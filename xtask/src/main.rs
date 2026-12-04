//! Developer automation: `ci`, `test`, `fixtures`, `bench`.
//!
//! - `cargo xtask ci` — fmt check + clippy `-D warnings` + tests + fixtures.
//! - `cargo xtask test` — tests only.
//! - `cargo xtask fixtures` — rebuild every `fixtures/*/*` case with two
//!   commits and compare the real binary's `--json` (subset) and mono raw
//!   output (byte-exact) against `facts.json` / `stdout.txt`.
//! - `cargo xtask bench` — cold/warm parse-cache table over synthetic files.
//! - `cargo xtask dist` — release binary + completions + man page + checksums
//!   under `target/distrib/`.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use semd_analyze::{analyze_with_cache, FileInput, RawDiff};
use semd_core::{
    AnalysisConfig, AnalysisState, BlobId, DiffLine, DiffLineKind, FileChange, FileRef, FileStatus,
    Hunk, RepoPath, Revision,
};
use semd_testkit::{assert_subset, load_facts, load_stdout, materialize, synthetic_files};

fn main() {
    let mut args = std::env::args().skip(1);
    let task = args.next().unwrap_or_else(|| {
        eprintln!("usage: cargo xtask <ci|test|fixtures [--filter <substr>]|bench|dist>");
        std::process::exit(2);
    });
    // `cargo xtask fixtures --filter rust` only runs fixtures whose path
    // contains the substring.
    let mut filter: Option<String> = None;
    let mut rest: Vec<String> = args.collect();
    if let Some(pos) = rest.iter().position(|a| a == "--filter") {
        if pos + 1 < rest.len() {
            filter = Some(rest.remove(pos + 1));
            rest.remove(pos);
        } else {
            eprintln!("xtask: --filter needs a value");
            std::process::exit(2);
        }
    }
    if !rest.is_empty() {
        eprintln!("xtask: unexpected arguments: {}", rest.join(" "));
        std::process::exit(2);
    }
    let code = match task.as_str() {
        "ci" => ci(),
        "test" => test(),
        "fixtures" => fixtures(filter.as_deref()),
        "bench" => bench(),
        "dist" => dist(),
        other => {
            eprintln!("xtask: unknown task '{other}'; expected ci|test|fixtures|bench|dist");
            2
        }
    };
    std::process::exit(code);
}

fn run(cmd: &str, args: &[&str], dir: &Path) -> i32 {
    println!("+ {cmd} {}", args.join(" "));
    let status = Command::new(cmd).args(args).current_dir(dir).status();
    match status {
        Ok(s) if s.success() => 0,
        Ok(s) => {
            eprintln!("xtask: '{cmd}' failed with {s}");
            1
        }
        Err(e) => {
            eprintln!("xtask: cannot run '{cmd}': {e}");
            1
        }
    }
}

fn workspace_root() -> PathBuf {
    // xtask lives at `<root>/xtask`, so its manifest dir's parent is the root.
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask has a parent dir")
        .to_path_buf()
}

fn ci() -> i32 {
    let root = workspace_root();
    for (cmd, args) in [
        ("cargo", vec!["fmt", "--all", "--check"]),
        (
            "cargo",
            vec![
                "clippy",
                "--workspace",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ],
        ),
        ("cargo", vec!["test", "--workspace"]),
    ] {
        let code = run(cmd, &args, &root);
        if code != 0 {
            return code;
        }
    }
    fixtures(None)
}

fn test() -> i32 {
    run("cargo", &["test", "--workspace"], &workspace_root())
}

/// Build a local release bundle: binary, completions, man page, checksums.
/// `cargo-dist`/the release workflow uploads the same layout.
fn dist() -> i32 {
    let root = workspace_root();
    let code = run("cargo", &["build", "--release", "-p", "semd-cli"], &root);
    if code != 0 {
        return code;
    }
    let out_dir = root.join("target").join("distrib");
    if let Err(e) = std::fs::create_dir_all(&out_dir) {
        eprintln!("xtask: cannot create {}: {e}", out_dir.display());
        return 1;
    }
    let exe = if cfg!(windows) { "semd.exe" } else { "semd" };
    let built = root.join("target").join("release").join(exe);
    let bin = out_dir.join(exe);
    if let Err(e) = std::fs::copy(&built, &bin) {
        eprintln!("xtask: cannot copy {}: {e}", built.display());
        return 1;
    }
    for (args, name) in [
        (vec!["completions", "bash"], "semd.bash"),
        (vec!["completions", "zsh"], "_semd"),
        (vec!["completions", "fish"], "semd.fish"),
        (vec!["man"], "semd.1"),
    ] {
        let output = Command::new(&bin).args(&args).output();
        match output {
            Ok(output) if output.status.success() => {
                if let Err(e) = std::fs::write(out_dir.join(name), output.stdout) {
                    eprintln!("xtask: cannot write {name}: {e}");
                    return 1;
                }
            }
            Ok(output) => {
                eprintln!("xtask: `semd {}` failed: {}", args.join(" "), output.status);
                return 1;
            }
            Err(e) => {
                eprintln!("xtask: cannot run {}: {e}", bin.display());
                return 1;
            }
        }
    }
    if let Err(e) = write_checksums(&out_dir) {
        eprintln!("xtask: cannot write SHA256SUMS: {e}");
        return 1;
    }
    println!("dist: artifacts in {}", out_dir.display());
    0
}

fn write_checksums(dir: &Path) -> std::io::Result<()> {
    let mut names = vec![
        "semd.bash".to_owned(),
        "semd.fish".to_owned(),
        "semd.1".to_owned(),
        "_semd".to_owned(),
    ];
    names.push(if cfg!(windows) { "semd.exe" } else { "semd" }.to_owned());
    let output = Command::new("sha256sum")
        .args(&names)
        .current_dir(dir)
        .output()
        .or_else(|_| {
            Command::new("shasum")
                .arg("-a")
                .arg("256")
                .args(&names)
                .current_dir(dir)
                .output()
        })?;
    if !output.status.success() {
        return Err(std::io::Error::other("checksum tool failed"));
    }
    std::fs::write(dir.join("SHA256SUMS"), output.stdout)
}

/// Cold vs warm parse-cache timings. Synthetic in-memory files, so the
/// numbers cover parsing + matching, not git ingestion. Soft gate: warns
/// (but succeeds) when the warm cache is not at least 1.5x faster.
fn bench() -> i32 {
    let config = AnalysisConfig::default();
    println!(
        "{:>6}  {:>8}  {:>10}  {:>10}  {:>8}  {:>10}",
        "files", "lines", "cold", "warm", "speedup", "cold target"
    );
    let mut slow = false;
    // Targets are the ARCH §11 rows covering at least this many lines
    // (50/120 ms, 500/700 ms, 2,000/2.5 s); these runs have fewer lines,
    // so the comparison is conservative.
    for (files, functions, target_cold_ms) in [
        (100usize, 6usize, 120.0),
        (1_000, 6, 700.0),
        (5_000, 6, 2_500.0),
    ] {
        let synthetic = synthetic_files(files, functions);
        let lines: usize = synthetic.iter().map(|f| f.new_text.lines().count()).sum();

        let cache_dir = match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(e) => {
                eprintln!("xtask bench: cannot create temp dir: {e}");
                return 1;
            }
        };
        let cache = match semd_parse::ParseCache::open_at(cache_dir.path().to_path_buf()) {
            Ok(cache) => cache,
            Err(e) => {
                eprintln!("xtask bench: cannot open cache: {e}");
                return 1;
            }
        };

        let cold_diff = build_diff(&synthetic);
        let start = Instant::now();
        let cold_set = analyze_with_cache(cold_diff, &config, Some(&cache));
        let cold = start.elapsed();

        // Warm-up populates whatever the cold pass did not, then measure.
        let _ = analyze_with_cache(build_diff(&synthetic), &config, Some(&cache));
        let warm_diff = build_diff(&synthetic);
        let start = Instant::now();
        let warm_set = analyze_with_cache(warm_diff, &config, Some(&cache));
        let warm = start.elapsed();

        assert_eq!(cold_set.files.len(), warm_set.files.len());
        let speedup = cold.as_secs_f64() / warm.as_secs_f64();
        let cold_ms = cold.as_secs_f64() * 1000.0;
        let warm_ms = warm.as_secs_f64() * 1000.0;
        println!(
            "{:>6}  {:>8}  {:>8.1}ms  {:>8.1}ms  {:>7.2}x  {:>8.0}ms",
            files, lines, cold_ms, warm_ms, speedup, target_cold_ms
        );
        let warm_target = target_cold_ms / 2.0;
        if cold_ms > target_cold_ms || warm_ms > warm_target {
            slow = true;
            eprintln!(
                "xtask bench: warning: {files} files at {cold_ms:.1}ms cold / {warm_ms:.1}ms warm \
                 misses {target_cold_ms:.0}ms / {warm_target:.0}ms targets"
            );
        }
        if speedup < 1.5 {
            slow = true;
            eprintln!(
                "xtask bench: warning: warm run on {files} files is only {speedup:.2}x faster"
            );
        }
    }
    if slow {
        println!("xtask bench: soft gate WARN (targets in ARCHITECTURE §11; not fatal)");
    } else {
        println!("xtask bench: soft gate PASS (cold/warm targets and >= 1.5x speedup)");
    }
    0
}

fn build_diff(files: &[semd_testkit::SyntheticFile]) -> RawDiff {
    let inputs = files
        .iter()
        .map(|file| {
            let old = file_ref(&file.path, file.old_blob, &file.old_text);
            let new = file_ref(&file.path, file.new_blob, &file.new_text);
            FileInput {
                change: FileChange {
                    old: Some(old),
                    new: Some(new),
                    status: FileStatus::Modified,
                    language: None,
                    analysis: AnalysisState::Analyzed,
                    hunks: vec![one_line_hunk()],
                    symbols: Vec::new(),
                    block_moves: Vec::new(),
                    warnings: Vec::new(),
                },
                old_text: Some(file.old_text.clone()),
                new_text: Some(file.new_text.clone()),
            }
        })
        .collect();
    RawDiff {
        base: Revision {
            spec: "base".into(),
            commit: None,
            label: "base".into(),
        },
        head: Revision {
            spec: "head".into(),
            commit: None,
            label: "head".into(),
        },
        files: inputs,
    }
}

fn file_ref(path: &str, blob: [u8; 20], text: &str) -> FileRef {
    FileRef {
        path: RepoPath::new(path),
        blob: BlobId(blob),
        byte_len: text.len() as u64,
        line_count: text.lines().count() as u32,
    }
}

fn one_line_hunk() -> Hunk {
    Hunk {
        old_start: 1,
        old_lines: 1,
        new_start: 1,
        new_lines: 1,
        lines: vec![
            DiffLine {
                kind: DiffLineKind::Removed,
                old_lineno: Some(1),
                new_lineno: None,
                text: "    let doubled = value.wrapping_mul(2);".into(),
            },
            DiffLine {
                kind: DiffLineKind::Added,
                old_lineno: None,
                new_lineno: Some(1),
                text: "    let doubled = value.wrapping_mul(3);".into(),
            },
        ],
    }
}

/// Rebuild every matching fixture and compare binary output.
fn fixtures(filter: Option<&str>) -> i32 {
    let root = workspace_root();
    // Make sure the binary under test is fresh.
    if run("cargo", &["build", "-p", "semd-cli"], &root) != 0 {
        return 1;
    }
    let bin = root.join("target").join("debug").join("semd");
    let mut cases = Vec::new();
    collect_fixtures(&root.join("fixtures"), &mut cases);
    cases.sort();
    if let Some(f) = filter {
        cases.retain(|c| c.to_string_lossy().contains(f));
    }
    if cases.is_empty() {
        eprintln!("xtask fixtures: no fixtures found under fixtures/");
        return 1;
    }
    let mut failures = 0;
    for case in &cases {
        if let Err(e) = check_fixture(&bin, case) {
            eprintln!("FAIL {}: {e}", case.display());
            failures += 1;
        } else {
            println!("ok   {}", case.display());
        }
    }
    if failures > 0 {
        eprintln!("xtask fixtures: {failures} failing fixture(s)");
        return 1;
    }
    println!("xtask fixtures: {} fixture(s) green", cases.len());
    0
}

fn collect_fixtures(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        // Symbol-only fixtures are validated by `cargo test -p semd-parse`,
        // not by the diff harness.
        if path.join(".symbols-only").exists() {
            println!(
                "skip  {} (symbols-only, see cargo test -p semd-parse)",
                path.display()
            );
            continue;
        }
        if path.join("old").is_dir() && path.join("new").is_dir() {
            out.push(path);
        } else {
            collect_fixtures(&path, out);
        }
    }
}

fn check_fixture(bin: &Path, case: &Path) -> Result<(), String> {
    let built = materialize(case);
    let repo_dir = built.repo.path();

    // Commit-to-commit mode, or worktree mode when the fixture overlays
    // uncommitted files via `worktree/`.
    let worktree_mode = case.join("worktree").is_dir();
    let mut json_args = vec!["--json".to_owned(), "--context".to_owned(), "3".to_owned()];
    // Raw/human run: raw by default; fixtures may pin `--mode` via a
    // `mode` file (M4 semantic fixtures).
    let mode = std::fs::read_to_string(case.join("mode"))
        .map(|s| s.trim().to_owned())
        .unwrap_or_else(|_| "raw".to_owned());
    if mode != "raw" && mode != "semantic" && mode != "stat" {
        return Err(format!(
            "unsupported fixture mode '{mode}' (expected raw|semantic|stat)"
        ));
    }
    let mut raw_args = vec![
        "--mode".to_owned(),
        mode,
        "--theme".to_owned(),
        "mono".to_owned(),
        "--width".to_owned(),
        "80".to_owned(),
        "--context".to_owned(),
        "3".to_owned(),
    ];
    if !worktree_mode {
        for a in [
            "--from".to_owned(),
            built.base.clone(),
            "--to".to_owned(),
            built.head.clone(),
        ] {
            json_args.push(a.clone());
            raw_args.push(a);
        }
    }
    let json_text = run_sem(bin, repo_dir, &json_args)?;
    let raw_text = run_sem(bin, repo_dir, &raw_args)?;

    let actual: serde_json::Value = serde_json::from_str(&json_text)
        .map_err(|e| format!("binary did not emit valid JSON: {e}\n{json_text}"))?;
    let expected = load_facts(case);
    assert_subset(&actual, &expected);

    if maybe_update_stdout(case, &raw_text)? {
        return Ok(());
    }
    let expected_stdout = load_stdout(case);
    if raw_text != expected_stdout {
        return Err(format!(
            "stdout.txt mismatch (re-run with UPDATE_STDOUT=1 and review the diff):\n--- expected ---\n{expected_stdout}\n--- actual ---\n{raw_text}"
        ));
    }
    Ok(())
}

/// Snapshot-update mode: `UPDATE_STDOUT=1` rewrites `stdout.txt` instead of
/// comparing. Always review the resulting `git diff` before committing.
fn maybe_update_stdout(case: &Path, raw_text: &str) -> Result<bool, String> {
    if std::env::var("UPDATE_STDOUT")
        .map(|v| v == "1")
        .unwrap_or(false)
    {
        std::fs::write(case.join("stdout.txt"), raw_text)
            .map_err(|e| format!("cannot write stdout.txt: {e}"))?;
        return Ok(true);
    }
    Ok(false)
}

fn run_sem(bin: &Path, dir: &Path, args: &[String]) -> Result<String, String> {
    let output = Command::new(bin)
        .args(args)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .env("CLICOLOR_FORCE", "0")
        .output()
        .map_err(|e| format!("cannot run test binary: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "semd exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    String::from_utf8(output.stdout).map_err(|e| format!("non-UTF-8 stdout: {e}"))
}

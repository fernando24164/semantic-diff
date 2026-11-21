//! Developer automation: `ci`, `test`, `fixtures`, `bench`.
//!
//! - `cargo xtask ci` — fmt check + clippy `-D warnings` + tests + fixtures.
//! - `cargo xtask test` — tests only.
//! - `cargo xtask fixtures` — rebuild every `fixtures/*/*` case with two
//!   commits and compare the real binary's `--json` (subset) and mono raw
//!   output (byte-exact) against `facts.json` / `stdout.txt`.
//! - `cargo xtask bench` — stub until M8.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

use semd_testkit::{assert_subset, load_facts, load_stdout, materialize};

fn main() {
    let mut args = std::env::args().skip(1);
    let task = args.next().unwrap_or_else(|| {
        eprintln!("usage: cargo xtask <ci|test|fixtures [--filter <substr>]|bench>");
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
        other => {
            eprintln!("xtask: unknown task '{other}'; expected ci|test|fixtures|bench");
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

fn bench() -> i32 {
    println!("xtask bench: criterion benchmarks arrive in M8");
    0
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

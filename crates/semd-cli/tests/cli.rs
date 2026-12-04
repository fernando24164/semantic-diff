//! CLI integration: exit codes, stderr contract, JSON validity, determinism.

use assert_cmd::Command;
use semd_testkit::TestRepo;

fn test_repo() -> (TestRepo, String, String) {
    let t = TestRepo::init();
    t.write("a.txt", "one\ntwo\nthree\n");
    let base = t.commit("base");
    t.write("a.txt", "one\nTWO\nthree\n");
    let head = t.commit("head");
    (t, base, head)
}

fn semd() -> Command {
    Command::cargo_bin("semd").unwrap()
}

#[test]
fn version_reports_semver() {
    semd()
        .arg("--version")
        .assert()
        .success()
        .stdout(predicates::str::contains("semd 0.1.0"));
}

#[test]
fn help_lists_subcommands() {
    let out = semd()
        .arg("--help")
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    for sub in ["diff", "pr", "compare", "symbols"] {
        assert!(text.contains(sub), "--help should list {sub}:\n{text}");
    }
}

#[test]
fn bad_revspec_exits_2_with_error_prefix() {
    let (t, _, _) = test_repo();
    semd()
        .current_dir(t.path())
        .args(["no-such-ref-xyz"])
        .assert()
        .code(2)
        .stderr(predicates::str::contains("semd: error:"))
        .stderr(predicates::str::contains("no-such-ref-xyz"));
}

#[test]
fn outside_a_repo_exits_2() {
    let dir = tempfile::tempdir().unwrap();
    semd()
        .current_dir(dir.path())
        .arg("--raw")
        .assert()
        .code(2)
        .stderr(predicates::str::contains("not a git repository"));
}

// Windows rejects control characters in file names; Unix filesystems allow them.
#[cfg(unix)]
#[test]
fn control_bytes_in_filenames_are_escaped_in_human_output() {
    let t = TestRepo::init();
    // ESC is legal in a git path and starts a terminal control sequence.
    let evil = "evil\u{1b}[31mred.rs";
    t.write(evil, "fn ok() {}\n");
    t.commit("base");
    t.write(evil, "fn ok() { let x = 1; }\n");

    for args in [
        vec!["--raw", "--theme", "mono", "--color", "always"],
        vec!["--stat", "--theme", "mono", "--color", "always"],
        vec!["--theme", "mono", "--color", "always"],
    ] {
        let out = semd()
            .current_dir(t.path())
            .args(&args)
            .assert()
            .success()
            .get_output()
            .stdout
            .clone();
        let text = String::from_utf8(out).unwrap();
        assert!(
            !text.contains('\u{1b}'),
            "{args:?} leaked an escape:\n{text}"
        );
        assert!(text.contains("\\x1b"), "{args:?} lost the path:\n{text}");
    }

    let out = semd()
        .current_dir(t.path())
        .arg("symbols")
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert!(
        !text.contains('\u{1b}'),
        "symbols leaked an escape:\n{text}"
    );
    assert!(text.contains("\\x1b"), "symbols lost the path:\n{text}");
}

#[test]
fn json_mode_reports_schema_version_1() {
    let (t, base, head) = test_repo();
    let out = semd()
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head, "--json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let value: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(value["schema_version"], 1);
    assert_eq!(value["files"][0]["status"]["kind"], "modified");
}

#[test]
fn stat_and_raw_succeed() {
    let (t, base, head) = test_repo();
    for mode in ["--stat", "--raw"] {
        semd()
            .current_dir(t.path())
            .args(["--from", &base, "--to", &head, mode])
            .assert()
            .success();
    }
}

#[test]
fn staged_and_from_conflict() {
    let (t, _, _) = test_repo();
    semd()
        .current_dir(t.path())
        .args(["--staged", "--from", "a", "--to", "b"])
        .assert()
        .code(2)
        .stderr(predicates::str::contains("semd: error:"));
}

#[test]
fn unimplemented_subcommands_fail_cleanly() {
    let (t, _, _) = test_repo();
    for args in [
        vec!["pr", "owner/repo#1"],
        vec!["compare", "https://example.com/r.git", "a..b"],
    ] {
        semd()
            .current_dir(t.path())
            .args(&args)
            .assert()
            .code(2)
            .stderr(predicates::str::contains("not implemented until"));
    }
}

#[test]
fn no_renames_flag_disables_move_detection() {
    let t = TestRepo::init();
    t.write("a.txt", "same\n");
    let base = t.commit("base");
    t.remove("a.txt");
    t.write("b.txt", "same\n");
    let head = t.commit("rename");

    // Default: paired as a rename.
    let out = semd()
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head, "--json-compact"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let value: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(value["files"][0]["status"]["kind"], "renamed");

    // Opt-out: plain delete + add.
    let out = semd()
        .current_dir(t.path())
        .args([
            "--from",
            &base,
            "--to",
            &head,
            "--json-compact",
            "--no-renames",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let value: serde_json::Value = serde_json::from_slice(&out).unwrap();
    let mut kinds: Vec<&str> = value["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["status"]["kind"].as_str().unwrap())
        .collect();
    kinds.sort_unstable();
    assert_eq!(kinds, vec!["added", "deleted"]);
}

#[test]
fn symbols_head_json_lists_rust_symbols() {
    let t = TestRepo::init();
    t.write("src/lib.rs", "pub fn hello() {}\nfn quiet() {}\n");
    t.write("notes.txt", "not rust\n");
    t.commit("base");

    // M3 acceptance shape: files[] | select(.path=="src/lib.rs") | .symbols | length > 0
    let out = semd()
        .current_dir(t.path())
        .args(["symbols", "HEAD", "--json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let value: serde_json::Value = serde_json::from_slice(&out).unwrap();
    let files = value["files"].as_array().unwrap();
    assert_eq!(files.len(), 1, "only .rs files are listed: {value}");
    assert_eq!(files[0]["path"], "src/lib.rs");
    assert!(!files[0]["symbols"].as_array().unwrap().is_empty());
}

#[test]
fn symbols_json_streams_multiple_files_as_one_document() {
    let t = TestRepo::init();
    t.write("a.rs", "fn a() {}\n");
    t.write("b.rs", "fn b() {}\n");
    t.commit("base");

    let out = semd()
        .current_dir(t.path())
        .args(["symbols", "HEAD", "--json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let value: serde_json::Value = serde_json::from_slice(&out).unwrap();
    let paths: Vec<&str> = value["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, vec!["a.rs", "b.rs"]);
}

#[test]
fn symbols_rejects_ranges() {
    let t = TestRepo::init();
    t.write("src/lib.rs", "fn f() {}\n");
    t.commit("base");
    semd()
        .current_dir(t.path())
        .args(["symbols", "HEAD~1..HEAD"])
        .assert()
        .code(2)
        .stderr(predicates::str::contains("single revision"));
}

#[test]
fn symbols_path_filter() {
    let t = TestRepo::init();
    t.write("src/a.rs", "fn a() {}\n");
    t.write("src/b.rs", "fn b() {}\n");
    t.commit("base");

    let out = semd()
        .current_dir(t.path())
        .args(["symbols", "HEAD", "--json", "--path", "src/a.rs"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let value: serde_json::Value = serde_json::from_slice(&out).unwrap();
    let files = value["files"].as_array().unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0]["path"], "src/a.rs");
}

#[test]
fn symbols_broken_pipe_exits_zero() {
    use std::io::Read as _;
    use std::process::Stdio;

    let t = TestRepo::init();
    for i in 0..200 {
        t.write(
            &format!("src/f{i}.rs"),
            &format!("pub fn f{i}() {{}}\n").repeat(50),
        );
    }
    t.commit("base");

    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_semd"))
        .current_dir(t.path())
        .args(["symbols", "HEAD", "--json"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn semd");
    let mut stdout = child.stdout.take().expect("piped stdout");
    let mut buf = [0u8; 20];
    stdout.read_exact(&mut buf).expect("read prefix");
    drop(stdout);

    let output = child.wait_with_output().expect("wait");
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
}

// APFS rejects arbitrary non-UTF-8 names; only Linux can create them here.
#[cfg(target_os = "linux")]
#[test]
fn non_utf8_worktree_path_is_skipped_with_warning() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;

    let t = TestRepo::init();
    let path = t.path().join(OsStr::from_bytes(b"caf\xe9.rs"));
    std::fs::write(&path, b"fn alpha() {}\n").unwrap();
    let _base = t.commit("base");
    std::fs::write(&path, b"fn alpha() { 1 }\n").unwrap();

    let out = semd()
        .current_dir(t.path())
        .args(["--json-compact"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let value: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(value["files"].as_array().unwrap().len(), 1, "{value}");
    assert_eq!(value["files"][0]["analysis"]["reason"], "non_utf8_path");
    assert_eq!(value["files"][0]["warnings"][0]["code"], "non_utf8");
    assert_eq!(value["files"][0]["symbols"], serde_json::json!([]));

    let out = semd()
        .current_dir(t.path())
        .args(["--mode", "semantic", "--theme", "mono"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("caf\u{fffd}.rs"), "{text}");
    assert!(text.contains("non-UTF-8 path"), "{text}");
    assert!(!text.contains("<unknown>"), "{text}");

    let out = semd()
        .current_dir(t.path())
        .args(["--raw", "--theme", "mono"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("caf\u{fffd}.rs"), "{text}");
    assert!(text.contains("non-UTF-8 file name"), "{text}");
    assert!(!text.contains("@@"), "{text}");

    let out = semd()
        .current_dir(t.path())
        .args(["--stat", "--theme", "mono"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("(skipped: non-UTF-8 path)"), "{text}");
}

#[test]
fn lfs_pointer_skip_is_reported_in_raw_and_stat() {
    let t = TestRepo::init();
    t.write(
        "model.bin",
        "version https://git-lfs/spec/v1\noid sha256:abc\n",
    );
    t.commit("base");
    t.write(
        "model.bin",
        "version https://git-lfs/spec/v1\noid sha256:def\n",
    );

    let out = semd()
        .current_dir(t.path())
        .args(["--raw", "--theme", "mono"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("git-lfs pointer"), "{text}");
    assert!(!text.contains("oid sha256:def"), "{text}");

    let out = semd()
        .current_dir(t.path())
        .args(["--stat", "--theme", "mono"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("(skipped: lfs pointer)"), "{text}");
}

#[cfg(target_os = "linux")]
#[test]
fn symbols_reports_non_utf8_paths_instead_of_omitting_them() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;

    let t = TestRepo::init();
    let dir = t.path().join(OsStr::from_bytes(b"caf\xe9"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("lib.rs"), b"fn alpha() {}\n").unwrap();
    t.commit("base");

    let out = semd()
        .current_dir(t.path())
        .args(["symbols", "HEAD", "--json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let value: serde_json::Value = serde_json::from_slice(&out).unwrap();
    let files = value["files"].as_array().unwrap();
    assert_eq!(files.len(), 1, "{value}");
    assert_eq!(files[0]["path"], "caf\u{fffd}/lib.rs");
    assert_eq!(files[0]["skipped"], "non_utf8_path");
    assert_eq!(files[0]["symbols"], serde_json::json!([]));
}

#[test]
fn symbols_path_prefix_accepts_a_trailing_slash() {
    let t = TestRepo::init();
    t.write("src/lib.rs", "fn alpha() {}\n");
    t.write("other.rs", "fn beta() {}\n");
    t.commit("base");

    let out = semd()
        .current_dir(t.path())
        .args(["symbols", "HEAD", "--path", "src/"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("src/lib.rs"), "{text}");
    assert!(!text.contains("other.rs"), "{text}");
}

#[cfg(target_os = "linux")]
#[test]
fn rename_to_non_utf8_path_keeps_rename_status() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;

    let t = TestRepo::init();
    t.write("old.rs", "fn alpha() {}\n");
    let base = t.commit("base");
    t.remove("old.rs");
    let path = t.path().join(OsStr::from_bytes(b"caf\xe9.rs"));
    std::fs::write(&path, b"fn alpha() {}\n").unwrap();
    let head = t.commit("rename");

    let out = semd()
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head, "--json-compact"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let value: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(value["files"].as_array().unwrap().len(), 1, "{value}");
    assert_eq!(value["files"][0]["status"]["kind"], "renamed");
    assert_eq!(value["files"][0]["analysis"]["reason"], "non_utf8_path");
}

#[test]
fn same_command_twice_is_byte_identical() {
    let (t, base, head) = test_repo();
    let run = || {
        semd()
            .current_dir(t.path())
            .args([
                "--from", &base, "--to", &head, "--theme", "mono", "--width", "80",
            ])
            .assert()
            .success()
            .get_output()
            .stdout
            .clone()
    };
    assert_eq!(run(), run());
}

#[test]
fn exit_code_reports_changes() {
    let (t, base, head) = test_repo();
    // Changes present -> exit 1 with --exit-code.
    semd()
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head, "--exit-code"])
        .assert()
        .code(1);
    // Same rev -> no changes -> exit 0 even with --exit-code.
    semd()
        .current_dir(t.path())
        .args(["--from", &head, "--to", &head, "--exit-code"])
        .assert()
        .success();
}

#[test]
fn no_color_matches_mono_theme() {
    use std::process::Command as StdCommand;
    let (t, base, head) = test_repo();
    let mono = semd()
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head, "--theme", "mono"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    // NO_COLOR=1 must produce the same bytes as --theme mono.
    let out = StdCommand::new(assert_cmd::cargo::cargo_bin("semd"))
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head])
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, mono);
}

#[test]
fn color_always_emits_ansi() {
    let (t, base, head) = test_repo();
    let out = semd()
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head, "--color", "always"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert!(
        out.windows(2).any(|w| w == b"\x1b["),
        "expected ANSI escapes with --color always"
    );
}

#[test]
fn dumb_terminal_and_color_never_emit_no_ansi() {
    use std::process::Command as StdCommand;
    let (t, base, head) = test_repo();
    let bin = assert_cmd::cargo::cargo_bin("semd");
    for (args, env) in [
        (vec!["--from", &base, "--to", &head], Some(("TERM", "dumb"))),
        (
            vec!["--from", &base, "--to", &head, "--color", "never"],
            None,
        ),
    ] {
        let mut cmd = StdCommand::new(&bin);
        cmd.current_dir(t.path()).args(&args);
        if let Some((key, value)) = env {
            cmd.env(key, value);
        }
        let out = cmd.output().unwrap();
        assert!(out.status.success());
        assert!(
            !out.stdout.windows(2).any(|w| w == b"\x1b["),
            "unexpected ANSI for {args:?}"
        );
    }
}

#[test]
fn lang_filter_disables_rust_analysis() {
    let (t, base, head) = test_repo();
    // a.txt is not Rust either way; use a Rust repo instead.
    let r = TestRepo::init();
    r.write("lib.rs", "fn f() {}\n");
    let b = r.commit("base");
    r.write("lib.rs", "fn g() {}\n");
    let h = r.commit("head");
    let out = semd()
        .current_dir(r.path())
        .args([
            "--from",
            &b,
            "--to",
            &h,
            "--json-compact",
            "--lang",
            "python",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let value: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(value["files"][0]["analysis"]["state"], "skipped");
    assert_eq!(value["files"][0]["language"], "rust");
    let _ = (t, base, head);
}

#[test]
fn default_mode_is_semantic() {
    let (t, base, head) = test_repo();
    let out = semd()
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("semantic diff"), "{text}");
}

#[test]
fn only_filters_rows_but_not_summary() {
    let t = TestRepo::init();
    t.write(
        "lib.rs",
        "fn old_name() {\n    let x = 1;\n    let y = x + 1;\n}\n",
    );
    let base = t.commit("base");
    t.write(
        "lib.rs",
        "fn new_name() {\n    let x = 1;\n    let y = x + 1;\n}\n",
    );
    let head = t.commit("head");

    let out = semd()
        .current_dir(t.path())
        .args([
            "--from", &base, "--to", &head, "--only", "body", "--theme", "mono",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert!(!text.contains("old_name -> new_name"), "{text}");
    assert!(text.contains("1 renamed"), "summary stays full:\n{text}");
}

#[test]
fn min_confidence_never_hides_added_rows() {
    let t = TestRepo::init();
    t.write(
        "lib.rs",
        "fn existing() {\n    let x = 1;\n    let y = x + 1;\n}\n",
    );
    let base = t.commit("base");
    t.write(
        "lib.rs",
        "fn existing() {\n    let x = 1;\n    let y = x + 1;\n}\nfn brand_new() {\n    let a = 1;\n    let b = a + 1;\n}\n",
    );
    let head = t.commit("head");

    let out = semd()
        .current_dir(t.path())
        .args([
            "--from",
            &base,
            "--to",
            &head,
            "--min-confidence",
            "1.0",
            "--theme",
            "mono",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("brand_new"), "{text}");
}

#[test]
fn min_confidence_keeps_reformatted_rows() {
    let t = TestRepo::init();
    t.write("lib.rs", "fn alpha() {\n    let x = 1;\n}\n");
    let base = t.commit("base");
    t.write("lib.rs", "fn alpha() {\n  let x = 1;\n}\n");
    let head = t.commit("head");

    let out = semd()
        .current_dir(t.path())
        .args([
            "--from",
            &base,
            "--to",
            &head,
            "--min-confidence",
            "0.5",
            "--theme",
            "mono",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("[=] alpha"), "{text}");
}

#[test]
fn wrapper_hint_skips_ambiguous_call_targets() {
    let t = TestRepo::init();
    t.write(
        "lib.rs",
        "struct A;\nimpl A { fn run(&self, x: u32) -> u32 { x + 1 } }\nstruct B;\nimpl B { fn run(&self, x: u32) -> u32 { x + 2 } }\n",
    );
    let base = t.commit("base");
    t.write(
        "lib.rs",
        "struct A;\nimpl A { fn run(&self, x: u32) -> u32 { x + 1 } }\nstruct B;\nimpl B { fn run(&self, x: u32) -> u32 { x + 2 }\n    fn go(&self, x: u32) -> u32 {\n        self.run(x)\n    }\n}\n",
    );
    let head = t.commit("head");

    let out = semd()
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head, "--json-compact"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let value: serde_json::Value = serde_json::from_slice(&out).unwrap();
    let symbols = value["files"][0]["symbols"].as_array().unwrap();
    let go = symbols
        .iter()
        .find(|symbol| symbol["name"]["to"] == "go")
        .expect("added go row");
    assert_eq!(go["refactor"], serde_json::json!([]));
}

#[test]
fn side_by_side_is_the_default() {
    let t = TestRepo::init();
    t.write(
        "lib.rs",
        "fn f() {\n    let x = 1;\n    let y = x + 1;\n}\n",
    );
    let base = t.commit("base");
    t.write(
        "lib.rs",
        "fn f() {\n    let x = 2;\n    let y = x + 2;\n}\n",
    );
    let head = t.commit("head");

    let out = semd()
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head, "--theme", "mono"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains('│'), "{text}");
    assert!(text.contains("let x = 1"), "{text}");
    assert!(text.contains("let x = 2"), "{text}");
    // Past on the left, present on the right.
    let row = text
        .lines()
        .find(|line| line.contains("let x = 1"))
        .expect("left side row");
    assert!(row.contains("let x = 2"), "{text}");
    assert!(
        row.find("let x = 1") < row.find("let x = 2"),
        "left column comes first: {row}"
    );
}

#[test]
fn no_pager_flag_keeps_streaming_output() {
    let (t, base, head) = test_repo();
    let out = semd()
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head, "--no-pager"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert!(!out.is_empty());
}

#[test]
fn no_side_by_side_restores_unified_hunks() {
    let t = TestRepo::init();
    t.write("lib.rs", "fn f() {\n    let x = 1;\n}\n");
    let base = t.commit("base");
    t.write("lib.rs", "fn f() {\n    let x = 2;\n}\n");
    let head = t.commit("head");

    let out = semd()
        .current_dir(t.path())
        .args([
            "--from",
            &base,
            "--to",
            &head,
            "--theme",
            "mono",
            "--no-side-by-side",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert!(!text.contains('│'), "{text}");
}

#[test]
fn sort_path_overrides_status_grouping() {
    let t = TestRepo::init();
    t.write("m.rs", "fn m() {\n    let x = 1;\n}\n");
    let base = t.commit("base");
    t.write("m.rs", "fn m() {\n    let x = 2;\n}\n");
    t.write("a.rs", "fn a() {\n    let y = 1;\n}\n");
    let head = t.commit("head");

    let out = semd()
        .current_dir(t.path())
        .args([
            "--from", &base, "--to", &head, "--sort", "path", "--theme", "mono",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    let a = text.find("a.rs").unwrap();
    let m = text.find("m.rs").unwrap();
    assert!(a < m, "path sort should put a.rs first:\n{text}");
}

#[test]
fn legend_is_forced_and_conflicts_with_no_legend() {
    let (t, base, head) = test_repo();
    let out = semd()
        .current_dir(t.path())
        .args([
            "--from", &base, "--to", &head, "--legend", "--theme", "mono",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("[+] added"), "{text}");

    semd()
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head, "--legend", "--no-legend"])
        .assert()
        .code(2)
        .stderr(predicates::str::contains("cannot combine"));
}

#[test]
fn only_rejects_unknown_kind() {
    let (t, base, head) = test_repo();
    semd()
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head, "--only", "added,klingon"])
        .assert()
        .code(2)
        .stderr(predicates::str::contains("unknown --only kind"));
}

#[test]
fn min_confidence_rejects_out_of_range() {
    let (t, base, head) = test_repo();
    semd()
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head, "--min-confidence", "1.5"])
        .assert()
        .code(2)
        .stderr(predicates::str::contains("within 0.0-1.0"));
}

#[test]
fn lang_rejects_unknown_language() {
    let (t, base, head) = test_repo();
    semd()
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head, "--lang", "klingon"])
        .assert()
        .code(2)
        .stderr(predicates::str::contains("unknown language"));
}

#[test]
fn jobs_zero_is_a_usage_error() {
    let (t, base, head) = test_repo();
    semd()
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head, "--jobs", "0"])
        .assert()
        .code(2)
        .stderr(predicates::str::contains("--jobs must be at least 1"));
}

#[test]
fn cache_and_jobs_do_not_change_json() {
    let t = TestRepo::init();
    t.write("src/lib.rs", "pub fn a() -> u32 {\n    1\n}\n");
    let base = t.commit("base");
    t.write("src/lib.rs", "pub fn b() -> u32 {\n    2\n}\n");
    let head = t.commit("head");

    let plain = semd()
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head, "--json-compact"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let tuned = semd()
        .current_dir(t.path())
        .args([
            "--from",
            &base,
            "--to",
            &head,
            "--json-compact",
            "--jobs",
            "2",
            "--no-cache",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert_eq!(plain, tuned);
}

#[test]
fn toon_output_is_plain_and_starts_with_the_schema() {
    let (t, base, head) = test_repo();
    let out = semd()
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head, "--toon"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert!(text.starts_with("schema_version: 1"), "{text}");
    assert!(!text.contains('\u{1b}'), "{text}");
}

#[test]
fn toon_conflicts_with_json() {
    let (t, base, head) = test_repo();
    semd()
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head, "--toon", "--json"])
        .assert()
        .code(2)
        .stderr(predicates::str::contains("only one of"));
}

#[test]
fn repo_config_theme_applies_from_a_subdirectory() {
    let (t, base, head) = test_repo();
    t.write("semd.toml", "[render]\ntheme = \"mono\"\n");
    let sub = t.path().join("nested");
    std::fs::create_dir_all(&sub).unwrap();
    let out = semd()
        .current_dir(&sub)
        .args(["--from", &base, "--to", &head, "--color", "always", "--raw"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert!(!out.contains(&0x1b), "repo config theme was ignored");
}

#[test]
fn explicit_config_beats_repo_config_and_no_config_skips_both() {
    let (t, base, head) = test_repo();
    t.write("semd.toml", "[render]\ntheme = \"mono\"\n");
    let explicit = t.path().join("explicit.toml");
    std::fs::write(&explicit, "[render]\ntheme = \"ansi\"\n").unwrap();

    let colored = semd()
        .current_dir(t.path())
        .args([
            "--from",
            &base,
            "--to",
            &head,
            "--config",
            explicit.to_str().unwrap(),
            "--color",
            "always",
            "--raw",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert!(
        colored.contains(&0x1b),
        "--config did not win over semd.toml"
    );

    let plain = semd()
        .current_dir(t.path())
        .args([
            "--from",
            &base,
            "--to",
            &head,
            "--no-config",
            "--color",
            "always",
            "--raw",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert!(
        plain.contains(&0x1b),
        "--no-config should fall back to the colored default theme"
    );

    semd()
        .current_dir(t.path())
        .args(["--config", "x.toml", "--no-config"])
        .assert()
        .code(2)
        .stderr(predicates::str::contains("cannot combine"));
}

#[test]
fn repo_config_overrides_user_config() {
    let user = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(user.path().join("semd")).unwrap();
    std::fs::write(
        user.path().join("semd").join("config.toml"),
        "[render]\ntheme = \"mono\"\n",
    )
    .unwrap();

    let (t, base, head) = test_repo();
    t.write("semd.toml", "[render]\ntheme = \"ansi\"\n");
    let out = semd()
        .env("XDG_CONFIG_HOME", user.path())
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head, "--color", "always", "--raw"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert!(
        out.contains(&0x1b),
        "repo config should override the user config"
    );
}

#[test]
fn semd_config_env_selects_the_user_layer() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("custom.toml");
    std::fs::write(&path, "[render]\ntheme = \"mono\"\n").unwrap();
    let (t, base, head) = test_repo();
    let out = semd()
        .env("SEMD_CONFIG", &path)
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head, "--color", "always", "--raw"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert!(!out.contains(&0x1b), "SEMD_CONFIG was not read");
}

#[test]
fn bad_or_unknown_config_keys_exit_2() {
    let (t, _, _) = test_repo();
    t.write("semd.toml", "[analysis]\nmin_similarty = 0.9\n");
    semd()
        .current_dir(t.path())
        .assert()
        .code(2)
        .stderr(predicates::str::contains("semd: error:"))
        .stderr(predicates::str::contains("min_similarty"));

    t.write("semd.toml", "[analysis]\nmin_similarity = 1.5\n");
    semd()
        .current_dir(t.path())
        .assert()
        .code(2)
        .stderr(predicates::str::contains("min_similarity"));
}

#[test]
fn config_languages_replace_the_defaults() {
    let (t, base, head) = test_repo();
    t.write("semd.toml", "[analysis]\nlanguages = [\"go\"]\n");
    let out = semd()
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head, "--json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let json: serde_json::Value = serde_json::from_slice(&out).unwrap();
    // `.txt` was never analyzable; this only proves the array parsed and the
    // run still succeeds. A Rust fixture below asserts the disabled language.
    assert_eq!(json["schema_version"], 1);

    let t = TestRepo::init();
    t.write("a.rs", "fn a() {}\n");
    let base = t.commit("base");
    t.write("a.rs", "fn a() {}\nfn b() {}\n");
    let head = t.commit("head");
    t.write("semd.toml", "[analysis]\nlanguages = [\"go\"]\n");
    let out = semd()
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head, "--json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let json: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(json["files"][0]["analysis"]["state"], "skipped");
    assert_eq!(
        json["files"][0]["analysis"]["reason"],
        "unsupported_language"
    );
}

#[test]
fn completions_and_man_pages_are_generated() {
    for shell in ["bash", "zsh", "fish"] {
        let out = semd()
            .args(["completions", shell])
            .assert()
            .success()
            .get_output()
            .stdout
            .clone();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("semd"), "{shell} completion lost the name");
    }

    let out = semd()
        .arg("man")
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains(".TH"), "man page has no roff title:\n{text}");
    assert!(text.contains("semd"), "man page lost the command name");
}

#[test]
fn semd_theme_env_is_used_when_the_flag_is_absent() {
    let (t, base, head) = test_repo();
    let out = semd()
        .env("SEMD_THEME", "mono")
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head, "--color", "always", "--raw"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert!(!out.contains(&0x1b), "SEMD_THEME was ignored");

    semd()
        .env("SEMD_THEME", "solarized")
        .current_dir(t.path())
        .args(["--from", &base, "--to", &head, "--raw"])
        .assert()
        .code(2)
        .stderr(predicates::str::contains("SEMD_THEME"));
}

#[test]
fn cache_dir_override_writes_symbols_there() {
    let t = TestRepo::init();
    t.write("a.rs", "fn a() {}\n");
    let base = t.commit("base");
    t.write("a.rs", "fn a() {}\nfn b() {}\n");
    let head = t.commit("head");
    let cache = tempfile::tempdir().unwrap();
    semd()
        .current_dir(t.path())
        .args([
            "--from",
            &base,
            "--to",
            &head,
            "--cache-dir",
            cache.path().to_str().unwrap(),
            "--json",
        ])
        .assert()
        .success();
    let symbols = cache.path().join("v1").join("symbols");
    let count = std::fs::read_dir(&symbols).unwrap().count();
    assert!(count > 0, "no cache entries under {}", symbols.display());
}

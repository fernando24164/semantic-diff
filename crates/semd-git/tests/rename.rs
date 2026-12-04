//! File rename/move detection (M2): commit diffs via `find_similar`,
//! worktree diffs via blob-hash pairing, `--no-renames` opt-out.

use semd_core::FileStatus;
use semd_git::{DiffRequest, Repo, Target};
use semd_testkit::TestRepo;

fn open(repo: &TestRepo) -> Repo {
    Repo::discover(repo.path()).expect("discover test repo")
}

fn range(t: &TestRepo, base: &str, head: &str, renames: bool) -> Vec<semd_git::RawFileChange> {
    let repo = open(t);
    let mut req = DiffRequest::new(
        Target::Commit(base.parse().unwrap()),
        Target::Commit(head.parse().unwrap()),
    );
    req.renames = renames;
    repo.diff(&req).expect("diff range")
}

fn kind_of(status: &FileStatus) -> &'static str {
    match status {
        FileStatus::Added => "added",
        FileStatus::Deleted => "deleted",
        FileStatus::Modified => "modified",
        FileStatus::Renamed { .. } => "renamed",
        FileStatus::Moved { .. } => "moved",
        FileStatus::RenamedAndMoved { .. } => "renamed_and_moved",
    }
}

#[test]
fn exact_rename_same_directory() {
    let t = TestRepo::init();
    t.write("svc.rs", "fn run() {\n    work();\n}\n");
    let base = t.commit("base");
    t.remove("svc.rs");
    t.write("service.rs", "fn run() {\n    work();\n}\n");
    let head = t.commit("rename");

    let files = range(&t, &base, &head, true);
    assert_eq!(files.len(), 1, "{files:?}");
    match &files[0].status {
        FileStatus::Renamed { similarity } => {
            assert!((*similarity - 1.0).abs() < 0.001, "{similarity}")
        }
        other => panic!("expected renamed, got {other:?}"),
    }
    assert_eq!(files[0].old.as_ref().unwrap().path.0, "svc.rs");
    assert_eq!(files[0].new.as_ref().unwrap().path.0, "service.rs");
    assert!(files[0].hunks.is_empty());
}

#[test]
fn directory_move_same_basename() {
    let t = TestRepo::init();
    t.write("src/auth.rs", "fn login() {\n    check();\n}\n");
    let base = t.commit("base");
    t.remove("src/auth.rs");
    t.write("src/session/auth.rs", "fn login() {\n    check();\n}\n");
    let head = t.commit("move");

    let files = range(&t, &base, &head, true);
    assert_eq!(files.len(), 1, "{files:?}");
    match &files[0].status {
        FileStatus::Moved { similarity } => {
            assert!((*similarity - 1.0).abs() < 0.001, "{similarity}")
        }
        other => panic!("expected moved, got {other:?}"),
    }
}

#[test]
fn rename_and_edit_reports_similarity_below_one() {
    let t = TestRepo::init();
    t.write(
        "src/old.rs",
        "fn alpha() {\n    one();\n    two();\n    three();\n    four();\n    five();\n}\n",
    );
    let base = t.commit("base");
    t.remove("src/old.rs");
    t.write(
        "lib/new.rs",
        "fn alpha() {\n    one();\n    TWO();\n    three();\n    four();\n    five();\n    six();\n}\n",
    );
    let head = t.commit("rename and edit");

    let files = range(&t, &base, &head, true);
    assert_eq!(files.len(), 1, "{files:?}");
    match &files[0].status {
        FileStatus::RenamedAndMoved { similarity } => {
            assert!(
                *similarity > 0.5 && *similarity < 1.0,
                "similarity={similarity}"
            );
        }
        other => panic!("expected renamed_and_moved, got {other:?}"),
    }
    assert!(!files[0].hunks.is_empty());
}

#[test]
fn no_renames_flag_keeps_delete_plus_add() {
    let t = TestRepo::init();
    t.write("svc.rs", "fn run() {\n    work();\n}\n");
    let base = t.commit("base");
    t.remove("svc.rs");
    t.write("service.rs", "fn run() {\n    work();\n}\n");
    let head = t.commit("rename");

    let files = range(&t, &base, &head, false);
    assert_eq!(files.len(), 2, "{files:?}");
    let mut kinds: Vec<&str> = files.iter().map(|f| kind_of(&f.status)).collect();
    kinds.sort_unstable();
    assert_eq!(kinds, vec!["added", "deleted"]);
}

#[test]
fn worktree_fallback_pairs_equal_blobs() {
    let t = TestRepo::init();
    t.write("a.txt", "same content\n");
    let base = t.commit("base");
    // Uncommitted delete + add with identical content.
    t.remove("a.txt");
    t.write("b.txt", "same content\n");

    let repo = open(&t);
    let mut req = DiffRequest::new(Target::Commit(base.parse().unwrap()), Target::Worktree);
    req.renames = true;
    let files = repo.diff(&req).expect("worktree diff");
    assert_eq!(files.len(), 1, "{files:?}");
    assert!(
        matches!(files[0].status, FileStatus::Renamed { .. }),
        "{:?}",
        files[0].status
    );
}

#[test]
fn high_threshold_suppresses_edit_pairing() {
    let t = TestRepo::init();
    t.write("src/old.rs", "fn alpha() {\n    one();\n    two();\n}\n");
    let base = t.commit("base");
    t.remove("src/old.rs");
    t.write("lib/new.rs", "fn alpha() {\n    one();\n    TWO();\n}\n");
    let head = t.commit("rename and edit");

    let repo = open(&t);
    let mut req = DiffRequest::new(
        Target::Commit(base.parse().unwrap()),
        Target::Commit(head.parse().unwrap()),
    );
    req.renames = true;
    req.rename_threshold = 100;
    let files = repo.diff(&req).expect("diff");
    // libgit2 0-100 similarity for a 1-line edit in 4 lines is below 100.
    let kinds: Vec<&str> = files.iter().map(|f| kind_of(&f.status)).collect();
    assert!(
        !kinds
            .iter()
            .any(|k| *k == "renamed" || *k == "moved" || *k == "renamed_and_moved"),
        "{kinds:?}"
    );
}

// Case-insensitive filesystems (default macOS/Windows) cannot hold both
// `Foo.txt` and `foo.txt`; the byte-level classification is Linux-only.
#[cfg(target_os = "linux")]
#[test]
fn case_only_rename_classified_by_exact_bytes() {
    let t = TestRepo::init();
    t.write("Foo.txt", "same\n");
    let base = t.commit("base");
    t.remove("Foo.txt");
    t.write("foo.txt", "same\n");
    let head = t.commit("case rename");

    let files = range(&t, &base, &head, true);
    assert_eq!(files.len(), 1, "{files:?}");
    assert!(
        matches!(files[0].status, FileStatus::Renamed { .. }),
        "{:?}",
        files[0].status
    );
}

#[test]
fn rename_detection_is_deterministic() {
    let t = TestRepo::init();
    t.write("src/auth.rs", "fn login() {\n    check();\n}\n");
    let base = t.commit("base");
    t.remove("src/auth.rs");
    t.write("src/session/auth.rs", "fn login() {\n    check();\n}\n");
    let head = t.commit("move");

    assert_eq!(range(&t, &base, &head, true), range(&t, &base, &head, true));
}

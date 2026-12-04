//! Tree-diff behavior: add/modify/delete, worktree, index, binary,
//! mode changes, edge cases, determinism.

use semd_core::{AnalysisState, FileStatus, SkipReason};
use semd_git::{DiffRequest, Repo, RevSpec, Target};
use semd_testkit::TestRepo;

fn open(repo: &TestRepo) -> Repo {
    Repo::discover(repo.path()).expect("discover test repo")
}

fn two_commits() -> (TestRepo, String, String) {
    let t = TestRepo::init();
    t.write("a.txt", "one\ntwo\nthree\n");
    t.write("gone.txt", "bye\n");
    let base = t.commit("base");
    t.write("a.txt", "one\nTWO\nthree\nfour\n");
    t.remove("gone.txt");
    t.write("new.txt", "hello\n");
    let head = t.commit("head");
    (t, base, head)
}

fn commit_range(t: &TestRepo, base: &str, head: &str) -> Vec<semd_git::RawFileChange> {
    let repo = open(t);
    let mut req = DiffRequest::new(
        Target::Commit(base.parse().unwrap()),
        Target::Commit(head.parse().unwrap()),
    );
    req.context = 3;
    repo.diff(&req).expect("diff range")
}

#[test]
fn modify_delete_add() {
    let (t, base, head) = two_commits();
    let files = commit_range(&t, &base, &head);
    let kinds: Vec<(&str, &str)> = files
        .iter()
        .map(|f| {
            let path = f.new.as_ref().or(f.old.as_ref()).unwrap().path.0.as_str();
            let kind = match f.status {
                FileStatus::Added => "added",
                FileStatus::Deleted => "deleted",
                FileStatus::Modified => "modified",
                _ => "other",
            };
            (path, kind)
        })
        .collect();
    assert!(kinds.contains(&("a.txt", "modified")), "{kinds:?}");
    assert!(kinds.contains(&("gone.txt", "deleted")), "{kinds:?}");
    assert!(kinds.contains(&("new.txt", "added")), "{kinds:?}");

    // Line numbers are 1-based and inclusive.
    let a = files
        .iter()
        .find(|f| f.new.as_ref().is_some_and(|r| r.path.0 == "a.txt"))
        .unwrap();
    assert!(!a.hunks.is_empty());
    let hunk = &a.hunks[0];
    assert_eq!((hunk.old_start, hunk.new_start), (1, 1));
    let removed: Vec<&str> = hunk
        .lines
        .iter()
        .filter(|l| l.kind == semd_core::DiffLineKind::Removed)
        .map(|l| l.text.as_str())
        .collect();
    assert_eq!(removed, vec!["two"]);
}

#[test]
fn untracked_included_by_default_and_excluded_on_request() {
    let t = TestRepo::init();
    t.write("tracked.txt", "hi\n");
    let base = t.commit("base");
    t.write("untracked.txt", "new here\n");

    let repo = open(&t);
    let base_target = Target::Commit(base.parse().unwrap());

    let mut req = DiffRequest::new(base_target.clone(), Target::Worktree);
    let files = repo.diff(&req).expect("worktree diff");
    assert!(files
        .iter()
        .any(|f| f.new.as_ref().is_some_and(|r| r.path.0 == "untracked.txt")));

    req.include_untracked = false;
    let files = repo.diff(&req).expect("tracked-only diff");
    assert!(!files
        .iter()
        .any(|f| f.new.as_ref().is_some_and(|r| r.path.0 == "untracked.txt")));
}

#[test]
fn worktree_sees_uncommitted_modifications() {
    let t = TestRepo::init();
    t.write("a.txt", "one\n");
    t.commit("base");
    t.write("a.txt", "one\ntwo\n");

    let repo = open(&t);
    let resolved = repo
        .resolve(&RevSpec::HeadToWorktree)
        .expect("resolve worktree");
    let req = DiffRequest::new(resolved.base, resolved.head);
    let files = repo.diff(&req).expect("diff");
    assert_eq!(files.len(), 1);
    assert!(matches!(files[0].status, FileStatus::Modified));
}

#[test]
fn worktree_sees_deletions() {
    let t = TestRepo::init();
    t.write("a.txt", "one\n");
    t.commit("base");
    t.remove("a.txt");

    let repo = open(&t);
    let req = DiffRequest::new(
        Target::Commit(t.sha("HEAD").parse().unwrap()),
        Target::Worktree,
    );
    let files = repo.diff(&req).expect("diff");
    assert_eq!(files.len(), 1);
    assert!(matches!(files[0].status, FileStatus::Deleted));
}

#[test]
fn staged_diffs_index() {
    let t = TestRepo::init();
    t.write("a.txt", "one\n");
    t.commit("base");
    // Modify and stage via the index directly.
    t.write("a.txt", "one\ntwo\n");
    {
        let repo_git = t.repo();
        let mut index = repo_git.index().unwrap();
        index.add_path(std::path::Path::new("a.txt")).unwrap();
        index.write().unwrap();
    }

    let repo = open(&t);
    let resolved = repo.resolve(&RevSpec::HeadToIndex).expect("resolve staged");
    let req = DiffRequest::new(resolved.base, resolved.head);
    let files = repo.diff(&req).expect("staged diff");
    assert_eq!(files.len(), 1, "{files:?}");
    assert!(matches!(files[0].status, FileStatus::Modified));
}

#[test]
fn binary_files_are_skipped_with_reason() {
    let t = TestRepo::init();
    t.write_bytes("img.bin", b"\x89PNG\r\n\x1a\n\0binary");
    let base = t.commit("base");
    t.write_bytes("img.bin", b"\x89PNG\r\n\x1a\n\0changed!");
    let head = t.commit("head");

    let files = commit_range(&t, &base, &head);
    assert_eq!(files.len(), 1);
    assert!(matches!(
        files[0].analysis,
        AnalysisState::Skipped {
            reason: SkipReason::Binary
        }
    ));
    assert!(files[0].hunks.is_empty());
    assert!(!files[0].warnings.is_empty());
}

// Windows has no executable bit, so the mode cannot change.
#[cfg(unix)]
#[test]
fn mode_change_is_modified_without_hunks() {
    let t = TestRepo::init();
    t.write("run.sh", "#!/bin/sh\necho hi\n");
    let base = t.commit("base");
    t.make_executable("run.sh");
    let head = t.commit("make executable");

    let files = commit_range(&t, &base, &head);
    assert_eq!(files.len(), 1, "{files:?}");
    assert!(matches!(files[0].status, FileStatus::Modified));
    assert!(files[0].hunks.is_empty());
}

#[test]
fn empty_file_add_has_no_hunks() {
    let t = TestRepo::init();
    let base = t.commit("empty base");
    t.write("empty.txt", "");
    let head = t.commit("add empty");

    let files = commit_range(&t, &base, &head);
    assert_eq!(files.len(), 1);
    assert!(matches!(files[0].status, FileStatus::Added));
    assert!(files[0].hunks.is_empty());
    assert!(matches!(files[0].analysis, AnalysisState::Analyzed));
}

#[test]
fn missing_trailing_newline_diffs_cleanly() {
    let t = TestRepo::init();
    t.write("a.txt", "one\ntwo");
    let base = t.commit("base");
    t.write("a.txt", "one\nTWO");
    let head = t.commit("head");

    let files = commit_range(&t, &base, &head);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].hunks.len(), 1);
    let hunk = &files[0].hunks[0];
    assert_eq!(
        (
            hunk.old_start,
            hunk.old_lines,
            hunk.new_start,
            hunk.new_lines
        ),
        (1, 2, 1, 2)
    );
}

#[test]
fn delete_plus_add_stays_separate_without_rename_detection() {
    // Rename-in-waiting: with detection off (M1 default, `--no-renames` in
    // M2+) a delete+add pair stays separate; with detection on (M2) the
    // same pair becomes a rename (see tests/rename.rs).
    let t = TestRepo::init();
    t.write("old_name.txt", "same content\n");
    let base = t.commit("base");
    t.remove("old_name.txt");
    t.write("new_name.txt", "same content\n");
    let head = t.commit("rename");

    let repo = open(&t);
    let mut req = DiffRequest::new(
        Target::Commit(base.parse().unwrap()),
        Target::Commit(head.parse().unwrap()),
    );
    req.renames = false;
    let files = repo.diff(&req).expect("diff");
    assert_eq!(files.len(), 2, "{files:?}");
    assert!(files
        .iter()
        .any(|f| matches!(f.status, FileStatus::Deleted)));
    assert!(files.iter().any(|f| matches!(f.status, FileStatus::Added)));
}

#[test]
fn pathspec_filters_files() {
    let (t, base, head) = two_commits();
    let repo = open(&t);
    let mut req = DiffRequest::new(
        Target::Commit(base.parse().unwrap()),
        Target::Commit(head.parse().unwrap()),
    );
    req.paths = vec!["a.txt".to_owned()];
    let files = repo.diff(&req).expect("filtered diff");
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].new.as_ref().unwrap().path.0, "a.txt");
}

#[test]
fn oversize_files_are_skipped_with_reason() {
    let t = TestRepo::init();
    t.write("big.txt", "x\n");
    let base = t.commit("base");
    let big = "y\n".repeat(10_000);
    t.write("big.txt", &big);
    let head = t.commit("head");

    let repo = open(&t);
    let mut req = DiffRequest::new(
        Target::Commit(base.parse().unwrap()),
        Target::Commit(head.parse().unwrap()),
    );
    req.max_file_bytes = 100;
    let files = repo.diff(&req).expect("diff");
    assert_eq!(files.len(), 1);
    assert!(matches!(
        files[0].analysis,
        AnalysisState::Skipped {
            reason: SkipReason::TooLarge
        }
    ));
    assert!(files[0].hunks.is_empty());
}

#[test]
fn oversize_worktree_file_is_skipped_without_reading_content() {
    let t = TestRepo::init();
    t.write("big.txt", "x\n");
    t.commit("base");
    let big = "y\n".repeat(10_000);
    t.write("big.txt", &big);

    let repo = open(&t);
    let mut req = DiffRequest::new(
        Target::Commit(t.sha("HEAD").parse().unwrap()),
        Target::Worktree,
    );
    req.max_file_bytes = 100;
    let files = repo.diff(&req).expect("diff");
    assert_eq!(files.len(), 1);
    assert!(matches!(
        files[0].analysis,
        AnalysisState::Skipped {
            reason: SkipReason::TooLarge
        }
    ));
    let new = files[0].new.as_ref().expect("new ref kept");
    assert_eq!(new.byte_len, big.len() as u64);
}

#[test]
fn same_command_twice_is_byte_identical() {
    let (t, base, head) = two_commits();
    let first = commit_range(&t, &base, &head);
    let second = commit_range(&t, &base, &head);
    assert_eq!(first, second);
}

#[test]
fn diff_line_budget_skips_with_reason() {
    let t = TestRepo::init();
    t.write("log.txt", "a\n");
    let base = t.commit("base");
    let big = "b\n".repeat(500);
    t.write("log.txt", &big);
    let head = t.commit("head");

    let repo = open(&t);
    let mut req = DiffRequest::new(
        Target::Commit(base.parse().unwrap()),
        Target::Commit(head.parse().unwrap()),
    );
    req.max_diff_lines_per_file = 10;
    let files = repo.diff(&req).expect("diff");
    assert_eq!(files.len(), 1);
    assert!(matches!(
        files[0].analysis,
        AnalysisState::Skipped {
            reason: SkipReason::TooLarge
        }
    ));
    assert!(files[0].hunks.is_empty());
    assert!(files[0]
        .warnings
        .iter()
        .any(|w| w.message.contains("max_diff_lines_per_file")));
}

#[test]
fn total_byte_budget_skips_later_files_with_warning() {
    let t = TestRepo::init();
    t.write("a.txt", "one\n");
    t.write("b.txt", "one\n");
    let base = t.commit("base");
    t.write("a.txt", "two\n");
    t.write("b.txt", "two\n");
    let head = t.commit("head");

    let repo = open(&t);
    let mut req = DiffRequest::new(
        Target::Commit(base.parse().unwrap()),
        Target::Commit(head.parse().unwrap()),
    );
    // Each file is 4 + 4 bytes across both sides; the first fits, the
    // second would push the running total past the cap.
    req.max_total_bytes = 10;
    let files = repo.diff(&req).expect("diff");

    assert_eq!(files.len(), 2);
    assert_eq!(files[0].new.as_ref().unwrap().path.0, "a.txt");
    assert!(
        !files[0].hunks.is_empty(),
        "the first file is exempt from the total budget"
    );
    assert!(matches!(files[0].analysis, AnalysisState::Analyzed));

    assert_eq!(files[1].new.as_ref().unwrap().path.0, "b.txt");
    assert!(matches!(
        files[1].analysis,
        AnalysisState::Skipped {
            reason: SkipReason::TooLarge
        }
    ));
    assert!(files[1].hunks.is_empty());
    assert!(files[1]
        .warnings
        .iter()
        .any(|w| w.message.contains("total diff budget")));
}

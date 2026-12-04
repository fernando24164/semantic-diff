//! Fixture materialization: `fixtures/<group>/<case>/{old,new,worktree}`.

use std::path::{Path, PathBuf};

use super::repo::TestRepo;

/// A fixture instantiated as two real commits.
pub struct FixtureRepo {
    /// The temporary repository holding both commits.
    pub repo: TestRepo,
    /// Full SHA of the `old/` commit.
    pub base: String,
    /// Full SHA of the `new/` commit.
    pub head: String,
}

/// Load and parse a fixture's `facts.json`.
pub fn load_facts(fixture_dir: &Path) -> serde_json::Value {
    let text = std::fs::read_to_string(fixture_dir.join("facts.json")).expect("read facts.json");
    serde_json::from_str(&text).expect("parse facts.json")
}

/// Build a repo from a fixture directory:
///
/// 1. copy `old/` → commit `base`,
/// 2. replace the worktree with `new/` → commit `head`,
/// 3. if `worktree/` exists, overlay it uncommitted (untracked/modified
///    worktree fixtures).
///
/// File mode bits (executable) are copied from the fixture sources so
/// mode-change fixtures survive.
pub fn materialize(fixture_dir: &Path) -> FixtureRepo {
    let repo = TestRepo::init();
    copy_tree(&fixture_dir.join("old"), repo.path(), true);
    let base = repo.commit("fixture: old");
    clear_worktree(repo.path());
    copy_tree(&fixture_dir.join("new"), repo.path(), true);
    let head = repo.commit("fixture: new");
    let overlay = fixture_dir.join("worktree");
    if overlay.is_dir() {
        copy_tree(&overlay, repo.path(), false);
    }
    FixtureRepo { repo, base, head }
}

/// Expected human output for a fixture (`--theme mono --width 80`).
pub fn load_stdout(fixture_dir: &Path) -> String {
    std::fs::read_to_string(fixture_dir.join("stdout.txt")).expect("read stdout.txt")
}

fn clear_worktree(root: &Path) {
    for entry in std::fs::read_dir(root).expect("read worktree") {
        let entry = entry.expect("dir entry");
        if entry.file_name() == ".git" {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            std::fs::remove_dir_all(&path).expect("clear dir");
        } else {
            std::fs::remove_file(&path).expect("clear file");
        }
    }
}

fn copy_tree(src: &Path, dst_root: &Path, create_root: bool) -> PathBuf {
    if create_root {
        std::fs::create_dir_all(dst_root).ok();
    }
    copy_dir(src, dst_root);
    dst_root.to_path_buf()
}

fn copy_dir(src: &Path, dst: &Path) {
    if !src.is_dir() {
        return;
    }
    for entry in std::fs::read_dir(src).expect("read fixture dir") {
        let entry = entry.expect("fixture entry");
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            std::fs::create_dir_all(&to).expect("create fixture dir");
            copy_dir(&from, &to);
        } else {
            std::fs::copy(&from, &to).expect("copy fixture file");
            copy_exec_bit(&from, &to);
        }
    }
}

#[cfg(unix)]
fn copy_exec_bit(from: &Path, to: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    let src_mode = std::fs::metadata(from)
        .expect("stat fixture file")
        .permissions()
        .mode();
    if src_mode & 0o111 != 0 {
        let mut perms = std::fs::metadata(to)
            .expect("stat copied file")
            .permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(to, perms).expect("chmod copied file");
    }
}

#[cfg(not(unix))]
fn copy_exec_bit(_from: &Path, _to: &Path) {}

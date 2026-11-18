//! Worktree helpers: disk reads and gitlink detection.

use std::path::Path;

/// gitlink (submodule) file mode.
pub(crate) const GITLINK_MODE: git2::FileMode = git2::FileMode::Commit;

/// Read a tracked or untracked file from the working tree.
pub(crate) fn read_worktree_file(workdir: &Path, rel: &Path) -> std::io::Result<Vec<u8>> {
    std::fs::read(workdir.join(rel))
}

//! Opening a repository from the filesystem.

use std::path::Path;

use super::{GitError, Repo};

impl Repo {
    /// Walk up from `start` until a git repository is found.
    ///
    /// `start` may be a file or a directory inside the worktree (or the
    /// `.git` dir itself). SHA-256 repositories are rejected: libgit2
    /// support is incomplete in v1.
    pub fn discover(start: &Path) -> Result<Self, GitError> {
        let inner = git2::Repository::discover(start)
            .map_err(|_| GitError::NotARepo(start.to_string_lossy().into_owned()))?;
        if is_sha256(&inner) {
            return Err(GitError::Sha256Unsupported);
        }
        Ok(Self { inner })
    }

    /// Worktree root, or `None` for bare repositories.
    pub fn workdir(&self) -> Option<&Path> {
        self.inner.workdir()
    }

    /// Read a blob's raw bytes from the object database. Used by the
    /// analysis pipeline to fetch file texts for parsed sides.
    pub fn read_blob(&self, blob: &semd_core::BlobId) -> Result<Vec<u8>, GitError> {
        let oid = git2::Oid::from_bytes(&blob.0).map_err(|_| GitError::Sha256Unsupported)?;
        crate::blob::read_odb_blob(&self.inner, oid)
    }
}

/// Best-effort SHA-256 detection via `extensions.objectFormat`.
fn is_sha256(repo: &git2::Repository) -> bool {
    repo.config()
        .and_then(|c| c.get_str("extensions.objectFormat").map(str::to_owned))
        .map(|v| v == "sha256")
        .unwrap_or(false)
}

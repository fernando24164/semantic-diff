//! Whole-revision file reads for `semd symbols` (M3 debug command).
//!
//! Walks one commit tree, reads blobs within the byte cap, and reports
//! skips explicitly. M4's pipeline will read only changed blobs; this
//! helper exists for whole-tree inspection.

use semd_core::{BlobId, RepoPath};

use super::{
    blob::{oid_to_blob, sniff_binary},
    GitError,
};

/// One file in a commit tree.
#[derive(Debug, Clone)]
pub struct TreeEntry {
    pub path: RepoPath,
    pub blob: BlobId,
    pub bytes: Option<Vec<u8>>,
    /// Why the content is absent (oversize, binary, submodule).
    pub skip: Option<TreeSkip>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeSkip {
    TooLarge,
    Binary,
    Submodule,
    /// Not read: the running total would exceed the budget.
    TotalBudget,
}

impl super::Repo {
    /// List files in `commit` with their bytes, sorted by path for
    /// determinism. `path_prefix` limits the walk before any blob is read;
    /// files past `max_total_bytes` are returned with [`TreeSkip::TotalBudget`]
    /// and never loaded.
    pub fn read_tree(
        &self,
        commit: &semd_core::CommitId,
        max_bytes: u64,
        max_total_bytes: u64,
        path_prefix: Option<&str>,
    ) -> Result<Vec<TreeEntry>, GitError> {
        let oid = git2::Oid::from_bytes(&commit.0).map_err(|_| GitError::Sha256Unsupported)?;
        let commit = self.inner.find_commit(oid).map_err(GitError::from)?;
        let tree = commit.tree().map_err(GitError::from)?;
        // Collect (path, blob, kind) first: the walk callback cannot fail,
        // so blob reads (which can) happen afterwards.
        let mut listed: Vec<(RepoPath, BlobId, Option<git2::ObjectType>)> = Vec::new();
        tree.walk(git2::TreeWalkMode::PreOrder, |root, entry| {
            // Directories are traversed, not reported.
            if entry.kind() == Some(git2::ObjectType::Tree) {
                return git2::TreeWalkResult::Ok;
            }
            let Some(name) = entry.name() else {
                return git2::TreeWalkResult::Ok;
            };
            if let Ok(blob) = oid_to_blob(&entry.id()) {
                let path = RepoPath::new(&format!("{root}{name}"));
                let matches = path_prefix.map_or(true, |prefix| {
                    path.0 == prefix
                        || path
                            .0
                            .strip_prefix(prefix)
                            .is_some_and(|rest| rest.starts_with('/'))
                });
                if matches {
                    listed.push((path, blob, entry.kind()));
                }
            }
            git2::TreeWalkResult::Ok
        })
        .map_err(GitError::from)?;

        let mut out = Vec::with_capacity(listed.len());
        let mut total_bytes: u64 = 0;
        let mut budget_exhausted = false;
        for (path, blob, kind) in listed {
            // Submodules point at commits, not blobs: record without content.
            if kind != Some(git2::ObjectType::Blob) {
                out.push(TreeEntry {
                    path,
                    blob,
                    bytes: None,
                    skip: Some(TreeSkip::Submodule),
                });
                continue;
            }
            if budget_exhausted {
                out.push(TreeEntry {
                    path,
                    blob,
                    bytes: None,
                    skip: Some(TreeSkip::TotalBudget),
                });
                continue;
            }
            let oid = git2::Oid::from_bytes(&blob.0).map_err(|_| GitError::Sha256Unsupported)?;
            // Header only: an oversize blob never enters memory.
            let (size, _) = self
                .inner
                .odb()
                .map_err(GitError::from)?
                .read_header(oid)
                .map_err(GitError::from)?;
            if (size as u64) > max_bytes {
                out.push(TreeEntry {
                    path,
                    blob,
                    bytes: None,
                    skip: Some(TreeSkip::TooLarge),
                });
                continue;
            }
            // Budget: keep the first file even if the config is odd, then
            // stop reading once the running total would exceed the cap.
            if total_bytes > 0 && total_bytes + size as u64 > max_total_bytes {
                budget_exhausted = true;
                out.push(TreeEntry {
                    path,
                    blob,
                    bytes: None,
                    skip: Some(TreeSkip::TotalBudget),
                });
                continue;
            }
            let bytes = self
                .inner
                .find_blob(oid)
                .map_err(GitError::from)?
                .content()
                .to_vec();
            total_bytes += size as u64;
            if sniff_binary(&bytes) {
                out.push(TreeEntry {
                    path,
                    blob,
                    bytes: None,
                    skip: Some(TreeSkip::Binary),
                });
            } else {
                out.push(TreeEntry {
                    path,
                    blob,
                    bytes: Some(bytes),
                    skip: None,
                });
            }
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(out)
    }
}

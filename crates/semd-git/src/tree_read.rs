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
    /// Path relative to the worktree root.
    pub path: RepoPath,
    /// Blob id in the commit tree.
    pub blob: BlobId,
    /// File bytes, absent when skipped.
    pub bytes: Option<Vec<u8>>,
    /// Why the content is absent (oversize, binary, submodule).
    pub skip: Option<TreeSkip>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// Why a tree entry has no content.
pub enum TreeSkip {
    /// Over the per-file byte cap.
    TooLarge,
    /// Binary content.
    Binary,
    /// Git submodule entry.
    Submodule,
    /// The path is not valid UTF-8.
    NonUtf8Path,
    /// Not read: the running total would exceed the budget.
    TotalBudget,
}

impl super::Repo {
    /// List files in `commit` with their bytes, sorted by path for
    /// determinism. `path_prefix` limits the walk before any blob is read;
    /// `accept` filters supported files before any blob is read. Files past
    /// `max_total_bytes` are returned with [`TreeSkip::TotalBudget`] and
    /// never loaded. Non-UTF-8 names are reported with
    /// [`TreeSkip::NonUtf8Path`] rather than omitted.
    pub fn read_tree(
        &self,
        commit: &semd_core::CommitId,
        max_bytes: u64,
        max_total_bytes: u64,
        path_prefix: Option<&str>,
        mut accept: impl FnMut(&RepoPath) -> bool,
    ) -> Result<Vec<TreeEntry>, GitError> {
        let oid = git2::Oid::from_bytes(&commit.0).map_err(|_| GitError::Sha256Unsupported)?;
        let commit = self.inner.find_commit(oid).map_err(GitError::from)?;
        // Collect raw paths first. An iterative walk keeps invalid UTF-8
        // directory names out of git2's UTF-8 callback root and avoids
        // unbounded recursion on hostile trees.
        let mut listed: Vec<(Vec<u8>, BlobId, Option<git2::ObjectType>)> = Vec::new();
        let path_prefix = path_prefix.map(|prefix| prefix.trim_end_matches('/'));
        let mut stack = vec![(commit.tree_id(), Vec::new())];
        while let Some((tree_id, root)) = stack.pop() {
            let tree = self.inner.find_tree(tree_id).map_err(GitError::from)?;
            for entry in tree.iter() {
                let mut raw_path = root.clone();
                raw_path.extend_from_slice(entry.name_bytes());
                if entry.kind() == Some(git2::ObjectType::Tree) {
                    raw_path.push(b'/');
                    stack.push((entry.id(), raw_path));
                    continue;
                }
                let path = RepoPath::new(&String::from_utf8_lossy(&raw_path));
                let matches = path_prefix.map_or(true, |prefix| {
                    path.0 == prefix
                        || path
                            .0
                            .strip_prefix(prefix)
                            .is_some_and(|rest| rest.starts_with('/'))
                });
                if matches && accept(&path) {
                    if let Ok(blob) = oid_to_blob(&entry.id()) {
                        listed.push((raw_path, blob, entry.kind()));
                    }
                }
            }
        }
        // Budget order follows exact path bytes, not lossy display text.
        listed.sort_by(|a, b| a.0.cmp(&b.0));

        let mut out = Vec::with_capacity(listed.len());
        let mut total_bytes: u64 = 0;
        let mut budget_exhausted = false;
        for (raw_path, blob, kind) in listed {
            let valid_utf8 = std::str::from_utf8(&raw_path).is_ok();
            let path = RepoPath::new(&String::from_utf8_lossy(&raw_path));
            if !valid_utf8 {
                out.push(TreeEntry {
                    path,
                    blob,
                    bytes: None,
                    skip: Some(TreeSkip::NonUtf8Path),
                });
                continue;
            }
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

//! `semd-git`: local git access behind a small, stable surface.
//!
//! Everything `git2` is hidden here. The rest of `semd` sees only
//! [`Repo`], [`Target`], [`RevSpec`], [`Resolved`], [`DiffRequest`] and
//! [`RawFileChange`]. No shelling out to `git` (ADR-0001).

#![forbid(unsafe_code)]

mod blob;
mod discover;
mod error;
mod revspec;
mod tree_diff;
mod tree_read;
mod worktree;

pub use error::GitError;
pub use revspec::{Resolved, RevSpec};
pub use tree_diff::{DiffRequest, RawFileChange};
pub use tree_read::{TreeEntry, TreeSkip};

/// Open handle to a git repository. Hides `git2::Repository`.
pub struct Repo {
    pub(crate) inner: git2::Repository,
}

/// One endpoint of a diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Commit(semd_core::CommitId),
    Index,
    Worktree,
}

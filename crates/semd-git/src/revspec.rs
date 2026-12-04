//! Revspec parsing and resolution (`ARCHITECTURE.md` §6.1).
//!
//! | CLI form | Meaning |
//! |---|---|
//! | _(none)_ | working tree + index vs `HEAD` |
//! | `--staged` | index vs `HEAD` |
//! | `<rev>` | working tree vs `<rev>` |
//! | `<a>..<b>` | tree `<b>` vs tree `<a>` |
//! | `<a>...<b>` | merge-base(`<a>`,`<b>`) vs `<b>` |
//! | `--from <a> --to <b>` | tree `<b>` vs tree `<a>` |

use semd_core::{CommitId, Revision};

use super::{GitError, Repo, Target};

/// A parsed revision specification, before object resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RevSpec {
    /// `semd`: working tree + index vs `HEAD`.
    HeadToWorktree,
    /// `semd --staged`: index vs `HEAD`.
    HeadToIndex,
    /// `semd <rev>`: working tree vs `<rev>`.
    RevToWorktree(String),
    /// `semd <a>..<b>` and `semd --from <a> --to <b>`.
    TwoDot {
        /// Base revision.
        base: String,
        /// Head revision.
        head: String,
    },
    /// `semd <a>...<b>`: base is the merge-base.
    ThreeDot {
        /// Left side of `...`.
        base: String,
        /// Right side of `...`.
        head: String,
    },
}

impl RevSpec {
    /// Parse the positional revspec argument: `<rev>`, `<a>..<b>` or
    /// `<a>...<b>`. `--staged` and `--from/--to` are handled by the CLI and
    /// never reach this function.
    pub fn parse(text: &str) -> Result<Self, GitError> {
        if text.is_empty() {
            return Err(GitError::InvalidRevspec {
                spec: text.to_owned(),
                reason: "empty revspec",
            });
        }
        if let Some((a, b)) = text.split_once("...") {
            if a.is_empty() || b.is_empty() {
                return Err(GitError::InvalidRevspec {
                    spec: text.to_owned(),
                    reason: "expected <a>...<b> with non-empty sides",
                });
            }
            return Ok(Self::ThreeDot {
                base: a.to_owned(),
                head: b.to_owned(),
            });
        }
        if let Some((a, b)) = text.split_once("..") {
            if a.is_empty() || b.is_empty() {
                return Err(GitError::InvalidRevspec {
                    spec: text.to_owned(),
                    reason: "expected <a>..<b> with non-empty sides",
                });
            }
            return Ok(Self::TwoDot {
                base: a.to_owned(),
                head: b.to_owned(),
            });
        }
        Ok(Self::RevToWorktree(text.to_owned()))
    }
}

/// A resolved diff: concrete endpoints plus display revisions.
#[derive(Debug, Clone)]
pub struct Resolved {
    /// Resolved base endpoint.
    pub base: Target,
    /// Resolved head endpoint.
    pub head: Target,
    /// Display revision for the base side.
    pub base_rev: Revision,
    /// Display revision for the head side.
    pub head_rev: Revision,
    /// Set for `...` (symmetric difference).
    pub merge_base: Option<CommitId>,
}

impl Repo {
    /// Resolve a [`RevSpec`] to concrete [`Target`]s.
    ///
    /// Commit-to-commit diffs read blobs only from the object database,
    /// never from the working tree. Errors name the offending revspec.
    pub fn resolve(&self, spec: &RevSpec) -> Result<Resolved, GitError> {
        match spec {
            RevSpec::HeadToWorktree => {
                let base = self.commit_of("HEAD")?;
                Ok(Resolved {
                    base: Target::Commit(base),
                    head: Target::Worktree,
                    base_rev: Revision {
                        spec: "HEAD".into(),
                        commit: Some(base),
                        label: short(base),
                    },
                    head_rev: Revision {
                        spec: "working tree".into(),
                        commit: None,
                        label: "working tree".into(),
                    },
                    merge_base: None,
                })
            }
            RevSpec::HeadToIndex => {
                let base = self.commit_of("HEAD")?;
                Ok(Resolved {
                    base: Target::Commit(base),
                    head: Target::Index,
                    base_rev: Revision {
                        spec: "HEAD".into(),
                        commit: Some(base),
                        label: short(base),
                    },
                    head_rev: Revision {
                        spec: "index".into(),
                        commit: None,
                        label: "index".into(),
                    },
                    merge_base: None,
                })
            }
            RevSpec::RevToWorktree(rev) => {
                let base = self.commit_of(rev)?;
                Ok(Resolved {
                    base: Target::Commit(base),
                    head: Target::Worktree,
                    base_rev: Revision {
                        spec: rev.clone(),
                        commit: Some(base),
                        label: short(base),
                    },
                    head_rev: Revision {
                        spec: "working tree".into(),
                        commit: None,
                        label: "working tree".into(),
                    },
                    merge_base: None,
                })
            }
            RevSpec::TwoDot { base, head } => {
                let b = self.commit_of(base)?;
                let h = self.commit_of(head)?;
                Ok(Resolved {
                    base: Target::Commit(b),
                    head: Target::Commit(h),
                    base_rev: Revision {
                        spec: base.clone(),
                        commit: Some(b),
                        label: short(b),
                    },
                    head_rev: Revision {
                        spec: head.clone(),
                        commit: Some(h),
                        label: short(h),
                    },
                    merge_base: None,
                })
            }
            RevSpec::ThreeDot { base, head } => {
                let b = self.commit_of(base)?;
                let h = self.commit_of(head)?;
                let mb_oid = self
                    .inner
                    .merge_base(oid_of(b)?, oid_of(h)?)
                    .map_err(|_| GitError::NoMergeBase(base.clone(), head.clone()))?;
                let mb = CommitId::from_bytes(mb_oid.as_bytes())
                    .map_err(|_| GitError::Sha256Unsupported)?;
                Ok(Resolved {
                    base: Target::Commit(mb),
                    head: Target::Commit(h),
                    base_rev: Revision {
                        spec: format!("{base} (merge-base)"),
                        commit: Some(mb),
                        label: short(mb),
                    },
                    head_rev: Revision {
                        spec: head.clone(),
                        commit: Some(h),
                        label: short(h),
                    },
                    merge_base: Some(mb),
                })
            }
        }
    }

    /// Resolve a single revision name to a commit id.
    fn commit_of(&self, rev: &str) -> Result<CommitId, GitError> {
        let obj = match self.inner.revparse_single(rev) {
            Ok(obj) => obj,
            Err(_) if rev == "HEAD" && head_is_unborn(&self.inner) => {
                return Err(GitError::UnbornHead);
            }
            Err(_) => return Err(GitError::NoSuchRevision(rev.to_owned())),
        };
        let commit = obj
            .peel_to_commit()
            .map_err(|_| GitError::NoSuchRevision(rev.to_owned()))?;
        CommitId::from_bytes(commit.id().as_bytes()).map_err(|_| GitError::Sha256Unsupported)
    }
}

fn head_is_unborn(repo: &git2::Repository) -> bool {
    matches!(repo.head(), Err(ref e) if e.code() == git2::ErrorCode::UnbornBranch)
}

fn short(id: CommitId) -> String {
    id.to_string()[..7].to_owned()
}

fn oid_of(id: CommitId) -> Result<git2::Oid, GitError> {
    git2::Oid::from_bytes(&id.0).map_err(|_| GitError::Sha256Unsupported)
}

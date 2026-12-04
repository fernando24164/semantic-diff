//! Typed errors for repository access and revspec handling.

/// Failures from [`crate::Repo`]. Every variant that stems from user input
/// names the offending revspec or path so the CLI can print it (exit 2).
#[derive(Debug, thiserror::Error)]
pub enum GitError {
    /// No git repository found searching up from the given path.
    #[error("not a git repository (searched from '{0}'); run inside a git worktree")]
    NotARepo(String),

    /// The revspec string itself is malformed (`a..`, `..b`, empty parts).
    #[error("invalid revspec '{spec}': {reason}")]
    InvalidRevspec {
        /// The offending revspec.
        spec: String,
        /// Why it is malformed.
        reason: &'static str,
    },

    /// The revspec parsed but matched no commit.
    #[error("revspec '{0}' did not match any commit")]
    NoSuchRevision(String),

    /// `HEAD` (or the requested ref) has no commits yet.
    #[error("unborn HEAD: no commits yet; commit something or add untracked files first")]
    UnbornHead,

    /// `a...b` with no common ancestor.
    #[error("no merge-base between '{0}' and '{1}'")]
    NoMergeBase(String, String),

    /// Direction a milestone does not support yet (M1: base is always a commit).
    #[error("unsupported diff direction: {0}")]
    UnsupportedDirection(String),

    /// Bare repository combined with a worktree endpoint.
    #[error("bare repository has no working tree")]
    NoWorktree,

    /// SHA-256 object format is not supported in v1.
    #[error("SHA-256 repositories are not supported in v1")]
    Sha256Unsupported,

    /// A single file could not be read; the diff continues without it.
    /// (Surfaced per-file as `AnalysisState::Failed`, not as this error.)
    #[error("cannot read '{path}': {message}")]
    UnreadableFile {
        /// File that could not be read.
        path: String,
        /// Underlying error.
        message: String,
    },

    /// Anything else from libgit2.
    #[error("git error: {0}")]
    Git(String),
}

impl From<git2::Error> for GitError {
    fn from(e: git2::Error) -> Self {
        Self::Git(e.message().to_owned())
    }
}

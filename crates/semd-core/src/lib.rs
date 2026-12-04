//! `semd-core`: pure data types for `semd`.
//!
//! This crate has no I/O, no git access, no parsing and no terminal
//! dependencies. It defines the stable data model shared by every other
//! crate: revisions, file changes, hunks, symbols, deltas, summaries,
//! configuration and errors. See `docs/ARCHITECTURE.md` §5.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod block;
pub mod changeset;
pub mod config;
pub mod delta;
pub mod error;
pub mod file;
pub mod fingerprint;
pub mod ids;
pub mod revision;
pub mod symbol;

pub use block::{BlockMove, Location, Side, SymbolRef};
pub use changeset::{
    AnalysisState, ChangeSet, FileCounts, SkipReason, Summary, SymbolCounts, Warning, WarningCode,
};
pub use config::AnalysisConfig;
pub use delta::{
    dice, round3, BodyChange, Confidence, Evidence, LocationChange, NameChange, OrderChange,
    RefactorHint, SignatureChange, SymbolDelta, VisibilityChange,
};
pub use error::CoreError;
pub use file::{DiffLine, DiffLineKind, FileChange, FileRef, FileStatus, Hunk};
pub use fingerprint::{Fingerprint, MinHash, FINGERPRINT_ALGO_VERSION};
pub use ids::{BlobId, CommitId, RepoPath, SymbolId};
pub use revision::Revision;
pub use symbol::{LineSpan, Symbol, SymbolKind, Visibility};

/// Language of a source file, when it could be determined.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LanguageId {
    /// Rust (`.rs`).
    Rust,
    /// Python (`.py`, `.pyi`).
    Python,
    /// TypeScript (`.ts`, `.tsx`).
    TypeScript,
    /// JavaScript (`.js`, `.jsx`, `.mjs`, `.cjs`).
    JavaScript,
    /// Go (`.go`).
    Go,
}

impl LanguageId {
    /// All languages known to the data model (parse support arrives per-milestone).
    pub const ALL: &'static [LanguageId] = &[
        LanguageId::Rust,
        LanguageId::Python,
        LanguageId::TypeScript,
        LanguageId::JavaScript,
        LanguageId::Go,
    ];

    /// CLI spelling (`CLI.md` §3 `--lang`).
    pub fn as_str(self) -> &'static str {
        match self {
            LanguageId::Rust => "rust",
            LanguageId::Python => "python",
            LanguageId::TypeScript => "typescript",
            LanguageId::JavaScript => "javascript",
            LanguageId::Go => "go",
        }
    }
}

impl std::str::FromStr for LanguageId {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "rust" | "rs" => Ok(LanguageId::Rust),
            "python" | "py" => Ok(LanguageId::Python),
            "typescript" | "ts" => Ok(LanguageId::TypeScript),
            "javascript" | "js" => Ok(LanguageId::JavaScript),
            "go" => Ok(LanguageId::Go),
            other => Err(format!(
                "unknown language '{other}'; expected one of rust,python,typescript,javascript,go"
            )),
        }
    }
}

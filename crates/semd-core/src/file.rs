//! File changes, hunks and diff lines: the ground truth of every diff.

use crate::{
    block::BlockMove, changeset::AnalysisState, changeset::Warning, delta::SymbolDelta, BlobId,
    LanguageId, RepoPath,
};

/// One changed (or unchanged-but-listed) file in a diff.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FileChange {
    /// File on the base side. `None` for added files.
    #[serde(default)]
    pub old: Option<FileRef>,
    /// File on the head side. `None` for deleted files.
    #[serde(default)]
    pub new: Option<FileRef>,
    /// Added/deleted/modified/renamed/moved.
    pub status: FileStatus,
    /// Detected language. `None` for skipped files and unknown extensions.
    #[serde(default)]
    pub language: Option<LanguageId>,
    /// Whether semantic analysis ran for this file.
    pub analysis: AnalysisState,
    /// Line hunks. Always present for text files, even when semantic
    /// analysis is skipped: the raw diff is ground truth.
    #[serde(default)]
    pub hunks: Vec<Hunk>,
    /// Symbol deltas. Empty until M4.
    #[serde(default)]
    pub symbols: Vec<SymbolDelta>,
    /// Block moves touching this file. Empty until M6.
    #[serde(default)]
    pub block_moves: Vec<BlockMove>,
    /// Per-file warnings (binary, too large, non-UTF-8, ...).
    #[serde(default)]
    pub warnings: Vec<Warning>,
}

/// File-level status. Rename/move detection arrives in M2; M1 emits only
/// `Added`, `Deleted` and `Modified`.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileStatus {
    /// File exists only on the head side.
    Added,
    /// File exists only on the base side.
    Deleted,
    /// Same path, changed content or mode.
    Modified,
    /// Basename changed.
    Renamed {
        /// Git similarity, 0.0–1.0.
        similarity: f32,
    },
    /// Directory changed, basename kept.
    Moved {
        /// Git similarity, 0.0–1.0.
        similarity: f32,
    },
    /// Both basename and directory changed.
    RenamedAndMoved {
        /// Git similarity, 0.0–1.0.
        similarity: f32,
    },
}

/// One side of a file: where it lives and how big it is.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FileRef {
    /// Path relative to the worktree root.
    pub path: RepoPath,
    /// Git blob id (zero for worktree-only content without an index entry).
    pub blob: BlobId,
    /// File size in bytes.
    pub byte_len: u64,
    /// Number of lines in the file.
    pub line_count: u32,
}

/// One hunk of a unified diff. Line numbers are 1-based and inclusive;
/// `old_start`/`new_start` point at the first line of the hunk (context or
/// change). A `\r` in CRLF files is part of the line ending and is never
/// counted: spans count lines, not bytes.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Hunk {
    /// First base-side line of the hunk (1-based).
    pub old_start: u32,
    /// Number of base-side lines in the hunk.
    pub old_lines: u32,
    /// First head-side line of the hunk (1-based).
    pub new_start: u32,
    /// Number of head-side lines in the hunk.
    pub new_lines: u32,
    /// Hunk body lines in diff order.
    pub lines: Vec<DiffLine>,
}

/// One line inside a hunk, without its trailing newline.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DiffLine {
    /// Context, addition or removal.
    pub kind: DiffLineKind,
    /// Base-side line number (1-based); `None` for additions.
    pub old_lineno: Option<u32>,
    /// Head-side line number (1-based); `None` for removals.
    pub new_lineno: Option<u32>,
    /// Line text without the trailing newline. For CRLF input the `\r`
    /// is preserved here so display stays faithful; hunk spans still
    /// count lines only.
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
/// Kind of a line inside a hunk.
pub enum DiffLineKind {
    /// Unchanged line included for context.
    Context,
    /// Line present only on the head side.
    Added,
    /// Line present only on the base side.
    Removed,
}

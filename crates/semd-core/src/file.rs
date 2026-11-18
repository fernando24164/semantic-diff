//! File changes, hunks and diff lines: the ground truth of every diff.

use crate::{
    block::BlockMove, changeset::AnalysisState, changeset::Warning, delta::SymbolDelta, BlobId,
    LanguageId, RepoPath,
};

/// One changed (or unchanged-but-listed) file in a diff.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FileChange {
    /// File on the base side. `None` for added files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old: Option<FileRef>,
    /// File on the head side. `None` for deleted files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new: Option<FileRef>,
    pub status: FileStatus,
    /// Detected language. `None` in M1 (no parsing yet) and for skipped files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<LanguageId>,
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
    Added,
    Deleted,
    Modified,
    Renamed { similarity: f32 },
    Moved { similarity: f32 },
    RenamedAndMoved { similarity: f32 },
}

/// One side of a file: where it lives and how big it is.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FileRef {
    pub path: RepoPath,
    pub blob: BlobId,
    pub byte_len: u64,
    pub line_count: u32,
}

/// One hunk of a unified diff. Line numbers are 1-based and inclusive;
/// `old_start`/`new_start` point at the first line of the hunk (context or
/// change). A `\r` in CRLF files is part of the line ending and is never
/// counted: spans count lines, not bytes.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Hunk {
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub lines: Vec<DiffLine>,
}

/// One line inside a hunk, without its trailing newline.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub old_lineno: Option<u32>,
    pub new_lineno: Option<u32>,
    /// Line text without the trailing newline. For CRLF input the `\r`
    /// is preserved here so display stays faithful; hunk spans still
    /// count lines only.
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffLineKind {
    Context,
    Added,
    Removed,
}

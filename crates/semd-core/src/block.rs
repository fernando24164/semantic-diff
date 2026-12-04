//! Block moves and refactor hints.

use crate::{symbol::LineSpan, RepoPath, SymbolId};

/// N moved lines, attached to the destination file.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BlockMove {
    /// Source location of the moved lines.
    pub from: Location,
    /// Destination location of the moved lines.
    pub to: Location,
    /// Non-empty lines moved.
    pub lines: u32,
    /// 1.0 for exact chunk fingerprints.
    pub confidence: f32,
}

/// A path + span: one end of a block move.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Location {
    /// File containing the lines.
    pub path: RepoPath,
    /// Inclusive line range.
    pub span: LineSpan,
}

/// Which side of a diff a symbol reference points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// The base/old revision.
    Old,
    /// The head/new revision.
    New,
}

/// Reference to a symbol on one side of a file. `name` is carried for
/// human-readable annotations (JSON additive field, ADR-0004).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SymbolRef {
    /// File containing the symbol.
    pub path: RepoPath,
    /// Which revision side the id belongs to.
    pub side: Side,
    /// File-local symbol id.
    pub id: SymbolId,
    /// Qualified name, for display only.
    #[serde(default)]
    pub name: String,
}

//! Block moves and refactor hints.

use crate::{symbol::LineSpan, RepoPath, SymbolId};

/// N moved lines, attached to the destination file.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BlockMove {
    pub from: Location,
    pub to: Location,
    /// Non-empty lines moved.
    pub lines: u32,
    /// 1.0 for exact chunk fingerprints.
    pub confidence: f32,
}

/// A path + span: one end of a block move.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Location {
    pub path: RepoPath,
    pub span: LineSpan,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Old,
    New,
}

/// Reference to a symbol on one side of a file. `name` is carried for
/// human-readable annotations (JSON additive field, ADR-0004).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SymbolRef {
    pub path: RepoPath,
    pub side: Side,
    pub id: SymbolId,
    #[serde(default)]
    pub name: String,
}

//! Symbols: named items (functions, structs, ...) extracted from source.
//!
//! M1 note: no extraction happens yet (`semd-parse` arrives in M3). These
//! types are defined now because they are part of the frozen JSON contract
//! (`docs/ARCHITECTURE.md` §5) and cost nothing to stabilize early.

use crate::{fingerprint::Fingerprint, SymbolId};

/// A named item in a source file.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Symbol {
    pub id: SymbolId,
    pub kind: SymbolKind,
    /// Unqualified name: `parse_token`.
    pub name: String,
    /// Qualified name: `impl Parser::parse_token`, `Class.method`, ...
    pub qualified_name: String,
    pub visibility: Visibility,
    /// 1-based inclusive span of the whole item.
    pub span: LineSpan,
    /// Item text from its start through the start of its body, whitespace
    /// collapsed to single spaces, with the symbol's own name excluded
    /// from the hash (but present in the text).
    pub signature: String,
    pub fingerprint: Fingerprint,
    pub parent: Option<SymbolId>,
    pub children: Vec<SymbolId>,
}

#[derive(
    Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum SymbolKind {
    Function,
    Method,
    Struct,
    Enum,
    Trait,
    Impl,
    Class,
    Interface,
    Module,
    Constant,
    Static,
    TypeAlias,
    Macro,
    Other(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    Public,
    Crate,
    Private,
    Unknown,
}

/// 1-based inclusive line span.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct LineSpan {
    pub start: u32,
    pub end: u32,
}

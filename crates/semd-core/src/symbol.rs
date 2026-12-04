//! Symbols: named items (functions, structs, ...) extracted from source.
//!
//! M1 note: no extraction happens yet (`semd-parse` arrives in M3). These
//! types are defined now because they are part of the frozen JSON contract
//! (`docs/ARCHITECTURE.md` §5) and cost nothing to stabilize early.

use crate::{fingerprint::Fingerprint, SymbolId};

/// A named item in a source file.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Symbol {
    /// File-local identifier.
    pub id: SymbolId,
    /// Function, struct, class, ...
    pub kind: SymbolKind,
    /// Unqualified name: `parse_token`.
    pub name: String,
    /// Qualified name: `impl Parser::parse_token`, `Class.method`, ...
    pub qualified_name: String,
    /// Declared visibility.
    pub visibility: Visibility,
    /// 1-based inclusive span of the whole item.
    pub span: LineSpan,
    /// Item text from its start through the start of its body, whitespace
    /// collapsed to single spaces, with the symbol's own name excluded
    /// from the hash (but present in the text).
    pub signature: String,
    /// Body/signature/doc hashes.
    pub fingerprint: Fingerprint,
    /// Enclosing symbol (`impl`, `class`, `mod`), if any.
    pub parent: Option<SymbolId>,
    /// Direct children (methods of an impl, members of a class).
    pub children: Vec<SymbolId>,
}

#[derive(
    Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
/// Kind of an extracted source symbol.
pub enum SymbolKind {
    /// Free function.
    Function,
    /// Function/method inside an impl, class or receiver.
    Method,
    /// Struct or record.
    Struct,
    /// Enum.
    Enum,
    /// Trait.
    Trait,
    /// Impl block container.
    Impl,
    /// Class.
    Class,
    /// Interface.
    Interface,
    /// Module/namespace container.
    Module,
    /// Constant.
    Constant,
    /// Static variable.
    Static,
    /// Type alias.
    TypeAlias,
    /// Macro definition.
    Macro,
    /// Grammar-specific kind not covered above.
    Other(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
/// Declared visibility of a symbol.
pub enum Visibility {
    /// Exported from the crate/module.
    Public,
    /// Crate-visible only.
    Crate,
    /// Module-private.
    Private,
    /// Language has no visibility concept or it could not be read.
    Unknown,
}

/// 1-based inclusive line span.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct LineSpan {
    /// First line (1-based, inclusive).
    pub start: u32,
    /// Last line (1-based, inclusive).
    pub end: u32,
}

//! Symbol deltas: composable per-symbol facts (populated in M4).
//!
//! A symbol can be renamed *and* relocated *and* edited at the same time,
//! so a delta is a set of optional parts plus `confidence` and `evidence`,
//! not a combinatorial enum.

use crate::{symbol::LineSpan, RepoPath, SymbolId};

/// One matched (or added/removed) symbol pair.
///
/// `old`/`new` are local ids within that file side; `None` on one side
/// means added/removed. Every claim carries `confidence` + `evidence`.
///
/// Conventions (M4): `name` and `location` are always `Some` — identity is
/// explicit, and spans locate the change. A rename is `name` with
/// `from != to`; a relocation is `location` with `from_path != to_path`
/// (equal paths mean span info only, never a move claim).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SymbolDelta {
    /// Local id on the base side (`None` when added).
    #[serde(default)]
    pub old: Option<SymbolId>,
    /// Local id on the head side (`None` when removed).
    #[serde(default)]
    pub new: Option<SymbolId>,
    /// Qualified-name change, when the name differs.
    #[serde(default)]
    pub name: Option<NameChange>,
    /// Path/span change; a path difference is a relocation.
    #[serde(default)]
    pub location: Option<LocationChange>,
    /// Signature change.
    #[serde(default)]
    pub signature: Option<SignatureChange>,
    /// Body change.
    #[serde(default)]
    pub body: Option<BodyChange>,
    /// Visibility change (`pub`, `export`, ...).
    #[serde(default)]
    pub visibility: Option<VisibilityChange>,
    /// Order change within the file.
    #[serde(default)]
    pub order: Option<OrderChange>,
    /// A changed hunk touched the span but no token-level delta was found.
    #[serde(default)]
    pub reformatted: bool,
    /// Advisory extract/inline/wrapper hints.
    #[serde(default)]
    pub refactor: Vec<RefactorHint>,
    /// Confidence in this delta, 0.0–1.0.
    pub confidence: f32,
    /// Why the matcher paired these symbols.
    #[serde(default)]
    pub evidence: Vec<Evidence>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
/// Qualified-name change.
pub struct NameChange {
    /// Old qualified name.
    pub from: String,
    /// New qualified name.
    pub to: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
/// Path and span change for a matched symbol.
pub struct LocationChange {
    /// Base-side path.
    pub from_path: RepoPath,
    /// Head-side path.
    pub to_path: RepoPath,
    /// Base-side span.
    pub from_span: LineSpan,
    /// Head-side span.
    pub to_span: LineSpan,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
/// Signature change between two matched symbols.
pub struct SignatureChange {
    /// Old signature, name excluded from the hash.
    pub from: String,
    /// New signature, name excluded from the hash.
    pub to: String,
    /// Change in parameter count (negative means fewer).
    pub parameter_count_delta: i16,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
/// Body similarity and changed-line counts.
pub struct BodyChange {
    /// Estimated token Jaccard, 0.0–1.0.
    pub similarity: f32,
    /// Added changed lines inside the body.
    pub added_lines: u32,
    /// Removed changed lines inside the body.
    pub removed_lines: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
/// Visibility change between two matched symbols.
pub struct VisibilityChange {
    /// Old visibility.
    pub from: crate::Visibility,
    /// New visibility.
    pub to: crate::Visibility,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
/// Position change relative to sibling symbols.
pub struct OrderChange {
    /// Index among siblings on the base side.
    pub from_index: u32,
    /// Index among siblings on the head side.
    pub to_index: u32,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
/// Why a matcher paired two symbols.
pub enum Evidence {
    /// Same qualified name.
    ExactName,
    /// Identical normalized body.
    ExactBody,
    /// Identical shape fingerprint (literals/names erased).
    ExactShape,
    /// Fuzzy match with the given similarity.
    Fuzzy {
        /// Token similarity, 0.0–1.0.
        similarity: f32,
    },
    /// Chunk-level block evidence.
    Chunk {
        /// Number of lines in the chunk.
        lines: u32,
    },
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
/// Advisory refactor hint attached to a symbol row (M6).
pub enum RefactorHint {
    /// Code was extracted into a new symbol.
    Extract {
        /// The new symbol.
        into: crate::SymbolRef,
        /// Symbols whose removed lines were extracted.
        from: Vec<crate::SymbolRef>,
        /// Fraction of the new body covered by moved lines.
        coverage: f32,
    },
    /// A symbol was inlined into its callers.
    Inline {
        /// The removed symbol.
        from: crate::SymbolRef,
        /// Symbols that absorbed its lines.
        into: Vec<crate::SymbolRef>,
        /// Fraction of the old body covered by moved lines.
        coverage: f32,
    },
    /// A small function only delegates to another one.
    Wrapper {
        /// The delegated-to symbol.
        wraps: crate::SymbolRef,
        /// Confidence in the wrapper heuristic.
        confidence: f32,
    },
}

/// Confidence/similarity values serialized with 3 decimals (CLI §7).
pub type Confidence = f32;

/// Round a 0.0–1.0 float to 3 decimals for stable JSON output.
pub fn round3(v: f32) -> f32 {
    (v * 1000.0).round() / 1000.0
}

/// Dice similarity `2·kept / total` from the doubled kept count, defined
/// as 1.0 on empty input and rounded to 3 decimals (CLI §7). Shared by
/// file-level (semd-git) and symbol-level (semd-analyze) matching so the
/// rounding rule lives in exactly one place.
pub fn dice(kept_times_two: u64, total: u64) -> f32 {
    if total == 0 {
        return 1.0;
    }
    round3(kept_times_two as f32 / total as f32)
}

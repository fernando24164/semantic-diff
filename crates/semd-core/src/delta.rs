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
    #[serde(default)]
    pub old: Option<SymbolId>,
    #[serde(default)]
    pub new: Option<SymbolId>,
    #[serde(default)]
    pub name: Option<NameChange>,
    #[serde(default)]
    pub location: Option<LocationChange>,
    #[serde(default)]
    pub signature: Option<SignatureChange>,
    #[serde(default)]
    pub body: Option<BodyChange>,
    #[serde(default)]
    pub visibility: Option<VisibilityChange>,
    #[serde(default)]
    pub order: Option<OrderChange>,
    #[serde(default)]
    pub reformatted: bool,
    #[serde(default)]
    pub refactor: Vec<RefactorHint>,
    pub confidence: f32,
    #[serde(default)]
    pub evidence: Vec<Evidence>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NameChange {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LocationChange {
    pub from_path: RepoPath,
    pub to_path: RepoPath,
    pub from_span: LineSpan,
    pub to_span: LineSpan,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SignatureChange {
    pub from: String,
    pub to: String,
    pub parameter_count_delta: i16,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BodyChange {
    /// Estimated token Jaccard, 0.0–1.0.
    pub similarity: f32,
    pub added_lines: u32,
    pub removed_lines: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct VisibilityChange {
    pub from: crate::Visibility,
    pub to: crate::Visibility,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OrderChange {
    pub from_index: u32,
    pub to_index: u32,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Evidence {
    ExactName,
    ExactBody,
    ExactShape,
    Fuzzy { similarity: f32 },
    Chunk { lines: u32 },
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefactorHint {
    Extract {
        into: crate::SymbolRef,
        from: Vec<crate::SymbolRef>,
        coverage: f32,
    },
    Inline {
        from: crate::SymbolRef,
        into: Vec<crate::SymbolRef>,
        coverage: f32,
    },
    Wrapper {
        wraps: crate::SymbolRef,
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

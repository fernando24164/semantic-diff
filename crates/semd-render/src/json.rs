//! JSON output: pretty (`--json`) and compact (`--json-compact`).
//!
//! Serializes the [`ChangeSet`](semd_core::ChangeSet) as-is: no ANSI, no
//! terminal dependence, stable field order from the struct definitions.

use semd_core::ChangeSet;

use crate::RenderError;

/// Pretty-printed JSON document.
pub fn to_json_pretty(cs: &ChangeSet) -> Result<String, RenderError> {
    serde_json::to_string_pretty(cs).map_err(RenderError::Json)
}

/// Single-line JSON document with identical data.
pub fn to_json_compact(cs: &ChangeSet) -> Result<String, RenderError> {
    serde_json::to_string(cs).map_err(RenderError::Json)
}

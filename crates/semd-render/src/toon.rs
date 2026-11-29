//! TOON output (`--toon`): the same `ChangeSet` document as JSON, encoded
//! with Token-Oriented Object Notation for LLM prompts.

use semd_core::ChangeSet;

use crate::RenderError;

/// Encode the full changeset as TOON (spec v4.1, comma delimiter).
pub fn to_toon(cs: &ChangeSet) -> Result<String, RenderError> {
    serde_toon::to_string(cs).map_err(|e| RenderError::Toon(e.to_string()))
}

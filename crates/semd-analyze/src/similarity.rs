//! Similarity primitives: MinHash Jaccard, line overlap, token ratios.
//!
//! All estimates are deterministic and rounded to 3 decimals for stable
//! JSON output.

use semd_core::{round3, Fingerprint};

/// Estimated token Jaccard from two MinHash sketches, or `None` when
/// either side has no sketch (fewer than `min_sketch_tokens` body tokens).
pub fn sketch_similarity(a: &Fingerprint, b: &Fingerprint) -> Option<f32> {
    match (&a.sketch, &b.sketch) {
        (Some(x), Some(y)) => {
            let equal = x
                .values
                .iter()
                .zip(y.values.iter())
                .filter(|(p, q)| p == q)
                .count();
            Some(round3(equal as f32 / x.values.len() as f32))
        }
        _ => None,
    }
}

/// Smaller-over-larger token-count ratio, or `None` when either side is
/// empty (fuzzy matching requires both sides non-empty).
pub fn token_ratio(a: u32, b: u32) -> Option<f32> {
    if a == 0 || b == 0 {
        return None;
    }
    Some(a.min(b) as f32 / a.max(b) as f32)
}

/// Dice similarity: [`semd_core::dice`], re-exported so callers keep one
/// import path for all similarity helpers.
pub use semd_core::dice;

/// Line overlap within a symbol span: `2·(span_lines − changed) /
/// (old_span_lines + new_span_lines)`.
pub fn line_overlap(old_span_lines: u32, new_span_lines: u32, changed: u32) -> f32 {
    let kept = old_span_lines.min(new_span_lines).saturating_sub(changed);
    dice(2 * kept as u64, (old_span_lines + new_span_lines) as u64)
}

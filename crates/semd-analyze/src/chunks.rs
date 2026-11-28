//! Content-defined chunking over changed lines (`ARCHITECTURE.md` §6.6).
//!
//! Gear hash over normalized line bytes; cut on `hash & 15 == 0` with the
//! configured min/max bounds (default 4/64, average 16). The same table and
//! normalization are used on both sides, so identical line sequences chunk
//! identically regardless of where they start in the file.

use semd_core::FINGERPRINT_ALGO_VERSION;

/// One changed line with its 1-based line number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Line {
    pub lineno: u32,
    pub text: String,
}

/// One chunk: line range plus a BLAKE3 fingerprint of its normalized text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Chunk {
    pub start: u32,
    pub end: u32,
    pub fingerprint: [u8; 32],
    /// Non-empty lines in the chunk.
    pub non_empty: u32,
    /// Total lines in the chunk.
    pub lines: u32,
}

/// Gear table: a fixed pseudo-random value per byte. Generated at compile
/// time so both sides and all runs agree without runtime state.
const fn gear_table() -> [u64; 256] {
    let mut table = [0u64; 256];
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    let mut i = 0;
    while i < 256 {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        table[i] = z ^ (z >> 31);
        i += 1;
    }
    table
}

static GEAR: [u64; 256] = gear_table();

/// Collapse whitespace so reindented code still matches. Blank lines
/// normalize to the empty string.
pub(crate) fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Split `lines` into content-defined chunks. The final tail is emitted
/// when it has at least `min` lines or when no cut happened at all; callers
/// still enforce the non-empty-line minimum before matching.
pub(crate) fn chunk_lines(lines: &[Line], min: u32, max: u32) -> Vec<Chunk> {
    if lines.is_empty() {
        return Vec::new();
    }
    let min = min.max(1);
    let max = max.max(min);
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut hash = 0u64;
    for (i, line) in lines.iter().enumerate() {
        let normalized = normalize(&line.text);
        for byte in normalized.as_bytes() {
            hash = (hash << 1).wrapping_add(GEAR[*byte as usize]);
        }
        let len = (i - start + 1) as u32;
        if len >= max || (len >= min && hash & 15 == 0) {
            out.push(chunk_of(&lines[start..=i]));
            start = i + 1;
            hash = 0;
        }
    }
    if start < lines.len() {
        let tail = &lines[start..];
        if tail.len() as u32 >= min || out.is_empty() {
            out.push(chunk_of(tail));
        }
    }
    out
}

fn chunk_of(lines: &[Line]) -> Chunk {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"semd-chunk-v");
    hasher.update(&FINGERPRINT_ALGO_VERSION.to_le_bytes());
    hasher.update(&(lines.len() as u64).to_le_bytes());
    let mut non_empty = 0u32;
    for line in lines {
        let normalized = normalize(&line.text);
        if !normalized.is_empty() {
            non_empty += 1;
        }
        hasher.update(&(normalized.len() as u64).to_le_bytes());
        hasher.update(normalized.as_bytes());
    }
    Chunk {
        start: lines[0].lineno,
        end: lines[lines.len() - 1].lineno,
        fingerprint: *hasher.finalize().as_bytes(),
        non_empty,
        lines: lines.len() as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(texts: &[&str]) -> Vec<Line> {
        texts
            .iter()
            .enumerate()
            .map(|(i, text)| Line {
                lineno: i as u32 + 1,
                text: (*text).to_owned(),
            })
            .collect()
    }

    #[test]
    fn chunking_is_deterministic_and_bounded() {
        let input = lines(&[
            "alpha();",
            "beta();",
            "gamma();",
            "delta();",
            "epsilon();",
            "zeta();",
            "eta();",
            "theta();",
            "iota();",
            "kappa();",
            "lambda();",
            "mu();",
        ]);
        let a = chunk_lines(&input, 4, 8);
        let b = chunk_lines(&input, 4, 8);
        assert_eq!(a, b);
        assert!(a.iter().all(|c| c.lines >= 1 && c.lines <= 8));
        // Chunks tile the input in order.
        assert_eq!(a.first().unwrap().start, 1);
        assert_eq!(a.last().unwrap().end, 12);
        for pair in a.windows(2) {
            assert_eq!(pair[0].end + 1, pair[1].start);
        }
    }

    #[test]
    fn line_numbers_do_not_affect_fingerprints() {
        let body = ["let a = 1;", "let b = 2;", "let c = 3;", "let d = 4;"];
        let first = lines(&body);
        let mut second = lines(&body);
        for (i, line) in second.iter_mut().enumerate() {
            line.lineno = i as u32 + 100;
        }
        let a = chunk_lines(&first, 4, 64);
        let b = chunk_lines(&second, 4, 64);
        assert_eq!(
            a.iter().map(|c| c.fingerprint).collect::<Vec<_>>(),
            b.iter().map(|c| c.fingerprint).collect::<Vec<_>>()
        );
    }

    #[test]
    fn whitespace_changes_do_not_change_the_fingerprint() {
        let a = chunk_lines(
            &lines(&["  let a = 1;", "let b = 2;", "let c = 3;", "let d = 4;"]),
            4,
            64,
        );
        let b = chunk_lines(
            &lines(&["let a = 1;", "  let b = 2;", "let c = 3;", "let d = 4;"]),
            4,
            64,
        );
        assert_eq!(a[0].fingerprint, b[0].fingerprint);
    }
}

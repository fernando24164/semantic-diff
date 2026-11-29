//! Synthetic file sets for performance benchmarks.
//!
//! Deterministic, no filesystem: callers turn these into `FileInput`s (or
//! write them into a repo) and measure the analysis pipeline.

/// One modified file: old and new source plus content-hash blob ids.
pub struct SyntheticFile {
    /// Repo-relative path (`.rs`, so the parser is exercised).
    pub path: String,
    /// Base-side source.
    pub old_text: String,
    /// Head-side source (one body edit, one rename).
    pub new_text: String,
    /// Cache key for `old_text`.
    pub old_blob: [u8; 20],
    /// Cache key for `new_text`.
    pub new_blob: [u8; 20],
}

/// Generate `files` Rust files with `functions` functions each. Every file
/// is modified: one body edit and one function rename.
pub fn synthetic_files(files: usize, functions: usize) -> Vec<SyntheticFile> {
    (0..files)
        .map(|file| {
            let old_text = source(file, functions, false);
            let new_text = source(file, functions, true);
            SyntheticFile {
                path: format!("src/mod_{file}.rs"),
                old_blob: blob_id(&old_text),
                new_blob: blob_id(&new_text),
                old_text,
                new_text,
            }
        })
        .collect()
}

fn source(file: usize, functions: usize, new: bool) -> String {
    let mut out = String::new();
    for f in 0..functions.max(1) {
        let name = if new && f == 1 {
            format!("renamed_{file}_{f}")
        } else {
            format!("f_{file}_{f}")
        };
        let factor = if new && f == 0 { 3 } else { 2 };
        out.push_str(&format!(
            "pub fn {name}(value: u32) -> u32 {{\n    \
             let doubled = value.wrapping_mul({factor});\n    \
             doubled.wrapping_add({f})\n}}\n\n"
        ));
    }
    out
}

/// The git blob id `text` would have (same 20 bytes for benchmark keys).
fn blob_id(text: &str) -> [u8; 20] {
    let hash = blake3::hash(text.as_bytes());
    let mut id = [0u8; 20];
    id.copy_from_slice(&hash.as_bytes()[..20]);
    id
}

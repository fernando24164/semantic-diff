//! `semd-parse`: tree-sitter frontends, normalization, symbol extraction.
//!
//! M3 implements Rust only. New languages (M6) add a variant in
//! [`registry`], a query under `queries/` and a module under [`langs`];
//! `semd-analyze` must not change.

#![forbid(unsafe_code)]

pub mod error;
pub mod langs;
pub mod normalize;
pub mod registry;

use semd_core::{LanguageId, RepoPath};

pub use error::ParseError;
pub use registry::{detect_language, Language};

/// One parsed file: sorted symbols with local ids.
#[derive(Debug)]
pub struct ParsedFile {
    pub language: LanguageId,
    pub symbols: Vec<semd_core::Symbol>,
    /// True when tree-sitter reported an `ERROR`/`MISSING` node: the symbol
    /// list is best-effort for this file.
    pub had_errors: bool,
}

/// Extract symbols from `text`. Returns `None` when the path's language is
/// unsupported.
pub fn extract_file(path: &RepoPath, text: &str) -> Result<Option<ParsedFile>, ParseError> {
    match detect_language(path) {
        Some(Language::Rust) => langs::rust::extract(text).map(Some),
        Some(Language::Python) => {
            langs::generic::extract(&langs::generic::python::SPEC, text).map(Some)
        }
        Some(Language::TypeScript) => {
            langs::generic::extract(&langs::generic::typescript::SPEC, text).map(Some)
        }
        Some(Language::JavaScript) => {
            langs::generic::extract(&langs::generic::javascript::SPEC, text).map(Some)
        }
        Some(Language::Go) => langs::generic::extract(&langs::generic::go::SPEC, text).map(Some),
        None => Ok(None),
    }
}

/// Minimum body tokens before a MinHash sketch is computed. The threshold
/// is fixed here in parse (no config knob exists); analyze degrades
/// gracefully when a symbol has no sketch.
pub const MIN_SKETCH_TOKENS: u32 = 20;

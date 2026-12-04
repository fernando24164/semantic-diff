//! `semd-parse`: tree-sitter frontends, normalization, symbol extraction.
//!
//! M3 implements Rust only. New languages (M6) add a variant in
//! [`registry`], a query under `queries/` and a module under [`langs`];
//! `semd-analyze` must not change.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod cache;
pub mod error;
pub mod langs;
pub mod normalize;
pub mod registry;

use std::cell::RefCell;

use semd_core::{BlobId, LanguageId, RepoPath};

pub use cache::ParseCache;
pub use error::ParseError;
pub use registry::{detect_language, Language};

/// One parsed file: sorted symbols with local ids.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ParsedFile {
    /// Detected language.
    pub language: LanguageId,
    /// Symbols in source order.
    pub symbols: Vec<semd_core::Symbol>,
    /// True when tree-sitter reported an `ERROR`/`MISSING` node: the symbol
    /// list is best-effort for this file.
    pub had_errors: bool,
}

/// Extract symbols from `text`. Returns `None` when the path's language is
/// unsupported.
pub fn extract_file(path: &RepoPath, text: &str) -> Result<Option<ParsedFile>, ParseError> {
    match detect_language(path) {
        Some(language) => extract_language(language, text).map(Some),
        None => Ok(None),
    }
}

/// Like [`extract_file`], but consult/warm the parse cache when `blob` and
/// `cache` are present. A cache failure is a miss, never an error.
pub fn extract_file_cached(
    path: &RepoPath,
    text: &str,
    blob: Option<&BlobId>,
    cache: Option<&ParseCache>,
) -> Result<Option<ParsedFile>, ParseError> {
    let Some(language) = detect_language(path) else {
        return Ok(None);
    };
    if let (Some(cache), Some(blob)) = (cache, blob) {
        if let Some(parsed) = cache.get(blob, language.id()) {
            return Ok(Some(parsed));
        }
    }
    let parsed = extract_language(language, text)?;
    if let (Some(cache), Some(blob)) = (cache, blob) {
        cache.put(blob, &parsed);
    }
    Ok(Some(parsed))
}

fn extract_language(language: Language, text: &str) -> Result<ParsedFile, ParseError> {
    match language {
        Language::Rust => langs::rust::extract(text),
        Language::Python => langs::generic::extract(&langs::generic::python::SPEC, text),
        Language::TypeScript => langs::generic::extract(&langs::generic::typescript::SPEC, text),
        Language::JavaScript => langs::generic::extract(&langs::generic::javascript::SPEC, text),
        Language::Go => langs::generic::extract(&langs::generic::go::SPEC, text),
    }
}

thread_local! {
    /// tree-sitter parsers are not `Sync`; one reused parser per worker
    /// thread avoids re-allocating it for every file.
    static PARSER: RefCell<Option<tree_sitter::Parser>> = const { RefCell::new(None) };
}

/// Run `f` with this thread's parser, switching it to `language` first.
pub(crate) fn with_parser<T>(
    language: tree_sitter::Language,
    f: impl FnOnce(&mut tree_sitter::Parser) -> Result<T, ParseError>,
) -> Result<T, ParseError> {
    PARSER.with(|cell| {
        let mut slot = cell.borrow_mut();
        let parser = slot.get_or_insert_with(tree_sitter::Parser::new);
        parser
            .set_language(&language)
            .map_err(|_| ParseError::Language)?;
        f(parser)
    })
}

/// Minimum body tokens before a MinHash sketch is computed. The threshold
/// is fixed here in parse (no config knob exists); analyze degrades
/// gracefully when a symbol has no sketch.
pub const MIN_SKETCH_TOKENS: u32 = 20;

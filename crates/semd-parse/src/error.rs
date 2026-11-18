//! Parse errors (grammar/query failures, never panics).

/// Failures from [`crate::extract_file`]. Unsupported languages are *not*
/// an error — extraction returns `None` for those.
#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    /// The pinned tree-sitter query failed to compile (caught by the query
    /// smoke test; unreachable in practice).
    #[error("rust query failed to compile: {0}")]
    Query(String),

    /// The grammar could not be loaded into a parser.
    #[error("tree-sitter language failed to load")]
    Language,

    /// The parser returned no tree.
    #[error("tree-sitter failed to parse the file")]
    ParseFailed,

    /// A node slice was not valid UTF-8 (unreachable for `&str` input,
    /// kept for API honesty).
    #[error("node text is not valid UTF-8")]
    Utf8,
}

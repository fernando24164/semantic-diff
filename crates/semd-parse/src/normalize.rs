//! Token normalization and fingerprinting (`ARCHITECTURE.md` §6.3).
//!
//! - Walk every leaf token in source order; comments are dropped from code
//!   (doc comments are collected separately for `doc_exact`).
//! - `,` and `;` are dropped (rustfmt/gofmt add/remove trailing separators).
//! - `body_exact`: BLAKE3 over `(tag, text)` pairs with a version domain.
//! - `shape_exact`: identifiers → `<id>`, literals → `<lit>`.
//! - String/number/char literals keep exact text in `body_exact`.

use semd_core::fingerprint::FINGERPRINT_ALGO_VERSION;

/// Identifier-like leaf kinds erased in `shape_exact`.
fn is_identifier_kind(kind: &str) -> bool {
    kind == "identifier" || kind.ends_with("_identifier")
}

/// Literal leaf kinds erased in `shape_exact`. `string_content` and
/// `escape_sequence` are the leaf pieces of string/char literals.
fn is_literal_kind(kind: &str) -> bool {
    kind.contains("literal") || kind == "string_content" || kind == "escape_sequence"
}

/// True for comment leaves (dropped from code tokens; docs collected
/// separately by [`collect_doc_texts`]).
fn is_comment_kind(kind: &str) -> bool {
    kind == "line_comment" || kind == "block_comment"
}

/// True for tokens dropped from every stream (statement/expression
/// separators that formatters add or remove).
fn is_dropped_token(text: &str) -> bool {
    text == "," || text == ";"
}

/// One normalized leaf token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// Grammar node kind (stable within the pinned grammar).
    pub kind: &'static str,
    /// Token text, with comments and separators removed.
    pub text: String,
    /// Start byte offset in the source file (for region filtering).
    pub start_byte: usize,
    /// End byte offset in the source file (exclusive).
    pub end_byte: usize,
}

/// Collect leaf tokens under `node` in source order, applying the
/// drop rules. Comments are skipped (see [`collect_doc_texts`]).
pub fn tokenize(node: tree_sitter::Node<'_>, source: &[u8]) -> Vec<Token> {
    let mut out = Vec::new();
    collect_tokens(node, source, &mut out);
    out
}

fn collect_tokens(node: tree_sitter::Node<'_>, source: &[u8], out: &mut Vec<Token>) {
    if node.child_count() == 0 {
        let kind = node.kind();
        if is_comment_kind(kind) {
            return;
        }
        let Ok(text) = node.utf8_text(source) else {
            return;
        };
        if is_dropped_token(text) {
            return;
        }
        // Leak-free interning: grammar kinds are a fixed set, so map them
        // to `&'static str` and keep `Token` free of lifetimes. Unknown
        // kinds fall back to buckets so fingerprints never depend on
        // allocation.
        let kind: &'static str = string_to_kind(kind);
        out.push(Token {
            kind,
            text: text.to_owned(),
            start_byte: node.start_byte(),
            end_byte: node.end_byte(),
        });
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_tokens(child, source, out);
    }
}

/// Map a grammar kind to a stable static string without allocating per
/// token. Known kinds are interned; anything else falls back to a small
/// set of buckets so fingerprints never depend on allocation.
fn string_to_kind(kind: &str) -> &'static str {
    match kind {
        "identifier" => "identifier",
        "type_identifier" => "type_identifier",
        "field_identifier" => "field_identifier",
        "shorthand_field_identifier" => "shorthand_field_identifier",
        "string_content" => "string_content",
        "escape_sequence" => "escape_sequence",
        "string_literal" => "string_literal",
        "char_literal" => "char_literal",
        "integer_literal" => "integer_literal",
        "float_literal" => "float_literal",
        "boolean_literal" => "boolean_literal",
        _ if kind.contains("literal") => "literal",
        _ if kind.ends_with("_identifier") => "identifier",
        _ => "token",
    }
}

/// Shape class for one token: identifiers and literals are erased.
pub fn shape_of(token: &Token) -> &str {
    if is_identifier_kind(token.kind) {
        "<id>"
    } else if is_literal_kind(token.kind) {
        "<lit>"
    } else {
        token.text.as_str()
    }
}

/// Collect doc-comment texts for an item: consecutive `///`/`//!` (or
/// `/** */`) comments immediately above it. Returns the raw texts with
/// markers stripped.
pub fn collect_doc_texts(item: tree_sitter::Node<'_>, source: &[u8]) -> Vec<String> {
    let mut docs = Vec::new();
    // Doc comments precede the item as siblings; walk backwards while the
    // gap to the item (or the previous doc comment) has no blank line.
    // Plain attributes between docs and item are skipped over.
    let mut limit_row = item.start_position().row;
    let mut current = item.prev_sibling();
    while let Some(node) = current {
        let kind = node.kind();
        if kind == "attribute_item" {
            limit_row = node.start_position().row;
            current = node.prev_sibling();
            continue;
        }
        if kind != "line_comment" && kind != "block_comment" {
            break;
        }
        // Blank line between comment and item (or previous comment) ends docs.
        if node.end_position().row + 1 < limit_row {
            break;
        }
        if let Some(text) = doc_text_of(node, source) {
            docs.push(text);
        }
        limit_row = node.start_position().row;
        current = node.prev_sibling();
    }
    docs.reverse();
    docs
}

/// Text of a single doc comment with markers stripped, or `None` when the
/// comment is not a doc comment.
fn doc_text_of(node: tree_sitter::Node<'_>, source: &[u8]) -> Option<String> {
    // Prefer the grammar's `doc` child when present.
    if let Some(doc) = node.child_by_field_name("doc") {
        let text = doc.utf8_text(source).ok()?;
        return Some(text.trim().to_owned());
    }
    let raw = node.utf8_text(source).ok()?;
    let raw = raw.trim();
    for marker in ["///", "//!", "/**", "/*!"] {
        if let Some(rest) = raw.strip_prefix(marker) {
            let rest = rest.strip_suffix("*/").unwrap_or(rest);
            return Some(rest.strip_prefix(' ').unwrap_or(rest).to_owned());
        }
    }
    None
}

/// BLAKE3 hash of a token stream: domain separator, algorithm version,
/// then length-prefixed `(tag, text)` pairs.
pub fn hash_tokens(domain: &[u8], tokens: &[Token], shape: bool) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(domain);
    hasher.update(&FINGERPRINT_ALGO_VERSION.to_le_bytes());
    hasher.update(&(tokens.len() as u64).to_le_bytes());
    for t in tokens {
        let class = if shape { shape_of(t) } else { t.text.as_str() };
        hasher.update(&(t.kind.len() as u64).to_le_bytes());
        hasher.update(t.kind.as_bytes());
        hasher.update(&(class.len() as u64).to_le_bytes());
        hasher.update(class.as_bytes());
    }
    *hasher.finalize().as_bytes()
}

/// Hash of doc texts (empty hash when there are none).
pub fn hash_docs(docs: &[String]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"semd-doc-v");
    hasher.update(&FINGERPRINT_ALGO_VERSION.to_le_bytes());
    hasher.update(&(docs.len() as u64).to_le_bytes());
    for d in docs {
        hasher.update(&(d.len() as u64).to_le_bytes());
        hasher.update(d.as_bytes());
    }
    *hasher.finalize().as_bytes()
}

/// 64 × 5-token-shingle MinHash over body token texts, or `None` when the
/// stream is shorter than `min_tokens`.
pub fn minhash(texts: &[String], min_tokens: u32) -> Option<semd_core::MinHash> {
    if (texts.len() as u32) < min_tokens {
        return None;
    }
    let mut values = [u64::MAX; 64];
    for window in texts.windows(5) {
        let mut shingle = Vec::with_capacity(64);
        for (i, token) in window.iter().enumerate() {
            if i > 0 {
                shingle.push(0u8);
            }
            shingle.extend_from_slice(token.as_bytes());
        }
        for (i, value) in values.iter_mut().enumerate() {
            let h = xxhash_rust::xxh3::xxh3_64_with_seed(&shingle, i as u64);
            if h < *value {
                *value = h;
            }
        }
    }
    Some(semd_core::MinHash { values })
}

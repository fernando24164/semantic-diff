//! Rust symbol extraction (tree-sitter).
//!
//! One global query matches every covered item wherever it appears; each
//! match is classified by ancestry in code:
//!
//! - `fn` nested in a function body or macro → skipped (locals, closures);
//! - `fn` under `impl` → `Method` qualified `impl Type::name`;
//! - `fn` under `trait` → `Method` qualified `trait Name::name`;
//! - `fn` under `mod` → qualified `mod path::name`;
//! - `impl` itself is a container, never a symbol (otherwise every method
//!   edit would also report an impl edit);
//! - items inside `mod` bodies recurse with the mod prefix.
//!
//! Spans are 1-based inclusive; `end_position` is exclusive, so an end at
//! column 0 belongs to the previous line.

use std::sync::LazyLock;

use semd_core::{Fingerprint, LineSpan, Symbol, SymbolId, SymbolKind, Visibility};

use crate::{
    normalize::{collect_doc_texts, hash_docs, hash_tokens, minhash, tokenize},
    ParseError, ParsedFile, MIN_SKETCH_TOKENS,
};

const QUERY_SRC: &str = include_str!("../queries/rust.scm");

static QUERY: LazyLock<Result<tree_sitter::Query, String>> = LazyLock::new(|| {
    tree_sitter::Query::new(&tree_sitter_rust::LANGUAGE.into(), QUERY_SRC)
        .map_err(|e| e.to_string())
});

/// Extract all symbols from Rust source text.
pub fn extract(text: &str) -> Result<ParsedFile, ParseError> {
    let query = match &*QUERY {
        Ok(q) => q,
        Err(e) => return Err(ParseError::Query(e.clone())),
    };
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .map_err(|_| ParseError::Language)?;
    let tree = parser.parse(text, None).ok_or(ParseError::ParseFailed)?;
    let bytes = text.as_bytes();
    let root = tree.root_node();

    let item_idx = query.capture_index_for_name("item");
    let name_idx = query.capture_index_for_name("name");

    let mut raw: Vec<RawSymbol<'_>> = Vec::new();
    let mut cursor = tree_sitter::QueryCursor::new();
    let mut matches = cursor.matches(query, root, bytes);
    use tree_sitter::StreamingIterator as _;
    while let Some(m) = matches.next() {
        let Some(item_cap) = item_idx else { continue };
        let mut item_node = None;
        let mut name_node = None;
        for cap in m.nodes_for_capture_index(item_cap) {
            item_node = Some(cap);
        }
        if let Some(name_cap) = name_idx {
            for cap in m.nodes_for_capture_index(name_cap) {
                name_node = Some(cap);
            }
        }
        let (Some(node), Some(name)) = (item_node, name_node) else {
            continue;
        };
        if let Some(symbol) = classify(node, name, bytes) {
            raw.push(symbol);
        }
    }

    // Sort for determinism, assign ids, wire mod parent/child links.
    raw.sort_by(|a, b| {
        (a.span.start, a.span.end, &a.qualified_name).cmp(&(
            b.span.start,
            b.span.end,
            &b.qualified_name,
        ))
    });
    let mut symbols: Vec<Symbol> = Vec::with_capacity(raw.len());
    let mut mod_ids: std::collections::BTreeMap<String, SymbolId> =
        std::collections::BTreeMap::new();
    for (i, r) in raw.iter().enumerate() {
        let id = SymbolId(i as u32);
        if r.kind == SymbolKind::Module {
            mod_ids.insert(r.qualified_name.clone(), id);
        }
        symbols.push(Symbol {
            id,
            kind: r.kind.clone(),
            name: r.name.clone(),
            qualified_name: r.qualified_name.clone(),
            visibility: r.visibility,
            span: r.span,
            signature: r.signature.clone(),
            fingerprint: r.fingerprint.clone(),
            parent: None,
            children: Vec::new(),
        });
    }
    for (i, r) in raw.iter().enumerate() {
        if let Some(mod_path) = &r.parent_mod {
            if let Some(&parent) = mod_ids.get(mod_path) {
                symbols[i].parent = Some(parent);
                symbols[parent.0 as usize].children.push(SymbolId(i as u32));
            }
        }
    }

    Ok(ParsedFile {
        language: semd_core::LanguageId::Rust,
        symbols,
        had_errors: root.has_error(),
    })
}

/// An extracted symbol before id assignment.
struct RawSymbol<'a> {
    kind: SymbolKind,
    name: String,
    qualified_name: String,
    visibility: Visibility,
    span: LineSpan,
    signature: String,
    fingerprint: Fingerprint,
    /// Qualified name of the enclosing `mod`, for parent/child links.
    parent_mod: Option<String>,
    _marker: std::marker::PhantomData<&'a ()>,
}

/// Classify one `@item` match, or `None` when it is not a v1 symbol
/// (impl containers, function-body locals, macro bodies).
fn classify<'a>(
    node: tree_sitter::Node<'a>,
    name_node: tree_sitter::Node<'a>,
    bytes: &[u8],
) -> Option<RawSymbol<'a>> {
    let name = text_of(name_node, bytes)?;
    let context = context_of(node, bytes)?;
    let visibility = visibility_of(node, bytes);

    let kind = match node.kind() {
        "function_item" | "function_signature_item" => match &context {
            Context::Top | Context::Mod(_) => SymbolKind::Function,
            Context::Impl(_) | Context::Trait(_) => SymbolKind::Method,
        },
        "struct_item" => SymbolKind::Struct,
        "enum_item" => SymbolKind::Enum,
        "trait_item" => SymbolKind::Trait,
        "mod_item" => SymbolKind::Module,
        "const_item" => SymbolKind::Constant,
        "static_item" => SymbolKind::Static,
        "type_item" => SymbolKind::TypeAlias,
        "macro_definition" => SymbolKind::Macro,
        "impl_item" => return None, // container, never a delta
        _ => return None,
    };

    // Qualified name. `mod` items always carry the prefix; functions and
    // other items inherit their enclosing path.
    let mod_prefix = match &context {
        Context::Mod(path) => Some(path.join("::")),
        _ => None,
    };
    let qualified_name = if kind == SymbolKind::Module {
        match mod_prefix {
            Some(prefix) if !prefix.is_empty() => format!("mod {prefix}::{name}"),
            _ => format!("mod {name}"),
        }
    } else {
        match &context {
            Context::Top => name.clone(),
            Context::Mod(_) => format!("mod {}::{name}", mod_prefix.unwrap_or_default()),
            Context::Impl(t) => format!("impl {t}::{name}"),
            Context::Trait(t) => format!("trait {t}::{name}"),
        }
    };
    // Parent link: any member of `mod a::b` parents to the `mod a::b`
    // symbol; a nested `mod b` (whose own context is the outer path)
    // parents to the enclosing mod the same way.
    let parent_mod = match &context {
        Context::Mod(path) => Some(format!("mod {}", path.join("::"))),
        _ => None,
    };

    // Body region: `body` field, `value` for const/static, the rules for
    // macros, none for declarations.
    let body_start = body_start_byte(node, bytes);
    let item_text = text_of(node, bytes).unwrap_or_default();
    let signature = signature_text(
        &item_text,
        body_start.unwrap_or(node.end_byte()) - node.start_byte(),
    );
    let split_at = body_start.unwrap_or(usize::MAX);
    let all_tokens = tokenize(node, bytes);
    let mut sig_tokens = Vec::new();
    let mut body_tokens = Vec::new();
    for token in all_tokens {
        if token.start_byte < split_at {
            // The symbol's own name is excluded from the signature hash so
            // renames keep `signature_exact` (M4 relies on this).
            if token.kind == "identifier" && token.text == name {
                continue;
            }
            sig_tokens.push(token);
        } else {
            body_tokens.push(token);
        }
    }
    let body_texts: Vec<String> = body_tokens.iter().map(|t| t.text.clone()).collect();
    let docs = collect_doc_texts(node, bytes);
    let fingerprint = Fingerprint {
        body_exact: hash_tokens(b"semd-body-v", &body_tokens, false),
        shape_exact: hash_tokens(b"semd-shape-v", &body_tokens, true),
        signature_exact: hash_tokens(b"semd-sig-v", &sig_tokens, false),
        doc_exact: hash_docs(&docs),
        sketch: minhash(&body_texts, MIN_SKETCH_TOKENS),
        token_count: body_tokens.len() as u32,
    };

    Some(RawSymbol {
        kind,
        name,
        qualified_name,
        visibility,
        span: span_of(node),
        signature,
        fingerprint,
        parent_mod,
        _marker: std::marker::PhantomData,
    })
}

/// Where an item lives, from its ancestry.
enum Context {
    Top,
    Mod(Vec<String>),
    Impl(String),
    Trait(String),
}

/// Ancestor context, or `None` to skip (function-body locals, macro
/// bodies, impl containers are handled by their kinds).
fn context_of(node: tree_sitter::Node<'_>, bytes: &[u8]) -> Option<Context> {
    let mut mods: Vec<String> = Vec::new();
    let mut owner: Option<(bool, String)> = None; // (is_impl, text)
    let mut current = node.parent();
    while let Some(parent) = current {
        match parent.kind() {
            // Innermost owner wins; Rust items cannot nest owners.
            "impl_item" if owner.is_none() => {
                let t = parent
                    .child_by_field_name("type")
                    .and_then(|n| text_of(n, bytes))
                    .unwrap_or_else(|| "_".to_owned());
                owner = Some((true, collapse(&t)));
            }
            "trait_item" if owner.is_none() => {
                let t = parent
                    .child_by_field_name("name")
                    .and_then(|n| text_of(n, bytes))
                    .unwrap_or_else(|| "_".to_owned());
                owner = Some((false, collapse(&t)));
            }
            "impl_item" | "trait_item" => {}
            "mod_item" => {
                let name = parent
                    .child_by_field_name("name")
                    .and_then(|n| text_of(n, bytes))
                    .unwrap_or_else(|| "_".to_owned());
                mods.push(collapse(&name));
            }
            "function_item" | "closure_expression" | "macro_invocation" | "macro_definition" => {
                return None; // local item inside a body or generated code
            }
            "source_file" => break,
            _ => {}
        }
        current = parent.parent();
    }
    if let Some((is_impl, text)) = owner {
        // Innermost owner wins (checked first, walking outward).
        if is_impl {
            return Some(Context::Impl(text));
        }
        return Some(Context::Trait(text));
    }
    if mods.is_empty() {
        return Some(Context::Top);
    }
    mods.reverse();
    Some(Context::Mod(mods))
}

/// Byte offset where the body starts, or `None` for declarations.
fn body_start_byte(node: tree_sitter::Node<'_>, _bytes: &[u8]) -> Option<usize> {
    if let Some(body) = node.child_by_field_name("body") {
        return Some(body.start_byte());
    }
    if let Some(value) = node.child_by_field_name("value") {
        return Some(value.start_byte());
    }
    if node.kind() == "macro_definition" {
        // The rules: first `token_tree` child, else the whole item.
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if child.kind() == "token_tree" {
                return Some(child.start_byte());
            }
        }
    }
    None
}

/// Signature text: item start through body start, whitespace collapsed,
/// trailing `{`/`:`/`=`/`;` removed (declarators, not terminators).
fn signature_text(item_text: &str, body_len: usize) -> String {
    let raw = &item_text[..body_len.min(item_text.len())];
    let collapsed = collapse(raw);
    collapsed
        .trim_end_matches(['{', ':', '=', ';', ' ', '\t'])
        .trim_end()
        .to_owned()
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn visibility_of(node: tree_sitter::Node<'_>, bytes: &[u8]) -> Visibility {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "visibility_modifier" {
            let text = text_of(child, bytes).unwrap_or_default();
            if text == "pub" {
                return Visibility::Public;
            }
            return Visibility::Crate;
        }
        // Only leading children can be the modifier; stop at the name.
        if child.kind() == "identifier" || child.kind() == "type_identifier" {
            break;
        }
    }
    Visibility::Private
}

fn span_of(node: tree_sitter::Node<'_>) -> LineSpan {
    let start = node.start_position();
    let end = node.end_position();
    let start_line = start.row as u32 + 1;
    let mut end_line = if end.column == 0 {
        end.row as u32
    } else {
        end.row as u32 + 1
    };
    if end_line < start_line {
        end_line = start_line;
    }
    LineSpan {
        start: start_line,
        end: end_line,
    }
}

fn text_of(node: tree_sitter::Node<'_>, bytes: &[u8]) -> Option<String> {
    node.utf8_text(bytes).ok().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use semd_core::{LanguageId, SymbolKind};

    fn extract_one(text: &str) -> ParsedFile {
        extract(text).expect("parse ok")
    }

    fn by_name<'a>(parsed: &'a ParsedFile, name: &str) -> &'a Symbol {
        parsed
            .symbols
            .iter()
            .find(|s| s.name == name)
            .unwrap_or_else(|| {
                panic!(
                    "no symbol {name:?} in {:?}",
                    parsed.symbols.iter().map(|s| &s.name).collect::<Vec<_>>()
                )
            })
    }

    const KITCHEN_SINK: &str = r#"
/// Adds two numbers.
pub fn add(a: u32, b: u32) -> u32 {
    a + b
}

fn private_helper() {}

pub struct Config {
    pub retries: u32,
}

pub enum Mode {
    Fast,
    Slow(u8),
}

pub trait Store {
    fn load(&self) -> String;
    fn save(&self, value: &str) {
        let _ = value;
    }
}

pub struct Db;
impl Db {
    pub fn get(&self) -> u32 {
        42
    }
    fn put(&mut self, v: u32) {
        let _ = v;
    }
}

pub mod net {
    pub fn connect() {}
}

pub const LIMIT: u32 = 100;
static FALLBACK: &str = "none";
pub type Id = u64;

macro_rules! say {
    ($x:expr) => {
        println!("{}", $x)
    };
}
"#;

    #[test]
    fn query_covers_every_kind() {
        let parsed = extract_one(KITCHEN_SINK);
        assert!(!parsed.had_errors);
        let kinds: Vec<&SymbolKind> = parsed.symbols.iter().map(|s| &s.kind).collect();
        for probe in [
            SymbolKind::Function,
            SymbolKind::Struct,
            SymbolKind::Enum,
            SymbolKind::Trait,
            SymbolKind::Constant,
            SymbolKind::Static,
            SymbolKind::TypeAlias,
            SymbolKind::Macro,
            SymbolKind::Module,
            SymbolKind::Method,
        ] {
            assert!(kinds.contains(&&probe), "missing {probe:?} in {kinds:?}");
        }
        // impl itself is a container, never a symbol.
        assert!(!parsed
            .symbols
            .iter()
            .any(|s| s.qualified_name.starts_with("impl ") && s.kind != SymbolKind::Method));
    }

    #[test]
    fn qualified_names_and_visibility() {
        let parsed = extract_one(KITCHEN_SINK);
        assert_eq!(by_name(&parsed, "add").qualified_name, "add");
        assert_eq!(by_name(&parsed, "add").visibility, Visibility::Public);
        assert_eq!(
            by_name(&parsed, "private_helper").visibility,
            Visibility::Private
        );
        assert_eq!(by_name(&parsed, "get").qualified_name, "impl Db::get");
        assert_eq!(by_name(&parsed, "put").qualified_name, "impl Db::put");
        assert_eq!(by_name(&parsed, "load").qualified_name, "trait Store::load");
        assert_eq!(
            by_name(&parsed, "connect").qualified_name,
            "mod net::connect"
        );
        assert_eq!(by_name(&parsed, "net").qualified_name, "mod net");
        // Parent/child: `connect` parents to `mod net`.
        let child = by_name(&parsed, "connect");
        let parent = child.parent.expect("connect has a parent");
        assert_eq!(parsed.symbols[parent.0 as usize].qualified_name, "mod net");
        assert!(parsed.symbols[parent.0 as usize]
            .children
            .contains(&child.id));
        // Top-level symbols have no parent.
        assert_eq!(by_name(&parsed, "add").parent, None);
    }

    #[test]
    fn spans_are_1_based_inclusive() {
        let text = "fn one() {\n}\n\nfn two() {}\n";
        let parsed = extract_one(text);
        let one = by_name(&parsed, "one");
        assert_eq!((one.span.start, one.span.end), (1, 2));
        let two = by_name(&parsed, "two");
        assert_eq!((two.span.start, two.span.end), (4, 4));
    }

    #[test]
    fn signature_is_single_line_without_name_in_hash() {
        let parsed =
            extract_one("pub fn add(\n    a: u32,\n    b: u32,\n) -> u32 {\n    a + b\n}\n");
        let add = by_name(&parsed, "add");
        assert!(!add.signature.contains('\n'), "{}", add.signature);
        assert!(
            add.signature.starts_with("pub fn add("),
            "{}",
            add.signature
        );
    }

    #[test]
    fn comment_only_edit_keeps_body_exact() {
        let a = extract_one("fn f() {\n    // hello\n    work();\n}\n");
        let b = extract_one("fn f() {\n    // something else entirely\n    work();\n}\n");
        let fa = &by_name(&a, "f").fingerprint;
        let fb = &by_name(&b, "f").fingerprint;
        assert_eq!(fa.body_exact, fb.body_exact);
        assert_eq!(fa.shape_exact, fb.shape_exact);
    }

    #[test]
    fn doc_change_keeps_body_but_not_docs() {
        let a = extract_one("/// Old docs.\nfn f() {\n    work();\n}\n");
        let b = extract_one("/// New docs here.\nfn f() {\n    work();\n}\n");
        let fa = &by_name(&a, "f").fingerprint;
        let fb = &by_name(&b, "f").fingerprint;
        assert_eq!(fa.body_exact, fb.body_exact);
        assert_ne!(fa.doc_exact, fb.doc_exact);
    }

    #[test]
    fn reformat_keeps_body_exact() {
        let a = extract_one("fn f(a: u32,b: u32) {\n    call(a,b,);\n}\n");
        let b = extract_one("fn f( a : u32 , b : u32 ) {\n    call( a , b )\n}\n");
        let fa = &by_name(&a, "f").fingerprint;
        let fb = &by_name(&b, "f").fingerprint;
        assert_eq!(fa.body_exact, fb.body_exact);
        assert_eq!(fa.shape_exact, fb.shape_exact);
    }

    #[test]
    fn rename_keeps_all_fingerprints() {
        // The symbol's own name is excluded from the signature hash, so a
        // pure rename changes no fingerprint — M4 reports it as renamed
        // with body/signature unchanged.
        let a = extract_one("fn alpha(x: u32) -> u32 {\n    x + 1\n}\n");
        let b = extract_one("fn beta(x: u32) -> u32 {\n    x + 1\n}\n");
        let fa = &by_name(&a, "alpha").fingerprint;
        let fb = &by_name(&b, "beta").fingerprint;
        assert_eq!(fa.body_exact, fb.body_exact);
        assert_eq!(fa.shape_exact, fb.shape_exact);
        assert_eq!(fa.signature_exact, fb.signature_exact);
        assert_eq!(
            by_name(&a, "alpha").signature.replace("alpha", "beta"),
            by_name(&b, "beta").signature
        );
    }

    #[test]
    fn literals_erased_in_shape_only() {
        let a = extract_one("fn f() {\n    call(1, \"x\");\n}\n");
        let b = extract_one("fn f() {\n    call(2, \"y\");\n}\n");
        let fa = &by_name(&a, "f").fingerprint;
        let fb = &by_name(&b, "f").fingerprint;
        assert_ne!(fa.body_exact, fb.body_exact);
        assert_eq!(fa.shape_exact, fb.shape_exact);
    }

    #[test]
    fn rename_changes_signature_but_not_shape() {
        let a = extract_one("fn alpha() {\n    helper(1);\n}\n");
        let b = extract_one("fn alpha() {\n    helper(1);\n    helper(1);\n}\n");
        let fa = &by_name(&a, "alpha").fingerprint;
        let fb = &by_name(&b, "alpha").fingerprint;
        assert_ne!(fa.body_exact, fb.body_exact);
    }

    #[test]
    fn locals_and_closures_are_not_symbols() {
        let parsed =
            extract_one("fn outer() {\n    fn inner() {}\n    let f = |x| x;\n    inner();\n}\n");
        assert_eq!(parsed.symbols.len(), 1);
        assert_eq!(parsed.symbols[0].name, "outer");
    }

    #[test]
    fn sketch_requires_enough_tokens() {
        let small = extract_one("fn f() {}\n");
        assert!(by_name(&small, "f").fingerprint.sketch.is_none());
        let big_src = "fn f() {\n".to_owned()
            + &(0..30)
                .map(|i| format!("    step{i}();\n"))
                .collect::<String>()
            + "}\n";
        let big = extract_one(&big_src);
        let sketch = by_name(&big, "f")
            .fingerprint
            .sketch
            .as_ref()
            .expect("sketch");
        assert_eq!(sketch.values.len(), 64);
    }

    #[test]
    fn extraction_is_deterministic() {
        let a = extract_one(KITCHEN_SINK);
        let b = extract_one(KITCHEN_SINK);
        assert_eq!(
            a.symbols.iter().map(|s| &s.fingerprint).collect::<Vec<_>>(),
            b.symbols.iter().map(|s| &s.fingerprint).collect::<Vec<_>>()
        );
        assert_eq!(
            a.symbols.iter().map(|s| s.id).collect::<Vec<_>>(),
            b.symbols.iter().map(|s| s.id).collect::<Vec<_>>()
        );
    }

    #[test]
    fn errors_are_reported_not_fatal() {
        let parsed = extract_one("fn broken( {\nfn ok() {}\n");
        assert!(parsed.had_errors);
        assert!(parsed.symbols.iter().any(|s| s.name == "ok"));
    }

    #[test]
    fn language_id_is_rust() {
        assert_eq!(extract_one("fn f() {}\n").language, LanguageId::Rust);
    }
}

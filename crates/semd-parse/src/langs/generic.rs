//! Generic tree-sitter frontend for Python, TypeScript, JavaScript and Go.
//!
//! Rust keeps its dedicated frontend in [`super::rust`] because its
//! containers (`impl`, `trait`) and visibility rules are special. The other
//! languages share one query-driven extractor:
//!
//! - `@item` is the span node (a decorated definition includes decorators,
//!   a `const f = () => …` includes the `const`),
//! - `@decl` is the semantic node when it differs from `@item`
//!   (`decorated_definition`, `variable_declarator`, `type_spec`),
//! - `@name` is the declarator,
//! - `@owner` is an explicit owner (Go receivers); otherwise owners are
//!   found by walking ancestors.
//!
//! Qualified names use the enclosing owner path (`Class.method`,
//! `Type.method`); functions nested in functions are locals and skipped.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use semd_core::{Fingerprint, LineSpan, Symbol, SymbolId, SymbolKind, Visibility};

use crate::{
    normalize::{collect_doc_texts, hash_docs, hash_tokens, minhash, tokenize},
    ParseError, ParsedFile, MIN_SKETCH_TOKENS,
};

use crate::registry::Language;

/// Per-language extraction rules.
pub(crate) struct LangSpec {
    pub language: Language,
    pub query: &'static str,
    pub query_name: &'static str,
    pub ts_language: fn() -> tree_sitter::Language,
    /// Symbol kind of the semantic node, or `None` to skip it.
    pub kind_of: fn(tree_sitter::Node<'_>, &[u8]) -> Option<SymbolKind>,
    /// Ancestor node kinds that mean "local declaration, not a symbol".
    pub skip_ancestors: &'static [&'static str],
    /// Ancestor node kinds whose `name` field contributes to the qualified
    /// name, outermost first.
    pub owner_kinds: &'static [&'static str],
    pub owner_sep: &'static str,
    pub visibility: fn(tree_sitter::Node<'_>, &str, &[u8]) -> Visibility,
}

struct QuerySet {
    query: tree_sitter::Query,
    item: Option<u32>,
    name: Option<u32>,
    decl: Option<u32>,
    owner: Option<u32>,
}

/// Extract symbols using `spec`. The compiled query is cached per language.
pub(crate) fn extract(spec: &'static LangSpec, text: &str) -> Result<ParsedFile, ParseError> {
    let compiled = query_cache(spec)?;
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&(spec.ts_language)())
        .map_err(|_| ParseError::Language)?;
    let tree = parser.parse(text, None).ok_or(ParseError::ParseFailed)?;
    let bytes = text.as_bytes();
    let root = tree.root_node();

    let mut raw: Vec<RawSymbol> = Vec::new();
    let mut seen: std::collections::BTreeSet<(usize, usize, String)> =
        std::collections::BTreeSet::new();
    let mut cursor = tree_sitter::QueryCursor::new();
    let mut matches = cursor.matches(&compiled.query, root, bytes);
    use tree_sitter::StreamingIterator as _;
    while let Some(m) = matches.next() {
        let item_node = last_capture(m, compiled.item);
        let Some(item_node) = item_node else { continue };
        let name_node = last_capture(m, compiled.name);
        let Some(name_node) = name_node else { continue };
        let sem_node = last_capture(m, compiled.decl).unwrap_or(item_node);
        // A decorated definition also matches the plain pattern for its
        // inner definition; keep only the decorated (wider) span.
        if item_node == sem_node
            && item_node
                .parent()
                .is_some_and(|p| p.kind() == "decorated_definition")
        {
            continue;
        }
        let Some(name) = text_of(name_node, bytes) else {
            continue;
        };
        let Some(kind) = (spec.kind_of)(sem_node, bytes) else {
            continue;
        };
        if is_local(sem_node, spec.skip_ancestors) {
            continue;
        }
        if !seen.insert((item_node.start_byte(), item_node.end_byte(), name.clone())) {
            continue;
        }
        let Some(qualified_name) = qualified_name(
            spec,
            sem_node,
            &name,
            last_capture(m, compiled.owner),
            bytes,
        ) else {
            continue;
        };
        let owner_path = owner_path(spec, sem_node, last_capture(m, compiled.owner), bytes);

        let body_start = body_start_of(sem_node);
        let item_text = text_of(item_node, bytes).unwrap_or_default();
        let signature = signature_text(
            &item_text,
            body_start.unwrap_or(item_node.end_byte()) - item_node.start_byte(),
        );
        let split_at = body_start.unwrap_or(usize::MAX);
        let all_tokens = tokenize(item_node, bytes);
        let mut sig_tokens = Vec::new();
        let mut body_tokens = Vec::new();
        for token in all_tokens {
            if token.start_byte < split_at {
                if token.text == name {
                    continue;
                }
                sig_tokens.push(token);
            } else {
                body_tokens.push(token);
            }
        }
        let body_texts: Vec<String> = body_tokens.iter().map(|t| t.text.clone()).collect();
        let docs = collect_doc_texts(item_node, bytes);
        let fingerprint = Fingerprint {
            body_exact: hash_tokens(b"semd-body-v", &body_tokens, false),
            shape_exact: hash_tokens(b"semd-shape-v", &body_tokens, true),
            signature_exact: hash_tokens(b"semd-sig-v", &sig_tokens, false),
            doc_exact: hash_docs(&docs),
            sketch: minhash(&body_texts, MIN_SKETCH_TOKENS),
            token_count: body_tokens.len() as u32,
        };

        let visibility = (spec.visibility)(item_node, &name, bytes);
        raw.push(RawSymbol {
            kind,
            name,
            qualified_name,
            visibility,
            span: span_of(item_node),
            signature,
            fingerprint,
            owner_path,
        });
    }

    raw.sort_by(|a, b| {
        (a.span.start, a.span.end, &a.qualified_name).cmp(&(
            b.span.start,
            b.span.end,
            &b.qualified_name,
        ))
    });
    let mut symbols: Vec<Symbol> = Vec::with_capacity(raw.len());
    let mut by_qualified: BTreeMap<String, SymbolId> = BTreeMap::new();
    for (i, r) in raw.iter().enumerate() {
        let id = SymbolId(i as u32);
        by_qualified.insert(r.qualified_name.clone(), id);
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
        if let Some(owner) = &r.owner_path {
            if let Some(&parent) = by_qualified.get(owner) {
                symbols[i].parent = Some(parent);
                symbols[parent.0 as usize].children.push(SymbolId(i as u32));
            }
        }
    }

    Ok(ParsedFile {
        language: spec.language.id(),
        symbols,
        had_errors: root.has_error(),
    })
}

struct RawSymbol {
    kind: SymbolKind,
    name: String,
    qualified_name: String,
    visibility: Visibility,
    span: LineSpan,
    signature: String,
    fingerprint: Fingerprint,
    /// Qualified name of the innermost owner, for parent/child links.
    owner_path: Option<String>,
}

fn last_capture<'tree>(
    m: &tree_sitter::QueryMatch<'_, 'tree>,
    index: Option<u32>,
) -> Option<tree_sitter::Node<'tree>> {
    let index = index?;
    let mut out = None;
    for cap in m.nodes_for_capture_index(index) {
        out = Some(cap);
    }
    out
}

fn is_local(node: tree_sitter::Node<'_>, skip: &[&str]) -> bool {
    let mut current = node.parent();
    while let Some(parent) = current {
        if skip.contains(&parent.kind()) {
            return true;
        }
        if parent.kind() == "program" || parent.kind() == "source_file" || parent.kind() == "module"
        {
            break;
        }
        current = parent.parent();
    }
    false
}

/// Qualified name for `name` in its owner context.
fn qualified_name(
    spec: &LangSpec,
    sem_node: tree_sitter::Node<'_>,
    name: &str,
    owner_node: Option<tree_sitter::Node<'_>>,
    bytes: &[u8],
) -> Option<String> {
    let owners = owners_of(spec, sem_node, owner_node, bytes);
    if owners.is_empty() {
        Some(name.to_owned())
    } else {
        Some(format!(
            "{}{}{}",
            owners.join(spec.owner_sep),
            spec.owner_sep,
            name
        ))
    }
}

fn owner_path(
    spec: &LangSpec,
    sem_node: tree_sitter::Node<'_>,
    owner_node: Option<tree_sitter::Node<'_>>,
    bytes: &[u8],
) -> Option<String> {
    let owners = owners_of(spec, sem_node, owner_node, bytes);
    (!owners.is_empty()).then(|| owners.join(spec.owner_sep))
}

fn owners_of(
    spec: &LangSpec,
    sem_node: tree_sitter::Node<'_>,
    owner_node: Option<tree_sitter::Node<'_>>,
    bytes: &[u8],
) -> Vec<String> {
    if let Some(owner) = owner_node {
        if let Some(text) = text_of(owner, bytes) {
            return vec![collapse(&text)];
        }
    }
    let mut owners: Vec<String> = Vec::new();
    let mut current = sem_node.parent();
    while let Some(parent) = current {
        if spec.owner_kinds.contains(&parent.kind()) {
            if let Some(name) = parent
                .child_by_field_name("name")
                .and_then(|n| text_of(n, bytes))
            {
                owners.push(collapse(&name));
            }
        }
        if parent.kind() == "program" || parent.kind() == "source_file" || parent.kind() == "module"
        {
            break;
        }
        current = parent.parent();
    }
    owners.reverse();
    owners
}

fn body_start_of(sem_node: tree_sitter::Node<'_>) -> Option<usize> {
    match sem_node.kind() {
        "variable_declarator" => {
            let value = sem_node.child_by_field_name("value")?;
            value
                .child_by_field_name("body")
                .map(|body| body.start_byte())
                .or_else(|| Some(value.start_byte()))
        }
        "type_spec" | "type_alias" => sem_node
            .child_by_field_name("type")
            .map(|ty| ty.start_byte()),
        _ => sem_node
            .child_by_field_name("body")
            .map(|body| body.start_byte()),
    }
}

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

// ---------------------------------------------------------------------------
// Per-language specs.
// ---------------------------------------------------------------------------

pub(crate) mod python {
    use super::*;

    pub(crate) static SPEC: LangSpec = LangSpec {
        language: Language::Python,
        query: include_str!("../queries/python.scm"),
        query_name: "python",
        ts_language: || tree_sitter_python::LANGUAGE.into(),
        kind_of: |node, _| match node.kind() {
            "function_definition" => Some(SymbolKind::Function),
            "class_definition" => Some(SymbolKind::Class),
            _ => None,
        },
        skip_ancestors: &["function_definition"],
        owner_kinds: &["class_definition"],
        owner_sep: ".",
        visibility: |_, name, _| {
            if name.starts_with('_') {
                Visibility::Private
            } else {
                Visibility::Public
            }
        },
    };
}

pub(crate) mod typescript {
    use super::*;

    pub(crate) static SPEC: LangSpec = LangSpec {
        language: Language::TypeScript,
        query: include_str!("../queries/typescript.scm"),
        query_name: "typescript",
        ts_language: || tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        kind_of: |node, _| match node.kind() {
            "function_declaration" => Some(SymbolKind::Function),
            "class_declaration" => Some(SymbolKind::Class),
            "method_definition" => Some(SymbolKind::Method),
            "interface_declaration" => Some(SymbolKind::Interface),
            "variable_declarator" => Some(SymbolKind::Function),
            _ => None,
        },
        skip_ancestors: &[
            "function_declaration",
            "function_expression",
            "arrow_function",
            "method_definition",
            "generator_function",
            "generator_function_declaration",
        ],
        owner_kinds: &["class_declaration"],
        owner_sep: ".",
        visibility: |_, _, _| Visibility::Unknown,
    };
}

pub(crate) mod javascript {
    use super::*;

    pub(crate) static SPEC: LangSpec = LangSpec {
        language: Language::JavaScript,
        query: include_str!("../queries/javascript.scm"),
        query_name: "javascript",
        ts_language: || tree_sitter_javascript::LANGUAGE.into(),
        kind_of: |node, _| match node.kind() {
            "function_declaration" => Some(SymbolKind::Function),
            "class_declaration" => Some(SymbolKind::Class),
            "method_definition" => Some(SymbolKind::Method),
            "variable_declarator" => Some(SymbolKind::Function),
            _ => None,
        },
        skip_ancestors: &[
            "function_declaration",
            "function_expression",
            "arrow_function",
            "method_definition",
            "generator_function",
            "generator_function_declaration",
        ],
        owner_kinds: &["class_declaration"],
        owner_sep: ".",
        visibility: |_, _, _| Visibility::Unknown,
    };
}

pub(crate) mod go {
    use super::*;

    pub(crate) static SPEC: LangSpec = LangSpec {
        language: Language::Go,
        query: include_str!("../queries/go.scm"),
        query_name: "go",
        ts_language: || tree_sitter_go::LANGUAGE.into(),
        kind_of: |node, bytes| match node.kind() {
            "function_declaration" => Some(SymbolKind::Function),
            "method_declaration" => Some(SymbolKind::Method),
            "type_spec" => {
                let kind = node
                    .child_by_field_name("type")
                    .map(|ty| ty.kind())
                    .unwrap_or("");
                let _ = bytes;
                Some(match kind {
                    "struct_type" => SymbolKind::Struct,
                    "interface_type" => SymbolKind::Interface,
                    _ => SymbolKind::TypeAlias,
                })
            }
            "type_alias" => Some(SymbolKind::TypeAlias),
            _ => None,
        },
        skip_ancestors: &["func_literal"],
        owner_kinds: &[],
        owner_sep: ".",
        visibility: |_, name, _| {
            if name.chars().next().is_some_and(|c| c.is_uppercase()) {
                Visibility::Public
            } else {
                Visibility::Private
            }
        },
    };
}

// ---------------------------------------------------------------------------
// Query cache.
// ---------------------------------------------------------------------------

static PYTHON_QUERY: LazyLock<Result<QuerySet, String>> = LazyLock::new(|| compile(&python::SPEC));
static TYPESCRIPT_QUERY: LazyLock<Result<QuerySet, String>> =
    LazyLock::new(|| compile(&typescript::SPEC));
static JAVASCRIPT_QUERY: LazyLock<Result<QuerySet, String>> =
    LazyLock::new(|| compile(&javascript::SPEC));
static GO_QUERY: LazyLock<Result<QuerySet, String>> = LazyLock::new(|| compile(&go::SPEC));

fn compile(spec: &LangSpec) -> Result<QuerySet, String> {
    let language = (spec.ts_language)();
    let query = tree_sitter::Query::new(&language, spec.query).map_err(|e| e.to_string())?;
    Ok(QuerySet {
        item: query.capture_index_for_name("item"),
        name: query.capture_index_for_name("name"),
        decl: query.capture_index_for_name("decl"),
        owner: query.capture_index_for_name("owner"),
        query,
    })
}

fn query_cache(spec: &LangSpec) -> Result<&'static QuerySet, ParseError> {
    let cached = match spec.query_name {
        "python" => &*PYTHON_QUERY,
        "typescript" => &*TYPESCRIPT_QUERY,
        "javascript" => &*JAVASCRIPT_QUERY,
        "go" => &*GO_QUERY,
        other => {
            return Err(ParseError::Query(format!(
                "unknown language spec '{other}'"
            )))
        }
    };
    cached
        .as_ref()
        .map_err(|e| ParseError::Query(format!("{} query failed to compile: {e}", spec.query_name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(spec: &'static LangSpec, text: &str) -> Vec<(String, String, SymbolKind)> {
        extract(spec, text)
            .expect("parse")
            .symbols
            .into_iter()
            .map(|s| (s.name, s.qualified_name, s.kind))
            .collect()
    }

    #[test]
    fn python_decorators_classes_and_locals() {
        let src = "\
@decorator
def top(x):
    def local():
        pass
    return x

class Outer:
    def method(self):
        return 1

    class Inner:
        def deep(self):
            return 2
";
        let got = names(&python::SPEC, src);
        assert_eq!(
            got,
            vec![
                ("top".into(), "top".into(), SymbolKind::Function),
                ("Outer".into(), "Outer".into(), SymbolKind::Class),
                ("method".into(), "Outer.method".into(), SymbolKind::Function),
                ("Inner".into(), "Outer.Inner".into(), SymbolKind::Class),
                (
                    "deep".into(),
                    "Outer.Inner.deep".into(),
                    SymbolKind::Function
                ),
            ]
        );
        let parsed = extract(&python::SPEC, src).unwrap();
        let top = parsed.symbols.iter().find(|s| s.name == "top").unwrap();
        // The decorator is part of the span.
        assert_eq!(top.span.start, 1);
    }

    #[test]
    fn typescript_methods_interfaces_and_arrows() {
        let src = "\
interface Shape { area(): number }

class Circle implements Shape {
  radius: number;
  area() { return 3.14 * this.radius; }
}

const make = (n: number) => {
  const local = () => n;
  return local();
};

function plain() { return 1; }
";
        let got = names(&typescript::SPEC, src);
        assert!(got.contains(&("Shape".into(), "Shape".into(), SymbolKind::Interface)));
        assert!(got.contains(&("Circle".into(), "Circle".into(), SymbolKind::Class)));
        assert!(got.contains(&("area".into(), "Circle.area".into(), SymbolKind::Method)));
        assert!(got.contains(&("make".into(), "make".into(), SymbolKind::Function)));
        assert!(got.contains(&("plain".into(), "plain".into(), SymbolKind::Function)));
        // The nested arrow is a local, not a symbol.
        assert!(!got.iter().any(|(name, _, _)| name == "local"));
    }

    #[test]
    fn javascript_classes_and_arrow_consts() {
        let src = "\
class Store {
  get() { return 1; }
}
const load = async (x) => x;
function plain() {}
";
        let got = names(&javascript::SPEC, src);
        assert!(got.contains(&("Store".into(), "Store".into(), SymbolKind::Class)));
        assert!(got.contains(&("get".into(), "Store.get".into(), SymbolKind::Method)));
        assert!(got.contains(&("load".into(), "load".into(), SymbolKind::Function)));
        assert!(got.contains(&("plain".into(), "plain".into(), SymbolKind::Function)));
    }

    #[test]
    fn go_receivers_and_types() {
        let src = "\
package main

type Server struct { port int }
type Handler interface { Handle() }
type ID = int

func NewServer() *Server { return &Server{} }

func (s *Server) Start(port int) {
}
";
        let got = names(&go::SPEC, src);
        assert!(got.contains(&("Server".into(), "Server".into(), SymbolKind::Struct)));
        assert!(got.contains(&("Handler".into(), "Handler".into(), SymbolKind::Interface)));
        assert!(got.contains(&("ID".into(), "ID".into(), SymbolKind::TypeAlias)));
        assert!(got.contains(&("NewServer".into(), "NewServer".into(), SymbolKind::Function)));
        assert!(got.contains(&("Start".into(), "Server.Start".into(), SymbolKind::Method)));
    }
}

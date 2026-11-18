# ADR-0002: tree-sitter for symbol extraction

- Status: accepted
- Date: 2026-11-18

## Context

The semantic layer needs to find declarations (functions, methods, types) in old and new file
contents, with line spans and body boundaries, for several languages, without compiling the
project or requiring a working toolchain.

Options:

1. **tree-sitter** — error-tolerant incremental parser, per-language grammars, query language for
   captures. Used by GitHub, Neovim, Zed. MIT licensed.
2. **Per-language native ASTs** (`syn` for Rust, `swc` for JS/TS, Python's `ast`, Go's
   `go/parser`) — accurate but N implementations, N build systems, no shared normalization.
3. **Compiler/LSP** (rust-analyzer, tsserver, gopls) — highest precision (types, references) but
   heavy, language-server lifecycle, requires a build-able project, often unavailable in CI.
4. **Regex heuristics** — fast to write, catastrophically wrong on nested code, strings, macros.

## Decision

Use tree-sitter with one query file per language and a small per-language Rust module for
qualified names and visibility. Parsing is syntax-only; no type information. This is sufficient
for the product promise ("which symbol moved/renamed, how similar is its body") and keeps startups
in milliseconds.

Scope discipline:

- Top-level declarations and methods only; no closures, local functions, or macro-generated code.
- One pinned grammar version per language; query smoke tests guard node-name changes.
- A parser failure is per-file (`AnalysisState::Failed`) and never aborts the diff.

`--precise` (rust-analyzer, call graph, reference counts) is a post-v1 opt-in and does not change
the default architecture.

## Consequences

- One consistent extraction/normalization pipeline; adding a language is a query + a small module.
- Native C grammars are linked in; they are well-tested but increase binary size. Keep one grammar
  per feature/language so downstream builds can trim.
- Syntax-only means macros, conditional compilation, and generated code are invisible. Documented
  as a known limitation; raw diff remains the fallback.
- Query/grammar versions must be pinned; a grammar bump can silently change node names, so the M3
  smoke tests are mandatory.
- Tree-sitter gives us robust spans even for syntactically invalid files (mid-edit working tree),
  which is essential for a diff tool.

## Revisit triggers

- Users need type-aware accuracy for refactors that preserve token similarity but change meaning.
- A supported language's grammar becomes unmaintained.
- Parsing dominates runtime on huge diffs (then investigate incremental parsing per file, not a
  new parser).

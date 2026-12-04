# ARCHITECTURE

Status: design for v0.1. This document is the source of truth for crate boundaries, public
types, and algorithms. If implementation must diverge, update this document and add an ADR in
the same PR.

---

## 1. Goals and non-goals

### Goals

1. Explain a git diff in terms of **files, symbols, and moved blocks**, not only lines.
2. Be **fast enough to replace `git diff` in daily use**: one command, no build step, no index.
3. Be **honest**: every inferred fact has `confidence` and `evidence`; raw diff is always available.
4. Be **deterministic and scriptable**: stable JSON schema, stable sort order, meaningful exit codes.
5. Work on **any git repo**, including PRs on GitHub, without checking out the working tree.

### Non-goals (v1)

- Type checking / name resolution (no rust-analyzer, no compile).
- Patch generation or applying changes.
- Syntax highlighting of full source (delta does this; optional post-v1).
- Copy detection, semantic merge, TUI, watch mode.
- SHA-256 git repositories (detect and warn; libgit2 support is incomplete).

### Design principles

- **Deep modules.** Each crate exposes a small interface and hides its mechanism
  (`docs/ADR/0001`). No premature traits: a second backend is not a requirement.
- **Pure core.** All data types live in `semd-core`, free of I/O and third-party heavy deps.
- **Heuristics annotate, never hide.** Every file still has its line hunks.
- **Fail soft.** Unsupported language, binary file, oversize file, parser error → a warning on
  that file, the rest of the diff still renders.

---

## 2. Pipeline

```text
                 ┌──────────────────────────────────────────────────────┐
 CLI args ──────▶│ semd-cli: parse args, load config, choose revisions  │
                 └───────────────┬──────────────────────────────────────┘
                                 ▼
                 ┌──────────────────────────────────────────────────────┐
                 │ semd-git: open repo, resolve revspec, tree diff,     │
                 │ read blobs from ODB, file rename detection (git2)    │
                 └───────────────┬──────────────────────────────────────┘
                                 ▼
                 ┌──────────────────────────────────────────────────────┐
                 │ semd-parse (parallel per file): language detect,     │
                 │ tree-sitter parse, symbol extraction, normalization  │
                 └───────────────┬──────────────────────────────────────┘
                                 ▼
                 ┌──────────────────────────────────────────────────────┐
                 │ semd-analyze: fingerprints, within-file matching,    │
                 │ cross-file matching, block moves, refactor hints,    │
                 │ summary                                              │
                 └───────────────┬──────────────────────────────────────┘
                                 ▼
                 ┌──────────────────────────────────────────────────────┐
                 │ semd-render: semantic | raw | stat | json            │
                 └───────────────┬──────────────────────────────────────┘
                                 ▼
                              stdout
```

Everything the renderer needs is in `ChangeSet`. Renderers never touch git or the filesystem.

---

## 3. Crates and responsibilities

| Crate | Responsibility | May depend on |
|---|---|---|
| `semd-core` | Data types, IDs, spans, config types, error enums. No I/O. | `serde`, `thiserror` |
| `semd-git` | Git access: discover repo, resolve revspecs, diff trees, blob bytes, rename detection. Hides `git2`. | `semd-core`, `git2` |
| `semd-parse` | Language registry, tree-sitter parsing, queries, token normalization, symbol extraction. | `semd-core`, tree-sitter + grammars |
| `semd-analyze` | Orchestrates parsing, fingerprinting, MinHash, matching, chunk moves, refactor classification, summary. | `semd-core`, `semd-parse`, `rayon` |
| `semd-render` | Themes, ANSI layout, semantic/raw/stat/side-by-side/JSON output, width handling. | `semd-core`, `similar`, `anstyle`, `anstream`, `unicode-width` |
| `semd-github` | PR/remote resolution, API client, clone cache, auth. Feature `github`. | `semd-core`, `semd-git`, `ureq`, `serde` |
| `semd-cli` | clap args, config discovery/merge, wiring, logging, exit codes. | all of the above |
| `semd-testkit` | Temp git repos, fixture loading, partial-JSON assertions, ANSI strip. `publish = false`. | `semd-core`, `git2`, `tempfile`, `serde_json` |
| `xtask` | `ci`, `test`, `fixtures`, `bench`, `dist` commands. | std + `xshell` |

Dependency direction is strictly downward: `core ← git/parse/render ← analyze ← cli`. `analyze`
owns the pipeline: it calls `parse` per file (in parallel) and remains unit-testable with synthetic
parsed files/symbols. `git` and `render` never know about each other.

---

## 4. Folder structure

```text
semantic-diff/
├── AGENTS.md
├── README.md
├── Cargo.toml                      # [workspace], shared deps
├── Cargo.lock
├── rust-toolchain.toml             # channel = "stable" + rustfmt, clippy
├── rustfmt.toml
├── clippy.toml
├── deny.toml                       # cargo-deny: licenses, advisories
├── LICENSE-MIT
├── LICENSE-APACHE
├── .gitignore
├── .github/
│   └── workflows/ci.yml            # fmt, clippy, test, deny, fixtures
├── crates/
│   ├── semd-core/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── ids.rs              # CommitId, BlobId, SymbolId, RepoPath
│   │       ├── revision.rs         # Revision, RevisionKind
│   │       ├── file.rs             # FileChange, FileStatus, FileRef, Hunk, DiffLine
│   │       ├── symbol.rs           # Symbol, SymbolKind, Visibility, LineSpan
│   │       ├── fingerprint.rs      # Fingerprint, MinHash (data only)
│   │       ├── block.rs            # BlockMove
│   │       ├── delta.rs            # SymbolDelta, NameChange, BodyChange, ...
│   │       ├── changeset.rs        # ChangeSet, Summary, Warning, AnalysisState
│   │       ├── config.rs           # AnalysisConfig, RenderConfig, thresholds
│   │       └── error.rs            # CoreError
│   ├── semd-git/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs              # //! docs + public re-exports
│   │       ├── discover.rs         # open repo from cwd / explicit path
│   │       ├── revspec.rs          # "" | rev | a..b | a...b | --staged
│   │       ├── tree_diff.rs        # git2 diff + find_similar
│   │       ├── blob.rs             # read blob by Oid, binary sniff, size cap
│   │       └── worktree.rs         # index/worktree target handling
│   ├── semd-parse/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs              # extract_file(), SymbolTree, ParsedFile
│   │       ├── registry.rs         # Language enum, extension map, support table
│   │       ├── normalize.rs        # token stream, shape stream, hashes
│   │       ├── queries/
│   │       │   ├── rust.scm
│   │       │   ├── python.scm
│   │       │   ├── typescript.scm
│   │       │   ├── javascript.scm
│   │       │   └── go.scm
│   │       └── langs/
│   │           ├── mod.rs          # LanguageSupport dispatch
│   │           ├── rust.rs         # query, capture mapping, qualified names
│   │           ├── python.rs
│   │           ├── typescript.rs
│   │           ├── javascript.rs
│   │           └── go.rs
│   ├── semd-analyze/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs              # analyze(diff, config) -> ChangeSet
│   │       ├── pipeline.rs         # stage orchestration, parallelism, warnings
│   │       ├── files.rs            # status normalization, language choice, skip rules
│   │       ├── similarity.rs       # minhash build/similarity, token-count buckets
│   │       ├── symbols.rs          # exact + fuzzy matching, delta construction
│   │       ├── chunks.rs           # gear-hash CDC over changed lines
│   │       └── refactor.rs         # extract/inline/wrapper hints
│   ├── semd-render/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs              # render(ChangeSet, RenderOptions, Write)
│   │       ├── theme.rs            # Theme, ColorRole, mono/ansi/truecolor
│   │       ├── layout.rs           # width, indent, truncation, ANSI-aware pad
│   │       ├── summary.rs          # header + counts + legend
│   │       ├── semantic.rs         # grouped file/symbol view
│   │       ├── raw.rs              # unified diff
│   │       ├── stat.rs             # --stat
│   │       └── json.rs             # serde_json serialization of ChangeSet
│   ├── semd-github/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── api.rs              # pull request metadata
│   │       ├── auth.rs             # GH_TOKEN, GITHUB_TOKEN, `gh auth token`
│   │       ├── cache.rs            # clone cache + lock
│   │       ├── pr.rs               # owner/repo#N, URL, #N
│   │       └── compare.rs          # URL + range
│   ├── semd-cli/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── main.rs             # thin: parse, run, map exit code
│   │       ├── args.rs             # clap derive definitions
│   │       ├── app.rs              # orchestration for each command
│   │       ├── config_load.rs      # user/repo/CLI merge, discovery
│   │       └── exit.rs             # ExitCode constants
│   └── semd-testkit/
│       ├── Cargo.toml
│       └── src/
│           ├── lib.rs
│           ├── repo.rs             # TestRepo::init/write/commit/tag
│           ├── fixtures.rs         # load fixtures/<lang>/<case>/{old,new,facts.json}
│           ├── ansi.rs             # strip_ansi()
│           └── assert.rs           # partial JSON subset assertion
├── xtask/
│   ├── Cargo.toml
│   └── src/main.rs
├── fixtures/
│   ├── rust/
│   │   ├── rename-function/{old/,new/,facts.json,stdout.txt}
│   │   ├── move-method/
│   │   ├── move-function-across-files/
│   │   ├── signature-change/
│   │   ├── body-edit/
│   │   ├── formatting-only/
│   │   ├── extract-function/
│   │   ├── file-move/
│   │   └── no-change/
│   ├── python/{rename-function,class-method-move}/
│   ├── typescript/{rename-function,method-move}/
│   ├── go/{rename-function,method-move}/
│   ├── text/block-move/
│   └── noise/{duplicate-getters,generated-code}/
├── benches/
│   └── analyze.rs
└── docs/
    ├── ARCHITECTURE.md
    ├── CLI.md
    ├── ROADMAP.md
    ├── LLM-PLAYBOOK.md
    ├── questions/                  # blockers written by agents
    └── ADR/
        ├── 0001-git-backend.md
        ├── 0002-tree-sitter.md
        ├── 0003-symbol-identity.md
        ├── 0004-json-contract.md
        ├── 0005-file-similarity.md
        └── 0006-non-utf8-paths.md
```

---

## 5. Data model (`semd-core`)

Types are shown as Rust signatures. All are `serde::{Serialize, Deserialize}` unless noted.
Field names are the JSON field names (snake_case).

### 5.1 Revisions and file changes

```rust
pub struct ChangeSet {
    pub schema_version: u32,          // 1
    pub base: Revision,
    pub head: Revision,
    pub files: Vec<FileChange>,       // sorted: status group, then path
    pub summary: Summary,
    pub warnings: Vec<Warning>,       // analysis-level (not per-file) warnings
}

pub struct Revision {
    pub spec: String,                 // "HEAD~1", "working tree", "index", "pull/123/head"
    pub commit: Option<CommitId>,
    pub label: String,                // resolved short sha or explicit label
}

pub struct CommitId(pub [u8; 20]);    // SHA-1 only in v1; Display = hex

pub struct FileChange {
    pub old: Option<FileRef>,
    pub new: Option<FileRef>,
    pub status: FileStatus,
    pub language: Option<LanguageId>,
    pub analysis: AnalysisState,      // Analyzed | Skipped(reason) | Failed(message)
    pub hunks: Vec<Hunk>,             // ground truth, always present for text files
    pub symbols: Vec<SymbolDelta>,
    pub block_moves: Vec<BlockMove>,
    pub warnings: Vec<Warning>,       // per-file warnings
}

pub enum FileStatus {
    Added,
    Deleted,
    Modified,
    Renamed { similarity: f32 },          // basename changed
    Moved { similarity: f32 },            // directory changed, basename same
    RenamedAndMoved { similarity: f32 },  // both
}

pub struct FileRef {
    pub path: RepoPath,               // forward slashes, repo-relative
    pub blob: BlobId,
    pub byte_len: u64,
    pub line_count: u32,
}

pub struct RepoPath(pub String);      // UTF-8; non-UTF-8 names are lossy for display only

pub struct Hunk {
    pub old_start: u32,               // 1-based
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub lines: Vec<DiffLine>,
}

pub struct DiffLine {
    pub kind: DiffLineKind,           // Context | Added | Removed
    pub old_lineno: Option<u32>,
    pub new_lineno: Option<u32>,
    pub text: String,                 // without trailing newline
}
```

### 5.2 Symbols and fingerprints

```rust
pub struct Symbol {
    pub id: SymbolId,                 // u32, unique within (file, side)
    pub kind: SymbolKind,
    pub name: String,                 // unqualified: "parse_token"
    pub qualified_name: String,       // "impl Parser::parse_token", "Class.method"
    pub visibility: Visibility,       // Public | Crate | Private | Unknown
    pub span: LineSpan,               // 1-based, inclusive
    pub signature: String,            // source text, single line (whitespace collapsed)
    pub fingerprint: Fingerprint,
    pub parent: Option<SymbolId>,
    pub children: Vec<SymbolId>,
}

pub enum SymbolKind {
    Function, Method, Struct, Enum, Trait, Impl, Class, Interface, Module,
    Constant, Static, TypeAlias, Macro, Other(String),
}

pub struct LineSpan { pub start: u32, pub end: u32 }

pub enum LanguageId { Rust, Python, TypeScript, JavaScript, Go }

pub struct Fingerprint {
    pub body_exact: [u8; 32],         // blake3(normalized body tokens)
    pub shape_exact: [u8; 32],        // token classes only; identifiers/literals erased
    pub signature_exact: [u8; 32],    // normalized signature, own name excluded
    pub doc_exact: [u8; 32],          // normalized doc comments (empty hash if none)
    pub sketch: Option<MinHash>,      // None when token_count < MIN_SKETCH_TOKENS (20)
    pub token_count: u32,
}

pub struct MinHash { pub values: [u64; 64] }
```

### 5.3 Deltas (composable, not a combinatorial enum)

A symbol can be renamed *and* relocated *and* have a signature change at the same time.
Model it as flags + optional parts; the renderer derives a primary label.

```rust
pub struct SymbolDelta {
    pub old: Option<SymbolId>,
    pub new: Option<SymbolId>,
    pub name: Option<NameChange>,          // old -> new
    pub location: Option<LocationChange>,  // path and/or line movement
    pub signature: Option<SignatureChange>,
    pub body: Option<BodyChange>,
    pub visibility: Option<VisibilityChange>,
    pub order: Option<OrderChange>,        // moved relative to siblings
    pub reformatted: bool,                 // raw diff touched span, tokens unchanged
    pub refactor: Vec<RefactorHint>,
    pub confidence: f32,                   // 1.0 for exact, else similarity estimate
    pub evidence: Vec<Evidence>,           // why we believe old==new
}

pub struct NameChange { pub from: String, pub to: String }

pub struct LocationChange {
    pub from_path: RepoPath,
    pub to_path: RepoPath,
    pub from_span: LineSpan,
    pub to_span: LineSpan,
}

pub struct SignatureChange {
    pub from: String,
    pub to: String,
    pub parameter_count_delta: i16,
}

pub struct BodyChange {
    pub similarity: f32,              // 0.0..=1.0, estimated token Jaccard
    pub added_lines: u32,
    pub removed_lines: u32,
}

pub struct VisibilityChange { pub from: Visibility, pub to: Visibility }

pub struct OrderChange { pub from_index: u32, pub to_index: u32 }

pub struct Location { pub path: RepoPath, pub span: LineSpan }

pub enum DiffLineKind { Context, Added, Removed }

pub enum Evidence {
    ExactName,
    ExactBody,
    ExactShape,
    Fuzzy { similarity: f32 },
    Chunk { lines: u32 },
}
```

`BlockMove` and `RefactorHint`:

```rust
pub struct BlockMove {
    pub from: Location,               // path + span
    pub to: Location,
    pub lines: u32,                   // non-empty lines moved
    pub confidence: f32,              // 1.0 for exact chunk fingerprints
}

pub enum Side { Old, New }
pub struct SymbolRef {
    pub path: RepoPath,
    pub side: Side,
    pub id: SymbolId,                 // local to that file side
}

pub enum RefactorHint {
    Extract { into: SymbolRef, from: Vec<SymbolRef>, coverage: f32 },
    Inline { from: SymbolRef, into: Vec<SymbolRef>, coverage: f32 },
    Wrapper { wraps: SymbolRef, confidence: f32 },
}
```

### 5.4 Summary, warnings, analysis state

```rust
pub struct Summary {
    pub files_changed: u32,
    pub files: FileCounts,            // added, deleted, modified, moved, renamed
    pub symbols: SymbolCounts,        // added, removed, renamed, relocated,
                                      // signature_changed, body_changed, reformatted
    pub lines_added: u32,
    pub lines_removed: u32,
    pub block_moves: u32,
}

pub struct FileCounts { pub added: u32, pub deleted: u32, pub modified: u32,
                        pub moved: u32, pub renamed: u32 }
// `renamed` includes renamed_and_moved; `files_changed` = files.len().
pub struct SymbolCounts { pub added: u32, pub removed: u32, pub renamed: u32,
                          pub relocated: u32, pub signature_changed: u32,
                          pub body_changed: u32, pub reformatted: u32 }
// A delta may increment several buckets (e.g. renamed + relocated).

pub enum SkipReason { Binary, UnsupportedLanguage, TooLarge, Submodule, LfsPointer, NonUtf8Path }

pub enum WarningCode {
    BinaryFile, UnsupportedLanguage, TooLarge, NonUtf8, ParserFailed,
    AmbiguousMatch, CacheUnavailable, Other,
}

pub struct Warning {
    pub code: WarningCode,
    pub path: Option<RepoPath>,
    pub message: String,
}

pub enum AnalysisState {
    Analyzed,
    Skipped { reason: SkipReason },
    Failed { message: String },       // parser/normalization error; raw diff still shown
}
```

**Serde conventions (JSON contract):**

- Enums use `#[serde(rename_all = "snake_case")]`.
- `FileStatus` is internally tagged: `{"kind": "moved", "similarity": 0.98}`.
- `AnalysisState` is internally tagged: `{"state": "skipped", "reason": "binary"}`.
- `Evidence` and `RefactorHint` are externally tagged: `"exact_body"`,
  `{"fuzzy": {"similarity": 0.91}}`, `{"extract": { ... }}`.
- `Option::None` → `null`; empty vectors → `[]`. Field order follows struct order but consumers
  must not rely on it.

### 5.5 Config types

```rust
pub struct AnalysisConfig {
    pub min_similarity: f32,          // default 0.82 within file
    pub cross_file_min_similarity: f32, // default 0.85
    pub rename_threshold: u8,         // git file rename similarity, default 50
    pub duplicate_body_limit: usize,  // default 2; more => ambiguous, name-only
    pub chunk_min_lines: u32,         // default 4
    pub chunk_max_lines: u32,         // default 64
    pub max_file_bytes: u64,          // default 2 MiB
    pub max_total_bytes: u64,         // default 64 MiB
    pub max_symbols_per_file: usize,  // default 5_000
    pub max_hints_per_file: usize,    // default 50
    pub max_total_symbols: usize,     // default 200_000
    pub max_nesting_depth: usize,     // default 12
    pub max_diff_lines_per_file: usize, // default 100_000
    pub languages: Vec<LanguageId>,   // enabled parsers
}
```

Validation happens in `AnalysisConfig::validate()`; invalid values are a CLI error (exit 2),
not a panic.

---

## 6. Algorithms

### 6.1 Revision resolution (`semd-git`)

| CLI form | Meaning |
|---|---|
| `semd` | working tree + index vs `HEAD` (staged and unstaged, including untracked) |
| `semd --staged` | index vs `HEAD` |
| `semd <rev>` | working tree vs `<rev>` |
| `semd <a>..<b>` | tree `<b>` vs tree `<a>` |
| `semd <a>...<b>` | merge-base(`<a>`,`<b>`) vs `<b>` |
| `semd --from <a> --to <b>` | explicit |
| `-- <path>...` | pathspec filter, applied before analysis |

Rules:

- Commit-to-commit diffs read blobs **only from the object database**; never the working tree.
- Working-tree diffs read tracked files from disk and include untracked files (like
  `git diff` + `git status`, opt out with `--no-untracked`).
- Missing/ambiguous revspec → exit 2 with the revspec in the message.
- Rename detection: `git2::Diff::find_similar` with `renames(true)`,
  `rename_threshold(config.rename_threshold)`, `copies(false)`, `rewrites(false)`.
  Copies/rewrites are post-v1 (too noisy for a review tool).
- File classification from old/new paths:
  - basename equal, directory differs → `Moved`
  - basename differs, directory equal → `Renamed`
  - both differ → `RenamedAndMoved`
  - pairing and the threshold use libgit2's internal metric; the reported
    `similarity` is our line-Dice estimate (ADR-0005), stored as 0.0–1.0.

Worktree limitation: libgit2's rename detection is reliable for index/tree diffs, less so for
unstaged changes. If similarity is unavailable, a path pair with equal content is still matched
by our own blob hash equality; otherwise it is added/deleted.

### 6.2 Language detection and file admission (`semd-analyze::files`)

Order:

1. Non-UTF-8 path → `Skipped(NonUtf8Path)` with the lossy display name in a warning.
2. Deleted file → use old path/content.
3. Submodule (gitlink) → skip analysis, show in raw.
4. Binary sniff: NUL byte in first 8 KiB of either side → `Skipped(Binary)`.
5. LFS pointer (`version https://git-lfs...` prefix, < 1 KiB) → `Skipped(LfsPointer)`.
6. Size cap (`max_file_bytes`, both sides) → `Skipped(TooLarge)`.
7. Extension map, then shebang for extensionless files. Unknown → `Skipped(UnsupportedLanguage)`.
8. Total budget exhausted (`max_total_bytes`) → remaining files `Skipped(TooLarge)`; emit warning.

Files that are skipped still get hunks and rendering; they simply have no symbol data. The
exception is a non-UTF-8 path, which is identified by its warning but cannot be safely addressed
for content reads.

### 6.3 Symbol extraction (`semd-parse`)

```rust
pub struct ParsedFile {
    pub language: LanguageId,
    pub symbols: Vec<Symbol>,         // sorted, local IDs assigned
    pub had_errors: bool,             // tree-sitter produced an ERROR/MISSING node
}
```

Per language, a tree-sitter query captures:

- `@item` – the whole declaration (span, kind)
- `@name` – identifier
- `@params` / `@signature` – signature region
- `@body` – body region (may be absent for declarations)
- `@owner` – enclosing type/impl receiver, for qualified names
Rust (M3) captures: `function_item`, `struct_item`, `enum_item`, `trait_item`, `impl_item`
(with nested methods), `mod_item`, `const_item`, `static_item`, `type_item`,
`macro_definition`. Closures, local functions and macro bodies are **not** symbols in v1.

Python (M6): `function_definition`, `class_definition`, decorated definitions. Qualified name
is `Class.method` / `Outer.Inner.method`; module prefixes are not added.

TypeScript/JavaScript (M6): `function_declaration`, `class_declaration`, `method_definition`,
`interface_declaration`, and `const f = (…) => …` (function-valued lexical declarations).
Qualified name is `Class.method`.

Go (M6): `function_declaration`, `method_declaration` (receiver type in qualified name),
`type_declaration`.

Extraction rules:

- Spans use tree-sitter's 0-based rows, converted to 1-based inclusive lines.
- A symbol's **body span** excludes its signature. For data types it is the field/variant list.
  If a language has no body (trait method declaration), body tokens are empty and
  `body_exact` is the hash of an empty stream.
- Signature text = item start through the start of the body, whitespace collapsed to single
  spaces, trailing `{`/`:` removed, and the symbol's own name token removed before hashing.
- Symbols are sorted by `(start_line, end_line, qualified_name)` and assigned `SymbolId`s in
  that order. Parents get contiguous children but IDs are not otherwise meaningful.
- Duplicate qualified names (e.g. overloads) are allowed; `(span, qualified_name)` disambiguates.
- **Container nodes are not deltas.** A Rust `impl` block is traversed to emit its methods (with
  `impl <Type>::<method>` qualified names) but is not itself matched or reported; otherwise every
  method edit would also appear as an impl edit. The same rule applies to any language node that
  exists only to group other symbols. `mod` and `class` remain reportable symbols because their
  own renames matter.

**Normalization** (`normalize.rs`):

- Walk the tree; emit every leaf token in source order.
- Skip comment nodes entirely; doc comments are collected separately for `doc_exact`.
- Skip trivia; drop `,` and `;` tokens (rustfmt/gofmt add/remove trailing separators).
- Token stream for `body_exact`: `(class_tag, token_text)`, length-prefixed, hashed with
  BLAKE3 plus a version domain separator.
- Shape stream: identifiers → `<id>`, literals → `<lit>`, keywords/punctuation kept.
  This catches refactors where names change but structure does not.
- String/number/char literals keep their exact text for `body_exact`; shape uses `<lit>`.
- The fingerprint algorithm version is a constant
  `FINGERPRINT_ALGO_VERSION: u32`, included in cache keys.

### 6.4 Similarity

For symbols with ≥ `min_sketch_tokens` tokens:

1. Build 5-token shingles from the body token sequence.
2. For each of 64 fixed seeds, take the minimum `xxh3_64(seed, shingle)`.
3. Estimated Jaccard similarity = `count_equal_positions / 64` (error roughly ±0.08).

For smaller symbols:

- Exact `body_exact` or `shape_exact` equality only; no fuzzy matching. This avoids pairing
  every two-line getter with every other two-line getter.

Thresholds and guards:

- Within-file fuzzy match: `>= 0.82`, candidate token-count ratio in `[0.6, 1.67]`.
- Cross-file fuzzy match: `>= 0.85`, candidate token-count ratio in `[0.8, 1.25]`.
- Ambiguity guard: if an exact body hash occurs more than `duplicate_body_limit` times among
  unmatched symbols, match only by name; otherwise leave as added/removed and lower confidence.
- Maximum 200 candidate comparisons per symbol; deterministic ordering of candidates.

### 6.5 Symbol matching

Two phases. All maps are `BTreeMap` or sorted vectors at the boundary.

**Phase A — within each file pair**

1. Match same `kind` + same `name` (and same parent qualified name). This is identity by name;
   body changes are reported, not treated as a different symbol.
2. For unmatched, match equal `(kind, body_exact)`; prefer nearest line distance.
3. For unmatched with sketches, fuzzy-match greedily by descending similarity. One-to-one.
4. Any remaining = added / removed.

**Phase B — across files** (for deltas still unmatched)

1. Exact body index: `(kind, body_exact) -> [old symbols]`. Apply ambiguity guard.
2. Match to the best candidate: prefer same basename, then same directory, then nearest line.
3. Fuzzy: candidates with same kind and token-count ratio `[0.8, 1.25]`, similarity ≥ 0.85;
   greedy best-first. Cap candidates.
4. Residual = added / removed.

After matching, build `SymbolDelta` per pair:

- `name` always (`from == to` when unchanged).
- `location` always carries both spans; a relocation is reported iff the
  paths differ. Pure line shifts (insertions above a function) are not
  relocations: same path, shifted spans, no other delta ⇒ the pair is
  omitted entirely. Within-file reordering is expressed by `order` and/or
  a `BlockMove`, never by `location` alone. Added/removed symbols carry
  the known side in both ends.
- `signature` if `signature_exact` differs.
- `body` if `body_exact` differs; similarity from fingerprints; `added_lines`/`removed_lines`
  from the hunks intersecting the symbol span.
- `reformatted = true` when a changed raw-diff line touches the symbol's span but no other semantic
  delta is present (whitespace/layout/comment-only edit). Context lines do not count as touches.
  Normalization ignores trivia, so such an edit produces **no** body delta; the raw hunk still
  shows the changed comments/formatting.
- `visibility`, `order` as applicable.
- `confidence` = 1.0 for exact evidence, else the estimated similarity; `evidence` accumulates
  `ExactName`, `ExactBody`, `ExactShape`, `Fuzzy { .. }`, etc.

**Deterministic pairing rule**: sort candidate pairs by
`(similarity desc, old_path, old_start, new_path, new_start)` and take greedily. Never rely on
hash-map iteration order.

### 6.6 Block (chunk) moves

Purpose: detect "these N lines moved from A to B", including non-code files.

1. From `hunks`, collect **deleted lines** (old side) and **added lines** (new side), each as
   `(path, lineno, text)`.
2. Content-defined chunking with a gear hash over normalized line bytes:
   - cut when `hash & MASK == 0`, with min 4, max 64 lines, average ≈16;
   - chunk fingerprint = BLAKE3 over concatenated normalized lines.
3. Index old chunks; drop fingerprints occurring more than 8 times (boilerplate).
4. For each new chunk, find an old chunk with the same fingerprint. Require:
   - ≥ 4 non-empty lines,
   - non-overlapping matches,
   - the old chunk is not already part of a matched block.
5. Choose the nearest unique candidate if several remain; otherwise mark confidence < 1.0 or
   skip.
6. Emit `BlockMove { from, to, lines, confidence }` and attach it to the **destination** file;
   the rendered row shows both paths, so a separate source entry is unnecessary.

Generic block moves handle moves between functions, files, and languages (text is text). They
work even when a file has no parsed symbols.

### 6.7 Refactor hints (advisory)

Applied only when both symbols exist and the involved files were parsed.

| Pattern | Detection | Minimum evidence |
|---|---|---|
| Extract function | Added symbol whose body chunks overlap ≥ 60% with deleted lines of an existing symbol that still exists | 4 lines, unique chunks |
| Inline function | Removed symbol whose deleted chunks appear in added lines of an existing symbol | 4 lines, unique chunks |
| Wrapper / delegation | Added symbol, ≤ 25 body tokens, one call to an existing symbol, parameters forwarded | signature similarity, low confidence |
| Block move | §6.6 | exact chunk hash |

Hints never suppress the underlying added/removed symbol rows. They add an annotation
(`⤴ extracted from login (72%)`) and a JSON `refactor` array. Caps: `max_hints_per_file`,
500 total; hints below 0.6 confidence are dropped.

Checkbox for later: cross-language extract (JS→TS) is out of scope; file renames still apply.

### 6.8 Classification summary

| Observation | Reported as |
|---|---|
| path changed, basename same | file `moved` |
| path changed, basename different | file `renamed` |
| same name, same body, different file | symbol `relocated` |
| different name, same body | symbol `renamed` |
| same name, signature differs, body same | symbol `signature changed` |
| same name, body tokens differ, similarity ≥ threshold | symbol `body changed` + similarity |
| comment/format-only change | symbol `reformatted` (no body delta); loose hunk lines |
| code block unique on both sides | `block moved` |
| new symbol built from removed lines | `extracted from …` |
| removed symbol's lines now inside another | `inlined into …` |
| no match above thresholds | `added` / `removed` |

---

## 7. Rendering (`semd-render`)

### 7.1 Modes

`RenderMode`: `Semantic` (default), `Raw`, `Stat`, `Json`, `JsonCompact`, `Toon`. Body/hunk
details use the two-column layout (past left, present right) by default in semantic and raw mode;
`--no-side-by-side` switches to unified output, and `--side-by-side` is kept as an explicit
no-op for compatibility.

Semantic layout:

1. Header: base/head labels, merge-base sha, totals, file and symbol counts, legend if tty.
2. Files grouped by status (default) or path; each file:
   - one header line with status badge, old→new path, similarity;
   - symbol rows sorted by (new start, old start, name);
   - block-move rows assigned to the destination file;
   - warnings/skip reason if analysis was skipped;
   - optional loose-change hunks (changes outside any symbol) at the end, context 3.
3. Footer legend is part of the header; no footer.

If a file has more than 30 symbol rows, show the first 30 and `… +N more (--expanded)`.

### 7.2 Color roles

| Role | Default (truecolor) | ANSI-16 fallback | Used for |
|---|---|---|---|
| `add` | `#3FB950` | green | added lines/symbols |
| `delete` | `#F85149` | red | removed lines/symbols |
| `rename` | `#D2A8FF` | bright magenta | renamed symbols/files |
| `move` | `#79C0FF` | bright cyan | relocated symbols, block moves |
| `refactor` | `#D29922` | yellow | extract/inline/wrapper hints |
| `signature` | `#FFA657` | bright yellow | signature changes |
| `header` | `#E6EDF3` bold | bold | headers |
| `muted` | `#8B949E` | dim | metadata, similarity, line numbers |
| `context` | `#6E7681` | dim | context lines |
| `added_word` | bg `#1F4A28` | green bg | word-level additions |
| `removed_word` | bg `#5A1E1E` | red bg | word-level removals |

Themes: `default` (above), `github-dark` (same palette, tuned contrast), `ansi` (16 colors
only), `mono` (no ANSI; ASCII tags `[+]`, `[-]`, `[~]`, `[>]`, `[r]`, `[x]`). `NO_COLOR`,
`TERM=dumb`, and a non-TTY stdout force mono unless `--color=always`.

### 7.3 Width and layout

- Width = `--width`, else terminal width when tty, else 100; clamped to `[60, 200]`.
- All padding/truncation uses `unicode-width`; ANSI sequences are excluded from measurement.
- Tabs expand to 4 spaces for display. Control characters are escaped.
- Long lines truncate with `…`; no wrapping in v1. Side-by-side uses two columns split evenly
  with a `│` separator.
- Side-by-side shows only changed bodies/hunks, not the whole file.
- Word-level highlight uses `similar::TextDiff::from_words` on paired changed lines.
- Human output longer than the terminal opens in a built-in alternate-screen pager when both
  stdout and stdin are TTYs. Keys: `q`/`Ctrl-D`/`Ctrl-C` quit, arrows or `j`/`k` scroll,
  `PageUp`/`PageDown`/`b`/`space`/`f` page, `g`/`G` jump, `/` searches (smart case) and
  `n`/`N` repeat. Matches stay reverse-video highlighted until `Esc` clears them. `m` opens or
  closes the folder explorer: a folder tree colored by file status
  (added/deleted/modified/renamed/moved). `c` collapses all bodies/hunks so only file headers
  and semantic rows remain; pressing it again expands. The diff re-renders at the reduced width
  instead of being clipped. `--no-pager` and all non-TTY output bypass it; JSON and TOON are
  never paged.

### 7.4 JSON

`--json` serializes `ChangeSet` pretty-printed; `--json-compact` emits one line. Contract:
`docs/CLI.md` §7 and ADR-0004. Additive changes only; `schema_version` bumps on breaking change.
`f32` confidence values are serialized with 3 decimals via a wrapper to avoid noise like
`0.8200000000000001`.

### 7.5 TOON

`--toon` (or `--mode toon`) encodes the same `ChangeSet` document as JSON using
Token-Oriented Object Notation (TOON spec v4.1, two-space indentation, comma delimiter) through
`serde_toon`. It is intended for LLM prompts: uniform arrays are tabular, keys appear once, and
the output contains no ANSI or terminal styling. `--only` and `--min-confidence` apply exactly
as in JSON; no pager is opened. The document is a lossless representation of the JSON model:
`serde_toon::from_str::<ChangeSet>` round-trips it.

---

## 8. GitHub mode (`semd-github`, M7)

Commands:

- `semd pr <owner>/<repo>#<n>` — metadata via API, then local analysis.
- `semd pr <url>` — same.
- `semd pr <n>` — current repo's `origin` remote.
- `semd compare <repo-url> <base>..<head>` — any public/private repo + range.

Flow for a PR:

1. Resolve metadata: `GET /repos/{owner}/{repo}/pulls/{n}` →
   `base.sha`, `head.sha`, `head.repo.clone_url`, `base.repo.clone_url`, `merge_commit_sha`.
2. Cache checkout under `$XDG_CACHE_HOME/semd/repos/<blake3(url)>`:
   - first use: `git clone --filter=blob:none --no-checkout <url> <dir>`;
   - ensure refs: `git fetch --depth=1 origin <base_sha> <head_sha>` and
     `refs/pull/<n>/head:refs/semd/pr/<n>` (PR head may be a fork; fetch from the fork URL);
   - serialized with an advisory file lock; cache permissions `0700`.
3. Run the normal pipeline on the two commits. No GitHub-specific analysis.
4. `--offline` uses only cached objects; error with a clear message if absent.
5. Auth: `GITHUB_TOKEN` → `GH_TOKEN` → `gh auth token` (exec, args only, no shell).
   Anonymous works for public repos within rate limits; 403/429 reports reset time.
   For private HTTPS clones, let the user's credential helper run first; if a token is available,
   pass it via `git -c http.extraHeader=Authorization: Bearer <token>` (argument vector, never a
   URL, never logged). SSH remotes use the user's agent.

Use `ureq` + rustls (small, blocking) for the handful of API calls. Shelling out to `git` is
allowed **only here** for clone/fetch (credential helpers, proxies, SSH config), never with a
shell and never with unsanitized arguments joined into a string.

Future: `--comment` to post a markdown summary to a PR (post-v1).

---

## 9. CLI and configuration

Full surface in `docs/CLI.md`. Summary:

```text
semd [REVSPEC] [-- path...]        # semantic diff (default command)
semd diff [REVSPEC]                # explicit form
semd pr REF                        # GitHub PR
semd compare URL RANGE             # remote repo range
semd symbols [REVSPEC]             # debug: dump extracted symbols (unstable output)
```

Key flags: `--staged`, `--from`, `--to`, `--raw`, `--stat`, `--json`, `--json-compact`,
`--side-by-side`/`--no-side-by-side`, `--color`, `--theme`, `--width`, `--no-renames`,
`--min-confidence`, `--only`, `--context`, `--lang`, `--jobs`, `--no-cache`, `--config`,
`--exit-code`, `-v/-q`.

Config discovery: `--config <PATH>` (exclusive), else `$SEMD_CONFIG` then
`<worktree-root>/semd.toml`, then `$XDG_CONFIG_HOME/semd/config.toml`.
Precedence: CLI > repo config > user config > defaults. `semd-cli/src/config_load.rs` merges
TOML tables key by key; unknown keys and invalid values are exit 2. Config files only set
analysis and render defaults (no command execution, no paths outside the repo, no tokens).
`--no-config` skips discovery. See ADR-0007.

---

## 10. Error handling

- Libraries return typed errors via `thiserror`; CLI wraps in `anyhow` and prints
  `semd: error: <context>: <cause>` to stderr.
- Per-file analysis failures are **not** fatal: recorded in `FileChange.analysis = Failed(..)`
  and rendered as a warning; exit code stays 0.
- Fatal: not a git repo, bad revspec, bad config, no PR access, invalid CLI combination.
- All output is plain UTF-8. Non-UTF-8 source is lossy-decoded with a warning. Non-UTF-8 paths are
  shown lossily for identification but skipped with `NonUtf8Path`; they are never opened through
  the mangled name.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | Success (diff or no diff) |
| 1 | Changes found and `--exit-code` (or `--fail-on`) is set |
| 2 | Usage, config, repository, network, or analysis setup error |

---

## 11. Performance, limits, caching

Targets (calibrated and enforced as a soft bench gate in M8, 12-core dev machine):

| Scenario | Cold target | Warm target (parse cache) |
|---|---|---|
| 50 changed files / 5k lines | < 120 ms | < 60 ms |
| 500 changed files / 50k lines | < 700 ms | < 250 ms |
| 2,000 changed files / 200k lines | < 2.5 s | < 900 ms |

Techniques:

- Read blobs once; keep only the hunk text needed for rendering. Full source text is dropped
  after symbols/fingerprints are extracted; side-by-side and word diff operate on `Hunk` lines.
- Parse files in parallel with `rayon`; tree-sitter `Parser` is not `Sync`, so each worker
  thread reuses one parser (`thread_local!`). `--jobs N` sets the pool size;
  `RAYON_NUM_THREADS` applies when the flag is absent.
- Match symbols sequentially (cheap) after parallel extraction; sort all maps.
- Cache extracted symbols/fingerprints keyed by
  `(blob_oid, language, FINGERPRINT_ALGO_VERSION)`. Layout:
  `$XDG_CACHE_HOME/semd/v1/symbols/<oid>.bin.zst` (postcard + zstd). Entries carry the key, so
  stale versions and wrong languages are misses; writes are temp file + atomic rename; the
  directory is pruned oldest-first past 500 MiB. `--no-cache` bypasses.
- Skip parsing when both sides share a blob and language (rename/mode change without edits).
- Skip parsing for identical old/new blobs (mode changes, renames without edits).
- Chunking is O(changed lines) and never cached.

Hard limits (untrusted input):

- 2 MiB per file, 64 MiB total parsed text, 5,000 symbols per file, 200,000 total,
  nesting depth 12, 100,000 diff lines per file.
- `semd symbols` applies `--path` and language detection before reading and shares the
  2 MiB/64 MiB caps; files past the total budget are reported with `"skipped": "total_budget"`
  and never loaded. It also applies the 5,000 per-file and 200,000 total symbol caps, and streams
  one file's JSON at a time instead of building the whole document in memory.
- Exceeding a limit yields a warning and a skip, never a panic or unbounded allocation.

---

## 12. Testing strategy

1. **Unit tests** (per crate): normalization, hash stability, MinHash determinism, chunker
   property tests (insertion stability, boundary determinism), span conversion, config validation.
2. **Semantic fixtures**: `fixtures/<lang>/<case>/{old,new}` are materialized as two commits by
   `semd-testkit`; expected facts in `facts.json` are asserted as a **subset** (so additive JSON
   fields do not break tests). Facts include only the fields the case is about.
3. **Render snapshots**: `stdout.txt` rendered with `--theme mono --width 80`; `insta` for
   updates reviewed by a human. At least one ANSI snapshot asserts color roles.
4. **CLI integration**: `assert_cmd` for exit codes, stderr messages, `--json` validity,
   path filtering, and revspec forms.
5. **False-positive suite**: `fixtures/noise/` (duplicate getters, generated code, vendored
   files) must produce zero rename/move claims.
6. **Performance**: criterion bench on a synthetic repo generated by testkit (`xtask bench`),
   soft thresholds in CI, hard regression check manually before release.
7. **GitHub**: API mocked with `wiremock`; clone/fetch tested against a local bare repo over
   `file://`; one `#[ignore]` network smoke test.

Fixture format (a **subset** of the real JSON, using the same field paths):

```json
// fixtures/rust/rename-function/facts.json
{
  "files": [
    {
      "status": { "kind": "modified" },
      "language": "rust",
      "symbols": [
        {
          "name": { "from": "parse_jwt", "to": "parse_token" },
          "location": {
            "from_path": "src/auth.rs", "to_path": "src/auth.rs",
            "from_span": { "start": 12, "end": 44 },
            "to_span": { "start": 12, "end": 44 }
          },
          "body": null,
          "evidence": ["exact_body"]
        }
      ]
    }
  ]
}
```

The harness checks each listed key/value at the corresponding path; extra fields are allowed.
Objects match recursively. Arrays match **by index** and the expected array may be shorter than
the actual one (`files` above asserts the first file only). Snapshot files use `$REPO` placeholders
for temp paths. Facts never assert human-formatted text; that is what `stdout.txt` snapshots are
for.

---

## 13. Vision → future (post-v1, do not build now)

- `--precise` via rust-analyzer/LSP for true call-graph moves and reference counts.
- Copy detection (duplicated functions), with an opt-in flag.
- `semd log`/`--since` to scan a range of commits and summarize churn by symbol.
- Markdown renderer for PR comments; SARIF output for CI annotations.
- Watch mode / TUI; `semd explain <symbol>` for history of one function.
- Syntax highlighting in side-by-side (tree-sitter-highlight or syntect).
- Semantic merge conflict explanation.
- More languages: Java, C#, C/C++, Ruby, PHP, Kotlin, Swift.

---

## 14. Dependency choices

Chosen at M0 from current stable versions; commit `Cargo.lock`. Every addition needs a reason,
license check, and an entry here.

| Dependency | Why | Alternatives considered | License |
|---|---|---|---|
| `git2` | Mature tree diffs + `find_similar` renames + ODB access; hides libgit2 | `gix` (pure Rust, more API churn), `git` CLI (parsing, slower) | MIT/Apache-2.0; libgit2 GPL-2.0 **with linking exception** |
| `tree-sitter` + `tree-sitter-{rust,python,typescript,javascript,go}` | Incremental, error-tolerant parsing with per-language queries | `syn` (Rust only), `swc` (JS only), compiler/LSP (heavy) | MIT |
| `similar` | Line/word diff with hunk iteration | hand-rolled Myers diff | Apache-2.0 |
| `clap` (derive) | Standard CLI | `bpaf`, `argh` | MIT/Apache-2.0 |
| `clap_complete` | Shell completions from the same command definition | hand-written scripts | MIT/Apache-2.0 |
| `clap_mangen` | Man page from the same command definition | hand-written roff | MIT/Apache-2.0 |
| `toml` | Parse `semd.toml` with serde and `deny_unknown_fields` | hand-rolled parser | MIT/Apache-2.0 |
| `serde` / `serde_json` | JSON contract | `simd-json` (overkill) | MIT/Apache-2.0 |
| `blake3` | Fast, stable hashing | `xxh3` (weaker collision story) | CC0/Apache-2.0 |
| `xxhash-rust` | MinHash seeds | `ahash` | BSL-1.0 |
| `rayon` | Per-file parallelism | manual threads | MIT/Apache-2.0 |
| `anstyle` / `anstream` | Typed styles + automatic TTY stripping | `owo-colors` (no auto strip) | MIT/Apache-2.0 |
| `unicode-width` | Correct alignment | `unicode-display-width` | MIT/Apache-2.0 |
| `terminal_size` | Width detection | `crossterm` (heavy) | MIT/Apache-2.0 |
| `crossterm` | Raw-mode key events for the built-in pager | `termion`, hand-rolled termios (unsafe) | MIT |
| `ureq` + rustls | Small blocking HTTP for GitHub | `reqwest` (heavy), `octocrab` (opinionated) | MIT/Apache-2.0 |
| `postcard` + `zstd` | Compact parse cache (M8) | `bincode`, `redb` | MIT/Apache-2.0 |
| `serde_toon` | TOON output for LLM prompts (same `ChangeSet`, lossless) | hand-written encoder, `serde_json` only | MIT/Apache-2.0 |
| `fd-lock` | Advisory locks for clone/parse cache | `fs2`, lock-by-create | MIT/Apache-2.0 |
| `insta`, `assert_cmd`, `predicates`, `tempfile`, `wiremock`, `criterion`, `xshell` | Test/dev tooling | — | MIT/Apache-2.0 |
| `cargo-deny` (CI tool) | License/advisory gate | manual | MIT/Apache-2.0 |

`unsafe` is forbidden in workspace crates (`#![forbid(unsafe_code)]`); FFI lives in dependencies.

---

## 15. Extension points

**Add a language (M6 pattern):**

1. Add a `Language` variant + extension list in `registry.rs`.
2. Write `queries/<lang>.scm` with `@item/@name/@params/@body/@owner`.
3. Implement name qualification/visibility in `langs/<lang>.rs`.
4. Add 2 fixtures (rename, cross-file move) + one negative (duplicate construct).
5. Add the grammar crate to `semd-parse` and the table in this document.
6. No changes to `semd-analyze` should be required. If they are, fix the abstraction first.

**Add a renderer:** new enum variant + function in `semd-render`; renderers receive only
`&ChangeSet`, `&RenderOptions`, and a `Write`. Snapshot required.

**Change the git backend:** `semd-git` is a deep module; replace its internals, keep its
`Repo::{open, resolve, diff}` surface. No trait exists until a real second backend is needed
(ADR-0001).

---

## 16. Known limitations (v1)

- Heuristics can be wrong on generated/minified code, heavy macros, and duplicated boilerplate.
  Mitigation: ambiguity guard, confidence labels, `--min-confidence`, raw fallback.
- Rust macros are opaque; code generated by macros is not analyzed.
- No type resolution: a moved generic helper may be matched to a similar one in another crate.
- Non-UTF-8 source is lossy-decoded with a warning. Non-UTF-8 paths are displayed lossily but
  skipped with an explicit reason.
- SHA-256 repos unsupported in v1.
- Working-tree rename detection inherits libgit2's limitations.
- Very large binary-ish lockfiles are skipped by size/binary rules.

# ROADMAP

Executable plan for `semd` v0.1. Each milestone is sized for **one agent session** unless noted,
ends in a demoable state, and has acceptance commands. An agent should pick the first milestone
whose dependencies are complete and whose status is not `DONE`.

- Status: `READY` (dependencies done), `IN PROGRESS`, `DONE`, `BLOCKED`.
- Update this table and the milestone checkboxes in the same PR that completes the work.
- Do not start two milestones at once. Do not implement a later milestone "while here".

## Status board

| Milestone | Status | Depends on | Estimate |
|---|---|---|---|
| M0 Bootstrap | DONE | — | 0.5 session |
| M1 Git ingestion + raw diff | DONE | M0 | 1–2 sessions |
| M2 File renames and moves | DONE | M1 | 1 session |
| M3 Symbol extraction (Rust) | DONE | M1 | 2 sessions |
| M4 Symbol matching + semantic view | DONE | M2, M3 | 2–3 sessions |
| M5 Renderer polish | DONE | M4 | 2 sessions |
| M6 Block moves, refactor hints, more languages | DONE | M4, M5 | 3 sessions |
| M7 GitHub PR / remote compare | TODO | M1, M4 | 2 sessions |
| M8 Performance + parse cache | DONE | M4, M6 | 2 sessions |
| M9 Release polish | DONE | all | 1 session |

```text
M0 ─▶ M1 ─▶ M2 ───────────────┐
        │                     ├─▶ M4 ─▶ M5 ─▶ M6 ─┐
        └─▶ M3 ───────────────┘      │            ├─▶ M9
                                      └─▶ M8 ──────┘
M1 ─▶ M7 (can run in parallel with M3/M4 once M1 is stable)
```

**Tracer bullet:** after M4, `semd` must already detect and colorfully display a Rust function
rename across files end-to-end. Everything after that broadens coverage without changing the
architecture.

---

## Global rules for every milestone

1. **Branch:** `milestone/mN-short-name`. One milestone per branch/PR.
2. **Tests first:** add a failing fixture or unit test before implementation. A test that passes
   immediately is not testing the new behavior.
3. **Contracts:** the public types in `docs/ARCHITECTURE.md` §5 and the CLI flags in
   `docs/CLI.md` are frozen for the milestone. Changes require a docs update in the same PR.
4. **No silent scope:** if a task is larger than estimated, split it into `Mx.1` here and stop.
   Do not leave the repo half-migrated.
5. **Green gate:** `cargo xtask ci` must pass before the milestone is marked `DONE`.
6. **Determinism:** run the acceptance command twice; diff the outputs (except paths/timestamps,
   which must not exist). They must be byte-identical.
7. **Fixtures are examples, not snapshots of bugs.** If behavior is undesirable, fix the code,
   then regenerate the snapshot and review the diff.

---

## Rust best practices (apply to every milestone)

Review checklist based on Apollo's Rust Best Practices Handbook. These are gates, not
suggestions: a milestone is not done until they hold.

- **Ownership** (ch. 1): take `&T`, `&str`, `&[T]` unless ownership is required; pass small
  `Copy` values by value; use `Cow` only when ownership is genuinely ambiguous. Clone once at a
  boundary, never per item in a loop.
- **Errors** (ch. 4): return `Result` and propagate with `?`; `thiserror` in libraries,
  `anyhow` only in `semd-cli`; no `unwrap`/`expect`/`panic!` outside tests. Per-file analysis
  problems stay warnings, never fatal errors.
- **Performance** (ch. 3): benchmark with `--release`; avoid redundant clones and intermediate
  `collect`s; prefer iterators over manual indexing; keep hot paths allocation-light and verify
  with `xtask bench`.
- **Linting** (ch. 2): CI runs `cargo clippy --all-targets --all-features --locked -- -D warnings`
  and `-D clippy::perf`. Use `#[expect(clippy::lint, reason = "...")]` instead of a bare
  `#[allow]`.
- **Testing** (ch. 5): test names describe behavior (`rename_function_body_unchanged`), one
  assertion per test where practical, doc tests for public API examples, `insta` for generated
  snapshots.
- **Dispatch** (ch. 6): generics/static dispatch by default; `dyn Trait` only for heterogeneous
  collections; box at API boundaries, not internally.
- **Type state** (ch. 7): encode valid states in types when that makes invalid operations
  unrepresentable (for example resolved commit vs. worktree targets).
- **Docs** (ch. 8): `///` says what/how for public items, `//` says why; every TODO links an
  issue (`// TODO(#42): ...`). Target: every library crate enables
  `#![deny(missing_docs)]`; the CLI binary is exempt. Every library crate enables it as of M9.
- **Threads and pointers** (ch. 9): shared state is `Send + Sync` by construction; tree-sitter
  parsers stay per-thread (`thread_local!`), never shared behind a lock. `unsafe` stays forbidden.

Run the full gate locally before marking a milestone `DONE`:

```bash
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo clippy --all-targets --all-features --locked -- -D clippy::perf
cargo xtask ci
```

---

## M0 — Bootstrap

**Status:** DONE (shipped in `feat/git-ingestion` alongside M1) · **Depends:** none · **Estimate:** 0.5 session
**Demo:** `cargo run -p semd-cli -- --version` prints `semd 0.1.0`; CI is green.

### Deliverables

- [x] Ensure a stable Rust toolchain is available (`rustup` or `mise`); pin it in
      `rust-toolchain.toml` and record the MSRV in `Cargo.toml`.
- [x] `git init` if the directory is not a repository; add `.gitignore` (`/target`, `*.snap.new`).
- [x] Workspace `Cargo.toml` (`resolver = "2"`) with members `crates/*` and `xtask`.
- [x] `rust-toolchain.toml` pinning stable + `rustfmt`, `clippy`; `rustfmt.toml`; `clippy.toml`.
- [x] `deny.toml` (licenses: MIT, Apache-2.0, BSD-2/3, ISC, Unicode-3.0; advisories deny).
- [x] Crates with placeholder `lib.rs`/`main.rs`, `#![forbid(unsafe_code)]`, module docs:
      `semd-core`, `semd-git`, `semd-parse`, `semd-analyze`, `semd-render`, `semd-github`,
      `semd-cli`, `semd-testkit` (`publish = false`).
- [x] `semd-cli`: clap derive skeleton with `--version`, `--help`, and subcommands that return
      `"not implemented yet"` with exit 2. Binary name `semd`.
- [x] `xtask`: `ci`, `test`, `fixtures` (no-op until M1), `bench` (stub).
- [x] `.github/workflows/ci.yml`: fmt, clippy `-D warnings`, test, `cargo deny check`.
- [x] LICENSE-MIT + LICENSE-APACHE, README link corrections if paths change.
- [x] Workspace dependency table (single source of versions) as listed in ARCHITECTURE §14;
      add dependencies only when a milestone needs them (don't pull git2/tree-sitter yet).

### Acceptance

```bash
cargo run -p semd-cli -- --version        # → semd 0.1.0
cargo run -p semd-cli -- --help           # lists diff, pr, compare, symbols
cargo xtask ci                            # green
cargo fmt --all --check
```

### Traps

- Do not implement any diffing here. Stubs must fail cleanly (exit 2), not panic.
- `cargo xtask` must work on a clean checkout; never rely on globally installed tools except
  `cargo-deny` in CI.
- Commit `Cargo.lock` (binary project).

---

## M1 — Git ingestion and raw diff

**Status:** DONE (`feat/git-ingestion`) · **Depends:** M0 · **Estimate:** 1–2 sessions
**Demo:** `semd HEAD~1..HEAD --raw` looks like a colorized `git diff`, and `--stat` summarizes it,
on real repositories.

### Deliverables

- [x] `semd-git` public surface (keep it this small):
      ```rust
      pub struct Repo { /* hides git2 */ }
      impl Repo {
          pub fn discover(start: &Path) -> Result<Self, GitError>;
          pub fn resolve(&self, spec: &RevSpec) -> Result<Resolved, GitError>;
          pub fn diff(&self, req: &DiffRequest) -> Result<Vec<RawFileChange>, GitError>;
      }
      pub enum Target { Commit(CommitId), Index, Worktree }
      ```
- [x] Revspec parser: none, `<rev>`, `<a>..<b>`, `<a>...<b>`, `--staged`, `--from/--to`.
      Merge-base for `...`. Errors name the offending revspec.
- [x] Tree diff: added/modified/deleted, mode changes, submodules, path filters. Rename detection
      **off** until M2 (use plain path matching).
- [x] Worktree mode: tracked modifications + untracked files (default on; opt out with
      `--no-untracked`), deleted tracked files, index vs worktree distinction for `--staged`.
- [x] Blob reading from the ODB for commit targets, from disk for worktree; cap at
      `max_file_bytes`, binary sniff (NUL in first 8 KiB), lossy UTF-8 with warning.
- [x] Line diff via `similar` with context; build `Hunk`/`DiffLine` in `semd-core`.
- [x] `semd-render`: raw unified renderer and stat renderer; theme plumbing with `mono` +
      `default`; `--color`, `--width`, `--context`.
- [x] CLI wiring, `--mode raw|stat|json`, `--json` skeleton with `schema_version`, files, hunks.
- [x] `semd-testkit`: `TestRepo::{init, write, remove, commit, tag}`, fixture materializer,
      ANSI stripper, partial-JSON assertions.
- [x] Fixtures: `raw/{add,modify,delete,binary,mode-change,untracked}`, `revspec/{two-dot,three-dot}`.

### Acceptance

```bash
cargo test -p semd-git -p semd-render -p semd-testkit
cargo run -p semd-cli -- --from <sha1> --to <sha2> --theme mono --width 80
cargo run -p semd-cli -- --from <sha1> --to <sha2> --stat
cargo run -p semd-cli -- --from <sha1> --to <sha2> --json | jq -e '.schema_version == 1'
```

Expected: snapshots match `fixtures/**/stdout.txt`; binary files print the binary notice; a bad
revspec exits 2 with `semd: error:`; running the same command twice is byte-identical.

**Completion notes (M1, `feat/git-ingestion`):**
- Post-M1 audit fix: non-UTF-8 paths are skipped with an explicit reason and warning instead of
  being opened through a mangled name (ADR-0006).
- Branch is `feat/git-ingestion` (human request) instead of `milestone/m1-*`.
- `revspec/{two-dot,three-dot}` need 3+ commits, so they live as integration tests
  (`crates/semd-git/tests/revspec.rs`) rather than `old/`+`new/` fixtures; see
  `fixtures/revspec/README.md`.
- CRLF verified: `\r` preserved in `DiffLine.text`, hunk spans count lines only.
- Default `--mode` is `raw`; the roadmap flips the default to `semantic` in M5.
- New dev-dependency `predicates` (companion of `assert_cmd` for CLI tests); recorded in
  `docs/ARCHITECTURE.md` §14.

### Traps

- Diff direction is base → head; line numbers are 1-based and inclusive spans.
- CRLF: preserve for display but hunk math must not count `\r`.
- Untracked files are **not** in `git2`'s workdir diff by default; set `include_untracked` and
  handle read errors per file.
- Empty files, files without trailing newline, and renames-in-waiting (deleted+added) need tests.
- Do not shell out to `git`. Do not read the working tree for commit-to-commit diffs.

---

## M2 — File renames and moves

**Status:** DONE (`feat/file-renames-moves`) · **Depends:** M1 · **Estimate:** 1 session
**Demo:** `semd` shows `src/auth.rs → src/session.rs  moved · 98% similar` instead of a delete
plus an add.

### Deliverables

- [x] Enable `git2` `find_similar`: `renames(true)`, `copies(false)`, `rewrites(false)`,
      `rename_threshold` from config (default 50).
- [x] Classify `Renamed` (basename changed), `Moved` (directory changed), `RenamedAndMoved`;
      store similarity 0.0–1.0.
- [x] Fallback for worktree diffs: pair deleted/added paths with equal blob hashes.
- [x] `--no-renames` disables detection (plain delete + add).
- [x] Summary counts for file statuses; JSON adds `status`, `old`, `new`, `similarity`.
- [x] Fixtures: `files/{exact-rename,directory-move,rename-and-edit,duplicate-content,case-only}`.

### Acceptance

```bash
cargo run -p semd-cli -- --from <sha1> --to <sha2> --json \
  | jq -e '.files[0].status.kind == "moved" and .files[0].status.similarity > 0.9'
cargo run -p semd-cli -- --from <sha1> --to <sha2> --no-renames --json \
  | jq -e '[.files[].status.kind] | index("moved") == null'
```

Expected: each fixture produces exactly one file entry with the expected status; duplicate-content
renames remain ambiguous rather than inventing a pairing; snapshots updated.

**Completion notes (M2, `feat/file-renames-moves`):**
- Pairing/threshold use libgit2 `find_similar` (matches `git diff -M`); the reported
  `similarity` is our line-Dice estimate because git2 0.20 omits
  `DiffDelta::similarity` (ADR-0005; `ARCHITECTURE.md` §6.1 amended).
- Worktree fallback pairs only hash-unique delete+add entries (unit-tested ambiguity
  guard); `duplicate-content` commit fixture mirrors git by pairing one entry and
  asserts summary counts so either pairing stays green.
- M1 `delete_plus_add` test now pins `renames: false`; pairing is covered in
  `tests/rename.rs`. Raw renderer gained `similarity index`/`rename from|to`
  headers; stat shows `old => new` for renames.

### Traps

- Call `find_similar` **before** iterating the diff; otherwise statuses are stale.
- libgit2 similarity is 0–100; convert once at the boundary, never mix units.
- Case-only renames on case-insensitive filesystems: classify by exact path bytes, not `Path`
  equality after normalization.
- Do not detect copies/rewrites in v1; they create noisy pairings in review.

---

## M3 — Symbol extraction (Rust)

**Status:** DONE (`feat/rust-symbol-extraction`) · **Depends:** M1 · **Estimate:** 2 sessions
**Demo:** `semd symbols HEAD --json` lists functions, structs, traits, impl methods with qualified
names and spans.

### Deliverables

- [x] `semd-parse` registry: `Language::Rust`, extension map, `LanguageSupport` table.
- [x] `tree-sitter` + `tree-sitter-rust` pinned; `queries/rust.scm` capturing
      `@item @name @params @body @owner`.
- [x] Covered items: `function_item`, `struct_item`, `enum_item`, `trait_item`, `impl_item`
      (methods as children; impl itself is a container, not a delta), `mod_item`, `const_item`,
      `static_item`, `type_item`, `macro_definition`. Skip closures, local fns, macro bodies.
- [x] Qualified names: `foo`, `impl Parser::foo`, `mod db::foo`; stable parent/child links.
- [x] Spans 1-based inclusive; signature text collapsed to one line, name excluded from the hash.
- [x] Normalization: leaf tokens, comments dropped (docs tracked separately), `,`/`;` dropped,
      identifiers/literals preserved for `body_exact`, erased for `shape_exact`.
- [x] Fingerprints: `body_exact`, `shape_exact`, `signature_exact`, `doc_exact`,
      `FINGERPRINT_ALGO_VERSION`; MinHash (64 × 5-token shingles) for ≥ 20 tokens.
- [x] `semd symbols` command (unstable output) + JSON dump; `--path` filter.
- [x] Unit tests: every Rust construct above; comment-only edit → equal `body_exact`; rustfmt-style
      reformat → equal `body_exact`; rename of the function → equal `body_exact`;
      determinism across runs; span conversion.

### Acceptance

```bash
cargo test -p semd-parse
cargo run -p semd-cli -- symbols HEAD --json | jq -e '.files[] | select(.path=="src/lib.rs") | .symbols | length > 0'
```

Expected: fixture `fixtures/rust/symbol-tree/` matches `facts.json`; no symbol nested inside a
macro body; impl methods appear once, not twice.

**Completion notes (M3, `feat/rust-symbol-extraction`):**
- Post-M3 audit fixes: `semd symbols` filters unsupported languages before blob reads, streams
  per-file JSON, and enforces per-file/total symbol caps.
- One global query + ancestry classification in code (no second query, no
  double counting); `function_signature_item` covers bodiless trait methods.
- Signature trailing `;`/`=` trimmed like `{`/`:` (declarators, not
  terminators); own name excluded from the signature hash per spec.
- New deps pinned: `tree-sitter` 0.25, `tree-sitter-rust` 0.24 (MIT),
  `blake3` (CC0/Apache-2.0), `xxhash-rust` with `xxh3` (MIT) — all pre-listed
  in `ARCHITECTURE.md` §14 for this milestone. Alternatives considered: `syn`
  (Rust-only, no query reuse for M6), std hashing (not stable across runs).
- `Repo::read_tree` added to `semd-git` for the debug command (M4 will read
  only changed blobs); `semd symbols` output stays explicitly unstable.
- Symbol-only fixtures skip `xtask fixtures` via `.symbols-only` and are
  validated by `cargo test -p semd-parse` instead.

### Traps

- tree-sitter rows are 0-based; convert exactly once. `end_position` is exclusive: if
  `end.column == 0`, the last line is `end.row - 1`.
- Apply the top-level query and the impl-method query without double-counting (walk `impl` children
  instead of running a second global query).
- Grammar node names differ by version: pin the grammar and write a tiny query smoke test.
- Rustfmt adds/removes trailing commas; dropping `,`/`;` from tokens is what makes formatting-only
  edits invisible. Do not "improve" this later without updating tests.
- Doc comments are `line_comment` with `outer_doc_comment_marker`; collect them, don't treat them
  as code. A doc-only change must not create a body delta.

---

## M4 — Symbol matching and semantic view

**Status:** DONE (`feat/symbol-matching`) · **Depends:** M2, M3 · **Estimate:** 2–3 sessions
**Demo (tracer bullet):** rename `parse_jwt` → `parse_token` and move it to another file; `semd`
shows `✎ renamed`, `⇄ relocated`, `body unchanged`, in color, and the same facts in JSON.

### Deliverables

- [x] `semd-analyze::analyze(RawDiff, &AnalysisConfig) -> ChangeSet`; parallel parsing via rayon,
      then deterministic matching.
- [x] Within-file matching: same kind+name → shape/body exact → fuzzy (≥ 0.82, token ratio
      0.6–1.67, sketch required) → residual.
- [x] Cross-file matching: exact body index with ambiguity guard (`duplicate_body_limit`), then
      fuzzy (≥ 0.85, ratio 0.8–1.25); candidate cap + deterministic tie-breaks.
- [x] Build composable `SymbolDelta`s (name/location/signature/body/visibility/order/evidence);
      do not collapse a rename+move into `Removed` + `Added`.
- [x] Location rule: path change = relocation; line shift alone does not create a relocation.
- [x] Body similarity from MinHash; `reformatted` semantics per ARCHITECTURE §6.5; per-delta
      `confidence` + `evidence` in JSON.
- [x] Minimal semantic renderer: header, summary, file groups, symbol rows, loose hunks.
      `--mode semantic` available; default can remain raw until M5.
- [x] Full JSON v1 for symbols/deltas; facts fixtures.
- [x] Fixtures (Rust): `rename-function`, `rename-and-move`, `move-across-files`,
      `signature-change`, `body-edit`, `add-remove`, `formatting-only`, `no-change`, `noise/dupes`.

### Acceptance

```bash
cargo test -p semd-analyze
cargo xtask fixtures --filter rust
cargo run -p semd-cli -- --from <sha1> --to <sha2> --mode semantic --theme mono --width 80
cargo run -p semd-cli -- --from <sha1> --to <sha2> --json \
  | jq -e '.files[] | select(.old.path=="src/auth.rs") | .symbols[] | select(.name.from=="parse_jwt")'
```

Expected: fixture facts all match; formatting-only produces no body deltas (the symbol may be
marked `reformatted` when a changed hunk line intersects its span; context lines do not count);
duplicate getters produce no rename claims; two consecutive runs are identical.

**Completion notes (M4, `feat/symbol-matching`):**
- Post-M4 audit fixes: semantic loose hunks now retain any changed line outside symbol spans, and
  context lines no longer mark untouched symbols as reformatted
  (`fixtures/rust/loose-change-after-symbol`).
- New crate `semd-analyze` (+`rayon`, pre-listed in ARCHITECTURE §14): parallel
  parse, sequential deterministic matching (identity → exact body →
  fuzzy ≥ 0.82/0.85, ambiguity-guarded, 200-candidate cap).
- `name`/`location` are always populated; relocation ⟺ paths differ
  (ARCHITECTURE §6.5 + §12.3 example amended in-PR; additive JSON only).
- `semd-git` gained `read_blob`; CLI assembles texts (ODB for commits/index,
  disk for worktree) and `--mode semantic` now renders (default stays raw).
- Reported file similarity stays the M2 line-Dice estimate; body similarity
  is MinHash Jaccard, else line overlap for small bodies.
- Bug found by fixtures: admission warnings hijacked `/dev/null` sides in raw
  headers — fixed; M1 `delete`/`untracked`/`mode-change` facts now assert
  `skipped/unsupported_language` per ARCHITECTURE §6.2.
- `None → null` enforced across the JSON contract (removed all
  `skip_serializing_if`); serialization now matches CLI.md §7 exactly.
- Testkit commits use fixed timestamps so fixture SHAs are deterministic;
  human semantic header shows 7-char SHAs (JSON keeps full ids).
- `cargo xtask fixtures --filter <substr>` added for the M4 acceptance.
- Eager-`?`-in-`unwrap_or` bug in delta construction caught by the
  residual-only tests (all added/removed deltas were dropped); fixed with
  explicit matches and a code comment.

### Traps

- Identity by name is **not** a rename. A rename requires a different name and strong body
  evidence; a same-name function with a new body is a body change.
- One-to-one matching: never reuse an old symbol for two new ones. Greedy is fine, but sort pairs.
- Ambiguity guard is mandatory; without it every `get_foo` pairs with every `get_bar`.
- Do not match a function to a struct even if bodies look alike; require equal `kind`.
- Span-based "moved" detection is noisy: ignore pure line shifts (see ARCHITECTURE §6.5).
- Keep `ChangeSet.files` sorted before rendering; HashMap order is a determinism bug.

---

## M5 — Renderer polish

**Status:** DONE (`milestone/m5-renderer-polish`) · **Depends:** M4 · **Estimate:** 2 sessions
**Demo:** a diff that is pleasant to read: color roles, grouped file sections, side-by-side bodies,
word-level highlights, correct alignment at any width, readable with `NO_COLOR`.

### Deliverables

- [x] Default mode becomes `semantic`; raw remains `--raw`.
- [x] Themes: `default`, `github-dark`, `ansi`, `mono`; `NO_COLOR`, `TERM=dumb`,
      `--color=always|never`; color roles exactly per ARCHITECTURE §7.2.
- [x] Header: base/head, merge-base, totals, file/symbol counts, legend (TTY only, `--no-legend`).
- [x] Grouping by status or path (`--sort`), deterministic ordering, long-list collapse
      (`--expanded`).
- [x] Side-by-side for changed bodies and raw hunks; tab expansion; ANSI-aware alignment;
      truncation with `…`; `unicode-width`.
- [x] Word-level diff for changed lines using `similar::TextDiff::from_words`.
- [x] Filters: `--only`, `--min-confidence` (never hide added/removed/raw), `--context`.
- [x] Warnings and skipped-analysis reasons visible, not swallowed.
- [x] Snapshot tests: mono at width 80 for every existing fixture, plus one ANSI snapshot per
      color role; `NO_COLOR=1` output equals `--theme mono`.

**Completion notes (M5, `milestone/m5-renderer-polish`):**
- Default `semd` output is now the semantic view; `--raw`/`--mode raw` keeps the unified diff.
- `theme.rs` owns the §7.2 palette: truecolor for `default`/`github-dark`, 16 colors for `ansi`,
  ASCII tags for `mono`; `layout.rs` measures stripped ANSI and expands tabs/controls.
- Side-by-side pairs removals with additions per change run, word-diffs each pair with
  `similar`, and reuses the same layout for raw hunks and changed symbol bodies.
- `--only`/`--min-confidence` filter `files[].symbols`/`block_moves` in semantic and JSON; the
  summary is computed first and always reports full totals. Raw/stat are never filtered.
- Warnings, skipped reasons and parser failures stay in the semantic view; file groups are
  separated by a blank line, and lists over 30 rows collapse behind `--expanded`.
- Post-M5, on user request: two columns are the default (`--no-side-by-side` keeps unified)
  and long human output opens a built-in pager (`q`/`Ctrl-D` quit, arrows/`j`/`k`, `/` search
  with highlighted matches, `Esc` clears, `m` opens/closes the colour-coded folder explorer,
  `c` collapses bodies to file names plus semantic rows);
  `--no-pager` and non-TTY runs bypass it.

### Acceptance

```bash
cargo xtask fixtures
NO_COLOR=1 cargo run -p semd-cli -- --from <a> --to <b> > /tmp/mono.txt
cargo run -p semd-cli -- --from <a> --to <b> --theme mono > /tmp/explicit.txt
diff /tmp/mono.txt /tmp/explicit.txt        # empty
cargo run -p semd-cli -- --from <a> --to <b> --width 60
cargo run -p semd-cli -- --from <a> --to <b> --width 200
```

Expected: no wrapping/ragged columns at 60/80/200; ANSI escape leakage absent from mono/JSON;
snapshots reviewed and committed.

### Traps

- ANSI codes break naive width math; always measure the stripped string.
- `anstream` auto-strips only when writing through it; don't bypass with `print!`.
- Emoji/wide glyphs in source code will misalign columns without `unicode-width`.
- JSON and stat must be unaffected by `--theme`; test it.
- Keep machine output (`--json`) and non-TTY output un-paged; `--no-pager` disables the
  built-in TTY pager. Broken pipe must exit 0.

---

## M6 — Block moves, refactor hints, more languages

**Status:** DONE (`feat/m6-block-moves-refactors-languages`) · **Depends:** M4, M5 · **Estimate:** 3 sessions (6a/6b/6c)
**Demo:** "41 lines moved from auth.rs:80–120 to session.rs:210–250", plus Python/TS/Go rename
detection, plus "extracted from login (72%)".

### 6a — Block moves (1 session)

- [x] Gear-hash content-defined chunking over **changed lines only** (deleted vs added),
      min 4 / max 64 / avg ≈16, BLAKE3 chunk fingerprint.
- [x] Match old↔new chunks globally; duplicate-fingerprint guard (> 8 occurrences = boilerplate);
      non-overlapping, nearest unique candidate.
- [x] Emit `BlockMove` assigned to destination file + cross-reference on source; caps per file.
- [x] Fixtures: `text/block-move`, `rust/block-move-within-file`,
      `rust/block-move-across-files`, `noise/boilerplate-move`.

### 6b — Languages (1 session)

- [x] Python, TypeScript, JavaScript, Go support via registry + query + qualified names.
- [x] Fixtures per language: `rename-function`, `method-move`, and one construct-specific case
      (decorator, arrow function const, Go receiver method).
- [x] Update `docs/ARCHITECTURE.md` language table and `docs/CLI.md` `--lang` values.

### 6c — Refactor hints (1 session)

- [x] Extract/inline detection from chunk overlap (≥ 60%, unique chunks); wrapper heuristic
      (≤ 25 body tokens, single call); advisory only.
- [x] `RefactorHint` in JSON + annotations in semantic view; confidence and evidence.
- [x] Fixtures: `rust/extract-function`, `rust/inline-function`, `rust/wrapper`,
      `noise/coincidental-overlap`.
- [x] False-positive gate: `fixtures/noise/*` must produce zero hints.

### Acceptance

```bash
cargo xtask fixtures
cargo run -p semd-cli -- --from <a> --to <b> --only blocks --json | jq '.files[].block_moves'
cargo run -p semd-cli -- --from <a> --to <b> --lang python --mode semantic
```

Expected: moved block spans are exact line ranges; no block move is reported for an unchanged
region; every new language detects a rename and a cross-file move; hints never replace the
underlying added/removed symbol rows.

### Traps

- Chunk boundaries must be computed identically on both sides, or identical blocks won't hash
  equal. Use the same gear table and normalization.
- Only chunk **changed** lines; chunking the whole file will report unchanged code as moved.
- Large minified files explode chunk counts; respect size caps and duplicate guards.
- Extract-function is not "new function exists": require overlap with **removed** lines of a
  symbol that still exists. Otherwise every new helper becomes an extraction.
- Language queries: qualify names by walking ancestors (class/impl/receiver), not by string
  concatenation from the query.

---

## M7 — GitHub PR / remote compare

**Status:** TODO · **Depends:** M1, M4 · **Estimate:** 2 sessions
**Demo:** `semd pr owner/repo#123` in an empty directory, and offline rerun from cache.

### Deliverables

- [ ] `semd-github` behind default-on feature `github`; `ureq` + rustls API client.
- [ ] Ref parsing: `owner/repo#N`, PR URL, bare `#N`/`N` with `origin`; `compare URL range`.
- [ ] PR metadata → base/head SHAs, fork clone URL, merge-base handling.
- [ ] Cache clone (`--filter=blob:none --no-checkout`), shallow fetch of base/head/PR refs,
      advisory lock, `0700`, LRU prune; `--offline`.
- [ ] Auth chain `GITHUB_TOKEN` → `GH_TOKEN` → `gh auth token`; clear 401/403/429 errors with
      reset time; never log tokens. Private HTTPS clones use the credential helper or an
      `http.extraHeader` argument vector, never a token in the URL.
- [ ] Network fetch may shell out to `git` **with argument vectors**, never a shell string.
- [ ] Tests: wiremock API, local bare repo over `file://` for clone/fetch, one `#[ignore]` smoke.
- [ ] Docs: install/auth section, `semd pr` and `semd compare` examples.

### Acceptance

```bash
cargo test -p semd-github
cargo run -p semd-cli -- pr <owner>/<repo>#<n> --mode semantic --width 100
cargo run -p semd-cli -- pr <owner>/<repo>#<n> --offline --json | jq -e '.schema_version == 1'
```

Expected: a public PR renders identically to a local `git diff` of the same commits; second run
offline succeeds; private repo without token fails with exit 2 and an auth-specific message.

### Traps

- Fork PR heads live on the fork, not the base repo; fetch the correct URL.
- `git fetch <sha>` may be rejected; fetch `refs/pull/N/head` and branch refs instead.
- Never `sh -c` with URLs/tokens; pass `Command::arg`.
- Don't checkout files; analysis uses the ODB.
- Cache paths derive from a hash of the URL, never the raw URL (path separators, tokens).

---

## M8 — Performance and parse cache

**Status:** DONE (`feat/m8-performance-cache`) · **Depends:** M4, M6 · **Estimate:** 2 sessions
**Demo:** cold/warm benchmarks in `xtask bench`, large-repo run within target budgets, memory
bounded.

### Deliverables

- [x] Parallel parse with a per-thread tree-sitter parser (`thread_local!`), stable merge order.
- [x] Parse cache: key `(blob_oid, language, algo_version)`, `postcard` + `zstd`,
      `$XDG_CACHE_HOME/semd/v1/symbols/<oid>.bin.zst`, atomic writes, `--no-cache`, LRU prune
      at 500 MiB.
- [x] Skip parsing identical blobs; drop source text when not needed for rendering.
- [x] Bench harness: synthetic repo generator (100/1k/5k files), criterion group, report table.
- [x] Enforce targets from ARCHITECTURE §11 as a soft gate; document measured numbers in README.
- [x] Cache correctness tests: stale algorithm version, corrupt file, concurrent writers.
- [x] `--jobs N`; honor `RAYON_NUM_THREADS`.

### Acceptance

```bash
cargo xtask bench                       # prints cold/warm table
cargo xtask ci
# determinism under parallelism:
for i in 1 2 3; do cargo run -p semd-cli -- --from <a> --to <b> --json | sha256sum; done
```

Expected: three identical hashes; warm run ≥ 2× faster on a 500-file diff; no allocation blowups
on a 2k-file fixture; cache disabled and enabled produce identical JSON.

### Traps

- Cache keys must include the fingerprint/normalization version; otherwise stale results after
  an algorithm change.
- Parallel results must be sorted before matching; do not let scheduler order affect tie-breaks.
- Do not cache the line diff or rendered output; they are cheap relative to parsing and change
  with render options.
- Evicting the cache while another process reads it: write temp + atomic rename, tolerate missing.

**Completion notes (M8, `feat/m8-performance-cache`):**
- `semd-parse::ParseCache` stores postcard+zstd entries keyed by blob oid; the entry itself
  carries language + `FINGERPRINT_ALGO_VERSION`, so a stale algorithm version or a foreign
  language is a miss. Writes use a unique temp file + rename; corrupt entries miss silently.
- `prepare` reuses the old symbol table when both sides share a blob and language (renames and
  mode changes), so identical bytes are parsed once even with `--no-cache`.
- Per-thread `tree_sitter::Parser` lives in `semd-parse`; rayon scheduling stays deterministic
  because matching still sorts before pairing.
- `--jobs N` configures rayon's global pool; `RAYON_NUM_THREADS` keeps working when the flag is
  absent. `--no-cache` bypasses the cache; results are byte-identical either way (CLI test).
- `cargo xtask bench` prints a cold/warm table for 100/1k/5k synthetic files; `cargo bench
  -p semd-analyze` provides the criterion group. Watermarks are documented in README.

---

## M9 — Release polish

**Status:** DONE (`milestone/m9-release-polish`) · **Depends:** all · **Estimate:** 1 session
**Demo:** downloadable static binaries, shell completions, man page, README with a real demo,
tag `v0.1.0`.

### Deliverables

- [x] Config discovery + merge implemented and documented (repo/user/CLI).
- [x] `semd completions <shell>` and a generated man page (`clap_mangen`).
- [x] `cargo-dist` equivalent release workflow: Linux x86_64/aarch64, macOS, Windows.
- [x] README: install, 30-second demo, supported languages, limitations.
- [x] Enable `#![deny(missing_docs)]` on every library crate and document public items.
- [x] CHANGELOG.md, version 0.1.0, `cargo deny` clean, license files verified.
- [x] `cargo publish --dry-run` for publishable crates (documented "binary-only release").
- [x] Final performance numbers and known-limitations section.
- [x] Roadmap status board fully updated; post-v1 backlog split into issues.

### Acceptance

```bash
cargo xtask ci
cargo xtask dist                         # artifacts + checksums
./target/distrib/semd --version
semd completions bash > /tmp/semd.bash && bash -n /tmp/semd.bash
semd --help | grep -q 'semantic diff'
```

Expected: fresh install from the release artifact runs all README examples; no debug output; no
reference to unimplemented flags.

**Completion notes (M9, `milestone/m9-release-polish`):**
- Config: `semd.toml` / user config / `--config` / `--no-config` / `SEMD_CONFIG`, merged key by
  key with `deny_unknown_fields`; ADR-0007. `[ignore]` and `[github]` are rejected until their
  features ship. `SEMD_THEME`, `SEMD_CACHE_DIR` and `--cache-dir` are now live.
- `semd completions <shell>` and `semd man` generate from the same clap definition.
- Release: `.github/workflows/release.yml` tests and builds five targets, generates
  completions/man and publishes archives + `SHA256SUMS` on `v*` tags; `cargo xtask dist` does the
  same locally. CI runs build+tests on Linux, macOS and Windows; the full gate runs on Linux.
  Non-UTF-8 path and executable-bit tests are Linux/Unix-only (APFS/NTFS/Windows cannot create
  their inputs).
- Docs: README rewritten for v0.1, CHANGELOG added, post-v1 items split into
  `docs/BACKLOG.md` (no remote tracker yet). GitHub PR mode remains M7/TODO and the README says
  so; `semd pr`/`compare` still exit 2.
- Dependencies added: `toml`, `clap_complete`, `clap_mangen` (ARCHITECTURE §14).
- Binary-only release: internal crates are not published, so `cargo publish` is out of scope.
- Animated demo recording is reproducible with `vhs docs/demo.tape`; the README carries the
  text version.
- The signed `v0.1.0` tag is the remaining manual release step.

---

## Post-v1 backlog (do not start)

Ordered by expected value (issue-sized entries in [`docs/BACKLOG.md`](BACKLOG.md)):

1. `--precise` type-aware mode via rust-analyzer (call graph, reference counts, true moves).
2. Copy detection (duplicated functions) as opt-in.
3. `semd log` / `--since` symbol churn over a commit range.
4. Markdown renderer for PR comments; SARIF for CI.
5. Syntax highlighting in side-by-side.
6. Watch mode and TUI (`semd tui`).
7. `semd explain <symbol>` history.
8. Semantic merge conflict explanation.
9. More languages: Java, C#, C/C++, Ruby, PHP, Kotlin, Swift.
10. Windows console polish (VT processing, width).

## Release checklist (v0.1.0)

- [ ] All milestone checkboxes ticked; status board says `DONE` (M7 is still TODO).
- [x] `cargo xtask ci` and `cargo deny check` green on a clean clone.
- [x] Fixture matrix covers every supported language and every delta kind.
- [x] JSON schema documented and validated against `jq` examples.
- [x] No `TODO`/`FIXME`/`dbg!`/`println!` in library crates.
- [x] Determinism test run 3× on the same input.
- [x] Bench numbers recorded in README.
- [ ] Tag signed; release notes list limitations honestly (tagging is the manual release step).

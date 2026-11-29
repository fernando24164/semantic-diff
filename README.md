# semd

**Semantic git diff for humans and coding agents.**

`semd` reads a git diff and answers the questions `git diff` forces you to reconstruct by hand:

- Which files were moved or renamed?
- Which functions/classes were renamed, relocated, extracted, inlined, or only reformatted?
- Which blocks of code moved between files?
- What changed inside a body, at token level, and how similar is it?

It aims for delta's visual polish **plus** a semantic layer. Every inferred fact carries a
confidence value, and the raw diff is always one flag away (`--raw`).

> **Status:** design + roadmap. The folder structure, public contracts and milestone plan are
> defined in [`docs/`](docs/). No Rust code has been written yet.

---

## Target output

Default mode, `--theme mono` (real output is colorized):

```text
$ semd main...feature

  semantic diff  main...feature   (merge-base 4f2a1c9)
  5 files changed   +212 −67
  files:   1 moved · 1 added · 3 modified
  symbols: 3 relocated · 2 renamed · 1 signature change · 4 body edits

  src/auth.rs → src/session.rs   moved · 98% similar
    ⇄ fn login                       moved    auth.rs:12 → session.rs:31
    ✎ fn parse_jwt → parse_token     renamed  body unchanged
    + fn refresh_session             added    ⤴ extracted from login (72%)

  src/api.rs                     modified
    ~ fn handle_request              body     +12 −4 · 71% similar
    − fn legacy_route                removed  (34 lines, no references left)
    ⇄ 41 lines                       moved    auth.rs:80–120 → api.rs:210–250

  src/config.rs                  added
    + struct RetryPolicy             added    28 lines
```

Changed bodies and loose hunks render as two columns — past on the left, present on the right.
`--no-side-by-side` restores unified output. On a terminal, long output opens a pager: scroll
with arrows or `j`/`k`, search with `/` (matches stay highlighted, `n`/`N` repeat, `Esc`
clears), open or close the colour-coded folder explorer with `m`, collapse all diff bodies to
file names plus semantic analysis with `c` (again to expand), and quit with `q` or `Ctrl-D`
(`--no-pager` prints directly).

Run it against a GitHub PR without cloning by hand:

```console
$ semd pr rust-lang/rust#123456
$ semd compare https://github.com/owner/repo main...feature-x
```

Machine-readable output, stable and versioned:

```console
$ semd --json | jq '.summary.symbols'
$ semd --toon                    # same document, compact for LLM prompts
```

---

## Why not just `git diff -M`?

Git detects renamed **files**. It does not know that:

- `parse_jwt()` in `auth.rs` became `parse_token()` in `session.rs`
- `handle_request()` lost 12 lines that now form a new `validate_body()` function
- 41 unchanged lines moved from one file to another

`semd` parses both revisions with tree-sitter, fingerprints symbols (body / shape / signature /
docs), matches them across the whole diff, and then explains the deltas. When the analysis is
uncertain it says so instead of guessing silently.

**It is heuristic, not type-aware** in v1. No compiler, no LSP, no build required. Type-aware
precision (`--precise` via rust-analyzer) is a post-v1 extension.

---

## Performance

`cargo xtask bench` measures the parse/match pipeline on generated Rust files
(`cargo run --release -p xtask -- bench`, 12-core dev machine):

| Changed files | Lines | Cold | Warm (parse cache) | Speedup |
|---|---|---|---|---|
| 100 | 3,000 | 26 ms | 5 ms | 5.0× |
| 1,000 | 30,000 | 159 ms | 38 ms | 4.2× |
| 5,000 | 150,000 | 803 ms | 191 ms | 4.2× |

Warm runs read symbols from `$XDG_CACHE_HOME/semd/v1/symbols` instead of parsing; `--no-cache`
disables the cache and `--jobs N` controls parallelism (`RAYON_NUM_THREADS` applies otherwise).
The full end-to-end targets (git ingestion included) are in
[`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) §11.

## Documentation map

| Document | What it answers |
|---|---|
| [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) | Crate layout, data model, matching algorithms, rendering, performance, testing |
| [`docs/ROADMAP.md`](docs/ROADMAP.md) | Milestones M0–M9, dependencies, ordered tasks, acceptance criteria |
| [`docs/CLI.md`](docs/CLI.md) | Command surface, flags, config file, JSON schema, exit codes |
| [`docs/LLM-PLAYBOOK.md`](docs/LLM-PLAYBOOK.md) | How an agent should execute one milestone safely |
| [`docs/ADR/`](docs/ADR/) | Architectural decisions and their rationale |
| [`AGENTS.md`](AGENTS.md) | Short entry point and non-negotiables for coding agents |

Start here if you are an agent: **`AGENTS.md` → `docs/ROADMAP.md` (pick the next unfinished
milestone) → `docs/ARCHITECTURE.md` (the relevant sections) → implement.**

---

## Non-goals (v1)

- Replacing `git diff` for patch generation.
- Type checking, compilation, or build-system integration.
- Storing state in the repo, running hooks, or modifying the working tree.
- GUI. Terminal output only (a TUI is post-v1).

## License

MIT OR Apache-2.0 (planned).

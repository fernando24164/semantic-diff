# AGENTS.md — entry point for coding agents

This repository builds `semd`, a semantic git diff CLI in Rust. The design is **spec-first**:
read the docs before writing code, and do not invent architecture that contradicts them.

## Read in this order

1. `README.md` — what the tool is (2 minutes).
2. `docs/ROADMAP.md` — find the next milestone whose dependencies are complete.
3. `docs/ARCHITECTURE.md` — read the sections relevant to that milestone.
4. `docs/LLM-PLAYBOOK.md` — follow the per-milestone workflow exactly.
5. The ADRs in `docs/ADR/` that the milestone mentions.

## Non-negotiables

- **One milestone per branch/PR.** Do not implement future milestones early.
- **Tests first.** Every behavior starts as a fixture or unit test that fails for the right reason.
- **Core is pure.** `semd-core` has no I/O, no git, no tree-sitter, no terminal dependencies.
- **Raw diff is ground truth.** Semantic hints never replace it; they annotate it.
- **Deterministic output.** Same inputs, same bytes. Sort everything; no HashMap iteration in output.
- **Confidence is mandatory.** Any inferred rename/move/refactor carries `confidence` + `evidence`.
- **No silent skipping.** Unsupported language, binary file, oversize file → explicit reason in output/JSON.
- **No `unwrap`/`expect` in library crates.** `thiserror` in libraries, `anyhow` only in the CLI.
- **No new dependency without justification.** Add a row to `docs/ARCHITECTURE.md` §14 and mention it in the PR.
- **Do not change the JSON contract** except additively; breaking changes bump `schemaVersion`.
- **Do not shell out to `git`** in the analysis path. Use `git2`. The only exception is network
  fetch for the GitHub mode (M7), documented in ADR-0001.
- **Never execute repository code**, hooks, build scripts, or tests from the target repo.
- **Cap untrusted input** (file size, symbol count, recursion, total parsed bytes) per
  `ARCHITECTURE.md` §11.

## Commands (available from M0 onward)

```bash
cargo xtask ci                 # fmt check + clippy -D warnings + tests + snapshot tests
cargo xtask test               # tests only
cargo xtask fixtures           # semantic fixture matrix
cargo xtask bench              # criterion benches (M8+)
cargo run -p semd-cli -- ...   # run the binary
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
```

## Layout

```
crates/semd-core      types, IDs, config, errors (pure)
crates/semd-git       git2 access: open, resolve, tree diff, blob read
crates/semd-parse     tree-sitter frontends, normalization, symbol extraction
crates/semd-analyze   file/symbol matching, similarity, block moves, refactor hints
crates/semd-render    themes, semantic/raw/stat/side-by-side/JSON rendering
crates/semd-github    PR + remote compare mode (feature "github")
crates/semd-cli       clap args, wiring, exit codes
crates/semd-testkit   temp repos, fixture harness, ANSI stripping (publish = false)
xtask                 dev automation
fixtures/             old/, new/, facts.json, stdout snapshots
docs/                 architecture, roadmap, CLI, ADRs
```

## Definition of done (every milestone)

- [ ] Acceptance commands in the roadmap section pass.
- [ ] `cargo xtask ci` is green.
- [ ] New behavior has a fixture (semantic facts + rendered snapshot where relevant).
- [ ] Public items have rustdoc; modules have a short `//!` comment.
- [ ] The roadmap checkboxes for the milestone are ticked.
- [ ] No unrelated refactors, no formatting churn in untouched files.
- [ ] If a public contract changed: `ARCHITECTURE.md` + `docs/CLI.md` updated, ADR added.

If you get stuck on an ambiguity, write the question under `docs/questions/Mx-*.md` and stop.
Do not guess around a contract.

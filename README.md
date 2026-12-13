# semd

**Semantic git diff for humans and coding agents.**

`semd` reads a git diff and answers the questions `git diff` forces you to reconstruct by hand:

- Which files were moved or renamed?
- Which functions/classes were renamed, relocated, extracted, inlined, or only reformatted?
- Which blocks of code moved between files?
- What changed inside a body, at token level, and how similar is it?

It aims for delta's visual polish **plus** a semantic layer. Every inferred fact carries a
confidence value, and the raw diff is always one flag away (`--raw`).

> **Status:** v0.1.0. Local git diffs, five languages, semantic/render/JSON/TOON output and the
> release pipeline are implemented. GitHub PR mode (`semd pr`, `semd compare`) is still planned
> (M7) and fails cleanly with exit 2.

---

## Install

Prebuilt binaries (Linux x86_64/aarch64, macOS x86_64/aarch64, Windows x86_64) are attached to
each tagged release. Each archive contains the `semd` binary, shell completions and `semd.1`.

From source (Rust 1.80+):

```bash
cargo install --path crates/semd-cli
# or build the local release bundle (binary + completions + man page + checksums)
cargo xtask dist && ./target/distrib/semd --version
```

The v0.1 crates are internal: releases are binary-only, so `cargo publish` is not part of the
release process.

CI builds and runs the test suite on Linux, macOS and Windows, and runs the full
fmt/clippy/fixtures/cargo-deny gate on Linux. Pushing a `v*` tag runs the release workflow, which
tests each target and uploads the archives and `SHA256SUMS`.

---

## Quick start

```console
$ cd your-repo
$ semd main...feature
```

Default mode, `--theme mono` (real output is colorized):

```text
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
file names plus semantic analysis with `c`, and quit with `q` or `Ctrl-D`
(`--no-pager` prints directly).

Common forms:

```bash
semd                                  # working tree vs HEAD, like git diff
semd --staged                         # review staged changes before commit
semd main...feature                   # PR-style review (merge-base)
semd HEAD~3..HEAD -- src/             # only a subtree
semd main...feature --raw             # plain unified diff
semd main...feature --json | jq .summary
semd main...feature --toon | pbcopy   # compact structured input for an LLM
```

---

## Semantics

`semd` parses both revisions with tree-sitter, fingerprints symbols (body / shape / signature /
docs), matches them across the whole diff, and explains the deltas. When the analysis is
uncertain it says so instead of guessing silently.

| Language | Extensions | Detects |
|---|---|---|
| Rust | `.rs` | functions, methods, structs, enums, traits, impls, modules, consts/statics, type aliases, macros |
| Python | `.py`, `.pyi` | functions, methods, classes, decorators |
| TypeScript | `.ts`, `.tsx` | functions, methods, interfaces, classes, arrow-function consts |
| JavaScript | `.js`, `.jsx`, `.mjs`, `.cjs` | functions, methods, classes, arrow-function consts |
| Go | `.go` | functions, receiver methods, types |

Files in other languages are shown as raw diffs with an explicit skip reason. Binary, oversized,
submodule, LFS-pointer and non-UTF-8 paths are surfaced the same way — never silently dropped.

**It is heuristic, not type-aware** in v1. No compiler, no LSP, no build required. Type-aware
precision (`--precise` via rust-analyzer) is a post-v1 extension.

---

## Configuration

`semd` reads `semd.toml` from the worktree root, then the user config at
`$XDG_CONFIG_HOME/semd/config.toml`. CLI flags win. `--config <PATH>` selects one file
exclusively; `--no-config` ignores files; `SEMD_CONFIG` replaces the user layer.

```toml
[analysis]
min_similarity = 0.82
cross_file_min_similarity = 0.85
rename_threshold = 50
languages = ["rust", "python", "typescript", "javascript", "go"]

[render]
theme = "default"      # default | github-dark | ansi | mono
width = "auto"         # "auto" or a number
context = 3
sort = "status"        # status | path
legend = "auto"        # "auto" | true | false
```

Unknown keys and invalid values are usage errors (exit 2). The full key list, precedence and
environment variables are in [`docs/CLI.md`](docs/CLI.md) §8.

---

## Completions and man page

```bash
semd completions bash > /tmp/semd.bash && bash -n /tmp/semd.bash
semd completions zsh  > "${fpath[1]}/_semd"
semd completions fish > ~/.config/fish/completions/semd.fish
semd man > /usr/local/share/man/man1/semd.1
```

---

## Machine-readable output

JSON is stable and versioned; `--toon` carries the same document in a compact form for LLM
prompts.

```console
$ semd --json | jq '.summary.symbols'
$ semd --toon                    # same document, compact for LLM prompts
```

The JSON contract, delta kinds and confidence/evidence fields are documented in
[`docs/CLI.md`](docs/CLI.md) §6–7. `semd symbols` output is explicitly unstable and meant for
debugging.

---

## Interactive folder map

The `folder-map` agent skill turns a `semd` run into one self-contained HTML page where every
folder is a box and every changed file carries the semantic deltas inside it. The skill lives in
[`.agents/skills/folder-map/`](.agents/skills/folder-map/) and agents discover it automatically;
ask for a "folder map" of a branch or PR. The renderer is stdlib Python, so you can
also run it by hand:

```bash
semd main...HEAD --json --no-pager > /tmp/semd-map.json
python3 .opencode/skills/folder-map/scripts/folder-map.py /tmp/semd-map.json -o folder-map.html
```

Narrow it to a subtree with the usual pathspec: `semd main...HEAD -- src/ crates/ ...`.

![HTML folder-map report: three-column review](docs/assets/folder-map-review.png)

*The HTML report's three-column review (before · changes · after) with a pinned change
highlighted on both sides.*

Open `folder-map.html` in a browser. Each folder box shows its file count and `+`/`−` lines; the
header carries the revision range and totals. Click a file to expand symbol renames, relocations,
body edits, refactor hints, block moves and warnings with their confidence; click a folder to
collapse it. The `Review ⧉` button opens a static three-column review (before · changes · after):
each symbol's span on both sides is painted by change kind (left bar, margin glyph, and word —
never colour alone), with subtle syntax tint and word-level highlights on paired changed lines;
lines absent from the JSON hunks show as `⋮ n unchanged lines omitted` gaps. Hover a change to
preview its spans on both sides, click or press `Enter` to pin it, `↑`/`↓` to move between
changes, `←`/`→` to walk files in map order, `Esc` to close. Inferred matches (confidence below
100%) are hatched and labelled, reformatted-only symbols stay grey, and cross-file moves link
between the two files' reviews. Filter by text or
status, hide unanalyzed files, expand/collapse everything, or press `/` to search. The page embeds
the JSON and works offline.

The canonical skill copy lives at `.agents/skills/folder-map/` (the shared Agent Skills location
read by Codex and OpenCode, including its `agents/openai.yaml` UI metadata);
`.claude/skills/folder-map` and `.opencode/skills/folder-map` are symlinks to it so Claude Code
and OpenCode find it natively — edit only the canonical copy. To install it globally into other
projects once this repo is on GitHub:
`npx skills add fernando24164/semantic-diff --skill folder-map -g` (the skills CLI places it
per agent), or copy the folder into `~/.agents/skills/` (Codex/OpenCode), `~/.claude/skills/`
(Claude Code), or `~/.config/opencode/skills/` (OpenCode).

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
disables the cache, `--cache-dir` moves it, and `--jobs N` controls parallelism
(`RAYON_NUM_THREADS` applies otherwise). The full end-to-end targets (git ingestion included) are
in [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) §11.

---

## Known limitations

- Heuristics can be wrong on generated/minified code, heavy macros and duplicated boilerplate.
  Mitigation: ambiguity guard, confidence labels, `--min-confidence`, raw fallback.
- Rust macros are opaque; code generated by macros is not analyzed.
- No type resolution: a moved generic helper may be matched to a similar one in another crate.
- Non-UTF-8 source is lossy-decoded with a warning; non-UTF-8 paths are shown lossily but skipped
  with an explicit reason.
- SHA-256 repositories are unsupported in v1.
- Working-tree rename detection inherits libgit2's limitations.
- GitHub PR / remote compare mode is not in v0.1 (`semd pr`, `semd compare` exit 2).
- The macOS and Windows release archives are built by CI but receive less manual testing than
  Linux.

See [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) §16 and [`CHANGELOG.md`](CHANGELOG.md).

---

## Documentation map

| Document | What it answers |
|---|---|
| [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) | Crate layout, data model, matching algorithms, rendering, performance, testing |
| [`docs/ROADMAP.md`](docs/ROADMAP.md) | Milestones M0–M9, dependencies, ordered tasks, acceptance criteria |
| [`docs/CLI.md`](docs/CLI.md) | Command surface, flags, config file, JSON schema, exit codes |
| [`docs/LLM-PLAYBOOK.md`](docs/LLM-PLAYBOOK.md) | How an agent should execute one milestone safely |
| [`docs/ADR/`](docs/ADR/) | Architectural decisions and their rationale |
| [`docs/BACKLOG.md`](docs/BACKLOG.md) | Post-v1 work, ordered by expected value |
| [`AGENTS.md`](AGENTS.md) | Short entry point and non-negotiables for coding agents |

---

## Non-goals (v1)

- Replacing `git diff` for patch generation.
- Type checking, compilation, or build-system integration.
- Storing state in the repo, running hooks, or modifying the working tree (the parse cache lives
  under the user cache dir).
- Standalone GUI/TUI applications. Terminal output is the primary surface; the folder-map skill
  above emits a static HTML *report* instead of an app shell (a TUI is post-v1).

## License

MIT OR Apache-2.0. See [`LICENSE-MIT`](LICENSE-MIT) and [`LICENSE-APACHE`](LICENSE-APACHE).

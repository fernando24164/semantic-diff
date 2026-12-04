# CLI CONTRACT

This is the user-facing contract for `semd` v0.1. Flags may be added, but existing flag names
and semantics are stable within 0.x. JSON changes are additive only (ADR-0004).

Binary: `semd` (package `semd-cli`).

---

## 1. Synopsis

```text
semd [OPTIONS] [REVSPEC] [-- <PATH>...]
semd diff [OPTIONS] [REVSPEC] [-- <PATH>...]
semd pr [OPTIONS] <REF>
semd compare [OPTIONS] <REPO_URL> <RANGE>
semd symbols [OPTIONS] [REVSPEC] [-- <PATH>...]
semd completions <SHELL>
semd man
```

`semd` with no subcommand is the diff command (delta-style UX). If the first token is not a
known subcommand or flag, it is treated as `REVSPEC`.

---

## 2. Revision forms (`semd`, `semd diff`)

| Invocation | Base | Head |
|---|---|---|
| `semd` | `HEAD` | working tree + index (includes untracked) |
| `semd --staged` | `HEAD` | index |
| `semd <rev>` | `<rev>` | working tree |
| `semd <a>..<b>` | `<a>` | `<b>` |
| `semd <a>...<b>` | merge-base(`<a>`,`<b>`) | `<b>` |
| `semd --from <a> --to <b>` | `<a>` | `<b>` |

- `..` and `...` follow git semantics. `...` is the review-friendly form.
- `--staged` cannot be combined with `--from/--to` or a range.
- `-- -- <path>` filters to paths; directories and globs accepted (git pathspec rules).
- Untracked files are included by default in whole-tree mode; `--no-untracked`
  restricts to tracked files.

---

## 3. Diff options

### Output mode

| Flag | Effect |
|---|---|
| `--mode <semantic\|raw\|stat\|json\|toon>` | Select renderer. Default `semantic`. |
| `--raw` | Shorthand for `--mode raw` (raw diff). |
| `--stat` | Shorthand for `--mode stat`. |
| `--json` | Shorthand for `--mode json`; pretty-printed. |
| `--json-compact` | JSON on one line. Implies `--mode json`. |
| `--toon` | Token-Oriented Object Notation for LLM prompts. Implies `--mode toon`; same data as JSON. |
| `--side-by-side` | Two-column body/hunk view (default; kept for compatibility). |
| `--no-side-by-side` | Unified one-column body/hunk view. |
| `--no-pager` | Write output directly instead of the interactive pager. |
| `--expanded` | Do not collapse long symbol lists. |

The interactive pager scrolls with arrows or `j`/`k`, searches with `/` (smart case, `n`/`N`
repeat, `Esc` clears), opens or closes the folder explorer with `m`, collapses all diff bodies
to file names plus semantic rows with `c` (press again to expand), and quits with `q` or
`Ctrl-D`. Explorer rows are colored by status: added, deleted, modified, renamed, moved.
| `--no-legend` | Hide the symbol legend in the header. |

### Analysis

| Flag | Default | Effect |
|---|---|---|
| `--lang <LIST>` | all | Comma list: `rust,python,typescript,javascript,go`. Files not in the list are shown raw. |
| `--min-confidence <0.0-1.0>` | `0.0` | Hide inferred rename/move/refactor rows below this confidence. Raw and added/removed rows are never hidden. |
| `--only <LIST>` | all | Comma list of delta kinds: `added,removed,renamed,relocated,signature,body,reformatted,reordered,blocks,refactors`. |
| `--no-renames` | off | Disable file rename/move detection (git `--no-renames`). |

### Rendering

| Flag | Default | Effect |
|---|---|---|
| `--color <auto\|always\|never>` | `auto` | `auto` = color when stdout is a TTY and `NO_COLOR` is unset. |
| `--theme <default\|github-dark\|ansi\|mono>` | `default` | Palette. `mono` is ASCII-tag output for snapshots/logs. |
| `--width <N>` | terminal or 100 | Clamp 60–200. |
| `--context <N>` | `3` | Context lines for raw/loose hunks. |
| `--sort <status\|path>` | `status` | File grouping order. |
| `--legend` | auto (TTY) | Force the legend. |

### Runtime

| Flag | Default | Effect |
|---|---|---|
| `--config <PATH>` | — | Explicit config file (exclusive; skips discovery). |
| `--no-config` | — | Ignore `semd.toml` and the user config file. |
| `--cache-dir <PATH>` | platform cache | Parse-cache root. |
| `--no-cache` | off | Disable the on-disk symbol parse cache. |
| `--jobs <N>` | rayon default | Parallelism for parsing (must be ≥ 1). |
| `--exit-code` | off | Exit 1 when any change is present. |

`--config`, `--no-config`, `completions` and `man` are global: they also work on
`semd symbols`.

### Examples

```bash
semd                                  # like git diff, but semantic
semd --staged                         # review staged changes before commit
semd main...feature                   # PR-style review (merge-base)
semd HEAD~3..HEAD -- src/             # only a subtree
semd main...feature --json | jq .summary
semd main...feature --toon | pbcopy        # compact structured input for an LLM
semd main...feature --only renamed,relocated --min-confidence 0.85
semd --theme mono --width 80 > review.txt
```

---

## 4. `semd pr` and `semd compare` (M7)

```text
semd pr [OPTIONS] <REF>
semd pr [OPTIONS] <OWNER>/<REPO>#<NUMBER>
semd pr [OPTIONS] <PR_URL>
semd pr [OPTIONS] <NUMBER>              # current repo's origin
semd compare [OPTIONS] <REPO_URL> <BASE>..<HEAD>
semd compare [OPTIONS] <REPO_URL> <BASE>...<HEAD>
```

All diff/output flags apply. Extra flags:

| Flag | Effect |
|---|---|
| `--repo <PATH>` | Cache clone location override (default hashed cache dir). |
| `--offline` | Use cache only; never touch the network. |
| `--keep` | Do not prune the cache clone after success (debug). |
| `--redact` | Omit token-bearing URLs from errors. |

Behaviour:

- PR metadata comes from the GitHub REST API; analysis runs on the two commits locally.
- Public repos work anonymously within rate limits. Private repos need `GITHUB_TOKEN`/`GH_TOKEN`
  or a logged-in `gh`.
- Fork PRs fetch the head from the fork's clone URL.
- Exit 0 on success (diff or no diff); 1 only with `--exit-code`; 2 on auth/network/API errors.
- Never writes to the target repo; the cache is `0700`.

Examples:

```bash
semd pr rust-lang/rust#123456
semd pr https://github.com/owner/repo/pull/42 --json
semd compare https://github.com/owner/repo v1.0.0...main
```

---

## 5. `semd symbols` (debug, unstable)

Dumps the extracted symbol tree for one revision. Intended for tests and troubleshooting; output
format is **not** stable. `--path` filters the tree before any blob is read, so pointing it at one
file does not pay for the rest of the repository. Only supported languages are read. Files past
`max_total_bytes` are listed with `"skipped": "total_budget"`. Symbol tables are capped per file
and in total; truncated files use `"skipped": "symbol_limit"` or `"total_symbol_budget"`.
Non-UTF-8 names are listed lossily with `"skipped": "non_utf8_path"`. Shape (M3+):

```json
{ "rev": "HEAD", "files": [ { "path": "src/auth.rs", "language": "rust", "symbols": [ ... ] } ] }
```

```bash
semd symbols HEAD --json | jq '.files[0].symbols'
semd symbols main --path src/auth.rs
```

---

## 6. Output modes

### 6.1 Semantic (default)

Header + grouped file sections + symbol rows + block moves + loose hunks + warnings.
Legend (TTY only):

```text
  +  added      −  removed     ✎  renamed      ⇄  moved
  ~  body       λ  signature   ≈  reformatted  ⤴  extracted    ⤵  inlined
```

Rows are suppressed by `--only` and `--min-confidence`; the header always reports full totals so
filters cannot hide the fact that something changed.

### 6.2 Raw

Unified diff with colors, `--context` lines, file headers showing status (`added`, `moved from
…`, `renamed from …`). Equivalent information to `git diff -M`, with our rendering. Binary files
print `Binary files a/x and b/y differ`.

### 6.3 Stat

```text
1 file changed, 2 insertions(+), 1 deletions(-)
src/lib.rs | 3 +2, -1 ++-
README.md | 1 +1, -0 +
```

### 6.4 JSON

See §7. No ANSI, no terminal-width dependence. Paths are repo-relative with `/` separators.

---

## 7. JSON schema (v1)

Top-level object. Field order is stable because it follows struct order; consumers must not rely
on it. Unknown fields must be ignored. Breaking changes bump `schema_version`.

```json
{
  "schema_version": 1,
  "base": {
    "spec": "main",
    "commit": "4f2a1c9d8e7b6a5f4e3d2c1b0a9f8e7d6c5b4a3f",
    "label": "main (merge-base)"
  },
  "head": {
    "spec": "feature",
    "commit": "9c8b7a6f5e4d3c2b1a0f9e8d7c6b5a4f3e2d1c0b",
    "label": "feature"
  },
  "summary": {
    "files_changed": 5,
    "files": { "added": 1, "deleted": 0, "modified": 3, "moved": 1, "renamed": 0 },
    "symbols": {
      "added": 2, "removed": 1, "renamed": 2, "relocated": 3,
      "signature_changed": 1, "body_changed": 4, "reformatted": 1,
      "reordered": 1
    },
    "lines_added": 212,
    "lines_removed": 67,
    "block_moves": 1
  },
  "files": [
    {
      "old": {
        "path": "src/auth.rs",
        "blob": "1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d7e8f9a0b",
        "byte_len": 4210,
        "line_count": 180
      },
      "new": {
        "path": "src/session.rs",
        "blob": "0f9e8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b3a2f1e",
        "byte_len": 4302,
        "line_count": 184
      },
      "status": { "kind": "moved", "similarity": 0.98 },
      "language": "rust",
      "analysis": { "state": "analyzed" },
      "hunks": [
        {
          "old_start": 10, "old_lines": 12,
          "new_start": 28, "new_lines": 12,
          "lines": [
            { "kind": "context", "old_lineno": 10, "new_lineno": 28, "text": "use crate::db;" }
          ]
        }
      ],
      "symbols": [
        {
          "old": 3,
          "new": 5,
          "name": { "from": "parse_jwt", "to": "parse_token" },
          "location": {
            "from_path": "src/auth.rs", "to_path": "src/session.rs",
            "from_span": { "start": 12, "end": 44 },
            "to_span": { "start": 31, "end": 63 }
          },
          "signature": null,
          "body": null,
          "visibility": null,
          "order": null,
          "reformatted": false,
          "refactor": [],
          "confidence": 1.0,
          "evidence": ["exact_body"]
        }
      ],
      "block_moves": [
        {
          "from": { "path": "src/auth.rs", "span": { "start": 80, "end": 120 } },
          "to": { "path": "src/session.rs", "span": { "start": 210, "end": 250 } },
          "lines": 41,
          "confidence": 1.0
        }
      ],
      "warnings": []
    }
  ],
  "warnings": []
}
```

Notes:

- `status.kind` ∈ `added | deleted | modified | renamed | moved | renamed_and_moved`.
- `status.similarity` is present for `renamed*`/`moved` only.
- `analysis.state` ∈ `analyzed | skipped | failed`; `skipped` carries a `reason` from
  `binary | unsupported_language | too_large | submodule | lfs_pointer | non_utf8_path`, while
  `failed` carries a `message`.
- `symbols[].old/new` are local symbol IDs within that file side (`null` for added/removed).
  IDs are stable for a given input but not meaningful across runs.
- `body.similarity` is `0.0–1.0`. `reformatted: true` means a changed raw-diff line touched the
  symbol's span (layout/comments) but no token-level semantic delta was found; context lines do
  not count.
- `confidence` is `1.0` for exact-body matches and the estimated Jaccard for fuzzy matches;
  never a fabricated "pretty" number.
- `evidence` is an array; unit variants serialize as strings (`"exact_body"`), parameterized ones
  as single-key objects (`{"fuzzy":{"similarity":0.91}}`).
- `refactor[]` entries are `{"extract":{…}}`, `{"inline":{…}}`, or `{"wrapper":{…}}` with
  `coverage`/`confidence`. Hints are advisory and always sit on the row they annotate.
- Similarity/confidence floats are rounded to 3 decimals.
- `warnings[]` entries: `{ "code": "...", "path": "...", "message": "..." }`; `path` nullable.
- `--json` is pretty; `--json-compact` is a single line. Both are UTF-8 without BOM.
- `--only` and `--min-confidence` filter the detail arrays (`files[].symbols`,
  `files[].block_moves`) in JSON exactly as they filter rows in human output. `summary` always
  reports full totals, so a filter can never make a change invisible to a machine consumer.

Stability policy: adding fields/variants is allowed in a minor release. Renaming/removing fields,
changing types, or changing semantics requires `schema_version` + 1 and a deprecation note.

---

## 8. Configuration

Implemented in M9. Discovery order:

1. `--config <PATH>` — exclusive: no other file is read.
2. `$SEMD_CONFIG` — replaces the user layer; the repo file still applies.
3. `<repo-root>/semd.toml`
4. `$XDG_CONFIG_HOME/semd/config.toml` (or `~/.config/semd/config.toml`)
5. built-in defaults

Precedence: CLI > repo > user > defaults. `--no-config` skips 2–4 and cannot be combined with
`--config`. Layers merge key by key: a repo file that sets only `theme` keeps the user file's
other keys.

```toml
# semd.toml
[analysis]
min_similarity = 0.82              # within-file fuzzy match threshold
cross_file_min_similarity = 0.85
rename_threshold = 50              # git file rename similarity (0-100)
duplicate_body_limit = 2           # identical bodies above this are ambiguous
chunk_min_lines = 4
chunk_max_lines = 64
max_file_bytes = 2_097_152
max_total_bytes = 67_108_864
max_symbols_per_file = 5_000
max_hints_per_file = 50
max_total_symbols = 200_000
max_nesting_depth = 12
max_diff_lines_per_file = 100_000
languages = ["rust", "python", "typescript", "javascript", "go"]

[render]
theme = "default"                  # default | github-dark | ansi | mono
width = "auto"                     # "auto" or a number (clamped 60-200)
context = 3
sort = "status"                    # status | path
legend = "auto"                    # "auto" | true | false
```

Unknown keys are an error (typo protection). Invalid values are a usage error (exit 2). The full
set of analysis keys is defined by `AnalysisConfig` in `ARCHITECTURE.md` §5.5; omitted keys use
the documented defaults. `[ignore]` and `[github]` are reserved for post-v1; they are rejected
today rather than silently ignored. Silently hiding changed files is dangerous in review, so
`ignore.paths` will ship with an explicit opt-in.

Environment overrides for presentation: `SEMD_THEME` (CLI `--theme` wins), `SEMD_CACHE_DIR`
(`--cache-dir` wins). Config files never contain tokens.

## 8.1 Completions and man page

```bash
semd completions bash > /tmp/semd.bash
semd completions zsh  > "${fpath[1]}/_semd"
semd completions fish > ~/.config/fish/completions/semd.fish
semd man > /usr/local/share/man/man1/semd.1
```

`cargo xtask dist` builds the release binary and writes the binary, completions, man page and
`SHA256SUMS` to `target/distrib/`.

---

## 9. Environment variables

| Variable | Effect |
|---|---|
| `NO_COLOR` | Disable color (unless `--color=always`). |
| `CLICOLOR_FORCE=1` | Force color when piped. |
| `TERM=dumb` | Mono output. |
| `SEMD_CONFIG` | Config path replacing the user layer (lower precedence than `--config`). |
| `SEMD_CACHE_DIR` | Cache root override (lower precedence than `--cache-dir`). |
| `SEMD_THEME` | Default theme override (lower precedence than `--theme`). |
| `RAYON_NUM_THREADS` | Parsing threads when `--jobs` is absent. |
| `GITHUB_TOKEN`, `GH_TOKEN` | GitHub API auth. |

Variables marked M9+ are not read yet.

---

## 10. Exit codes and errors

| Code | Meaning |
|---|---|
| 0 | Success |
| 1 | Changes found and `--exit-code` was passed |
| 2 | Usage/config/repository/network error |

- Errors go to stderr as `semd: error: <message>`; unknown flags print a clap usage hint.
- A single file failing analysis is a warning, not an error; the exit code stays 0.
- Broken pipe (`| head`) exits 0 silently, matching standard CLI behavior.

---

## 11. Compatibility promises

- `semd` binary name, subcommand names, and documented flags: stable.
- Human output: **not** stable; parse JSON instead.
- JSON: additive within `schema_version = 1`.
- Config keys: additive; unknown keys error (so add keys in minor releases with defaults).
- `semd symbols` output: explicitly unstable.

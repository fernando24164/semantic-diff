---
name: folder-map
description: Build an interactive HTML map where every folder is a box and each file carries the semantic changes semd found — use when the user asks for a visual/HTML diff map, folder boxes, repo change map, or review dashboard.
license: MIT
---

# Folder map report

Turn a `semd` diff into one self-contained HTML file: a responsive map of folder boxes, each
holding its changed files, with symbol renames/moves/body edits, block moves, warnings and
confidence available on click.

The canonical copy lives at `.agents/skills/folder-map/` (the shared Agent Skills location).
`.claude/skills/folder-map` and `.opencode/skills/folder-map` are symlinks to it, so Claude Code
and OpenCode discover the same skill natively — edit only the canonical copy. The renderer is
`scripts/folder-map.py` (Python 3, standard library only, no network).

## Workflow

1. **Pick the revision.** Use what the user asked for. Default to `main...HEAD` when `main`
   exists (PR-style merge-base); otherwise `HEAD` (working tree vs HEAD). If the user named
   folders, pass them as git pathspecs after `--`.
2. **Make sure `semd` runs.** Prefer `semd` on `PATH`; otherwise
   `cargo run -q -p semd-cli --`.
3. **Capture the JSON.** From the repository root:

   ```bash
   semd main...HEAD --json --no-pager > "${TMPDIR:-/tmp}/semd-map.json"
   # narrower scope: semd main...HEAD -- src/ crates/ --json --no-pager > ...
   ```

   If semd exits non-zero, show its stderr and fix the revision — never hand-write or guess JSON.
4. **Render.** Run the script from this skill's directory (the one holding this `SKILL.md`), or
   use its absolute path:

   ```bash
   python3 scripts/folder-map.py "${TMPDIR:-/tmp}/semd-map.json" -o folder-map.html
   ```

   `-` reads JSON from stdin. `--self-test` checks the renderer without touching a real diff.
5. **Report back.** Give the output path, the revision range, and the summary counts printed by
   the script. Do not commit the HTML unless the user asks.

## Rules

- Empty diff: say "no changes"; do not produce an empty report silently.
- One file per run; the HTML embeds the JSON, so it opens offline and needs no server.
- Never invent symbol data. If a file is skipped (`binary`, `unsupported_language`, `too_large`,
  …), the map shows the reason from `analysis`.
- The JSON schema is `schema_version: 1`; unknown fields are ignored, so additive semd changes
  keep working.

## What the report shows

- A header with base/head labels and totals.
- One box per folder (nested), sized by content: files, `+`/`−` lines, symbol count.
- Status-colored file rows: click to expand symbol deltas, refactor hints, block moves and
  warnings.
- Click `Review ⧉` for a static three-column review (before · changes · after). Code spans are
  painted by change kind (left bar + margin glyph + word in the middle column), with subtle
  syntax tint and word-level highlighting on paired changed lines. Lines missing from the JSON
  hunks appear as `⋮ n unchanged lines omitted` gaps — never invented code. Inferred matches
  (confidence < 100%) are hatched and labelled; refactor hints are badge-only.
- Hover or focus a symbol under Changes to preview its spans on both sides; click or `Enter`
  pins it (and expands its signature/evidence detail), `↑`/`↓` move between entries, `←`/`→`
  move between files in map order, `Esc` closes and returns focus. Cross-file moves link to the
  other file's review (with a ghost row in the source file). On narrow screens the columns stack.
- Filter by text, status, or "hide unanalyzed"; expand/collapse all folders; `/` focuses search.

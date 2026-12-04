# Post-v1 backlog

Issues for work after v0.1, ordered by expected value. This file is the tracker until the
repository has a remote issue tracker; each section is one issue-sized unit with a goal and a
definition of done. Do not start these before v0.1 ships.

## 1. `--precise` type-aware mode

**Goal:** use rust-analyzer (or a compiler's reference data) for call graphs, reference counts
and true moves instead of heuristics.

**Done when:** `--precise` produces the same JSON contract, is opt-in, degrades to the current
mode when the analyzer is unavailable, and has a benchmark showing the cost.

## 2. Copy detection

**Goal:** opt-in detection of duplicated functions/files (`--copies`), kept off by default to
avoid noisy pairings.

**Done when:** ambiguity guards match the rename path, JSON carries similarity/evidence, and a
negative fixture with boilerplate produces no copies.

## 3. `semd log` / `--since` symbol churn

**Goal:** aggregate symbol changes over a commit range, with per-symbol churn (edits, moves,
renames) and a deterministic table/JSON output.

**Done when:** it reuses the existing `ChangeSet` per commit, bounds history traversal, and
documents exit codes and filters.

## 4. Markdown renderer and SARIF

**Goal:** render a PR-comment Markdown summary and a SARIF report for CI.

**Done when:** Markdown is stable enough for bots (snapshot-tested), SARIF validates against the
schema, and both respect `--only`/`--min-confidence`.

## 5. Syntax highlighting in side-by-side

**Goal:** per-language highlighting in changed bodies without breaking width math.

**Done when:** highlighting is theme-aware, measured with `unicode-width`, and can be disabled
for mono/snapshot output.

## 6. Watch mode and TUI

**Goal:** `semd tui` and a watch mode that re-renders on file changes.

**Done when:** it never executes repository code, handles a missing working tree, and shares the
pager's key bindings.

## 7. `semd explain <symbol>`

**Goal:** show the history of one symbol across commits (renames, moves, body edits).

**Done when:** matching is bounded and deterministic, and ambiguous histories are labelled.

## 8. Semantic merge-conflict explanation

**Goal:** explain why two sides conflict in semantic terms (same symbol edited/renamed/moved).

**Done when:** it works from the three git stages and never mutates the index or worktree.

## 9. More languages

**Goal:** Java, C#, C/C++, Ruby, PHP, Kotlin and Swift, following the extension recipe in
`ARCHITECTURE.md` §15 (query + registry + qualification + fixtures, no analyzer changes).

**Done when:** each language has rename and cross-file-move fixtures plus one construct-specific
fixture, and the support table/docs are updated.

## 10. Windows console polish

**Goal:** enable VT processing, correct width detection and pager behaviour in Windows
terminals.

**Done when:** CI smoke-tests a Windows release artifact and the roadmap lists the verified
terminal hosts.

## Deferred config

- `[ignore] paths` with an explicit `--filter-ignored` opt-in (never hide changed files by
  default).
- `[github]` section once M7 lands.

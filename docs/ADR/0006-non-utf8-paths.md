# ADR-0006: Skip analysis for non-UTF-8 paths

- Status: accepted
- Date: 2026-11-24

## Context

Git paths are byte strings. On Unix they need not be valid UTF-8. `semd` stores paths as
`RepoPath(String)` and reads worktree files by joining that string onto the worktree root.
Lossy-decoding a non-UTF-8 name changes the bytes, so the resulting path usually does not exist.
The old behavior could silently drop the file during a tree walk or report a still-existing
symbol as removed, with no warning.

## Decision

- Keep a lossy-decoded `RepoPath` only for display and warning context.
- For diff ingestion, mark the file `Skipped(NonUtf8Path)` with a `non_utf8` warning. Do not
  build file refs, read content, or parse symbols through the mangled name.
- For `semd symbols`, walk raw entry-name bytes and list the file with
  `"skipped": "non_utf8_path"` instead of omitting it.
- Source content keeps its existing lossy UTF-8 behavior with a warning.

## Consequences

- JSON schema version stays `1`: this adds an `AnalysisState::Skipped` reason variant, which
  consumers already must tolerate under ADR-0004.
- Human and JSON output identify the file approximately, but never claim a semantic result for
  a path that cannot be addressed reliably.
- Raw hunks are unavailable for these skipped path entries; the explicit skip reason replaces
  the previous silent wrong answer.

# ADR-0004: Stable JSON contract, unstable human output

- Status: accepted
- Date: 2026-11-18

## Context

`semd` targets two audiences: humans reading a terminal and agents/CI consuming structured data.
Human-friendly output evolves constantly (colors, grouping, layout); machine consumers need
stability, or every UI tweak breaks integrations.

## Decision

- Human output is **not** a compatibility surface. It may change in any minor release.
- JSON is the contract, documented in `docs/CLI.md` §7 and versioned by top-level
  `schema_version` (currently `1`).
- Within a schema version: additive changes only (new optional fields, new enum variants that
  consumers must tolerate). Removals, renames, type changes, or semantic changes bump the version.
- Field names are `snake_case`; paths are repo-relative UTF-8 with `/`; confidence floats are
  `0.0–1.0` rounded to 3 decimals.
- Every semantic claim carries `evidence` and, where applicable, `confidence`. There is no
  "trust me" field.
- `semd symbols` output is explicitly unstable (debugging aid) and lives outside the schema
  promise.
- `--json` is pretty-printed, `--json-compact` is one line; both contain identical data and no
  ANSI. JSON output never depends on terminal width, theme, or `NO_COLOR`. `--only` and
  `--min-confidence` filter detail arrays, but `summary` always reports full totals.

## Consequences

- CLI/render changes are cheap; integrations remain safe.
- Adding data requires no coordination, but consumers must ignore unknown fields and unknown enum
  variants (documented requirement).
- A breaking change is a deliberate, documented event with a migration note, not an accident.
- Tests assert a **subset** of `facts.json`, which keeps fixtures compatible with additive fields
  while still failing when the claimed behavior changes.
- Snapshots are only for human output; never use a full JSON snapshot as the semantic test.

## Revisit triggers

- A second consumer (editor plugin, PR bot) depends on details that are still unstable.
- We need to expose data that cannot be added without changing existing semantics (e.g. symbol
  IDs becoming globally meaningful) — that is a `schema_version = 2` discussion.

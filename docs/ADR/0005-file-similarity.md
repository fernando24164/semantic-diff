# ADR-0005: Reported file similarity is estimated, not libgit2's number

- Status: accepted
- Date: 2026-11-18
- Deciders: M2 implementation

## Context

`docs/ARCHITECTURE.md` §6.1 says file similarity "comes from libgit2 as
0–100, stored as 0.0–1.0". The `git2` 0.20 bindings do not expose
`git_diff_delta.similarity` (the accessor exists upstream but is commented
out: "TODO: expose when diffs are more exposed"). We cannot read the
number without `unsafe` (forbidden) or shelling out to `git` (forbidden in
the analysis path by ADR-0001).

## Decision

- Pairing and the `rename_threshold` gate still use libgit2's internal
  metric via `find_similar`: behavior matches `git diff -M`.
- The *reported* `FileStatus` similarity is our own estimate, computed in
  `semd-git`:
  - identical blob ids → exactly `1.0`;
  - otherwise line-Dice `2·kept / (old_lines + new_lines)` from the hunk
    stats (identical content ⇒ no hunks ⇒ `1.0` by construction);
  - without decoded text (binary/too-large) → byte-size Dice under the
    same identical-blob shortcut.
- All estimates are rounded to 3 decimals, deterministic, and total on
  equal inputs.

## Consequences

- `moved · 98% similar` rows report our estimate; exact renames always say
  exactly `1.0`. The acceptance gate (`similarity > 0.9` on a move) holds.
- Threshold semantics are libgit2's; only the displayed number is ours.
  This is documented on the estimator functions in `tree_diff.rs`.

## Revisit triggers

- `git2` exposes `DiffDelta::similarity` (or we vendor a patch): switch
  the reporter to the native number and keep the estimator as fallback.
- A renderer needs similarity guarantees (e.g. `--min-confidence` on
  files in M5): re-evaluate estimator error bounds then.

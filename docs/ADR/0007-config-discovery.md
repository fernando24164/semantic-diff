# ADR-0007: Config discovery, merge and error policy

- Status: accepted
- Date: 2026-12-04

## Context

`docs/CLI.md` §8 described a config file from M1 onward, but the binary only used built-in
defaults. M9 implements discovery and merge. The main choices are how layers combine, how a
half-specified file behaves, and what to do with keys that belong to a feature (GitHub mode,
ignore globs) that v0.1 does not ship.

## Decision

- Layers: built-in defaults < user config < repo `semd.toml`. `--config PATH` is exclusive:
  when given, no other file is read. `SEMD_CONFIG` replaces the user layer; the repo file still
  overrides it. `--no-config` skips every file and conflicts with `--config`.
- Merge TOML tables key by key before deserializing. A repo file that sets one key keeps the
  user file's other keys; `AnalysisConfig` uses `#[serde(default)]` so omitted fields keep the
  documented defaults.
- Unknown keys are errors (`deny_unknown_fields`) and invalid values fail `validate()`. Both are
  usage errors (exit 2) naming the file or key. A typo must never silently do nothing.
- Only `[analysis]` and `[render]` exist in v0.1. `[ignore]` and `[github]` are rejected rather
  than accepted-and-ignored; they will ship with the feature that consumes them.
- CLI flags always win over config. `SEMD_THEME` sits between CLI and config; `--cache-dir` wins
  over `SEMD_CACHE_DIR`.
- Config files cannot execute anything, set paths outside the repo, or contain credentials.

## Consequences

- A repo can commit shared analysis/render defaults without touching developer machines.
- The precedence and error policy are testable in one module (`semd-cli/src/config_load.rs`) and
  covered by CLI integration tests for repo, user, explicit, env and no-config paths.
- Adding `[ignore]`/`[github]` later is additive and must update this ADR and `CLI.md`; v0.1 users
  get a clear error instead of a key that quietly does nothing.

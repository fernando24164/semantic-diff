//! Exit codes (`docs/CLI.md` §10).

/// Success (diff or no diff).
pub const SUCCESS: i32 = 0;
/// Changes found and `--exit-code` was passed.
pub const CHANGES: i32 = 1;
/// Usage, config, repository, network or setup error.
pub const ERROR: i32 = 2;

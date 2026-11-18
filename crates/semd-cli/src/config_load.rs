//! Config loading. M1: built-in defaults only.
//!
//! File discovery (`<repo>/semd.toml`, `$XDG_CONFIG_HOME/semd/config.toml`)
//! and `--config`/`--no-config` arrive with M9. Centralizing defaults here
//! keeps that change to one module.

use semd_core::AnalysisConfig;

/// Load the effective analysis config: CLI overrides applied onto defaults.
/// (M1 has no config file yet, so this is just validated defaults.)
pub fn load() -> Result<AnalysisConfig, String> {
    let config = AnalysisConfig::default();
    config.validate().map_err(|e| e.to_string())?;
    Ok(config)
}

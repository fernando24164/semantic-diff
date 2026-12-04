//! Config discovery and merge (`docs/CLI.md` §8).
//!
//! Layers, lowest to highest: built-in defaults, user config, repo config,
//! `--config`. `--config` is exclusive (no discovery); `--no-config` skips
//! every file. `SEMD_CONFIG` replaces the user layer.
//!
//! Unknown keys are errors so a typo cannot silently do nothing.

use std::path::{Path, PathBuf};

use semd_core::AnalysisConfig;
use semd_render::{SortOrder, Theme};
use serde::Deserialize;

/// CLI flags that select config files.
#[derive(Debug, Default, clap::Args)]
pub struct ConfigArgs {
    /// Explicit config file (exclusive; merged with CLI flags).
    #[arg(long, global = true)]
    pub config: Option<PathBuf>,
    /// Ignore `semd.toml` and the user config file.
    #[arg(long, global = true)]
    pub no_config: bool,
}

/// Effective config after discovery and merge.
pub struct Loaded {
    /// Analysis limits and thresholds.
    pub analysis: AnalysisConfig,
    /// Render defaults from `[render]`; CLI flags still win.
    pub render: RenderDefaults,
}

/// `[render]` values that a config file can supply.
#[derive(Debug, Default, Clone, Copy)]
pub struct RenderDefaults {
    /// Palette, when configured.
    pub theme: Option<Theme>,
    /// Fixed width, when configured; `None` means auto.
    pub width: Option<usize>,
    /// Context lines, when configured.
    pub context: Option<u32>,
    /// Grouping order, when configured.
    pub sort: Option<SortOrder>,
    /// `Some(true)` forces the legend, `Some(false)` hides it, `None` is TTY auto.
    pub legend: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileConfig {
    analysis: Option<AnalysisConfig>,
    render: Option<FileRender>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileRender {
    theme: Option<String>,
    width: Option<WidthValue>,
    context: Option<u32>,
    sort: Option<String>,
    legend: Option<LegendValue>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum WidthValue {
    Auto(String),
    Number(usize),
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum LegendValue {
    Auto(String),
    Fixed(bool),
}

/// Load and merge config for `cwd`.
pub fn load(opts: &ConfigArgs, cwd: &Path) -> Result<Loaded, String> {
    if opts.config.is_some() && opts.no_config {
        return Err("cannot combine --config with --no-config".into());
    }

    let mut table = toml::Table::new();
    if let Some(path) = &opts.config {
        merge_file(&mut table, path)?;
    } else if !opts.no_config {
        if let Some(path) = std::env::var_os("SEMD_CONFIG") {
            merge_file(&mut table, Path::new(&path))?;
        } else if let Some(path) = user_config_path() {
            if path.is_file() {
                merge_file(&mut table, &path)?;
            }
        }
        if let Some(root) = repo_root(cwd) {
            let path = root.join("semd.toml");
            if path.is_file() {
                merge_file(&mut table, &path)?;
            }
        }
    }

    let file = toml::Value::Table(table)
        .try_into::<FileConfig>()
        .map_err(|e| format!("invalid config: {e}"))?;
    let analysis = file.analysis.unwrap_or_default();
    analysis.validate().map_err(|e| e.to_string())?;
    let render = match file.render {
        Some(render) => render_defaults(render)?,
        None => RenderDefaults::default(),
    };
    Ok(Loaded { analysis, render })
}

fn merge_file(into: &mut toml::Table, path: &Path) -> Result<(), String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read config {}: {e}", path.display()))?;
    let layer = toml::from_str::<toml::Table>(&text)
        .map_err(|e| format!("invalid config {}: {e}", path.display()))?;
    merge_tables(into, layer);
    Ok(())
}

/// Recursively overlay `overlay` on `base`; tables merge key by key.
fn merge_tables(base: &mut toml::Table, overlay: toml::Table) {
    for (key, value) in overlay {
        match (base.get_mut(&key), value) {
            (Some(toml::Value::Table(base)), toml::Value::Table(overlay)) => {
                merge_tables(base, overlay);
            }
            (_, value) => {
                base.insert(key, value);
            }
        }
    }
}

fn repo_root(cwd: &Path) -> Option<PathBuf> {
    semd_git::Repo::discover(cwd)
        .ok()
        .and_then(|repo| repo.workdir().map(Path::to_path_buf))
}

fn user_config_path() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .map(|root| root.join("semd").join("config.toml"))
}

/// Parse a theme name shared by `[render] theme` and `SEMD_THEME`.
pub fn parse_theme(value: &str) -> Result<Theme, String> {
    match value {
        "default" => Ok(Theme::Default),
        "github-dark" => Ok(Theme::GithubDark),
        "ansi" => Ok(Theme::Ansi),
        "mono" => Ok(Theme::Mono),
        other => Err(format!(
            "invalid theme {other:?} (expected default, github-dark, ansi, mono)"
        )),
    }
}

/// Parse a sort order shared by `[render] sort`.
pub fn parse_sort(value: &str) -> Result<SortOrder, String> {
    match value {
        "status" => Ok(SortOrder::Status),
        "path" => Ok(SortOrder::Path),
        other => Err(format!(
            "invalid sort order {other:?} (expected status or path)"
        )),
    }
}

fn render_defaults(file: FileRender) -> Result<RenderDefaults, String> {
    let theme = match file.theme.as_deref() {
        None => None,
        Some(value) => Some(parse_theme(value).map_err(|e| format!("invalid config: {e}"))?),
    };
    let width = match file.width {
        None => None,
        Some(WidthValue::Auto(value)) if value == "auto" => None,
        Some(WidthValue::Auto(value)) => {
            return Err(format!(
                "invalid config: render.width {value:?} (expected \"auto\" or a number)"
            ))
        }
        Some(WidthValue::Number(value)) => Some(value),
    };
    let sort = match file.sort.as_deref() {
        None => None,
        Some(value) => Some(parse_sort(value).map_err(|e| format!("invalid config: {e}"))?),
    };
    let legend = match file.legend {
        None => None,
        Some(LegendValue::Auto(value)) if value == "auto" => None,
        Some(LegendValue::Auto(value)) => {
            return Err(format!(
                "invalid config: render.legend {value:?} (expected \"auto\" or a boolean)"
            ))
        }
        Some(LegendValue::Fixed(value)) => Some(value),
    };
    Ok(RenderDefaults {
        theme,
        width,
        context: file.context,
        sort,
        legend,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load_text(text: &str) -> Result<Loaded, String> {
        let file = toml::from_str::<toml::Table>(text)
            .map_err(|e| e.to_string())?
            .try_into::<FileConfig>()
            .map_err(|e| e.to_string())?;
        let analysis = file.analysis.unwrap_or_default();
        analysis.validate().map_err(|e| e.to_string())?;
        let render = match file.render {
            Some(render) => render_defaults(render)?,
            None => RenderDefaults::default(),
        };
        Ok(Loaded { analysis, render })
    }

    #[test]
    fn partial_analysis_keeps_other_defaults() {
        let loaded = load_text("[analysis]\nrename_threshold = 80\n").unwrap();
        assert_eq!(loaded.analysis.rename_threshold, 80);
        assert_eq!(
            loaded.analysis.min_similarity,
            AnalysisConfig::default().min_similarity
        );
    }

    #[test]
    fn render_values_parse() {
        let loaded = load_text(
            "[render]\ntheme = \"mono\"\nwidth = \"auto\"\ncontext = 5\nsort = \"path\"\nlegend = true\n",
        )
        .unwrap();
        assert_eq!(loaded.render.theme, Some(Theme::Mono));
        assert_eq!(loaded.render.width, None);
        assert_eq!(loaded.render.context, Some(5));
        assert_eq!(loaded.render.sort, Some(SortOrder::Path));
        assert_eq!(loaded.render.legend, Some(true));
    }

    #[test]
    fn unknown_keys_are_errors() {
        assert!(load_text("[analysis]\nmin_similarty = 0.9\n").is_err());
        assert!(load_text("[render]\ntheme = \"mono\"\ncolour = true\n").is_err());
        assert!(load_text("[typo]\nx = 1\n").is_err());
    }

    #[test]
    fn invalid_values_are_errors() {
        assert!(load_text("[analysis]\nmin_similarity = 2.0\n").is_err());
        assert!(load_text("[render]\ntheme = \"solarized\"\n").is_err());
        assert!(load_text("[render]\nwidth = \"wide\"\n").is_err());
        assert!(load_text("[render]\nlegend = \"sometimes\"\n").is_err());
    }

    #[test]
    fn later_layers_override_only_their_keys() {
        let mut table = toml::from_str::<toml::Table>(
            "[analysis]\nmin_similarity = 0.5\nrename_threshold = 80\n",
        )
        .unwrap();
        merge_tables(
            &mut table,
            toml::from_str::<toml::Table>("[analysis]\nrename_threshold = 70\n").unwrap(),
        );
        let file = toml::Value::Table(table).try_into::<FileConfig>().unwrap();
        let analysis = file.analysis.unwrap();
        assert_eq!(analysis.min_similarity, 0.5);
        assert_eq!(analysis.rename_threshold, 70);
    }
}

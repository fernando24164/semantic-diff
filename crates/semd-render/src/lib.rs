//! `semd-render`: terminal and JSON output. Renderers receive only a
//! [`ChangeSet`](semd_core::ChangeSet), [`RenderOptions`] and a writer;
//! they never touch git or the filesystem.
//!
//! M1 implements `raw`, `stat` and `json`. `semantic`, side-by-side and
//! word-level highlighting arrive in M4/M5.

#![forbid(unsafe_code)]

pub mod json;
pub mod layout;
pub mod raw;
pub mod stat;
pub mod theme;

mod semantic;
mod side_by_side;
mod word_diff;

use semd_core::ChangeSet;

pub use theme::{ColorChoice, Theme};

/// Which renderer to use. `Semantic` is accepted by the CLI parser but
/// rejected at render time until M4.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderMode {
    Raw,
    Stat,
    Json,
    JsonCompact,
    Semantic,
}

/// Everything a renderer needs to know about presentation.
#[derive(Debug, Clone)]
pub struct RenderOptions {
    pub mode: RenderMode,
    pub theme: Theme,
    /// Whether ANSI escapes may be emitted. The CLI computes this from
    /// `--color`, `NO_COLOR`, `TERM` and TTY detection.
    pub color_enabled: bool,
    /// Clamped to 60–200 (see [`layout::clamp_width`]).
    pub width: usize,
    /// Context lines shown around raw hunk changes.
    pub context: usize,
}

/// Render errors: only I/O/serialization can fail. Unimplemented modes are
/// a usage error surfaced by the CLI as exit 2.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("semantic mode is not implemented until M4; use --raw, --stat or --json")]
    SemanticNotImplemented,
    #[error("side-by-side view is not implemented until M5")]
    SideBySideNotImplemented,
    #[error("i/o error while rendering: {0}")]
    Io(#[from] std::io::Error),
    #[error("json serialization failed: {0}")]
    Json(#[from] serde_json::Error),
}

/// Render `cs` to `out` (no trailing pager, no colors unless enabled).
pub fn render(
    cs: &ChangeSet,
    opts: &RenderOptions,
    out: &mut dyn std::io::Write,
) -> Result<(), RenderError> {
    match opts.mode {
        RenderMode::Raw => raw::render_raw(cs, opts, out),
        RenderMode::Stat => stat::render_stat(cs, opts, out),
        RenderMode::Json => {
            let text = json::to_json_pretty(cs)?;
            writeln!(out, "{text}")?;
            Ok(())
        }
        RenderMode::JsonCompact => {
            let text = json::to_json_compact(cs)?;
            writeln!(out, "{text}")?;
            Ok(())
        }
        RenderMode::Semantic => Err(RenderError::SemanticNotImplemented),
    }
}

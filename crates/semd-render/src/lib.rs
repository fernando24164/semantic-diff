//! `semd-render`: terminal and JSON output. Renderers receive only a
//! [`ChangeSet`](semd_core::ChangeSet), [`RenderOptions`] and a writer;
//! they never touch git or the filesystem.
//!
//! `raw`, `stat`, `json` and `semantic` are implemented; `--side-by-side`
//! and word-level highlights are M5 features of the semantic/raw views.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod filter;
pub mod json;
pub mod layout;
pub mod raw;
pub mod semantic;
mod side;
pub mod stat;
pub mod theme;
pub mod toon;

use semd_core::ChangeSet;

pub use filter::DeltaKinds;
pub use theme::{ColorChoice, Theme};

/// Which renderer to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderMode {
    /// Unified raw diff.
    Raw,
    /// Per-file summary table.
    Stat,
    /// Pretty-printed JSON document.
    Json,
    /// Single-line JSON document.
    JsonCompact,
    /// TOON document for LLM prompts.
    Toon,
    /// Semantic file/symbol view (default).
    Semantic,
}

/// File grouping order (`--sort`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortOrder {
    /// Group by status, then path.
    Status,
    /// Sort by head-side path.
    Path,
}

/// Everything a renderer needs to know about presentation.
#[derive(Debug, Clone)]
pub struct RenderOptions {
    /// Renderer to run.
    pub mode: RenderMode,
    /// Palette (ignored by JSON/stat/Toon).
    pub theme: Theme,
    /// Whether ANSI escapes may be emitted. The CLI computes this from
    /// `--color`, `NO_COLOR`, `TERM` and TTY detection.
    pub color_enabled: bool,
    /// Clamped to 60–200 (see [`layout::clamp_width`]).
    pub width: usize,
    /// Two-column bodies/hunks (`--side-by-side`).
    pub side_by_side: bool,
    /// Hide changed bodies and loose hunks; keep file headers and semantic
    /// rows (pager `c`).
    pub summary_only: bool,
    /// Show the symbol legend (TTY only unless `--legend`).
    pub legend: bool,
    /// Do not collapse long symbol lists (`--expanded`).
    pub expanded: bool,
    /// File grouping order.
    pub sort: SortOrder,
    /// Detail kinds kept by `--only`; filters apply to semantic and JSON.
    pub only: DeltaKinds,
    /// Hide inferred rows below this confidence (`--min-confidence`).
    pub min_confidence: f32,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            mode: RenderMode::Semantic,
            theme: Theme::Default,
            color_enabled: false,
            width: 80,
            side_by_side: false,
            summary_only: false,
            legend: false,
            expanded: false,
            sort: SortOrder::Status,
            only: DeltaKinds::all(),
            min_confidence: 0.0,
        }
    }
}

/// Render errors: only I/O/serialization can fail.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    /// Writing to the output sink failed.
    #[error("i/o error while rendering: {0}")]
    Io(#[from] std::io::Error),
    /// JSON serialization failed.
    #[error("json serialization failed: {0}")]
    Json(#[from] serde_json::Error),
    /// TOON serialization failed.
    #[error("toon serialization failed: {0}")]
    Toon(String),
}

/// Render `cs` to `out` (no trailing pager, no colors unless enabled).
pub fn render(
    cs: &ChangeSet,
    opts: &RenderOptions,
    out: &mut dyn std::io::Write,
) -> Result<(), RenderError> {
    let filtered = matches!(
        opts.mode,
        RenderMode::Semantic | RenderMode::Json | RenderMode::JsonCompact | RenderMode::Toon
    ) && (opts.only != DeltaKinds::all() || opts.min_confidence > 0.0);
    if filtered {
        let mut view = cs.clone();
        filter::apply(&mut view, opts.only, opts.min_confidence);
        render_impl(&view, opts, out)
    } else {
        render_impl(cs, opts, out)
    }
}

fn render_impl(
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
        RenderMode::Toon => {
            let text = toon::to_toon(cs)?;
            writeln!(out, "{text}")?;
            Ok(())
        }
        RenderMode::Semantic => semantic::render_semantic(cs, opts, out),
    }
}

//! CLI surface for M1–M5 (`docs/CLI.md` §§1–3, §5 subset).
//!
//! Implemented now: `semd [REVSPEC]`, `semd diff`, `--staged`,
//! `--from/--to`, `--raw/--stat/--json`, `--theme/--color/--width`,
//! `--context`, `--no-renames`, `--exit-code`, `--side-by-side`/`--no-side-by-side`,
//! `--sort`, `--only`, `--min-confidence`, `--expanded`, `--legend`,
//! `--jobs`, `--no-cache`, `--no-pager`, `semd symbols` (debug, unstable
//! output).
//! Deferred: `pr`, `compare`, `completions` (stubs that fail cleanly with
//! exit 2), config-file flags (M9).

use clap::{Args, Parser, Subcommand, ValueEnum};

/// Semantic git diff for humans and coding agents.
#[derive(Debug, Parser)]
#[command(name = "semd", version, about = "semantic git diff")]
pub struct Cli {
    /// Explicit diff subcommand. When omitted, the top-level diff options apply.
    #[command(subcommand)]
    pub command: Option<Command>,

    /// Diff options for `semd [REVSPEC] [-- paths]`.
    #[command(flatten)]
    pub diff: DiffArgs,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Show the diff (explicit form of the default command).
    Diff(DiffArgs),
    /// Show a GitHub PR (not implemented until M7).
    Pr(StubRefArg),
    /// Compare a remote repository range (not implemented until M7).
    Compare(StubCompareArg),
    /// Dump the extracted symbol tree for one revision (unstable output).
    Symbols(SymbolsArgs),
    /// Generate shell completions (not implemented until M9).
    Completions(StubCompletionsArg),
}

#[derive(Debug, Args)]
pub struct StubRefArg {
    /// PR reference, e.g. `owner/repo#123`.
    pub reference: Option<String>,
}

#[derive(Debug, Args)]
pub struct StubCompareArg {
    pub repo_url: Option<String>,
    pub range: Option<String>,
}

#[derive(Debug, Args)]
pub struct SymbolsArgs {
    /// Revision to inspect (default: `HEAD`). Must resolve to a commit.
    pub revspec: Option<String>,
    /// Machine-readable dump (unstable format).
    #[arg(long)]
    pub json: bool,
    /// Only include this path (file or directory prefix).
    #[arg(long)]
    pub path: Option<String>,
}

#[derive(Debug, Args)]
pub struct StubCompletionsArg {
    pub shell: Option<String>,
}

/// Options for the diff command.
#[derive(Debug, Args)]
pub struct DiffArgs {
    /// Revision spec: `<rev>`, `<a>..<b>` or `<a>...<b>`.
    /// Defaults to working tree (plus index and untracked files) vs `HEAD`.
    pub revspec: Option<String>,

    /// Diff base (requires `--to`).
    #[arg(long)]
    pub from: Option<String>,
    /// Diff head (requires `--from`).
    #[arg(long)]
    pub to: Option<String>,

    /// Diff index vs `HEAD` (cannot combine with revspec or `--from/--to`).
    #[arg(long)]
    pub staged: bool,

    /// Restrict to tracked files (default includes untracked files).
    #[arg(long)]
    pub no_untracked: bool,

    /// Select the renderer. Default: `semantic`.
    #[arg(long, value_enum)]
    pub mode: Option<ModeArg>,
    /// Shorthand for `--mode raw`.
    #[arg(long)]
    pub raw: bool,
    /// Shorthand for `--mode stat`.
    #[arg(long)]
    pub stat: bool,
    /// Shorthand for `--mode json` (pretty-printed).
    #[arg(long)]
    pub json: bool,
    /// Compact single-line JSON (implies `--mode json`).
    #[arg(long)]
    pub json_compact: bool,
    /// Token-Oriented Object Notation for LLM prompts (implies `--mode toon`).
    #[arg(long)]
    pub toon: bool,

    /// Two-column body/hunk view: past on the left, present on the right
    /// (default; kept for compatibility).
    #[arg(long)]
    pub side_by_side: bool,
    /// Write output directly instead of opening the interactive pager.
    #[arg(long)]
    pub no_pager: bool,
    /// Show changed hunks as unified one-column output instead of two columns.
    #[arg(long)]
    pub no_side_by_side: bool,
    /// Do not collapse long symbol lists.
    #[arg(long)]
    pub expanded: bool,
    /// Hide the symbol legend in the header.
    #[arg(long)]
    pub no_legend: bool,
    /// Force the symbol legend even when stdout is not a TTY.
    #[arg(long)]
    pub legend: bool,

    /// Comma list of delta kinds to show:
    /// `added,removed,renamed,relocated,signature,body,reformatted,reordered,blocks,refactors`.
    #[arg(long)]
    pub only: Option<String>,
    /// Hide inferred rows below this confidence (added/removed are kept).
    #[arg(long, default_value_t = 0.0)]
    pub min_confidence: f32,

    /// File grouping order.
    #[arg(long, value_enum, default_value_t = SortArg::Status)]
    pub sort: SortArg,

    /// Output palette.
    #[arg(long, value_enum)]
    pub theme: Option<ThemeArg>,
    /// When to emit ANSI color.
    #[arg(long, value_enum)]
    pub color: Option<ColorArg>,
    /// Output width (60–200). Defaults to the terminal width, else 100.
    #[arg(long)]
    pub width: Option<usize>,
    /// Context lines around raw hunk changes.
    #[arg(long, default_value_t = 3)]
    pub context: u32,

    /// Disable file rename/move detection (`git --no-renames`).
    #[arg(long)]
    pub no_renames: bool,

    /// Comma-separated languages to analyze (`rust,python,typescript,javascript,go`).
    /// Files in other languages are shown raw.
    #[arg(long)]
    pub lang: Option<String>,

    /// Parsing threads (default: rayon's, honoring RAYON_NUM_THREADS).
    #[arg(long)]
    pub jobs: Option<usize>,

    /// Disable the on-disk symbol parse cache.
    #[arg(long)]
    pub no_cache: bool,

    /// Exit 1 when any change is present.
    #[arg(long)]
    pub exit_code: bool,

    /// Path filters (git pathspec rules).
    #[arg(last = true)]
    pub paths: Vec<String>,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, ValueEnum)]
pub enum ModeArg {
    Raw,
    Stat,
    Json,
    Toon,
    Semantic,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, ValueEnum)]
pub enum ThemeArg {
    Default,
    #[value(name = "github-dark")]
    GithubDark,
    Ansi,
    Mono,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, ValueEnum)]
pub enum ColorArg {
    Auto,
    Always,
    Never,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, ValueEnum)]
pub enum SortArg {
    Status,
    Path,
}

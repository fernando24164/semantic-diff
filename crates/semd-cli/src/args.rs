//! CLI surface for M1–M3 (`docs/CLI.md` §§1–3, §5 subset).
//!
//! Implemented now: `semd [REVSPEC]`, `semd diff`, `--staged`,
//! `--from/--to`, `--raw/--stat/--json`, `--theme/--color/--width`,
//! `--context`, `--no-renames`, `--exit-code`, `-q/-v`, `semd symbols`
//! (debug, unstable output). Deferred: `pr`, `compare`, `completions`
//! (stubs that fail cleanly with exit 2), config-file flags (M9),
//! `--jobs`, `--no-cache`, filters (M4/M5).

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

    /// Include untracked files (default on).
    #[arg(long)]
    pub untracked: bool,
    /// Restrict to tracked files.
    #[arg(long, conflicts_with = "untracked")]
    pub no_untracked: bool,

    /// Select the renderer. Default: `raw` (becomes `semantic` in M5).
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

    /// Exit 1 when any change is present.
    #[arg(long)]
    pub exit_code: bool,

    /// Suppress warnings on stderr.
    #[arg(short, long)]
    pub quiet: bool,
    /// Repeat for more diagnostics on stderr (`-vv` = debug).
    #[arg(short, long, action = clap::ArgAction::Count)]
    pub verbose: u8,

    /// Path filters (git pathspec rules).
    #[arg(last = true)]
    pub paths: Vec<String>,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, ValueEnum)]
pub enum ModeArg {
    Raw,
    Stat,
    Json,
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

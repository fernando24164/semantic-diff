//! Wiring: args → config → `semd-git` → `ChangeSet` → renderer → exit code.

use std::io::IsTerminal as _;

use semd_core::{ChangeSet, Summary};
use semd_git::{DiffRequest, Repo, RevSpec};
use semd_render::{layout, theme, RenderError, RenderMode, RenderOptions};

use crate::{args::*, config_load, exit, logging};

/// Run the CLI. Returns the process exit code; all errors are already
/// reported as `semd: error: ...` on stderr.
pub fn run(cli: Cli) -> i32 {
    match cli.command {
        None => run_diff(cli.diff),
        Some(Command::Diff(args)) => run_diff(args),
        Some(Command::Pr(_)) => stub("semd pr is not implemented until M7"),
        Some(Command::Compare(_)) => stub("semd compare is not implemented until M7"),
        Some(Command::Symbols(_)) => stub("semd symbols is not implemented until M3"),
        Some(Command::Completions(_)) => stub("semd completions is not implemented until M9"),
    }
}

fn stub(message: &str) -> i32 {
    eprintln!("semd: error: {message}");
    exit::ERROR
}

fn run_diff(args: DiffArgs) -> i32 {
    logging::init(args.verbose, args.quiet);

    let config = match config_load::load() {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };

    let revspec = match build_revspec(&args) {
        Ok(r) => r,
        Err(e) => return fail(&e),
    };
    let mode = match resolve_mode(&args) {
        Ok(m) => m,
        Err(e) => return fail(&e),
    };

    let cwd = std::env::current_dir().unwrap_or_else(|_| ".".into());
    let repo = match Repo::discover(&cwd) {
        Ok(r) => r,
        Err(e) => return fail(&e.to_string()),
    };
    let resolved = match repo.resolve(&revspec) {
        Ok(r) => r,
        Err(e) => return fail(&e.to_string()),
    };

    let mut req = DiffRequest::new(resolved.base.clone(), resolved.head.clone());
    req.paths = args.paths.clone();
    req.include_untracked = !args.no_untracked;
    req.renames = !args.no_renames;
    req.rename_threshold = config.rename_threshold;
    req.max_file_bytes = config.max_file_bytes;
    req.max_total_bytes = config.max_total_bytes;
    req.context = args.context;

    let files = match repo.diff(&req) {
        Ok(f) => f,
        Err(e) => return fail(&e.to_string()),
    };
    let changeset = ChangeSet {
        schema_version: 1,
        base: resolved.base_rev,
        head: resolved.head_rev,
        summary: Summary::from_files(&files),
        files,
        warnings: Vec::new(),
    };

    let stdout_is_tty = std::io::stdout().is_terminal();
    let color_enabled = theme::resolve_color(
        match args.color.unwrap_or(ColorArg::Auto) {
            ColorArg::Auto => theme::ColorChoice::Auto,
            ColorArg::Always => theme::ColorChoice::Always,
            ColorArg::Never => theme::ColorChoice::Never,
        },
        stdout_is_tty,
    );
    let width = layout::resolve_width(args.width, stdout_tty_width());
    let opts = RenderOptions {
        mode,
        theme: match args.theme.unwrap_or(ThemeArg::Default) {
            ThemeArg::Default => theme::Theme::Default,
            ThemeArg::GithubDark => theme::Theme::GithubDark,
            ThemeArg::Ansi => theme::Theme::Ansi,
            ThemeArg::Mono => theme::Theme::Mono,
        },
        color_enabled,
        width,
        context: args.context as usize,
    };

    let stream_choice = if color_enabled {
        anstream::ColorChoice::Always
    } else {
        anstream::ColorChoice::Never
    };
    let mut out = anstream::AutoStream::new(std::io::stdout(), stream_choice).lock();
    match semd_render::render(&changeset, &opts, &mut out) {
        Ok(()) => {}
        Err(RenderError::SemanticNotImplemented) => {
            return fail("semantic mode is not implemented until M4; use --raw, --stat or --json");
        }
        Err(RenderError::SideBySideNotImplemented) => return fail("not implemented until M5"),
        Err(RenderError::Io(e)) if e.kind() == std::io::ErrorKind::BrokenPipe => {
            return exit::SUCCESS
        }
        Err(e) => return fail(&e.to_string()),
    }

    if args.exit_code && !changeset.files.is_empty() {
        return exit::CHANGES;
    }
    exit::SUCCESS
}

fn build_revspec(args: &DiffArgs) -> Result<RevSpec, String> {
    if args.staged && (args.from.is_some() || args.to.is_some() || args.revspec.is_some()) {
        return Err("--staged cannot be combined with --from/--to or a revspec range".into());
    }
    if args.staged {
        return Ok(RevSpec::HeadToIndex);
    }
    match (&args.from, &args.to) {
        (Some(from), Some(to)) => {
            if args.revspec.is_some() {
                return Err("cannot combine --from/--to with a positional revspec".into());
            }
            Ok(RevSpec::TwoDot {
                base: from.clone(),
                head: to.clone(),
            })
        }
        (None, None) => match &args.revspec {
            None => Ok(RevSpec::HeadToWorktree),
            Some(text) => RevSpec::parse(text).map_err(|e| e.to_string()),
        },
        _ => Err("--from and --to must be given together".into()),
    }
}

fn resolve_mode(args: &DiffArgs) -> Result<RenderMode, String> {
    let mut flags = Vec::new();
    if args.raw {
        flags.push(RenderMode::Raw);
    }
    if args.stat {
        flags.push(RenderMode::Stat);
    }
    if args.json {
        flags.push(RenderMode::Json);
    }
    if args.json_compact {
        flags.push(RenderMode::JsonCompact);
    }
    if flags.len() > 1 {
        return Err("only one of --raw, --stat, --json, --json-compact may be given".into());
    }
    if let Some(flag) = flags.into_iter().next() {
        if args.mode.is_some() {
            return Err("cannot combine --mode with --raw/--stat/--json/--json-compact".into());
        }
        return Ok(flag);
    }
    Ok(match args.mode.unwrap_or(ModeArg::Raw) {
        ModeArg::Raw => RenderMode::Raw,
        ModeArg::Stat => RenderMode::Stat,
        ModeArg::Json => RenderMode::Json,
        ModeArg::Semantic => RenderMode::Semantic,
    })
}

fn stdout_tty_width() -> Option<usize> {
    terminal_size::terminal_size().map(|(w, _)| w.0 as usize)
}

fn fail(message: &str) -> i32 {
    eprintln!("semd: error: {message}");
    exit::ERROR
}

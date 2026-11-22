//! Wiring: args → config → `semd-git` → `ChangeSet` → renderer → exit code.

use std::io::{IsTerminal as _, Write as _};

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
        Some(Command::Symbols(args)) => run_symbols(args),
        Some(Command::Completions(_)) => stub("semd completions is not implemented until M9"),
    }
}

fn stub(message: &str) -> i32 {
    eprintln!("semd: error: {message}");
    exit::ERROR
}

fn run_diff(args: DiffArgs) -> i32 {
    logging::init(args.verbose, args.quiet);

    let mut config = match config_load::load() {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    match parse_languages(args.lang.as_deref()) {
        Ok(Some(langs)) => config.languages = langs,
        Ok(None) => {}
        Err(e) => return fail(&e),
    }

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
    req.max_diff_lines_per_file = config.max_diff_lines_per_file;
    req.context = args.context;

    let files = match repo.diff(&req) {
        Ok(f) => f,
        Err(e) => return fail(&e.to_string()),
    };

    // Assemble analysis inputs: commit/index sides from the ODB, worktree
    // files from disk. Unreadable sides fail that file softly.
    let mut inputs = Vec::with_capacity(files.len());
    for change in files {
        // Skipped/failed files are not analyzed; don't read their content again.
        let (old_text, new_text) = if matches!(change.analysis, semd_core::AnalysisState::Analyzed)
        {
            let old_text = change
                .old
                .as_ref()
                .and_then(|r| read_blob_lossy(&repo, &r.blob));
            let new_text = match &resolved.head {
                semd_git::Target::Worktree => change
                    .new
                    .as_ref()
                    .and_then(|r| read_worktree_lossy(repo.workdir(), &r.path)),
                _ => change
                    .new
                    .as_ref()
                    .and_then(|r| read_blob_lossy(&repo, &r.blob)),
            };
            (old_text, new_text)
        } else {
            (None, None)
        };
        inputs.push(semd_analyze::FileInput {
            change,
            old_text,
            new_text,
        });
    }
    let changeset = semd_analyze::analyze(
        semd_analyze::RawDiff {
            base: resolved.base_rev,
            head: resolved.head_rev,
            files: inputs,
        },
        &config,
    );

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

/// Parse `--lang a,b`: comma-separated language ids (CLI.md §3).
/// Returns `Ok(None)` when the flag was absent (keep configured defaults).
fn parse_languages(raw: Option<&str>) -> Result<Option<Vec<semd_core::LanguageId>>, String> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let mut langs = Vec::new();
    for part in raw.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        langs.push(part.parse::<semd_core::LanguageId>()?);
    }
    if langs.is_empty() {
        return Err("--lang needs at least one language".into());
    }
    Ok(Some(langs))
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

/// Read a blob as lossy UTF-8. `None` on ODB errors (the file keeps its
/// hunks; analysis degrades to unparsed).
fn read_blob_lossy(repo: &semd_git::Repo, blob: &semd_core::BlobId) -> Option<String> {
    repo.read_blob(blob)
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// Read a worktree file as lossy UTF-8. `None` when unreadable.
fn read_worktree_lossy(
    workdir: Option<&std::path::Path>,
    path: &semd_core::RepoPath,
) -> Option<String> {
    let root = workdir?;
    std::fs::read(root.join(&path.0))
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// Debug command: dump the extracted symbol tree for one commit revision.
/// Output format is explicitly unstable (ADR-0004); parse `--json` only in
/// tests, never in integrations.
fn run_symbols(args: SymbolsArgs) -> i32 {
    logging::init(0, false);

    let config = match config_load::load() {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };

    // A single revision: default `HEAD`. Ranges are rejected — symbols
    // inspects one tree, not a diff.
    let rev_text = args.revspec.clone().unwrap_or_else(|| "HEAD".to_owned());
    let revspec = match RevSpec::parse(&rev_text) {
        Ok(r @ (RevSpec::RevToWorktree(_) | RevSpec::HeadToWorktree | RevSpec::HeadToIndex)) => r,
        Ok(_) => return fail("semd symbols takes a single revision, not a range"),
        Err(e) => return fail(&e.to_string()),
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
    let Some(commit) = resolved.base_rev.commit else {
        return fail("semd symbols requires a revision that resolves to a commit");
    };

    let entries = match repo.read_tree(
        &commit,
        config.max_file_bytes,
        config.max_total_bytes,
        args.path.as_deref(),
    ) {
        Ok(e) => e,
        Err(e) => return fail(&e.to_string()),
    };

    let mut files = Vec::new();
    for entry in &entries {
        if semd_parse::detect_language(&entry.path).is_none() {
            continue;
        }
        let text = entry
            .bytes
            .as_ref()
            .map(|b| String::from_utf8_lossy(b).into_owned());
        let (symbols, skipped) = match (&text, entry.skip) {
            (Some(t), None) => match semd_parse::extract_file(&entry.path, t) {
                Ok(Some(parsed)) => (parsed.symbols, None),
                Ok(None) => (Vec::new(), None),
                Err(e) => (Vec::new(), Some(format!("parse error: {e}"))),
            },
            _ => (
                Vec::new(),
                Some(match entry.skip {
                    Some(semd_git::TreeSkip::Binary) => "binary".to_owned(),
                    Some(semd_git::TreeSkip::TooLarge) => "too_large".to_owned(),
                    Some(semd_git::TreeSkip::Submodule) => "submodule".to_owned(),
                    Some(semd_git::TreeSkip::TotalBudget) => "total_budget".to_owned(),
                    None => "unreadable".to_owned(),
                }),
            ),
        };
        files.push(serde_json::json!({
            "path": entry.path.0,
            "language": "rust",
            "symbols": symbols,
            "skipped": skipped,
        }));
    }

    // Lock stdout once and turn a closed pipe (`| head`) into a clean exit
    // instead of `println!` panicking.
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let written = if args.json {
        let doc = serde_json::json!({"rev": rev_text, "files": files});
        match serde_json::to_string_pretty(&doc) {
            Ok(text) => writeln!(out, "{text}"),
            Err(e) => return fail(&format!("cannot serialize symbols: {e}")),
        }
    } else {
        (|| -> std::io::Result<()> {
            for file in &files {
                let path = file["path"].as_str().unwrap_or("?");
                let symbols = file["symbols"].as_array().map(Vec::as_slice).unwrap_or(&[]);
                writeln!(out, "{path} (rust, {} symbols)", symbols.len())?;
                for s in symbols {
                    let kind = s["kind"].as_str().unwrap_or("?");
                    let name = s["qualified_name"].as_str().unwrap_or("?");
                    let span = s["span"].as_object();
                    let (start, end) = match span {
                        Some(o) => (
                            o.get("start").and_then(|v| v.as_u64()).unwrap_or(0),
                            o.get("end").and_then(|v| v.as_u64()).unwrap_or(0),
                        ),
                        None => (0, 0),
                    };
                    writeln!(out, "  {kind} {name} [{start}-{end}]")?;
                }
            }
            Ok(())
        })()
    };
    match written {
        Ok(()) => exit::SUCCESS,
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => exit::SUCCESS,
        Err(e) => fail(&format!("cannot write symbols: {e}")),
    }
}

fn fail(message: &str) -> i32 {
    eprintln!("semd: error: {message}");
    exit::ERROR
}

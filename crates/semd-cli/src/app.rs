//! Wiring: args → config → `semd-git` → `ChangeSet` → renderer → exit code.

use std::io::{IsTerminal as _, Write as _};

use clap::CommandFactory as _;
use semd_git::{DiffRequest, Repo, RevSpec};
use semd_render::{
    filter::DeltaKinds, layout, theme, RenderError, RenderMode, RenderOptions, SortOrder,
};

use crate::{args::*, config_load, exit};

/// Run the CLI. Returns the process exit code; all errors are already
/// reported as `semd: error: ...` on stderr.
pub fn run(cli: Cli) -> i32 {
    let Cli {
        command,
        diff,
        config,
    } = cli;
    match command {
        None => run_diff(diff, &config),
        Some(Command::Diff(args)) => run_diff(args, &config),
        Some(Command::Pr(_)) => stub("semd pr is not implemented until M7"),
        Some(Command::Compare(_)) => stub("semd compare is not implemented until M7"),
        Some(Command::Symbols(args)) => run_symbols(args, &config),
        Some(Command::Completions(args)) => run_completions(args),
        Some(Command::Man) => run_man(),
    }
}

fn run_completions(args: CompletionsArgs) -> i32 {
    let mut command = Cli::command();
    match generate_to_stdout(|out| {
        clap_complete::generate(args.shell, &mut command, "semd", out);
        Ok(())
    }) {
        Ok(()) => exit::SUCCESS,
        Err(code) => code,
    }
}

fn run_man() -> i32 {
    let man = clap_mangen::Man::new(Cli::command());
    match generate_to_stdout(|out| man.render(out)) {
        Ok(()) => exit::SUCCESS,
        Err(code) => code,
    }
}

/// Run a generator directly against stdout, mapping a closed pipe to success.
fn generate_to_stdout(
    generate: impl FnOnce(&mut dyn std::io::Write) -> std::io::Result<()>,
) -> Result<(), i32> {
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    match generate(&mut out) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Err(exit::SUCCESS),
        Err(e) => Err(fail(&format!("cannot write output: {e}"))),
    }
}

fn stub(message: &str) -> i32 {
    eprintln!("semd: error: {message}");
    exit::ERROR
}

fn run_diff(args: DiffArgs, config_args: &config_load::ConfigArgs) -> i32 {
    let cwd = std::env::current_dir().unwrap_or_else(|_| ".".into());
    let loaded = match config_load::load(config_args, &cwd) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    let mut config = loaded.analysis;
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
    let only = match args.only.as_deref().map(DeltaKinds::from_csv).transpose() {
        Ok(kinds) => kinds.unwrap_or_else(DeltaKinds::all),
        Err(e) => return fail(&e),
    };
    if !(0.0..=1.0).contains(&args.min_confidence) {
        return fail("--min-confidence must be within 0.0-1.0");
    }
    if args.legend && args.no_legend {
        return fail("cannot combine --legend with --no-legend");
    }
    if args.side_by_side && args.no_side_by_side {
        return fail("cannot combine --side-by-side with --no-side-by-side");
    }
    if let Err(e) = configure_jobs(args.jobs) {
        return fail(&e);
    }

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
    req.context = args.context.or(loaded.render.context).unwrap_or(3);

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
    let cache = if args.no_cache {
        None
    } else if let Some(root) = args.cache_dir.clone() {
        semd_parse::ParseCache::open_root(root)
    } else {
        semd_parse::ParseCache::open_default()
    };
    let changeset = semd_analyze::analyze_with_cache(
        semd_analyze::RawDiff {
            base: resolved.base_rev,
            head: resolved.head_rev,
            files: inputs,
        },
        &config,
        cache.as_ref(),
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
    let theme = match (args.theme, std::env::var("SEMD_THEME").ok()) {
        (Some(ThemeArg::Default), _) => theme::Theme::Default,
        (Some(ThemeArg::GithubDark), _) => theme::Theme::GithubDark,
        (Some(ThemeArg::Ansi), _) => theme::Theme::Ansi,
        (Some(ThemeArg::Mono), _) => theme::Theme::Mono,
        (None, Some(value)) => match config_load::parse_theme(&value) {
            Ok(theme) => theme,
            Err(e) => return fail(&format!("SEMD_THEME: {e}")),
        },
        (None, None) => loaded.render.theme.unwrap_or(theme::Theme::Default),
    };
    let width = layout::resolve_width(args.width.or(loaded.render.width), stdout_tty_width());
    let sort = match args.sort {
        Some(SortArg::Status) => SortOrder::Status,
        Some(SortArg::Path) => SortOrder::Path,
        None => loaded.render.sort.unwrap_or(SortOrder::Status),
    };
    let legend = match (args.legend, args.no_legend) {
        (true, _) => true,
        (_, true) => false,
        (false, false) => loaded.render.legend.unwrap_or(stdout_is_tty),
    };
    let opts = RenderOptions {
        mode,
        theme,
        color_enabled,
        width,
        side_by_side: !args.no_side_by_side,
        summary_only: false,
        legend,
        expanded: args.expanded,
        sort,
        only,
        min_confidence: args.min_confidence,
    };

    let stream_choice = if color_enabled {
        anstream::ColorChoice::Always
    } else {
        anstream::ColorChoice::Never
    };
    // Page only human output on an interactive terminal. Machine output and
    // explicit --no-pager keep the plain stream.
    let paging = !args.no_pager
        && stdout_is_tty
        && std::io::stdin().is_terminal()
        && std::env::var("TERM").as_deref() != Ok("dumb")
        && !matches!(
            opts.mode,
            RenderMode::Json | RenderMode::JsonCompact | RenderMode::Toon
        );
    if paging {
        let mut buf = Vec::new();
        {
            let mut out = anstream::AutoStream::new(&mut buf, stream_choice);
            if let Err(e) = semd_render::render(&changeset, &opts, &mut out) {
                return fail(&e.to_string());
            }
        }
        let height = stdout_tty_height();
        let lines = buf.iter().filter(|&&byte| byte == b'\n').count();
        if let Some(height) = height.filter(|&height| height >= 2 && lines > height) {
            let page_width = stdout_tty_width().map_or(width, |w| w.min(width));
            let text = String::from_utf8_lossy(&buf);
            let explorer = crate::pager::FolderExplorer::new(
                &changeset,
                semd_render::theme::Styler::new(opts.theme, color_enabled),
            );
            let render_at = |content_width: usize, summary_only: bool| -> String {
                let mut buf = Vec::new();
                let mut page_opts = opts.clone();
                page_opts.width = content_width;
                page_opts.summary_only = summary_only;
                let mut out = anstream::AutoStream::new(&mut buf, stream_choice);
                let _ = semd_render::render(&changeset, &page_opts, &mut out);
                String::from_utf8_lossy(&buf).into_owned()
            };
            match crate::pager::run(&text, page_width, height, &explorer, render_at) {
                Ok(()) => {}
                Err(_) => {
                    if let Err(e) = write_stdout(&buf) {
                        return e;
                    }
                }
            }
        } else if let Err(e) = write_stdout(&buf) {
            return e;
        }
    } else {
        let mut out = anstream::AutoStream::new(std::io::stdout(), stream_choice).lock();
        match semd_render::render(&changeset, &opts, &mut out) {
            Ok(()) => {}
            Err(RenderError::Io(e)) if e.kind() == std::io::ErrorKind::BrokenPipe => {
                return exit::SUCCESS
            }
            Err(e) => return fail(&e.to_string()),
        }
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
    if args.toon {
        flags.push(RenderMode::Toon);
    }
    if flags.len() > 1 {
        return Err(
            "only one of --raw, --stat, --json, --json-compact, --toon may be given".into(),
        );
    }
    if let Some(flag) = flags.into_iter().next() {
        if args.mode.is_some() {
            return Err(
                "cannot combine --mode with --raw/--stat/--json/--json-compact/--toon".into(),
            );
        }
        return Ok(flag);
    }
    Ok(match args.mode.unwrap_or(ModeArg::Semantic) {
        ModeArg::Raw => RenderMode::Raw,
        ModeArg::Stat => RenderMode::Stat,
        ModeArg::Json => RenderMode::Json,
        ModeArg::Toon => RenderMode::Toon,
        ModeArg::Semantic => RenderMode::Semantic,
    })
}

/// Configure rayon's global pool for `--jobs`. Without the flag rayon
/// already honors `RAYON_NUM_THREADS`.
fn configure_jobs(jobs: Option<usize>) -> Result<(), String> {
    let Some(jobs) = jobs else {
        return Ok(());
    };
    if jobs == 0 {
        return Err("--jobs must be at least 1".into());
    }
    // A second call only happens in tests that invoke `run` repeatedly;
    // the existing pool is fine in that case.
    let _ = rayon::ThreadPoolBuilder::new()
        .num_threads(jobs)
        .build_global();
    Ok(())
}

fn stdout_tty_width() -> Option<usize> {
    terminal_size::terminal_size().map(|(w, _)| w.0 as usize)
}

fn stdout_tty_height() -> Option<usize> {
    terminal_size::terminal_size().map(|(_, h)| h.0 as usize)
}

/// Write a fully rendered buffer, treating a closed pipe as success.
fn write_stdout(bytes: &[u8]) -> Result<(), i32> {
    match std::io::stdout().write_all(bytes) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Err(exit::SUCCESS),
        Err(e) => Err(fail(&e.to_string())),
    }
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

#[derive(serde::Serialize)]
struct SymbolFile<'a> {
    path: &'a str,
    language: &'static str,
    symbols: Vec<semd_core::Symbol>,
    skipped: Option<String>,
}

fn tree_skip_reason(skip: semd_git::TreeSkip) -> &'static str {
    match skip {
        semd_git::TreeSkip::Binary => "binary",
        semd_git::TreeSkip::TooLarge => "too_large",
        semd_git::TreeSkip::Submodule => "submodule",
        semd_git::TreeSkip::NonUtf8Path => "non_utf8_path",
        semd_git::TreeSkip::TotalBudget => "total_budget",
    }
}

fn extract_symbol_file<'a>(
    entry: &'a semd_git::TreeEntry,
    language: semd_parse::Language,
    remaining: &mut usize,
    config: &semd_core::AnalysisConfig,
    cache: Option<&semd_parse::ParseCache>,
) -> SymbolFile<'a> {
    let skipped = match entry.skip {
        Some(skip) => Some(tree_skip_reason(skip).to_owned()),
        None if *remaining == 0 => Some("total_symbol_budget".to_owned()),
        None if entry.bytes.is_none() => Some("unreadable".to_owned()),
        None => None,
    };
    if let Some(skipped) = skipped {
        return SymbolFile {
            path: &entry.path.0,
            language: language.id().as_str(),
            symbols: Vec::new(),
            skipped: Some(skipped),
        };
    }
    let text = String::from_utf8_lossy(entry.bytes.as_deref().unwrap_or_default());
    let (mut symbols, mut skipped) =
        match semd_parse::extract_file_cached(&entry.path, &text, Some(&entry.blob), cache) {
            Ok(Some(parsed)) => (parsed.symbols, None),
            Ok(None) => (Vec::new(), None),
            Err(e) => (Vec::new(), Some(format!("parse error: {e}"))),
        };
    let keep = (*remaining).min(config.max_symbols_per_file);
    if symbols.len() > keep {
        symbols.truncate(keep);
        skipped = Some(if keep == *remaining {
            "total_symbol_budget".to_owned()
        } else {
            "symbol_limit".to_owned()
        });
    }
    *remaining -= symbols.len();
    SymbolFile {
        path: &entry.path.0,
        language: language.id().as_str(),
        symbols,
        skipped,
    }
}

/// Debug command: dump the extracted symbol tree for one commit revision.
/// Output format is explicitly unstable (ADR-0004); parse `--json` only in
/// tests, never in integrations.
fn run_symbols(args: SymbolsArgs, config_args: &config_load::ConfigArgs) -> i32 {
    let cwd = std::env::current_dir().unwrap_or_else(|_| ".".into());
    let config = match config_load::load(config_args, &cwd) {
        Ok(c) => c.analysis,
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
        |path| semd_parse::detect_language(path).is_some(),
    ) {
        Ok(e) => e,
        Err(e) => return fail(&e.to_string()),
    };

    // Lock stdout once and turn a closed pipe (`| head`) into a clean exit
    // instead of `println!` panicking. JSON is written one borrowed file at a
    // time, so neither a Value tree nor the whole output is held in memory.
    let cache = semd_parse::ParseCache::open_default();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let mut remaining = config.max_total_symbols;
    let mut first = true;
    let mut pretty = Vec::new();
    let written = (|| -> std::io::Result<()> {
        if args.json {
            write!(out, "{{\n  \"rev\": ")?;
            serde_json::to_writer(&mut out, &rev_text).map_err(std::io::Error::other)?;
            write!(out, ",\n  \"files\": [")?;
        }
        for entry in entries {
            let Some(language) = semd_parse::detect_language(&entry.path) else {
                continue;
            };
            let file =
                extract_symbol_file(&entry, language, &mut remaining, &config, cache.as_ref());
            if args.json {
                pretty.clear();
                serde_json::to_writer_pretty(&mut pretty, &file).map_err(std::io::Error::other)?;
                write!(out, "{}", if first { "\n    " } else { ",\n    " })?;
                for (i, line) in pretty.split(|&byte| byte == b'\n').enumerate() {
                    if i > 0 {
                        write!(out, "\n    ")?;
                    }
                    out.write_all(line)?;
                }
            } else {
                writeln!(
                    out,
                    "{} ({}, {} symbols)",
                    layout::sanitize_text(file.path),
                    file.language,
                    file.symbols.len()
                )?;
                for symbol in &file.symbols {
                    let kind =
                        serde_json::to_string(&symbol.kind).map_err(std::io::Error::other)?;
                    writeln!(
                        out,
                        "  {} {} [{}-{}]",
                        kind.trim_matches('"'),
                        layout::sanitize_text(&symbol.qualified_name),
                        symbol.span.start,
                        symbol.span.end
                    )?;
                }
                if let Some(reason) = &file.skipped {
                    writeln!(out, "  skipped: {reason}")?;
                }
            }
            first = false;
        }
        if args.json {
            write!(out, "\n  ]\n}}\n")?;
        }
        Ok(())
    })();
    match written {
        Ok(()) => exit::SUCCESS,
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => exit::SUCCESS,
        Err(e) => fail(&format!("cannot write symbols: {e}")),
    }
}

fn fail(message: &str) -> i32 {
    eprintln!("semd: error: {}", layout::sanitize_text(message));
    exit::ERROR
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, source: &str) -> semd_git::TreeEntry {
        semd_git::TreeEntry {
            path: semd_core::RepoPath::new(path),
            blob: semd_core::BlobId([0; 20]),
            bytes: Some(source.as_bytes().to_vec()),
            skip: None,
        }
    }

    #[test]
    fn symbols_output_applies_per_file_limit() {
        let config = semd_core::AnalysisConfig {
            max_symbols_per_file: 2,
            ..semd_core::AnalysisConfig::default()
        };
        let entry = entry("lib.rs", "fn a() {}\nfn b() {}\nfn c() {}\n");
        let mut remaining = 10;
        let file = extract_symbol_file(
            &entry,
            semd_parse::Language::Rust,
            &mut remaining,
            &config,
            None,
        );
        assert_eq!(file.symbols.len(), 2);
        assert_eq!(remaining, 8);
        assert_eq!(file.skipped.as_deref(), Some("symbol_limit"));
    }

    #[test]
    fn symbols_output_applies_total_limit_and_stops_parsing() {
        let config = semd_core::AnalysisConfig::default();
        let entry = entry("lib.rs", "fn a() {}\nfn b() {}\nfn c() {}\n");
        let mut remaining = 2;
        let file = extract_symbol_file(
            &entry,
            semd_parse::Language::Rust,
            &mut remaining,
            &config,
            None,
        );
        assert_eq!(file.symbols.len(), 2);
        assert_eq!(remaining, 0);
        assert_eq!(file.skipped.as_deref(), Some("total_symbol_budget"));

        let file = extract_symbol_file(
            &entry,
            semd_parse::Language::Rust,
            &mut remaining,
            &config,
            None,
        );
        assert!(file.symbols.is_empty());
        assert_eq!(remaining, 0);
        assert_eq!(file.skipped.as_deref(), Some("total_symbol_budget"));
    }

    #[test]
    fn symbols_output_shares_total_limit_across_files() {
        let config = semd_core::AnalysisConfig::default();
        let mut remaining = 3;
        let first = entry("a.rs", "fn a1() {}\nfn a2() {}\n");
        let first = extract_symbol_file(
            &first,
            semd_parse::Language::Rust,
            &mut remaining,
            &config,
            None,
        );
        assert_eq!(first.symbols.len(), 2);
        assert_eq!(remaining, 1);

        let second = entry("b.rs", "fn b1() {}\nfn b2() {}\n");
        let second = extract_symbol_file(
            &second,
            semd_parse::Language::Rust,
            &mut remaining,
            &config,
            None,
        );
        assert_eq!(second.symbols.len(), 1);
        assert_eq!(remaining, 0);
        assert_eq!(second.skipped.as_deref(), Some("total_symbol_budget"));
    }
}

//! File admission and parallel parsing (`ARCHITECTURE.md` §6.2).
//!
//! Admission order per file pair:
//! 1. already skipped/failed by `semd-git` (binary, too large, submodule)
//!    → kept as-is, no symbols;
//! 2. LFS pointer prefix → `Skipped(LfsPointer)`;
//! 3. extension map → unknown becomes `Skipped(UnsupportedLanguage)`;
//! 4. parse both sides (when present); oversize symbol tables truncate
//!    with a warning; tree errors warn but stay `Analyzed`.

use semd_core::{AnalysisState, FileChange, RepoPath, SkipReason, Warning, WarningCode};
use semd_parse::ParsedFile;

/// One file ready for matching: the raw change plus parsed sides.
pub struct FileWork {
    pub change: FileChange,
    pub old_path: Option<RepoPath>,
    pub new_path: Option<RepoPath>,
    pub old: Option<ParsedFile>,
    pub new: Option<ParsedFile>,
}

/// Admit and parse one file. Never fails: problems become warnings and
/// skipped/failed states on the owned change.
pub fn prepare(
    mut change: FileChange,
    old_text: Option<String>,
    new_text: Option<String>,
    config: &semd_core::AnalysisConfig,
) -> FileWork {
    let old_path = change.old.as_ref().map(|r| r.path.clone());
    let new_path = change.new.as_ref().map(|r| r.path.clone());

    // Already decided upstream: nothing to parse.
    if !matches!(change.analysis, AnalysisState::Analyzed) {
        return FileWork {
            change,
            old_path,
            new_path,
            old: None,
            new: None,
        };
    }

    // LFS pointer: tiny text file starting with the version marker.
    let is_pointer = |t: &Option<String>| {
        t.as_deref()
            .is_some_and(|s| s.len() < 1024 && s.starts_with("version https://git-lfs"))
    };
    if is_pointer(&old_text) || is_pointer(&new_text) {
        let path = if is_pointer(&new_text) {
            new_path.clone()
        } else {
            old_path.clone()
        };
        change.analysis = AnalysisState::Skipped {
            reason: SkipReason::LfsPointer,
        };
        change.warnings.push(Warning {
            code: WarningCode::Other,
            path,
            message: "git-lfs pointer; content not analyzed".into(),
        });
        return FileWork {
            change,
            old_path,
            new_path,
            old: None,
            new: None,
        };
    }

    // Language from the new path, else the old path.
    let probe = new_path.as_ref().or(old_path.as_ref());
    let language = probe.and_then(semd_parse::detect_language).map(|l| l.id());
    let Some(language) = language else {
        change.analysis = AnalysisState::Skipped {
            reason: SkipReason::UnsupportedLanguage,
        };
        change.warnings.push(Warning {
            code: WarningCode::UnsupportedLanguage,
            path: probe.cloned(),
            message: "no parser for this language; shown raw only".into(),
        });
        return FileWork {
            change,
            old_path,
            new_path,
            old: None,
            new: None,
        };
    };
    if !config.languages.contains(&language) {
        change.language = Some(language);
        change.analysis = AnalysisState::Skipped {
            reason: SkipReason::UnsupportedLanguage,
        };
        change.warnings.push(Warning {
            code: WarningCode::UnsupportedLanguage,
            path: probe.cloned(),
            message: "language disabled via --lang/config; shown raw only".into(),
        });
        return FileWork {
            change,
            old_path,
            new_path,
            old: None,
            new: None,
        };
    }
    change.language = Some(language);

    let mut old = None;
    let mut new = None;
    if let (Some(path), Some(text)) = (old_path.as_ref(), old_text.as_ref()) {
        match semd_parse::extract_file(path, text) {
            Ok(Some(parsed)) => old = capped(parsed, &mut change, config),
            Ok(None) => {}
            Err(e) => return failed(change, old_path, new_path, format!("parse error: {e}")),
        }
    }
    if let (Some(path), Some(text)) = (new_path.as_ref(), new_text.as_ref()) {
        match semd_parse::extract_file(path, text) {
            Ok(Some(parsed)) => new = capped(parsed, &mut change, config),
            Ok(None) => {}
            Err(e) => return failed(change, old_path, new_path, format!("parse error: {e}")),
        }
    }
    if old.as_ref().is_some_and(|p: &ParsedFile| p.had_errors)
        || new.as_ref().is_some_and(|p: &ParsedFile| p.had_errors)
    {
        change.warnings.push(Warning {
            code: WarningCode::ParserFailed,
            path: probe.cloned(),
            message: "partial parse (syntax errors); symbols are best-effort".into(),
        });
    }
    FileWork {
        change,
        old_path,
        new_path,
        old,
        new,
    }
}

/// Truncate oversize symbol tables with a warning instead of dropping the
/// whole file.
fn capped(
    mut parsed: ParsedFile,
    change: &mut FileChange,
    config: &semd_core::AnalysisConfig,
) -> Option<ParsedFile> {
    if parsed.symbols.len() > config.max_symbols_per_file {
        parsed.symbols.truncate(config.max_symbols_per_file);
        change.warnings.push(Warning {
            code: WarningCode::Other,
            path: None,
            message: format!(
                "symbol table truncated to {} entries",
                config.max_symbols_per_file
            ),
        });
    }
    Some(parsed)
}

fn failed(
    change: FileChange,
    old_path: Option<RepoPath>,
    new_path: Option<RepoPath>,
    message: String,
) -> FileWork {
    let mut change = change;
    change.analysis = AnalysisState::Failed {
        message: message.clone(),
    };
    change.warnings.push(Warning {
        code: WarningCode::ParserFailed,
        path: new_path.clone().or(old_path.clone()),
        message,
    });
    FileWork {
        change,
        old_path,
        new_path,
        old: None,
        new: None,
    }
}

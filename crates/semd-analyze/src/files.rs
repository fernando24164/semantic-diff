//! File admission and parallel parsing (`ARCHITECTURE.md` §6.2).
//!
//! Admission order per file pair:
//! 1. already skipped/failed by `semd-git` (binary, too large, submodule,
//!    non-UTF-8 path) → kept as-is, no symbols;
//! 2. LFS pointer prefix → `Skipped(LfsPointer)`;
//! 3. extension map → unknown becomes `Skipped(UnsupportedLanguage)`;
//! 4. parse both sides (when present); oversize symbol tables truncate
//!    with a warning; tree errors warn but stay `Analyzed`.

use semd_core::{AnalysisState, FileChange, RepoPath, SkipReason, Warning, WarningCode};
use semd_parse::ParsedFile;

/// One file ready for matching: the raw change plus parsed sides.
pub struct FileWork {
    /// Raw git change, already carrying status and hunks.
    pub change: FileChange,
    /// Base-side path, when the file exists there.
    pub old_path: Option<RepoPath>,
    /// Head-side path, when the file exists there.
    pub new_path: Option<RepoPath>,
    /// Parsed base side.
    pub old: Option<ParsedFile>,
    /// Parsed head side.
    pub new: Option<ParsedFile>,
}

/// Admit and parse one file. Never fails: problems become warnings and
/// skipped/failed states on the owned change.
pub fn prepare(
    mut change: FileChange,
    old_text: Option<String>,
    new_text: Option<String>,
    config: &semd_core::AnalysisConfig,
    cache: Option<&semd_parse::ParseCache>,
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

    let old_blob = change.old.as_ref().map(|r| r.blob);
    let new_blob = change.new.as_ref().map(|r| r.blob);
    let mut old = None;
    let mut new = None;
    if let (Some(path), Some(text)) = (old_path.as_ref(), old_text.as_ref()) {
        match semd_parse::extract_file_cached(path, text, old_blob.as_ref(), cache) {
            Ok(Some(parsed)) => old = capped(parsed, &mut change, config),
            Ok(None) => {}
            Err(e) => return failed(change, old_path, new_path, format!("parse error: {e}")),
        }
    }
    // Same blob and language (rename/mode change without edits): reuse the
    // old symbol table instead of parsing identical bytes twice.
    let same_source = old.is_some()
        && old_blob.is_some()
        && old_blob == new_blob
        && old_path.as_ref().and_then(semd_parse::detect_language)
            == new_path.as_ref().and_then(semd_parse::detect_language);
    if same_source {
        new = old.clone();
    } else if let (Some(path), Some(text)) = (new_path.as_ref(), new_text.as_ref()) {
        match semd_parse::extract_file_cached(path, text, new_blob.as_ref(), cache) {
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
    // Nesting-depth cap (ARCH §11): pathological nesting is skipped, never
    // recursed over unboundedly downstream.
    let deepest = old
        .as_ref()
        .map(max_nesting_depth)
        .unwrap_or(0)
        .max(new.as_ref().map(max_nesting_depth).unwrap_or(0));
    if deepest > config.max_nesting_depth {
        change.analysis = AnalysisState::Skipped {
            reason: SkipReason::TooLarge,
        };
        change.warnings.push(Warning {
            code: WarningCode::TooLarge,
            path: probe.cloned(),
            message: format!(
                "symbol nesting depth {deepest} exceeds max_nesting_depth ({})",
                config.max_nesting_depth
            ),
        });
        return FileWork {
            change,
            old_path,
            new_path,
            old: None,
            new: None,
        };
    }
    FileWork {
        change,
        old_path,
        new_path,
        old,
        new,
    }
}

/// Deepest parent-chain length in a parsed file (roots count as 1).
/// Cycles and dangling parents are guarded: each chain is walked at most
/// `symbols.len()` steps.
fn max_nesting_depth(parsed: &ParsedFile) -> usize {
    use std::collections::HashMap;
    let index_of: HashMap<u32, usize> = parsed
        .symbols
        .iter()
        .enumerate()
        .map(|(i, s)| (s.id.0, i))
        .collect();
    let mut deepest = 0usize;
    for i in 0..parsed.symbols.len() {
        let mut depth = 0usize;
        let mut cur = Some(i);
        let mut steps = 0usize;
        while let Some(c) = cur {
            if steps > parsed.symbols.len() {
                break;
            }
            steps += 1;
            depth += 1;
            let parent = parsed.symbols[c].parent.map(|p| p.0);
            cur = parent.and_then(|id| index_of.get(&id).copied());
        }
        deepest = deepest.max(depth);
    }
    deepest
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

#[cfg(test)]
mod tests {
    use super::*;
    use semd_core::{AnalysisConfig, BlobId, FileRef, FileStatus, Hunk, LanguageId};

    fn file_change(old: Option<&str>, new: Option<&str>) -> FileChange {
        let mk = |path: &str| FileRef {
            path: RepoPath(path.to_owned()),
            blob: BlobId([0u8; 20]),
            byte_len: 10,
            line_count: 2,
        };
        FileChange {
            old: old.map(mk),
            new: new.map(mk),
            status: FileStatus::Modified,
            language: None,
            analysis: AnalysisState::Analyzed,
            hunks: Vec::<Hunk>::new(),
            symbols: Vec::new(),
            block_moves: Vec::new(),
            warnings: Vec::new(),
        }
    }

    #[test]
    fn lfs_pointer_is_skipped_with_reason() {
        let change = file_change(Some("model.bin"), Some("model.bin"));
        let work = prepare(
            change,
            Some("version https://git-lfs/spec/v1\noid sha256:abc\n".into()),
            Some("version https://git-lfs/spec/v1\noid sha256:def\n".into()),
            &AnalysisConfig::default(),
            None,
        );
        assert!(matches!(
            work.change.analysis,
            AnalysisState::Skipped {
                reason: SkipReason::LfsPointer
            }
        ));
        assert!(work.old.is_none() && work.new.is_none());
    }

    #[test]
    fn unknown_extension_is_unsupported_language() {
        let change = file_change(Some("notes.txt"), Some("notes.txt"));
        let work = prepare(
            change,
            Some("hello\n".into()),
            Some("hello world\n".into()),
            &AnalysisConfig::default(),
            None,
        );
        assert!(matches!(
            work.change.analysis,
            AnalysisState::Skipped {
                reason: SkipReason::UnsupportedLanguage
            }
        ));
        assert!(work.change.language.is_none());
    }

    #[test]
    fn rust_file_records_language() {
        let change = file_change(Some("src/lib.rs"), Some("src/lib.rs"));
        let work = prepare(
            change,
            Some("fn f() {}\n".into()),
            Some("fn f() {}\n".into()),
            &AnalysisConfig::default(),
            None,
        );
        assert!(matches!(work.change.analysis, AnalysisState::Analyzed));
        assert_eq!(work.change.language, Some(LanguageId::Rust));
        assert!(work.old.is_some() && work.new.is_some());
    }

    #[test]
    fn disabled_language_is_skipped_but_recorded() {
        let config = AnalysisConfig {
            languages: vec![LanguageId::Python],
            ..AnalysisConfig::default()
        };
        let change = file_change(Some("src/lib.rs"), Some("src/lib.rs"));
        let work = prepare(
            change,
            Some("fn f() {}\n".into()),
            Some("fn f() {}\n".into()),
            &config,
            None,
        );
        assert!(matches!(
            work.change.analysis,
            AnalysisState::Skipped {
                reason: SkipReason::UnsupportedLanguage
            }
        ));
        // The language is known even though analysis is disabled.
        assert_eq!(work.change.language, Some(LanguageId::Rust));
    }

    #[test]
    fn deep_nesting_hits_the_cap() {
        let config = AnalysisConfig {
            max_nesting_depth: 1,
            ..AnalysisConfig::default()
        };
        let src = "pub mod outer {\n    pub mod inner {\n        pub fn f() {}\n    }\n}\n";
        let change = file_change(Some("src/lib.rs"), Some("src/lib.rs"));
        let work = prepare(change, Some(src.into()), Some(src.into()), &config, None);
        assert!(matches!(
            work.change.analysis,
            AnalysisState::Skipped {
                reason: SkipReason::TooLarge
            }
        ));
        assert!(work.old.is_none() && work.new.is_none());
    }

    #[test]
    fn nesting_depth_counts_parent_chains() {
        let src = "pub mod outer {\n    pub mod inner {\n        pub fn f() {}\n    }\n}\n";
        let parsed = semd_parse::langs::rust::extract(src).expect("parse");
        assert!(max_nesting_depth(&parsed) >= 3);
    }
}

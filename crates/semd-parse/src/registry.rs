//! Language registry: extension map and support table (M6 pattern).
//!
//! M3 supports Rust only. Adding a language: new [`Language`] variant,
//! extension list here, `queries/<lang>.scm`, `langs/<lang>.rs`.

use semd_core::{LanguageId, RepoPath};

/// Languages with a tree-sitter frontend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Language {
    Rust,
}

impl Language {
    pub fn id(self) -> LanguageId {
        match self {
            Language::Rust => LanguageId::Rust,
        }
    }

    /// Filename extensions (without dot) handled by this language.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Language::Rust => &["rs"],
        }
    }

    /// Grammar crate name (for diagnostics and the support table).
    pub fn grammar(self) -> &'static str {
        match self {
            Language::Rust => "tree-sitter-rust",
        }
    }
}

/// Detect the language from the file extension. Extensionless files and
/// unknown extensions return `None` (shebang detection is M6).
pub fn detect_language(path: &RepoPath) -> Option<Language> {
    let ext = path.0.rsplit('.').next()?;
    // No dot, or a trailing dot with nothing after it.
    if !path.0.contains('.') || ext.is_empty() {
        return None;
    }
    match ext {
        "rs" => Some(Language::Rust),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_by_extension() {
        assert_eq!(
            detect_language(&RepoPath::new("src/lib.rs")),
            Some(Language::Rust)
        );
        assert_eq!(detect_language(&RepoPath::new("Makefile")), None);
        assert_eq!(detect_language(&RepoPath::new("run.py")), None);
    }
}

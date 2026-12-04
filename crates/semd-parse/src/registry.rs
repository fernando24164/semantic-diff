//! Language registry: extension map and support table.
//!
//! Adding a language: new [`Language`] variant, extension list here,
//! `queries/<lang>.scm`, and a spec in [`crate::langs`].

use semd_core::{LanguageId, RepoPath};

/// Languages with a tree-sitter frontend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Language {
    /// Rust.
    Rust,
    /// Python.
    Python,
    /// TypeScript.
    TypeScript,
    /// JavaScript.
    JavaScript,
    /// Go.
    Go,
}

impl Language {
    /// Data-model id for this language.
    pub fn id(self) -> LanguageId {
        match self {
            Language::Rust => LanguageId::Rust,
            Language::Python => LanguageId::Python,
            Language::TypeScript => LanguageId::TypeScript,
            Language::JavaScript => LanguageId::JavaScript,
            Language::Go => LanguageId::Go,
        }
    }

    /// Filename extensions (without dot) handled by this language.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Language::Rust => &["rs"],
            Language::Python => &["py"],
            Language::TypeScript => &["ts"],
            Language::JavaScript => &["js", "mjs", "cjs"],
            Language::Go => &["go"],
        }
    }
}

/// Every language the registry knows. Single source of truth for
/// extension-based detection below.
pub const ALL_LANGUAGES: &[Language] = &[
    Language::Rust,
    Language::Python,
    Language::TypeScript,
    Language::JavaScript,
    Language::Go,
];

/// Detect the language from the file extension. Extensionless files and
/// unknown extensions return `None` (shebang detection is out of scope).
pub fn detect_language(path: &RepoPath) -> Option<Language> {
    let ext = path.0.rsplit('.').next()?;
    // No dot, or a trailing dot with nothing after it.
    if !path.0.contains('.') || ext.is_empty() {
        return None;
    }
    ALL_LANGUAGES
        .iter()
        .copied()
        .find(|language| language.extensions().contains(&ext))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_by_extension() {
        assert_eq!(
            detect_language(&RepoPath::new("src/lib.rs")),
            Some(Language::Rust)
        );
        assert_eq!(
            detect_language(&RepoPath::new("app.py")),
            Some(Language::Python)
        );
        assert_eq!(
            detect_language(&RepoPath::new("app.ts")),
            Some(Language::TypeScript)
        );
        assert_eq!(
            detect_language(&RepoPath::new("app.js")),
            Some(Language::JavaScript)
        );
        assert_eq!(
            detect_language(&RepoPath::new("app.go")),
            Some(Language::Go)
        );
        assert_eq!(detect_language(&RepoPath::new("Makefile")), None);
        assert_eq!(detect_language(&RepoPath::new("notes.txt")), None);
    }

    #[test]
    fn detection_agrees_with_declared_extensions() {
        for language in ALL_LANGUAGES {
            for ext in language.extensions() {
                let path = RepoPath::new(&format!("src/file.{ext}"));
                assert_eq!(detect_language(&path), Some(*language));
            }
        }
    }
}

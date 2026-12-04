//! Analysis configuration: limits and thresholds (`ARCHITECTURE.md` §5.5).

use crate::{error::CoreError, LanguageId};

/// Knobs for ingestion and (later) matching. Validation failures are CLI
/// usage errors (exit 2), never panics.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AnalysisConfig {
    /// Within-file fuzzy match threshold (M4).
    pub min_similarity: f32,
    /// Cross-file fuzzy match threshold (M4).
    pub cross_file_min_similarity: f32,
    /// Git file-rename similarity, 0–100 (M2).
    pub rename_threshold: u8,
    /// Max identical bodies before a match is ambiguous (M4).
    pub duplicate_body_limit: usize,
    /// Lower block-move chunk bound (M6).
    pub chunk_min_lines: u32,
    /// Upper block-move chunk bound (M6).
    pub chunk_max_lines: u32,
    /// Largest single file to read/parse, in bytes.
    pub max_file_bytes: u64,
    /// Total parsed bytes across the whole diff.
    pub max_total_bytes: u64,
    /// Largest symbol table per file (M3).
    pub max_symbols_per_file: usize,
    /// Largest hint list per file (M6).
    pub max_hints_per_file: usize,
    /// Total symbols across the whole diff (ARCH §11: 200,000).
    #[serde(default = "default_max_total_symbols")]
    pub max_total_symbols: usize,
    /// Deepest accepted symbol nesting (ARCH §11: 12).
    #[serde(default = "default_max_nesting_depth")]
    pub max_nesting_depth: usize,
    /// Most diff lines kept per file (ARCH §11: 100,000).
    #[serde(default = "default_max_diff_lines_per_file")]
    pub max_diff_lines_per_file: usize,
    /// Enabled parsers (M3+).
    pub languages: Vec<LanguageId>,
}

fn default_max_total_symbols() -> usize {
    200_000
}

fn default_max_nesting_depth() -> usize {
    12
}

fn default_max_diff_lines_per_file() -> usize {
    100_000
}

impl Default for AnalysisConfig {
    fn default() -> Self {
        Self {
            min_similarity: 0.82,
            cross_file_min_similarity: 0.85,
            rename_threshold: 50,
            duplicate_body_limit: 2,
            chunk_min_lines: 4,
            chunk_max_lines: 64,
            max_file_bytes: 2 * 1024 * 1024,
            max_total_bytes: 64 * 1024 * 1024,
            max_symbols_per_file: 5_000,
            max_hints_per_file: 50,
            max_total_symbols: default_max_total_symbols(),
            max_nesting_depth: default_max_nesting_depth(),
            max_diff_lines_per_file: default_max_diff_lines_per_file(),
            languages: vec![
                LanguageId::Rust,
                LanguageId::Python,
                LanguageId::TypeScript,
                LanguageId::JavaScript,
                LanguageId::Go,
            ],
        }
    }
}

impl AnalysisConfig {
    /// Check ranges; returns the first problem found.
    pub fn validate(&self) -> Result<(), CoreError> {
        if !(0.0..=1.0).contains(&self.min_similarity) {
            return Err(CoreError::InvalidConfig(
                "min_similarity must be within 0.0-1.0".into(),
            ));
        }
        if !(0.0..=1.0).contains(&self.cross_file_min_similarity) {
            return Err(CoreError::InvalidConfig(
                "cross_file_min_similarity must be within 0.0-1.0".into(),
            ));
        }
        if self.rename_threshold > 100 {
            return Err(CoreError::InvalidConfig(
                "rename_threshold must be within 0-100".into(),
            ));
        }
        if self.max_file_bytes == 0 || self.max_total_bytes == 0 {
            return Err(CoreError::InvalidConfig(
                "max_file_bytes and max_total_bytes must be non-zero".into(),
            ));
        }
        if self.max_symbols_per_file == 0 || self.max_total_symbols == 0 {
            return Err(CoreError::InvalidConfig(
                "max_symbols_per_file and max_total_symbols must be non-zero".into(),
            ));
        }
        if self.max_nesting_depth == 0 || self.max_diff_lines_per_file == 0 {
            return Err(CoreError::InvalidConfig(
                "max_nesting_depth and max_diff_lines_per_file must be non-zero".into(),
            ));
        }
        if self.chunk_min_lines == 0 || self.chunk_max_lines < self.chunk_min_lines {
            return Err(CoreError::InvalidConfig(
                "chunk_max_lines must be >= chunk_min_lines > 0".into(),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_validate() {
        AnalysisConfig::default().validate().unwrap();
    }

    #[test]
    fn language_ids_parse_from_cli_spellings() {
        use std::str::FromStr as _;
        assert_eq!(LanguageId::from_str("rust").unwrap(), LanguageId::Rust);
        assert_eq!(
            LanguageId::from_str("TypeScript").unwrap(),
            LanguageId::TypeScript
        );
        assert_eq!(LanguageId::from_str("JS").unwrap(), LanguageId::JavaScript);
        assert!(LanguageId::from_str("klingon").is_err());
    }

    #[test]
    fn new_caps_have_sane_defaults_and_validate() {
        let c = AnalysisConfig::default();
        assert_eq!(c.max_total_symbols, 200_000);
        assert_eq!(c.max_nesting_depth, 12);
        assert_eq!(c.max_diff_lines_per_file, 100_000);
        let mut bad = c.clone();
        bad.max_total_symbols = 0;
        assert!(bad.validate().is_err());
    }

    #[test]
    fn reject_bad_threshold() {
        let c = AnalysisConfig {
            min_similarity: 1.5,
            ..AnalysisConfig::default()
        };
        assert!(c.validate().is_err());
    }
}

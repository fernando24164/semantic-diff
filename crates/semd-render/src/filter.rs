//! `--only` / `--min-confidence` detail filters (CLI §3, §6.1).
//!
//! Filters mutate only `files[].symbols` and `files[].block_moves`; the
//! summary is computed before filtering, so a filter can never hide the
//! fact that something changed.

use semd_core::{ChangeSet, SymbolDelta};

/// Selected delta kinds. Default: everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeltaKinds {
    /// Keep added symbols.
    pub added: bool,
    /// Keep removed symbols.
    pub removed: bool,
    /// Keep renamed symbols.
    pub renamed: bool,
    /// Keep relocated symbols.
    pub relocated: bool,
    /// Keep signature changes.
    pub signature: bool,
    /// Keep body changes.
    pub body: bool,
    /// Keep reformatted symbols.
    pub reformatted: bool,
    /// Keep reordered symbols.
    pub reordered: bool,
    /// Keep block moves.
    pub blocks: bool,
    /// Keep refactor hints.
    pub refactors: bool,
}

impl Default for DeltaKinds {
    fn default() -> Self {
        Self::all()
    }
}

impl DeltaKinds {
    /// Every kind enabled.
    pub fn all() -> Self {
        Self {
            added: true,
            removed: true,
            renamed: true,
            relocated: true,
            signature: true,
            body: true,
            reformatted: true,
            reordered: true,
            blocks: true,
            refactors: true,
        }
    }

    /// Parse `--only added,renamed,...`. Unknown names are a usage error.
    pub fn from_csv(raw: &str) -> Result<Self, String> {
        let mut kinds = Self {
            added: false,
            removed: false,
            renamed: false,
            relocated: false,
            signature: false,
            body: false,
            reformatted: false,
            reordered: false,
            blocks: false,
            refactors: false,
        };
        let mut any = false;
        for part in raw.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            any = true;
            match part {
                "added" => kinds.added = true,
                "removed" => kinds.removed = true,
                "renamed" => kinds.renamed = true,
                "relocated" => kinds.relocated = true,
                "signature" => kinds.signature = true,
                "body" => kinds.body = true,
                "reformatted" => kinds.reformatted = true,
                "reordered" => kinds.reordered = true,
                "blocks" => kinds.blocks = true,
                "refactors" => kinds.refactors = true,
                other => {
                    return Err(format!(
                        "unknown --only kind '{other}'; expected \
                         added,removed,renamed,relocated,signature,body,reformatted,\
                         reordered,blocks,refactors"
                    ))
                }
            }
        }
        if !any {
            return Err("--only needs at least one kind".into());
        }
        Ok(kinds)
    }

    fn keeps(&self, d: &SymbolDelta) -> bool {
        (self.added && d.old.is_none())
            || (self.removed && d.new.is_none())
            || (self.renamed && d.name.as_ref().is_some_and(|n| n.from != n.to))
            || (self.relocated
                && d.location
                    .as_ref()
                    .is_some_and(|l| l.from_path != l.to_path))
            || (self.signature && d.signature.is_some())
            || (self.body && d.body.is_some())
            || (self.reformatted && d.reformatted)
            || (self.reordered && d.order.is_some())
            || (self.refactors && !d.refactor.is_empty())
    }
}

/// Apply the filters in place. Added/removed rows are never hidden by
/// `--min-confidence`; they can still be deselected with `--only`.
pub fn apply(cs: &mut ChangeSet, kinds: DeltaKinds, min_confidence: f32) {
    for file in &mut cs.files {
        file.symbols.retain(|d| {
            if !kinds.keeps(d) {
                return false;
            }
            if d.old.is_none() || d.new.is_none() {
                return true;
            }
            d.confidence >= min_confidence
        });
        if !kinds.refactors {
            for d in &mut file.symbols {
                d.refactor.clear();
            }
        }
        file.block_moves
            .retain(|b| kinds.blocks && b.confidence >= min_confidence);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use semd_core::{
        AnalysisState, BodyChange, FileChange, FileStatus, NameChange, OrderChange, Revision,
        Summary,
    };

    fn delta(name: &str, confidence: f32, body: bool) -> SymbolDelta {
        SymbolDelta {
            old: Some(semd_core::SymbolId(0)),
            new: Some(semd_core::SymbolId(0)),
            name: Some(NameChange {
                from: "old".into(),
                to: name.into(),
            }),
            location: None,
            signature: None,
            body: body.then_some(BodyChange {
                similarity: confidence,
                added_lines: 1,
                removed_lines: 1,
            }),
            visibility: None,
            order: None,
            reformatted: false,
            refactor: vec![],
            confidence,
            evidence: vec![],
        }
    }

    fn changeset(symbols: Vec<SymbolDelta>) -> ChangeSet {
        let files = vec![FileChange {
            old: None,
            new: None,
            status: FileStatus::Modified,
            language: None,
            analysis: AnalysisState::Analyzed,
            hunks: vec![],
            symbols,
            block_moves: vec![],
            warnings: vec![],
        }];
        ChangeSet {
            schema_version: 1,
            base: Revision {
                spec: "a".into(),
                commit: None,
                label: "a".into(),
            },
            head: Revision {
                spec: "b".into(),
                commit: None,
                label: "b".into(),
            },
            summary: Summary::from_files(&files),
            files,
            warnings: vec![],
        }
    }

    #[test]
    fn only_keeps_selected_kinds() {
        let mut cs = changeset(vec![delta("new", 1.0, false)]);
        apply(&mut cs, DeltaKinds::from_csv("body").unwrap(), 0.0);
        assert!(cs.files[0].symbols.is_empty());
        assert_eq!(cs.summary.symbols.renamed, 1);
    }

    /// A matched pair with unchanged name and no semantic delta parts.
    fn plain_delta(name: &str) -> SymbolDelta {
        let mut d = delta(name, 1.0, false);
        d.name = Some(NameChange {
            from: name.into(),
            to: name.into(),
        });
        d
    }

    #[test]
    fn reformatted_row_survives_confidence_and_only_filters() {
        let mut row = plain_delta("alpha");
        row.reformatted = true;
        let mut cs = changeset(vec![row]);

        apply(&mut cs, DeltaKinds::all(), 0.9);
        assert_eq!(cs.files[0].symbols.len(), 1);

        apply(&mut cs, DeltaKinds::from_csv("reformatted").unwrap(), 0.0);
        assert_eq!(cs.files[0].symbols.len(), 1);

        apply(&mut cs, DeltaKinds::from_csv("body").unwrap(), 0.0);
        assert!(cs.files[0].symbols.is_empty());
    }

    #[test]
    fn reordered_row_survives_confidence_and_only_filters() {
        let mut row = plain_delta("beta");
        row.order = Some(OrderChange {
            from_index: 0,
            to_index: 1,
        });
        let mut cs = changeset(vec![row]);

        apply(&mut cs, DeltaKinds::all(), 0.9);
        assert_eq!(cs.files[0].symbols.len(), 1);

        apply(&mut cs, DeltaKinds::from_csv("reordered").unwrap(), 0.0);
        assert_eq!(cs.files[0].symbols.len(), 1);

        apply(&mut cs, DeltaKinds::from_csv("body").unwrap(), 0.0);
        assert!(cs.files[0].symbols.is_empty());
    }

    #[test]
    fn min_confidence_never_hides_added_or_removed() {
        let mut added = delta("new", 0.2, false);
        added.old = None;
        let mut cs = changeset(vec![added, delta("other", 0.2, true)]);
        apply(&mut cs, DeltaKinds::all(), 0.9);
        assert_eq!(cs.files[0].symbols.len(), 1);
        assert!(cs.files[0].symbols[0].old.is_none());
    }

    #[test]
    fn unknown_only_kind_is_an_error() {
        assert!(DeltaKinds::from_csv("added,klingon").is_err());
        assert!(DeltaKinds::from_csv("").is_err());
    }
}

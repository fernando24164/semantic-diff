//! Revisions: the two endpoints of a diff.

use crate::CommitId;

/// One endpoint of a diff: a commit, the index, or the working tree.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Revision {
    /// What the user typed (`HEAD~1`, `main...feature`, `working tree`, ...).
    pub spec: String,
    /// Resolved commit, when the endpoint is (or resolves to) a commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<CommitId>,
    /// Short human label: short sha, `working tree`, `index`, ...
    pub label: String,
}

//! `semd-analyze`: symbol matching, block moves, refactor hints.
//!
//! M4 implements the pipeline (`analyze`) plus within-file and cross-file
//! matching with composable deltas. Block moves and refactor hints (M6)
//! plug into the same `ChangeSet`. Parsing runs in parallel via `rayon`;
//! matching is sequential and fully deterministic.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod blocks;
mod chunks;
pub mod files;
pub mod pipeline;
mod refactor;
pub mod similarity;
pub mod symbols;

pub use pipeline::{analyze, analyze_with_cache, FileInput, RawDiff};

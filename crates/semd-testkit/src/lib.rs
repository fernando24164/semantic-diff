//! `semd-testkit`: temporary git repositories and fixture helpers for tests.
//!
//! Not published. Used by crate integration tests, `cargo xtask fixtures`
//! and (later) the semantic fixture matrix.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod ansi;
pub mod assert;
pub mod fixtures;
pub mod repo;
pub mod synthetic;

pub use assert::assert_subset;
pub use fixtures::{load_facts, load_stdout, materialize, FixtureRepo};
pub use repo::TestRepo;
pub use synthetic::{synthetic_files, SyntheticFile};

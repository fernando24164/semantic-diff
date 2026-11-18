//! Core errors: pure validation failures. I/O and git errors live in
//! the crates that perform I/O.

/// Errors producible without touching the filesystem or the network.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    /// A config value failed validation (CLI exit 2).
    #[error("invalid config: {0}")]
    InvalidConfig(String),

    /// A hex object id did not parse.
    #[error("invalid object id: {0}")]
    InvalidObjectId(String),
}

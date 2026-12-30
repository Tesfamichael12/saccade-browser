//! Error types for the Saccade core library.

use std::fmt;

/// Errors returned by the Saccade core library.
#[derive(Debug)]
pub enum Error {
    /// The supplied observation is malformed or violates the protocol invariants.
    InvalidObservation(String),
    /// The supplied budget options are invalid.
    InvalidBudget(String),
    /// A continuation cursor is outside the ranked node list.
    CursorOutOfRange {
        /// The cursor supplied by the caller.
        cursor: usize,
        /// The total number of ranked nodes.
        total: usize,
    },
    /// JSON could not be serialized or deserialized.
    Json(serde_json::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidObservation(message) => {
                write!(formatter, "invalid observation: {message}")
            }
            Self::InvalidBudget(message) => write!(formatter, "invalid budget: {message}"),
            Self::CursorOutOfRange { cursor, total } => write!(
                formatter,
                "cursor {cursor} is out of range for {total} ranked nodes"
            ),
            Self::Json(source) => write!(formatter, "invalid JSON: {source}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(source) => Some(source),
            Self::InvalidObservation(_)
            | Self::InvalidBudget(_)
            | Self::CursorOutOfRange { .. } => None,
        }
    }
}

impl From<serde_json::Error> for Error {
    fn from(source: serde_json::Error) -> Self {
        Self::Json(source)
    }
}

/// Result type used throughout the Saccade core library.
pub type Result<T> = std::result::Result<T, Error>;

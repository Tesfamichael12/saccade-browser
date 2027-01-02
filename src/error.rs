//! Error types for the Saccade core library.

use std::fmt;

/// Errors returned by the Saccade core library.
#[derive(Debug)]
pub enum Error {
    /// The supplied observation is malformed or violates the protocol invariants.
    InvalidObservation(String),
    /// The supplied budget options are invalid.
    InvalidBudget(String),
    /// A continuation cursor is damaged or past the end.
    InvalidCursor,
    /// A continuation cursor belongs to another view.
    StaleCursor,
    /// The budget cannot fit even a shortened form of the next item.
    BudgetTooSmall {
        /// The limit supplied by the caller.
        max_tokens: usize,
        /// The smallest limit that returns the next item.
        minimum: usize,
    },
    /// An element identifier is not part of the current view.
    StaleRef(String),
    /// The browser or page could not do what was asked.
    Browser {
        /// Stable name of the problem, such as `navigation_failed`.
        code: &'static str,
        /// Explanation for a person.
        message: String,
    },
    /// A problem reported by the background process of a session.
    Remote {
        /// Stable name of the problem.
        name: String,
        /// Explanation for a person.
        message: String,
    },
    /// JSON could not be serialized or deserialized.
    Json(serde_json::Error),
}

impl Error {
    pub(crate) fn browser(code: &'static str, message: impl Into<String>) -> Self {
        Self::Browser {
            code,
            message: message.into(),
        }
    }

    /// Stable name for programs and agents to act on. The message wording may change; this may not.
    #[must_use]
    pub fn code(&self) -> &str {
        match self {
            Self::InvalidObservation(_) => "invalid_observation",
            Self::InvalidBudget(_) => "invalid_budget",
            Self::InvalidCursor => "invalid_cursor",
            Self::StaleCursor => "stale_cursor",
            Self::BudgetTooSmall { .. } => "budget_too_small",
            Self::StaleRef(_) => "stale_ref",
            Self::Browser { code, .. } => code,
            Self::Remote { name, .. } => name,
            Self::Json(_) => "invalid_json",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidObservation(message) | Self::InvalidBudget(message) => {
                formatter.write_str(message)
            }
            Self::InvalidCursor => {
                formatter.write_str("the cursor cannot be read; start again without one")
            }
            Self::StaleCursor => formatter.write_str(
                "the page or goal has changed since this cursor was made; take a new view",
            ),
            Self::BudgetTooSmall {
                max_tokens,
                minimum,
            } => write!(
                formatter,
                "{max_tokens} tokens cannot fit the next item; use at least {minimum}"
            ),
            Self::StaleRef(id) => write!(
                formatter,
                "'{}' is not in the current view; look again to get new identifiers",
                id.escape_debug()
            ),
            Self::Browser { message, .. } | Self::Remote { message, .. } => {
                formatter.write_str(message)
            }
            // The parser's own message can quote the input, which may hold a secret.
            Self::Json(source) => write!(
                formatter,
                "the input does not match the expected JSON format at line {} column {}",
                source.line(),
                source.column()
            ),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(source) => Some(source),
            Self::InvalidObservation(_)
            | Self::InvalidBudget(_)
            | Self::InvalidCursor
            | Self::StaleCursor
            | Self::BudgetTooSmall { .. }
            | Self::StaleRef(_)
            | Self::Browser { .. }
            | Self::Remote { .. } => None,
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

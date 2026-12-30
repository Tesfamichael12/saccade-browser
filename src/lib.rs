//! Core types and algorithms for Saccade, the budget-aware browser layer for agents.
//!
//! The crate is split into protocol and policy modules that do not require a browser. Browser
//! integration (CDP) lives behind the `saccade` CLI in later releases; the types here are the
//! stable contract used by the CLI, the MCP server and alternative implementations.

#![forbid(unsafe_code)]

pub mod budget;
pub mod error;
pub mod observation;
pub mod tokens;

pub use budget::{BudgetOptions, BudgetStats, BudgetedObservation, ObservationStats, budget};
pub use error::{Error, Result};
pub use observation::{Node, NodePriority, Observation, ObservationMode};
pub use tokens::{ApproxTokenCounter, TokenCounter};

/// Version of the Saccade protocol implemented by this crate.
pub const PROTOCOL_VERSION: &str = "0.1";

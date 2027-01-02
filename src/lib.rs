//! Core types and algorithms for Saccade, the budget-aware browser layer for agents.
//!
//! Only `browser` needs Chrome. It captures a page; `observe` cleans it, `identity` names its items
//! and `look` ranks them and fits them to the budget. Those steps also work on saved pages.

// Only the Windows part of `os` needs unsafe code.
#![cfg_attr(not(windows), forbid(unsafe_code))]
#![cfg_attr(windows, deny(unsafe_code))]

mod act;
pub mod browser;
pub mod budget;
mod cdp;
pub mod changes;
pub mod config;
pub mod delta;
pub mod error;
pub mod export;
pub mod identity;
pub mod ipc;
pub mod look;
pub mod mcp;
pub mod net;
pub mod observation;
pub mod observe;
mod os;
pub mod policy;
pub mod receipt;
mod secrets;
pub mod session;
pub mod tape;
pub mod tokens;
pub mod trace;
pub mod workflow;

pub use browser::{Browser, BrowserOptions};
pub use budget::{
    BudgetOptions, BudgetStats, BudgetedObservation, ObservationStats, TruncatedNode, budget,
};
pub use delta::{ChangedNode, Delta, diff, diff_with_history};
pub use error::{Error, Result};
pub use identity::IdTracker;
pub use look::{View, render_view};
pub use observation::{Node, NodePriority, NodeState, Observation, ObservationMode};
pub use observe::RawPage;
pub use receipt::Receipt;
pub use tokens::{ApproxTokenCounter, O200kTokenCounter, TokenCounter};

/// Version of the Saccade protocol implemented by this crate.
pub const PROTOCOL_VERSION: &str = "0.2";

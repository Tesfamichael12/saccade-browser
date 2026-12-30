//! Run receipts: accounting for what a browser-agent run cost.

use serde::{Deserialize, Serialize};

/// A receipt for one task or workflow run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunReceipt {
    /// Optional task name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    /// Whether the task completed successfully.
    pub success: bool,
    /// Total steps attempted.
    #[serde(default)]
    pub steps: u32,
    /// Steps that passed their expectations.
    #[serde(default)]
    pub steps_passed: u32,
    /// Model calls observed or reported by the harness.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_calls: Option<u32>,
    /// Estimated tokens in Saccade observations returned to the model.
    #[serde(default)]
    pub observation_tokens_estimated: u64,
    /// Estimated tokens spent on tool/schema definitions.
    #[serde(default)]
    pub schema_tokens_estimated: u64,
    /// Bytes transferred from the network.
    #[serde(default)]
    pub bytes_used: u64,
    /// Bytes blocked by data-saving rules.
    #[serde(default)]
    pub bytes_blocked: u64,
    /// Wall-clock duration in milliseconds.
    #[serde(default)]
    pub duration_ms: u64,
    /// Estimated price in USD, when the caller configured a token price.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_cost_usd: Option<f64>,
    /// Identifier of the token counter used for the estimate.
    pub token_estimator: String,
    /// Additional notes, warnings or non-determinism flags.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

impl RunReceipt {
    /// Create an empty receipt for a task.
    #[must_use]
    pub fn new(task: impl Into<String>, token_estimator: impl Into<String>) -> Self {
        Self {
            task: Some(task.into()),
            success: false,
            steps: 0,
            steps_passed: 0,
            model_calls: None,
            observation_tokens_estimated: 0,
            schema_tokens_estimated: 0,
            bytes_used: 0,
            bytes_blocked: 0,
            duration_ms: 0,
            estimated_cost_usd: None,
            token_estimator: token_estimator.into(),
            notes: Vec::new(),
        }
    }

    /// Total estimated tokens across observations and tool schemas.
    #[must_use]
    pub fn total_estimated_tokens(&self) -> u64 {
        self.observation_tokens_estimated
            .saturating_add(self.schema_tokens_estimated)
    }

    /// Estimated cost for successful work, or `None` if the run failed or had no cost.
    #[must_use]
    pub fn estimated_cost_per_success(&self) -> Option<f64> {
        if self.success {
            self.estimated_cost_usd
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::RunReceipt;

    #[test]
    fn totals_and_cost_per_success() {
        let mut receipt = RunReceipt::new("shop-checkout", "approx-chars-per-token");
        receipt.success = true;
        receipt.observation_tokens_estimated = 8_420;
        receipt.schema_tokens_estimated = 640;
        receipt.estimated_cost_usd = Some(0.021);

        assert_eq!(receipt.total_estimated_tokens(), 9_060);
        assert_eq!(receipt.estimated_cost_per_success(), Some(0.021));

        receipt.success = false;
        assert_eq!(receipt.estimated_cost_per_success(), None);
    }

    #[test]
    fn round_trips_through_json() {
        let receipt = RunReceipt::new("task", "approx-chars-per-token");
        let json = serde_json::to_string(&receipt).unwrap();
        let decoded: RunReceipt = serde_json::from_str(&json).unwrap();
        assert_eq!(receipt, decoded);
    }
}

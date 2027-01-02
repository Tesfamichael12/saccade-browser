//! Receipts: what a session or run cost.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::net::{DataMode, Download, NetworkTotals};
use crate::observation::escape_text;

/// What a run or a whole session cost.
///
/// Values that we do not know are left out. Zero means that we measured it and there was none.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    /// Protocol version.
    pub protocol: String,
    /// Session or task name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    /// Whether the last run passed.
    pub success: bool,
    /// Steps that were started.
    pub steps: u64,
    /// Steps that passed.
    pub steps_passed: u64,
    /// Stable name of the problem that stopped the last run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped_by: Option<String>,
    /// Estimated tokens.
    pub tokens: TokenCosts,
    /// Measured network use.
    pub network: NetworkTotals,
    /// Measured time.
    pub duration_ms: u64,
    /// What was downloaded.
    pub data_mode: DataMode,
    /// Tokens times the price in the settings. Only Saccade's own output, not the whole model bill.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_price: Option<f64>,
    /// Sites and kinds of files that used the most data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub largest: Vec<Download>,
}

/// Estimated tokens that Saccade gave to the agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenCosts {
    /// Everything returned: views, change reports, errors and notes.
    pub output_estimated: u64,
    /// Descriptions of the tools, when used through MCP.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_descriptions_estimated: Option<u64>,
    /// How they were counted.
    pub counter: String,
}

/// Price of a number of tokens.
#[must_use]
pub fn price(tokens: u64, per_million: Option<f64>) -> Option<f64> {
    #[allow(clippy::cast_precision_loss)]
    per_million.map(|price| tokens as f64 * price / 1_000_000.0)
}

/// The most that a run may cost, for automated tests.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ceiling {
    /// Estimated tokens in Saccade's output.
    pub tokens: Option<u64>,
    /// Bytes received.
    pub bytes: Option<u64>,
    /// Seconds.
    pub seconds: Option<f64>,
    /// Estimated price.
    pub price: Option<f64>,
}

impl Receipt {
    /// Everything that is wrong with a run: a failure, and each limit that it passed.
    #[must_use]
    pub fn exceeds(&self, ceiling: &Ceiling) -> Vec<String> {
        let mut wrong = Vec::new();
        if !self.success {
            let why = self.stopped_by.as_deref().unwrap_or("unknown reason");
            wrong.push(format!("the run did not succeed: {}", escape_text(why)));
        }
        let mut over = |what: &str, used: f64, limit: Option<f64>| {
            if limit.is_some_and(|limit| used > limit) {
                let limit = limit.unwrap_or_default();
                wrong.push(format!("{what}: {used} is more than {limit}"));
            }
        };
        #[allow(clippy::cast_precision_loss)]
        let number = |value: u64| value as f64;
        over(
            "tokens",
            number(self.tokens.output_estimated),
            ceiling.tokens.map(number),
        );
        over(
            "bytes",
            number(self.network.bytes_used),
            ceiling.bytes.map(number),
        );
        over(
            "seconds",
            number(self.duration_ms) / 1_000.0,
            ceiling.seconds,
        );
        match (self.estimated_price, ceiling.price) {
            (None, Some(_)) => wrong.push("the receipt has no price to compare".to_owned()),
            (price, limit) => over("price", price.unwrap_or_default(), limit),
        }
        wrong
    }

    /// Short text for a person.
    #[must_use]
    pub fn render_text(&self) -> String {
        let mut text = String::new();
        #[allow(clippy::cast_precision_loss)]
        let seconds = self.duration_ms as f64 / 1_000.0;
        let _ = writeln!(
            text,
            "{:<16}{} steps, {} passed, {seconds:.1} s",
            self.task.as_deref().unwrap_or("session"),
            self.steps,
            self.steps_passed,
        );
        if let Some(problem) = &self.stopped_by {
            let _ = writeln!(text, "{:<16}{problem}", "stopped by");
        }
        let _ = writeln!(
            text,
            "{:<16}{} estimated in Saccade output ({})",
            "tokens", self.tokens.output_estimated, self.tokens.counter
        );
        if let Some(tools) = self.tokens.tool_descriptions_estimated {
            let _ = writeln!(text, "{:<16}{tools} estimated in tool descriptions", "");
        }
        let net = &self.network;
        let _ = writeln!(
            text,
            "{:<16}{} used ({} mode), {} requests blocked, {} from cache",
            "data",
            bytes(net.bytes_used),
            self.data_mode.name(),
            net.requests_blocked,
            net.requests_cached
        );
        for download in &self.largest {
            let _ = writeln!(
                text,
                "{:<16}{} {} from {}",
                "",
                bytes(download.bytes),
                download.kind,
                download.site
            );
        }
        let price = match self.estimated_price {
            Some(price) => format!("{price:.6} estimated, for Saccade output only"),
            None => "unknown; set price_per_million_tokens in saccade.toml".to_owned(),
        };
        let _ = write!(text, "{:<16}{price}", "price");
        text
    }
}

#[allow(clippy::cast_precision_loss)]
fn bytes(count: u64) -> String {
    match count {
        0..1_000 => format!("{count} B"),
        1_000..1_000_000 => format!("{:.1} kB", count as f64 / 1e3),
        _ => format!("{:.1} MB", count as f64 / 1e6),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_values_are_left_out() {
        let receipt = Receipt {
            protocol: "0.2".to_owned(),
            task: None,
            success: false,
            steps: 2,
            steps_passed: 1,
            stopped_by: Some("covered_by".to_owned()),
            tokens: TokenCosts {
                output_estimated: 540,
                tool_descriptions_estimated: None,
                counter: "o200k_base".to_owned(),
            },
            network: NetworkTotals {
                bytes_used: 412_300,
                ..NetworkTotals::default()
            },
            duration_ms: 2_140,
            data_mode: DataMode::Lite,
            estimated_price: None,
            largest: Vec::new(),
        };
        let json = serde_json::to_string(&receipt).unwrap();
        assert!(!json.contains("price") && !json.contains("tool_descriptions"));
        assert_eq!(serde_json::from_str::<Receipt>(&json).unwrap(), receipt);
        let text = receipt.render_text();
        assert!(text.contains("412.3 kB used (lite mode)") && text.contains("unknown"));
        assert_eq!(price(2_000_000, Some(1.5)), Some(3.0));
        assert_eq!(price(5, None), None);
    }
}

//! The settings file, `saccade.toml`.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::net::DataMode;
use crate::policy::DEFAULT_CONFIRM;

/// Settings of a session. Command options override the file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Token limit of one reply.
    pub max_tokens: usize,
    /// What to download.
    pub data: DataMode,
    /// Types or sites to download although the data mode blocks them.
    pub data_allow: Vec<String>,
    /// Websites the browser may open. Empty allows all.
    pub allowed_sites: Vec<String>,
    /// Words in the name of a control that stop an action until it is approved.
    pub confirm: Vec<String>,
    /// Price used for the cost estimate. Without it, receipts show no price.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price_per_million_tokens: Option<f64>,
    /// Spending limits of a session.
    pub limits: Limits,
}

/// Spending limits. A session stops between steps when one is reached.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    /// Tokens in everything Saccade returned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens: Option<u64>,
    /// Bytes received from the network.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// Seconds since the session started.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seconds: Option<u64>,
    /// Estimated price. Needs `price_per_million_tokens`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<f64>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            max_tokens: 800,
            data: DataMode::default(),
            data_allow: Vec::new(),
            allowed_sites: Vec::new(),
            confirm: DEFAULT_CONFIRM.map(str::to_owned).into(),
            price_per_million_tokens: None,
            limits: Limits::default(),
        }
    }
}

impl Settings {
    /// Read settings from a file, or from `saccade.toml` in the current folder when it exists.
    ///
    /// # Errors
    ///
    /// Returns `invalid_settings` for a missing chosen file, an unknown name or an impossible value.
    pub fn load(chosen: Option<&Path>) -> Result<Self> {
        let path = chosen.unwrap_or(Path::new("saccade.toml"));
        if chosen.is_none() && !path.exists() {
            return Ok(Self::default());
        }
        let problem = |text: String| {
            Error::browser("invalid_settings", format!("{}: {text}", path.display()))
        };
        let text = std::fs::read_to_string(path).map_err(|error| problem(error.to_string()))?;
        Self::parse(&text).map_err(|error| problem(error.to_string()))
    }

    /// Read settings from text.
    ///
    /// # Errors
    ///
    /// Returns `invalid_settings` for an unknown name or an impossible value.
    pub fn parse(text: &str) -> Result<Self> {
        let problem = |text: String| Error::browser("invalid_settings", text);
        let settings: Self =
            toml::from_str(text).map_err(|error| problem(error.message().to_owned()))?;
        let bad_price =
            |price: Option<f64>| price.is_some_and(|price| !(price >= 0.0 && price.is_finite()));
        if settings.max_tokens == 0 {
            return Err(problem("max_tokens must be greater than zero".to_owned()));
        }
        if bad_price(settings.price_per_million_tokens) || bad_price(settings.limits.price) {
            return Err(problem("a price must be zero or more".to_owned()));
        }
        if settings.limits.price.is_some() && settings.price_per_million_tokens.is_none() {
            return Err(problem(
                "limits.price needs price_per_million_tokens".to_owned(),
            ));
        }
        Ok(settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mistakes_are_refused() {
        let good = "data = 'text'\nallowed_sites = ['a.test']\n[limits]\nbytes = 10\n";
        let settings = Settings::parse(good).unwrap();
        assert_eq!(settings.data, DataMode::Text);
        assert_eq!(settings.limits.bytes, Some(10));
        assert!(settings.confirm.contains(&"pay".to_owned()));

        for bad in [
            "alowed_sites = ['a.test']",
            "data = 'light'",
            "max_tokens = 0",
            "price_per_million_tokens = -1.0",
            "[limits]\nprice = 1.0",
            "[limits]\nbytse = 1",
        ] {
            let problem = Settings::parse(bad).unwrap_err();
            assert_eq!(problem.code(), "invalid_settings", "{bad}");
        }
    }
}

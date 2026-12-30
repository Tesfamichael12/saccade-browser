//! Token counting abstractions.
//!
//! Saccade controls the size of its own output. It cannot observe the model's full prompt or
//! bill, and tokenizers differ between model providers and between languages. The default
//! [`ApproxTokenCounter`] is therefore an explicit, deterministic estimate, not a billing
//! figure. Callers who need model-specific accounting can supply another [`TokenCounter`].

/// Counts tokens in a piece of text.
pub trait TokenCounter: Send + Sync {
    /// Human-readable identifier recorded in receipts and observation envelopes.
    fn name(&self) -> &'static str;

    /// Estimate or compute the number of tokens in `text`.
    fn count(&self, text: &str) -> usize;
}

/// A deterministic approximation: `ceil(number of Unicode scalar values / chars_per_token)`.
///
/// This is cheap and dependency-free. It is not a model tokenizer; Amharic and other non-Latin
/// scripts can tokenize far less efficiently in real models. Use a model-specific counter for
/// benchmark accounting when exact provider numbers are required.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApproxTokenCounter {
    chars_per_token: usize,
}

impl ApproxTokenCounter {
    /// Default characters-per-token ratio used by the approximation.
    pub const DEFAULT_CHARS_PER_TOKEN: usize = 4;

    /// Create a counter with the given ratio. Values below one are clamped to one.
    #[must_use]
    pub fn new(chars_per_token: usize) -> Self {
        Self {
            chars_per_token: chars_per_token.max(1),
        }
    }
}

impl Default for ApproxTokenCounter {
    fn default() -> Self {
        Self::new(Self::DEFAULT_CHARS_PER_TOKEN)
    }
}

impl TokenCounter for ApproxTokenCounter {
    fn name(&self) -> &'static str {
        "approx-chars-per-token"
    }

    fn count(&self, text: &str) -> usize {
        if text.is_empty() {
            return 0;
        }
        let characters = text.chars().count();
        characters.div_ceil(self.chars_per_token)
    }
}

#[cfg(test)]
mod tests {
    use super::{ApproxTokenCounter, TokenCounter};

    #[test]
    fn empty_text_costs_zero_tokens() {
        assert_eq!(ApproxTokenCounter::default().count(""), 0);
    }

    #[test]
    fn counts_by_unicode_scalar_value() {
        let counter = ApproxTokenCounter::default();
        assert_eq!(counter.count("abcd"), 1);
        assert_eq!(counter.count("abcde"), 2);
        assert_eq!(counter.count("ሰላም"), 1);
    }

    #[test]
    fn zero_ratio_is_clamped() {
        let counter = ApproxTokenCounter::new(0);
        assert_eq!(counter.count("ab"), 2);
    }
}

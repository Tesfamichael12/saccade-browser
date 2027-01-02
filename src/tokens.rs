//! Token counting abstractions.
//!
//! Saccade controls the size of its own output. It cannot observe the model's full prompt or
//! bill, and tokenizers differ between model providers and between languages. The default
//! [`O200kTokenCounter`] is exact for models that use `o200k_base` and an estimate for all others,
//! including Claude. [`ApproxTokenCounter`] is a fast guess for tests and comparisons. Callers who
//! need other accounting can supply their own [`TokenCounter`].

/// Counts tokens in a piece of text.
pub trait TokenCounter: Send + Sync {
    /// Human-readable identifier recorded in receipts and observation envelopes.
    fn name(&self) -> &'static str;

    /// Estimate or compute the number of tokens in `text`.
    fn count(&self, text: &str) -> usize;

    /// Whether `text` has at most `limit` tokens.
    ///
    /// Must agree with [`TokenCounter::count`]. Override it when a counter can stop early.
    fn fits(&self, text: &str, limit: usize) -> bool {
        self.count(text) <= limit
    }
}

/// Counts tokens with OpenAI's `o200k_base` vocabulary, which is built into the program.
///
/// Page text that spells a special token, such as `<|endoftext|>`, is counted as ordinary text.
/// The vocabulary is loaded on first use and then shared.
///
/// Text longer than 64 KiB is counted in pieces and the counts are added, which can differ from
/// one single count by a few tokens per piece. The tokenizer's pattern matcher runs out of stack on
/// millions of repeated spaces, and a web page must not be able to crash the program.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct O200kTokenCounter;

impl O200kTokenCounter {
    /// Build the vocabulary in the background. It takes almost 0.1 s, which a starting browser hides.
    pub fn prepare() {
        std::thread::spawn(tiktoken_rs::o200k_base_singleton);
    }
}

impl TokenCounter for O200kTokenCounter {
    fn name(&self) -> &'static str {
        "o200k_base"
    }

    fn count(&self, text: &str) -> usize {
        let tokenizer = tiktoken_rs::o200k_base_singleton();
        pieces(text)
            .map(|piece| tokenizer.count_ordinary(piece))
            .sum()
    }

    fn fits(&self, text: &str, limit: usize) -> bool {
        let tokenizer = tiktoken_rs::o200k_base_singleton();
        pieces(text)
            .try_fold(limit, |left, piece| {
                let count = tokenizer.count_ordinary_up_to(piece, left)?;
                Some(left - count)
            })
            .is_some()
    }
}

/// Split text into pieces of at most 64 KiB without cutting a character in half.
fn pieces(mut text: &str) -> impl Iterator<Item = &str> {
    const MAX_BYTES: usize = 64 * 1024;
    std::iter::from_fn(move || {
        if text.is_empty() {
            return None;
        }
        let (piece, rest) = text.split_at(text.floor_char_boundary(MAX_BYTES));
        text = rest;
        Some(piece)
    })
}

/// A deterministic approximation: `ceil(number of Unicode scalar values / chars_per_token)`.
///
/// This is cheap and needs no vocabulary. It is not a model tokenizer: it counts Amharic several
/// times too low, so a budget measured with it does not protect an agent reading Amharic pages.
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
    use super::{ApproxTokenCounter, O200kTokenCounter, TokenCounter, pieces};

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
    fn o200k_counts_real_tokens() {
        let counter = O200kTokenCounter;
        assert_eq!(counter.count(""), 0);
        assert_eq!(counter.count("hello world"), 2);
        // Spelled by a page, this is seven ordinary tokens and not one control token.
        assert_eq!(counter.count("<|endoftext|>"), 7);
    }

    #[test]
    fn o200k_counts_amharic_far_above_the_approximation() {
        let text = "\u{1230}\u{120b}\u{121d} \u{1208}\u{12d3}\u{1208}\u{121d} ".repeat(10);
        let real = O200kTokenCounter.count(&text);
        let guess = ApproxTokenCounter::default().count(&text);
        assert!(real > 4 * guess, "real {real}, guess {guess}");
    }

    #[test]
    fn fits_agrees_with_count() {
        let counter = O200kTokenCounter;
        for text in [
            "",
            "pay",
            "a b c d e f",
            "\u{1230}\u{120b}\u{121d}",
            "   \n\n  x",
        ] {
            let count = counter.count(text);
            assert!(counter.fits(text, count), "{text:?}");
            assert!(count == 0 || !counter.fits(text, count - 1), "{text:?}");
        }
    }

    #[test]
    fn hostile_text_is_counted_without_failing() {
        for text in ["a", " ", "\n", "\u{1230}", "e\u{301}", "!?"] {
            assert!(O200kTokenCounter.count(&text.repeat(5_000)) > 0);
        }
        // Without pieces, this much repeated space overflows the tokenizer's stack.
        assert!(O200kTokenCounter.count(&" ".repeat(3_000_000)) > 0);
        assert!(!O200kTokenCounter.fits(&" ".repeat(3_000_000), 100));
    }

    #[test]
    fn long_text_is_split_without_losing_or_cutting_characters() {
        let text = "a\u{1230}\u{1f600}".repeat(20_000);
        let parts: Vec<&str> = pieces(&text).collect();
        assert!(parts.len() > 1);
        assert!(parts.iter().all(|part| part.len() <= 64 * 1024));
        assert_eq!(parts.concat(), text);
    }

    #[test]
    fn zero_ratio_is_clamped() {
        let counter = ApproxTokenCounter::new(0);
        assert_eq!(counter.count("ab"), 2);
    }
}

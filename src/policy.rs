//! Rules about where the browser may go and which actions need a person's approval.

use std::hash::{DefaultHasher, Hash, Hasher};

/// Words that stop an action by default. The Amharic words mean pay, delete and send.
pub const DEFAULT_CONFIRM: [&str; 7] = ["pay", "delete", "send", "transfer", "ክፈል", "ሰርዝ", "ላክ"];

/// Websites the browser may open. Empty means every website.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sites(pub Vec<String>);

impl Sites {
    /// Check an address as reported by the browser.
    ///
    /// `example.com` allows only that name, `*.example.com` allows every name below it, and a rule
    /// may end with a port. Once a list is set, only web addresses are allowed.
    #[must_use]
    pub fn allow(&self, url: &str) -> bool {
        if self.0.is_empty() || url == "about:blank" || url.is_empty() {
            return true;
        }
        let Some((host, port)) = host_and_port(url) else {
            return false;
        };
        self.0.iter().any(|rule| {
            let rule = rule.trim().to_ascii_lowercase();
            let (name, wanted_port) = match rule.rsplit_once(':') {
                Some((name, port)) if port.bytes().all(|byte| byte.is_ascii_digit()) => {
                    (name, Some(port))
                }
                _ => (rule.as_str(), None),
            };
            let named = match name.strip_prefix("*.") {
                Some(parent) => host
                    .strip_suffix(parent)
                    .is_some_and(|rest| rest.ends_with('.')),
                None => host == name,
            };
            named && wanted_port.is_none_or(|wanted| wanted == port)
        })
    }
}

/// Host name and port of a web address, in lower case.
fn host_and_port(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let default = match scheme.to_ascii_lowercase().as_str() {
        "http" | "ws" => "80",
        "https" | "wss" => "443",
        _ => return None,
    };
    let host = rest.split(['/', '?', '#', '\\']).next()?;
    let host = host.rsplit('@').next()?.to_ascii_lowercase();
    match host.rsplit_once(':') {
        Some((name, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => {
            Some((name.to_owned(), port.to_owned()))
        }
        _ => Some((host, default.to_owned())),
    }
}

/// Host and port of an address, for messages. Never contains a path, query or login.
#[must_use]
pub fn site(url: &str) -> String {
    match host_and_port(url) {
        Some((host, port)) if port == "80" || port == "443" => host,
        Some((host, port)) => format!("{host}:{port}"),
        None => url.split(':').next().unwrap_or_default().to_owned(),
    }
}

/// The first rule word found in the name of a control.
///
/// Words in Latin letters must match a whole word, so "pay" does not match "display". Other scripts
/// often join words and endings, so there any occurrence counts.
#[must_use]
pub fn risky_word<'a>(name: &str, words: &'a [String]) -> Option<&'a str> {
    let name = name.to_lowercase();
    words.iter().map(String::as_str).find(|word| {
        let wanted = word.trim().to_lowercase();
        if wanted.is_empty() {
            return false;
        }
        if !wanted.is_ascii() {
            return name.contains(&wanted);
        }
        name.match_indices(&wanted).any(|(start, found)| {
            let before = name[..start].chars().next_back();
            let after = name[start + found.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
    })
}

/// A short code for one exact action. Any difference in the parts gives another code.
///
/// It is not a secret and proves nothing about who approved. It only makes sure that an approval
/// cannot be used for something else.
#[must_use]
pub fn approval_code(parts: &[&str]) -> String {
    let mut hasher = DefaultHasher::new();
    parts.hash(&mut hasher);
    format!("{:08x}", hasher.finish() & 0xffff_ffff)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites_match_exactly() {
        let sites = Sites(vec![
            "example.com".to_owned(),
            "*.example.org".to_owned(),
            "localhost:8000".to_owned(),
        ]);
        for allowed in [
            "https://example.com/a?b",
            "http://EXAMPLE.com:8080/",
            "https://shop.example.org/",
            "https://a.b.example.org/",
            "http://localhost:8000/x",
            "about:blank",
        ] {
            assert!(sites.allow(allowed), "{allowed}");
        }
        for refused in [
            "https://notexample.com/",
            "https://example.com.evil.test/",
            "https://example.com@evil.test/",
            "https://evil.test/?example.com",
            "https://evil.test\\@example.com/",
            "https://example.org/",
            "https://badexample.org/",
            "http://localhost:8001/",
            "file:///etc/passwd",
            "data:text/html,hi",
        ] {
            assert!(!sites.allow(refused), "{refused}");
        }
        assert!(Sites::default().allow("file:///tmp/page.html"));
    }

    #[test]
    fn risky_words_are_whole_words() {
        let words: Vec<String> = DEFAULT_CONFIRM.map(str::to_owned).into();
        assert_eq!(risky_word("Pay now", &words), Some("pay"));
        assert_eq!(risky_word("DELETE?", &words), Some("delete"));
        assert_eq!(risky_word("አሁን ክፈል", &words), Some("ክፈል"));
        assert_eq!(risky_word("Display settings", &words), None);
        assert_eq!(risky_word("Payments", &words), None);
    }
}

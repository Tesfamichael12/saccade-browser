//! Finding secrets and removing them, in every shape they can take.
//!
//! Only secrets that were typed or that have a telling name can be recognized. A name, a message or
//! an account balance on a page looks like any other text.

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE};

use crate::observation::escape_text;

/// Shorter secrets cannot be removed everywhere without removing ordinary text too.
const MIN_CHARS: usize = 4;
/// A value with a telling name, such as `token=1`, is only a real secret when it is long enough.
const MIN_NAMED_CHARS: usize = 8;
/// Parts of Base64 text shorter than this could be there by chance.
const MIN_ENCODED_CHARS: usize = 8;

/// Replace every secret in a text.
pub(crate) fn hide(text: &mut String, secrets: &[String], with: &str) {
    for secret in secrets.iter().filter(|s| s.chars().count() >= MIN_CHARS) {
        for shape in shapes(secret) {
            if text.contains(&shape) {
                *text = text.replace(&shape, with);
            }
        }
    }
}

/// Replace every secret in the content of a file. Very short ones are replaced only where they are
/// a complete value, such as `"123"` or `=123&`.
pub(crate) fn hide_in_file(data: &mut Vec<u8>, secrets: &[String], with: &str) {
    for secret in secrets.iter().filter(|secret| !secret.is_empty()) {
        let short = secret.chars().count() < MIN_CHARS;
        for shape in shapes(secret) {
            replace(data, shape.as_bytes(), with.as_bytes(), short);
        }
    }
}

fn replace(data: &mut Vec<u8>, wanted: &[u8], with: &[u8], only_whole: bool) {
    let ends = |byte: Option<&u8>| byte.is_none_or(|byte| b"\"'=&<>".contains(byte));
    let mut result = Vec::new();
    let (mut copied, mut start) = (0, 0);
    while let Some(found) = find(&data[start..], wanted) {
        let from = start + found;
        let to = from + wanted.len();
        let whole = ends(from.checked_sub(1).and_then(|i| data.get(i))) && ends(data.get(to));
        if whole || !only_whole {
            result.extend_from_slice(&data[copied..from]);
            result.extend_from_slice(with);
            copied = to;
        }
        start = to;
    }
    if copied > 0 {
        result.extend_from_slice(&data[copied..]);
        *data = result;
    }
}

fn find(data: &[u8], wanted: &[u8]) -> Option<usize> {
    let first = *wanted.first()?;
    let mut start = 0;
    while let Some(next) = data[start..].iter().position(|&byte| byte == first) {
        start += next;
        if data[start..].starts_with(wanted) {
            return Some(start);
        }
        start += 1;
    }
    None
}

/// The secret as it can appear in pages, addresses, forms, JSON and login headers.
fn shapes(secret: &str) -> Vec<String> {
    let encode = |keep: fn(u8) -> bool, space: &str| -> String {
        secret
            .bytes()
            .map(|byte| match byte {
                b' ' => space.to_owned(),
                byte if keep(byte) => char::from(byte).to_string(),
                byte => format!("%{byte:02X}"),
            })
            .collect()
    };
    let form = |byte: u8| byte.is_ascii_alphanumeric() || b"*-._".contains(&byte);
    let part = |byte: u8| byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte);
    let json = serde_json::to_string(secret).unwrap_or_default();
    let json = json.trim_matches('"').to_owned();
    let ascii_json = json.chars().fold(String::new(), |mut text, letter| {
        if letter.is_ascii() {
            text.push(letter);
        } else {
            for unit in letter.encode_utf16(&mut [0; 2]) {
                text.push_str(&format!("\\u{unit:04x}"));
            }
        }
        text
    });
    let html = secret.replace('&', "&amp;").replace('<', "&lt;");
    let html = html.replace('>', "&gt;");
    let mut all = vec![
        secret.to_owned(),
        escape_text(secret),
        encode(form, "+"),
        encode(part, "%20"),
        encode(form, "+").to_lowercase(),
        html.replace('"', "&quot;").replace('\'', "&#39;"),
        html.replace('"', "&#34;").replace('\'', "&#x27;"),
        html,
        ascii_json,
        json,
    ];
    // Base64 text depends on what stands before the secret, as in "name:password".
    for before in 0..3 {
        let bytes = [&vec![0; before], secret.as_bytes()].concat();
        let (from, to) = ((before * 8).div_ceil(6), bytes.len() * 8 / 6);
        if to >= from + MIN_ENCODED_CHARS {
            all.push(STANDARD.encode(&bytes)[from..to].to_owned());
            all.push(URL_SAFE.encode(&bytes)[from..to].to_owned());
        }
    }
    all.sort_by_key(|shape| std::cmp::Reverse(shape.len()));
    all.dedup();
    all
}

/// Whether the name of a field or parameter says that its value is a secret.
pub(crate) fn is_secret_name(name: &str) -> bool {
    let mut words = vec![String::new()];
    let mut lower_before = false;
    for letter in name.chars() {
        if !letter.is_alphanumeric() || (letter.is_uppercase() && lower_before) {
            words.push(String::new());
        }
        if letter.is_alphanumeric()
            && let Some(word) = words.last_mut()
        {
            word.extend(letter.to_lowercase());
        }
        lower_before = letter.is_lowercase();
    }
    let all: String = words.concat();
    let inside = [
        "password",
        "passwd",
        "secret",
        "token",
        "apikey",
        "accesskey",
        "credential",
        "signature",
        "sessionid",
        "csrf",
        "xsrf",
    ];
    let whole = [
        "pwd", "auth", "session", "sid", "sig", "otp", "pin", "cvc", "cvv", "nonce", "jwt",
    ];
    inside.iter().any(|part| all.contains(part))
        || words.iter().any(|word| whole.contains(&word.as_str()))
}

/// Parts of an address query or a submitted form: name, value as written and decoded value.
fn pairs(query: &str) -> impl Iterator<Item = (&str, &str, String)> {
    query.split('&').map(|pair| {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        (name, value, decode(value))
    })
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut result = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let code = bytes
            .get(index + 1..index + 3)
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match (bytes[index], code) {
            (b'%', Some(byte)) => {
                result.push(byte);
                index += 2;
            }
            (b'+', _) => result.push(b' '),
            (byte, _) => result.push(byte),
        }
        index += 1;
    }
    String::from_utf8_lossy(&result).into_owned()
}

/// An address without its part after `#`, with parameters in a fixed order and without the values
/// of parameters that are secrets by name.
pub(crate) fn clean_address(url: &str, with: &str) -> String {
    let url = url.split('#').next().unwrap_or_default();
    let Some((place, query)) = url.split_once('?') else {
        return url.to_owned();
    };
    let mut parts: Vec<String> = pairs(query)
        .map(|(name, value, _)| {
            if value.is_empty() {
                name.to_owned()
            } else if is_secret_name(name) {
                format!("{name}={with}")
            } else {
                format!("{name}={value}")
            }
        })
        .collect();
    parts.sort();
    format!("{place}?{}", parts.join("&"))
}

/// Secrets in the query of an address, recognized by their names.
pub(crate) fn in_address(url: &str) -> Vec<String> {
    let url = url.split('#').next().unwrap_or_default();
    url.split_once('?')
        .map(|(_, query)| in_form(query))
        .unwrap_or_default()
}

/// Secrets in a submitted form, recognized by their names.
pub(crate) fn in_form(form: &str) -> Vec<String> {
    pairs(form)
        .filter(|(name, _, value)| is_secret_name(name) && is_long(value))
        .map(|(_, _, value)| value)
        .collect()
}

fn is_long(value: &str) -> bool {
    value.chars().count() >= MIN_NAMED_CHARS
}

/// Secrets in a page or a JSON text, recognized by the kind or name of their field.
pub(crate) fn in_text(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for tag in ["<input", "<meta", "<INPUT", "<META"] {
        for (start, _) in text.match_indices(tag) {
            found.extend(in_tag(&text[start + tag.len()..]));
        }
    }
    // "name" : "value"
    let mut rest = text;
    while let Some(colon) = rest.find(':') {
        let (before, after) = (&rest[..colon], &rest[colon + 1..]);
        rest = after;
        let Some(before) = before.trim_end().strip_suffix('"') else {
            continue;
        };
        let name = before.rsplit('"').next().unwrap_or_default();
        let value = after.trim_start();
        if name.len() > 64 || !value.starts_with('"') || !is_secret_name(name) {
            continue;
        }
        let mut reader = serde_json::Deserializer::from_str(value).into_iter::<String>();
        if let Some(Ok(value)) = reader.next()
            && is_long(&value)
        {
            found.push(value);
        }
    }
    found
}

/// The secret value of one HTML tag, when it has one.
fn in_tag(mut text: &str) -> Option<String> {
    let (mut name, mut kind, mut purpose, mut value) =
        <(String, String, String, String)>::default();
    loop {
        text = text.trim_start_matches(|letter: char| letter.is_whitespace() || letter == '/');
        let end = text.find(|letter: char| letter.is_whitespace() || "=>".contains(letter))?;
        let attribute = text[..end].to_lowercase();
        text = text[end..].trim_start();
        if attribute.is_empty() && text.starts_with('>') {
            break;
        }
        let Some(after) = text.strip_prefix('=') else {
            continue;
        };
        let after = after.trim_start();
        let (content, rest) = match after.chars().next()? {
            quote @ ('"' | '\'') => after[1..].split_once(quote)?,
            _ => after.split_at(after.find(|c: char| c.is_whitespace() || c == '>')?),
        };
        text = rest;
        let content = content
            .replace("&quot;", "\"")
            .replace("&#39;", "'")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&");
        match attribute.as_str() {
            "name" | "id" if !is_secret_name(&name) => name = content,
            "type" => kind = content.to_lowercase(),
            "autocomplete" => purpose = content.to_lowercase(),
            "value" | "content" => value = content,
            _ => {}
        }
    }
    let typed = kind == "password"
        || purpose.split_whitespace().any(|word| {
            word.starts_with("cc-") || word.ends_with("-password") || word == "one-time-code"
        });
    let named = is_secret_name(&name) && is_long(&value);
    ((typed || named) && !value.is_empty()).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_removed_in_every_shape() {
        let secret = "pä ss&\"1'<x>/+?";
        let encoded = |before: &str| STANDARD.encode(format!("{before}{secret}-after"));
        let text = [
            secret.to_owned(),
            serde_json::to_string(secret).unwrap(),
            "p\\u00e4 ss&\\\"1'<x>/+?".to_owned(),
            "p%C3%A4+ss%26%221%27%3Cx%3E%2F%2B%3F".to_owned(),
            "p%c3%a4+ss%26%221%27%3cx%3e%2f%2b%3f".to_owned(),
            "pä ss&amp;&quot;1&#39;&lt;x&gt;/+?".to_owned(),
            encoded(""),
            encoded("a"),
            encoded("me:"),
            encoded("abc:"),
        ]
        .join("\n");
        let mut data = text.clone().into_bytes();
        hide_in_file(&mut data, &[secret.to_owned()], "GONE");
        let data = String::from_utf8(data).unwrap();
        assert!(data.lines().all(|line| line.contains("GONE")), "{data}");
        for line in data.lines() {
            assert!(!line.contains("ss"), "{line}");
        }
    }

    #[test]
    fn short_secrets_are_removed_only_as_whole_values() {
        let mut data = b"<i>1234</i> x=123&y \"123\" 0123".to_vec();
        hide_in_file(&mut data, &["123".to_owned()], "GONE");
        assert_eq!(data, b"<i>1234</i> x=GONE&y \"GONE\" 0123");
    }

    #[test]
    fn telling_names() {
        for name in [
            "access_token",
            "apiKey",
            "X-Auth",
            "sessionId",
            "sid",
            "PIN",
            "csrf-token",
            "userPassword",
        ] {
            assert!(is_secret_name(name), "{name}");
        }
        for name in ["author", "shipping", "side", "design", "q", "opinion", ""] {
            assert!(!is_secret_name(name), "{name}");
        }
    }

    #[test]
    fn secrets_are_found_by_field() {
        let page = r#"<meta name=csrf-token content="abcdefgh1"><meta name=author content="Abebe Kebede">
            <input type="password" value="pw"><input value='4111 1111' autocomplete="billing cc-number">
            <input name=q value="ordinary words"><input type=hidden name=token value=unquoted-value>
            <input name="a" value="Tom &amp; Jerry" type=password> <input broken
            {"refreshToken" : "json-\u0041-value", "name": "not secret at all", "pin": "1"}"#;
        assert_eq!(
            in_text(page),
            [
                "pw",
                "4111 1111",
                "unquoted-value",
                "Tom & Jerry",
                "abcdefgh1",
                "json-A-value"
            ]
        );
        assert_eq!(
            in_address("https://a.test/?q=long+value&token=ab%20cdefgh#token=x"),
            ["ab cdefgh"]
        );
        assert_eq!(
            clean_address("https://a.test/p?z=1&token=abc&a=2&empty=#part", "GONE"),
            "https://a.test/p?a=2&empty&token=GONE&z=1"
        );
    }
}

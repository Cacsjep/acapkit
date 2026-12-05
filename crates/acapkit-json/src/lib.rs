//! JSON text written by hand. An app mostly writes JSON; requests carry small values in the query.

mod read;
pub use read::{parse, Value};

use std::fmt::Write as _;

/// A text as a JSON string, quotes included.
pub fn string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A number with at most `digits` decimals; not-a-number becomes null.
pub fn number(value: f64, digits: usize) -> String {
    if !value.is_finite() {
        return "null".into();
    }
    let text = format!("{value:.digits$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    }
}

pub fn strings(list: &[String]) -> String {
    format!("[{}]", list.iter().map(|s| string(s)).collect::<Vec<_>>().join(","))
}

pub fn option(value: Option<f64>, digits: usize) -> String {
    value.map(|v| number(v, digits)).unwrap_or_else(|| "null".into())
}

/// A list of documents that are JSON already.
pub fn list(items: &[String]) -> String {
    format!("[{}]", items.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_are_escaped() {
        assert_eq!(string("a\"b\\c\n\u{1}"), "\"a\\\"b\\\\c\\n\\u0001\"");
    }

    #[test]
    fn numbers_lose_empty_decimals() {
        assert_eq!(number(1.50, 2), "1.5");
        assert_eq!(number(2.0, 2), "2");
        assert_eq!(number(f64::NAN, 2), "null");
        assert_eq!(option(None, 1), "null");
    }
}

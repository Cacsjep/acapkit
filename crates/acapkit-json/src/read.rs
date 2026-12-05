//! Reading JSON text. Small on purpose: an app reads its own settings and the small documents a
//! page sends, nothing else.

use std::fmt::Write;

/// A JSON value. An object keeps its members in the order they were written.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    List(Vec<Value>),
    Object(Vec<(String, Value)>),
}

impl Value {
    /// A member of an object.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Object(members) => members.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Text(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Number(n) => Some(*n),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn as_list(&self) -> Option<&[Value]> {
        match self {
            Value::List(items) => Some(items),
            _ => None,
        }
    }
    pub fn members(&self) -> Option<&[(String, Value)]> {
        match self {
            Value::Object(members) => Some(members),
            _ => None,
        }
    }

    /// The value as JSON text. A whole number is written without a point.
    pub fn to_json(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }

    fn write(&self, out: &mut String) {
        match self {
            Value::Null => out.push_str("null"),
            Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Number(n) if !n.is_finite() => out.push_str("null"),
            Value::Number(n) if n.fract() == 0.0 && n.abs() < 9.0e15 => {
                let _ = write!(out, "{}", *n as i64);
            }
            Value::Number(n) => {
                let _ = write!(out, "{n}");
            }
            Value::Text(s) => out.push_str(&crate::string(s)),
            Value::List(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    item.write(out);
                }
                out.push(']');
            }
            Value::Object(members) => {
                out.push('{');
                for (i, (key, value)) in members.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_str(&crate::string(key));
                    out.push(':');
                    value.write(out);
                }
                out.push('}');
            }
        }
    }
}

impl From<&str> for Value {
    fn from(text: &str) -> Value {
        Value::Text(text.into())
    }
}
impl From<String> for Value {
    fn from(text: String) -> Value {
        Value::Text(text)
    }
}
impl From<f64> for Value {
    fn from(n: f64) -> Value {
        Value::Number(n)
    }
}
impl From<bool> for Value {
    fn from(b: bool) -> Value {
        Value::Bool(b)
    }
}

/// Reads JSON text. The error is a sentence that says where the text stops being JSON.
pub fn parse(text: &str) -> Result<Value, String> {
    let mut reader = Reader { bytes: text.as_bytes(), at: 0 };
    reader.space();
    let value = reader.value(0)?;
    reader.space();
    if reader.at != reader.bytes.len() {
        return Err(reader.wrong("something follows the value"));
    }
    Ok(value)
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

/// Lists and objects inside each other, at most this deep. Deeper text is refused, so that no
/// text can use up the stack.
const DEEPEST: usize = 64;

impl Reader<'_> {
    fn wrong(&self, what: &str) -> String {
        format!("This is not JSON: {what} at character {}", self.at + 1)
    }

    fn space(&mut self) {
        while matches!(self.bytes.get(self.at), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.at += 1;
        }
    }

    fn word(&mut self, word: &str, value: Value) -> Result<Value, String> {
        if self.bytes[self.at..].starts_with(word.as_bytes()) {
            self.at += word.len();
            Ok(value)
        } else {
            Err(self.wrong("an unknown word"))
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value, String> {
        if depth > DEEPEST {
            return Err(self.wrong("too many lists or objects inside each other"));
        }
        match self.bytes.get(self.at) {
            None => Err(self.wrong("the text ends too early")),
            Some(b'n') => self.word("null", Value::Null),
            Some(b't') => self.word("true", Value::Bool(true)),
            Some(b'f') => self.word("false", Value::Bool(false)),
            Some(b'"') => Ok(Value::Text(self.text()?)),
            Some(b'[') => {
                self.at += 1;
                let mut items = Vec::new();
                self.space();
                if self.bytes.get(self.at) == Some(&b']') {
                    self.at += 1;
                    return Ok(Value::List(items));
                }
                loop {
                    self.space();
                    items.push(self.value(depth + 1)?);
                    self.space();
                    match self.bytes.get(self.at) {
                        Some(b',') => self.at += 1,
                        Some(b']') => {
                            self.at += 1;
                            return Ok(Value::List(items));
                        }
                        _ => return Err(self.wrong("a list misses a comma or its end")),
                    }
                }
            }
            Some(b'{') => {
                self.at += 1;
                let mut members = Vec::new();
                self.space();
                if self.bytes.get(self.at) == Some(&b'}') {
                    self.at += 1;
                    return Ok(Value::Object(members));
                }
                loop {
                    self.space();
                    if self.bytes.get(self.at) != Some(&b'"') {
                        return Err(self.wrong("a name is expected"));
                    }
                    let key = self.text()?;
                    self.space();
                    if self.bytes.get(self.at) != Some(&b':') {
                        return Err(self.wrong("a colon is expected after a name"));
                    }
                    self.at += 1;
                    self.space();
                    let value = self.value(depth + 1)?;
                    members.push((key, value));
                    self.space();
                    match self.bytes.get(self.at) {
                        Some(b',') => self.at += 1,
                        Some(b'}') => {
                            self.at += 1;
                            return Ok(Value::Object(members));
                        }
                        _ => return Err(self.wrong("an object misses a comma or its end")),
                    }
                }
            }
            Some(b'-' | b'0'..=b'9') => {
                let start = self.at;
                while matches!(self.bytes.get(self.at), Some(b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')) {
                    self.at += 1;
                }
                // The slice holds only ASCII, so it is text.
                let text = std::str::from_utf8(&self.bytes[start..self.at]).unwrap_or("");
                match text.parse::<f64>() {
                    Ok(n) if n.is_finite() => Ok(Value::Number(n)),
                    _ => {
                        self.at = start;
                        Err(self.wrong("a number is written wrongly"))
                    }
                }
            }
            Some(_) => Err(self.wrong("a value is expected")),
        }
    }

    fn hex4(&mut self) -> Result<u32, String> {
        let digits = self.bytes.get(self.at..self.at + 4).and_then(|d| std::str::from_utf8(d).ok()).and_then(|d| u32::from_str_radix(d, 16).ok());
        match digits {
            Some(n) => {
                self.at += 4;
                Ok(n)
            }
            None => Err(self.wrong("four hex digits are expected after \\u")),
        }
    }

    fn text(&mut self) -> Result<String, String> {
        self.at += 1; // the opening quote
        let mut out: Vec<u8> = Vec::new();
        loop {
            match self.bytes.get(self.at) {
                None => return Err(self.wrong("a text has no end")),
                Some(b'"') => {
                    self.at += 1;
                    // The input was text and only whole characters were copied or added.
                    return String::from_utf8(out).map_err(|_| self.wrong("a text is not UTF-8"));
                }
                Some(b'\\') => {
                    self.at += 1;
                    let c = *self.bytes.get(self.at).ok_or_else(|| self.wrong("a text has no end"))?;
                    self.at += 1;
                    let plain = match c {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let first = self.hex4()?;
                            // A character outside the first 65536 comes as two halves.
                            let code = if (0xd800..0xdc00).contains(&first) {
                                if self.bytes.get(self.at..self.at + 2) != Some(b"\\u") {
                                    return Err(self.wrong("half a character"));
                                }
                                self.at += 2;
                                let second = self.hex4()?;
                                if !(0xdc00..0xe000).contains(&second) {
                                    return Err(self.wrong("half a character"));
                                }
                                0x10000 + ((first - 0xd800) << 10) + (second - 0xdc00)
                            } else {
                                first
                            };
                            char::from_u32(code).ok_or_else(|| self.wrong("half a character"))?
                        }
                        _ => return Err(self.wrong("an unknown escape")),
                    };
                    let mut buffer = [0u8; 4];
                    out.extend_from_slice(plain.encode_utf8(&mut buffer).as_bytes());
                }
                Some(c) if *c < 0x20 => return Err(self.wrong("a control character inside a text")),
                Some(c) => {
                    out.push(*c);
                    self.at += 1;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_kind_of_value() {
        let v = parse(r#" { "name": "Front \"door\"", "fps": 25, "gain": -1.5e1, "on": true, "off": false, "none": null, "list": [1, [2], {}], "empty": [] } "#).unwrap();
        assert_eq!(v.get("name").and_then(Value::as_str), Some("Front \"door\""));
        assert_eq!(v.get("fps").and_then(Value::as_f64), Some(25.0));
        assert_eq!(v.get("gain").and_then(Value::as_f64), Some(-15.0));
        assert_eq!(v.get("on").and_then(Value::as_bool), Some(true));
        assert_eq!(v.get("off").and_then(Value::as_bool), Some(false));
        assert_eq!(v.get("none"), Some(&Value::Null));
        assert_eq!(v.get("list").and_then(Value::as_list).map(<[Value]>::len), Some(3));
        assert_eq!(v.get("missing"), None);
    }

    #[test]
    fn reads_escapes_and_characters_of_any_language() {
        let v = parse(r#""a\n\t\u00e4\ud83d\ude00 \u00fc ß""#).unwrap();
        assert_eq!(v.as_str(), Some("a\n\t\u{e4}\u{1f600} \u{fc} ß"));
    }

    #[test]
    fn writes_what_it_read() {
        let text = r#"{"a":1,"b":[true,null,"x\"y"],"c":{"d":0.5},"e":-3}"#;
        assert_eq!(parse(text).unwrap().to_json(), text);
    }

    #[test]
    fn says_where_the_text_stops_being_json() {
        assert_eq!(parse("{\"a\":}").unwrap_err(), "This is not JSON: a value is expected at character 6");
        assert!(parse("[1,2").unwrap_err().contains("a list misses a comma or its end"));
        assert!(parse("{\"a\":1} x").unwrap_err().contains("something follows the value"));
        assert!(parse("\"abc").unwrap_err().contains("a text has no end"));
        assert!(parse("01x").is_err());
        assert!(parse("").unwrap_err().contains("the text ends too early"));
        assert!(parse("\"\\ud83d\"").unwrap_err().contains("half a character"));
        assert!(parse("nul").is_err());
    }

    #[test]
    fn refuses_text_that_is_nested_too_deep() {
        let deep = "[".repeat(100) + &"]".repeat(100);
        assert!(parse(&deep).unwrap_err().contains("too many lists"));
        let fine = "[".repeat(60) + &"]".repeat(60);
        assert!(parse(&fine).is_ok());
    }
}

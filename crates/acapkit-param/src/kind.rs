//! The type of a parameter, as the library and the manifest write it: "string:maxlen=64",
//! "int:min=0;max=100", "enum:1|Low,10|Medium", "bool:no,yes", "password", with the control
//! words "hidden:", "nosync:" and "readonly:" in front. The device uses the type to draw the
//! parameter in its own settings page; it does not check values against it.

use std::fmt;

#[derive(Debug, Clone, PartialEq)]
enum Base {
    Text,
    Whole {
        min: Option<i64>,
        max: Option<i64>,
        range: String,
    },
    Flag {
        off: String,
        on: String,
    },
    Choice(Vec<(String, String)>),
    Password,
    Raw(String),
}

/// The type of a parameter. Made with [`Type::text`], [`Type::whole`], [`Type::flag`],
/// [`Type::choice`], [`Type::password`] or [`Type::raw`], then narrowed and marked.
#[derive(Debug, Clone, PartialEq)]
pub struct Type {
    base: Base,
    max_len: Option<usize>,
    hidden: bool,
    no_sync: bool,
    read_only: bool,
}

impl Type {
    fn of(base: Base) -> Type {
        Type {
            base,
            max_len: None,
            hidden: false,
            no_sync: false,
            read_only: false,
        }
    }

    /// A text: "string". Every Unicode character is allowed.
    pub fn text() -> Type {
        Type::of(Base::Text)
    }

    /// A whole number: "int".
    pub fn whole() -> Type {
        Type::of(Base::Whole {
            min: None,
            max: None,
            range: String::new(),
        })
    }

    /// Off or on, kept as "no" and "yes": "bool:no,yes". A checkbox in the device's settings page.
    pub fn flag() -> Type {
        Type::flag_words("no", "yes")
    }

    /// Off or on with words of your own. The first is the one for off.
    pub fn flag_words(off: &str, on: &str) -> Type {
        Type::of(Base::Flag {
            off: off.into(),
            on: on.into(),
        })
    }

    /// One of several values, each with the name shown for it: "enum:1|Low,10|Medium". A name
    /// that equals its value is left out.
    pub fn choice(options: &[(&str, &str)]) -> Type {
        assert!(!options.is_empty(), "a choice needs an option");
        for (value, name) in options {
            assert!(
                !value.contains([',', '|']) && !name.contains([',', '|']),
                "an option may not hold , or |: {value} {name}"
            );
        }
        Type::of(Base::Choice(
            options
                .iter()
                .map(|(v, n)| (v.to_string(), n.to_string()))
                .collect(),
        ))
    }

    /// A text that is shown as stars and can be read through this library only, not through
    /// `param.cgi`: "password".
    pub fn password() -> Type {
        Type::of(Base::Password)
    }

    /// Any type as it is written, for the ones the header calls deprecated ("textarea", "IP",
    /// "radio:a,b") or a later one. Control words are still put in front.
    pub fn raw(written: &str) -> Type {
        Type::of(Base::Raw(written.into()))
    }

    /// The longest value in characters: "maxlen=". For a text, a whole number and a password.
    pub fn max_len(mut self, characters: usize) -> Type {
        assert!(
            matches!(self.base, Base::Text | Base::Whole { .. } | Base::Password),
            "only a text, a whole number and a password have a length"
        );
        self.max_len = Some(characters);
        self
    }

    /// The smallest whole number: "min=".
    pub fn min(mut self, smallest: i64) -> Type {
        match &mut self.base {
            Base::Whole { min, .. } => *min = Some(smallest),
            _ => panic!("only a whole number has a smallest value"),
        }
        self
    }

    /// The largest whole number: "max=".
    pub fn max(mut self, largest: i64) -> Type {
        match &mut self.base {
            Base::Whole { max, .. } => *max = Some(largest),
            _ => panic!("only a whole number has a largest value"),
        }
        self
    }

    /// The allowed whole numbers as single values and spans: "range=0,1024-65535". It takes the
    /// place of the smallest and the largest value.
    pub fn range(mut self, written: &str) -> Type {
        match &mut self.base {
            Base::Whole { range, .. } => *range = written.into(),
            _ => panic!("only a whole number has a range"),
        }
        self
    }

    /// Not shown in the device's own settings page: "hidden:".
    pub fn hidden(mut self) -> Type {
        self.hidden = true;
        self
    }

    /// A change lasts until the app is restarted or the parameters are loaded again: "nosync:".
    pub fn no_sync(mut self) -> Type {
        self.no_sync = true;
        self
    }

    /// Cannot be changed through this library nor through `param.cgi`, and is greyed out in the
    /// device's settings page: "readonly:".
    pub fn read_only(mut self) -> Type {
        self.read_only = true;
        self
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (on, word) in [
            (self.hidden, "hidden:"),
            (self.no_sync, "nosync:"),
            (self.read_only, "readonly:"),
        ] {
            if on {
                f.write_str(word)?;
            }
        }
        let len = self.max_len.map(|n| format!("maxlen={n}"));
        match &self.base {
            Base::Text | Base::Password => {
                f.write_str(if self.base == Base::Text {
                    "string"
                } else {
                    "password"
                })?;
                if let Some(len) = len {
                    write!(f, ":{len}")?;
                }
                Ok(())
            }
            Base::Whole { min, max, range } => {
                let mut parts: Vec<String> = len.into_iter().collect();
                if !range.is_empty() {
                    parts.push(format!("range={range}"));
                } else {
                    parts.extend(min.map(|n| format!("min={n}")));
                    parts.extend(max.map(|n| format!("max={n}")));
                }
                if parts.is_empty() {
                    f.write_str("int")
                } else {
                    write!(f, "int:{}", parts.join(";"))
                }
            }
            Base::Flag { off, on } => write!(f, "bool:{off},{on}"),
            Base::Choice(options) => {
                let list: Vec<String> = options
                    .iter()
                    .map(|(v, n)| {
                        if v == n || n.is_empty() {
                            v.clone()
                        } else {
                            format!("{v}|{n}")
                        }
                    })
                    .collect();
                write!(f, "enum:{}", list.join(","))
            }
            Base::Raw(written) => f.write_str(written),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Type;

    #[test]
    fn types_are_written_as_the_header_shows_them() {
        assert_eq!(Type::text().to_string(), "string");
        assert_eq!(Type::text().max_len(64).to_string(), "string:maxlen=64");
        assert_eq!(Type::whole().to_string(), "int");
        assert_eq!(Type::whole().min(0).to_string(), "int:min=0");
        assert_eq!(
            Type::whole().max_len(3).min(0).max(100).to_string(),
            "int:maxlen=3;min=0;max=100"
        );
        assert_eq!(
            Type::whole().max_len(5).range("0,1024-65535").to_string(),
            "int:maxlen=5;range=0,1024-65535"
        );
        assert_eq!(Type::flag().to_string(), "bool:no,yes");
        assert_eq!(Type::flag_words("off", "on").to_string(), "bool:off,on");
        assert_eq!(
            Type::choice(&[("TCPIP", "TCPIP"), ("HTTP", "HTTP"), ("OFF", "OFF")]).to_string(),
            "enum:TCPIP,HTTP,OFF"
        );
        assert_eq!(
            Type::choice(&[("1", "Low"), ("10", "Medium"), ("30", "High")]).to_string(),
            "enum:1|Low,10|Medium,30|High"
        );
        assert_eq!(
            Type::password().max_len(64).to_string(),
            "password:maxlen=64"
        );
        assert_eq!(Type::raw("textarea").to_string(), "textarea");
    }

    #[test]
    fn control_words_go_in_front() {
        assert_eq!(Type::text().hidden().to_string(), "hidden:string");
        assert_eq!(Type::text().no_sync().to_string(), "nosync:string");
        assert_eq!(
            Type::whole().min(1).read_only().to_string(),
            "readonly:int:min=1"
        );
        assert_eq!(
            Type::flag().hidden().read_only().to_string(),
            "hidden:readonly:bool:no,yes"
        );
    }
}

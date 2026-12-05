//! Parameters as the settings of a form: `<ak-params>` shows and changes them like settings kept
//! in a file. A field's key is the parameter's name: a short one of the app's own, or a full
//! `root.` path of any parameter of the device.

use crate::Params;
use acapkit_data::{routes_at, Field, Keeper, Settings};
use acapkit_http::{App, Level};
use acapkit_json::Value;
use std::sync::{Arc, Mutex};

/// The two words a flag is kept with, as the parameter had them: no/yes, off/on, false/true, 0/1.
const WORDS: [(&str, &str); 4] = [("no", "yes"), ("off", "on"), ("false", "true"), ("0", "1")];

fn words_of(text: &str) -> (String, String) {
    let lower = text.to_ascii_lowercase();
    for (off, on) in WORDS {
        if lower == off || lower == on {
            // The parameter's own way of writing: "YES" stays in capitals.
            let same_case = |word: &str| {
                if text.chars().all(|c| !c.is_ascii_lowercase())
                    && text.chars().any(|c| c.is_ascii_uppercase())
                {
                    word.to_ascii_uppercase()
                } else {
                    word.to_string()
                }
            };
            return (same_case(off), same_case(on));
        }
    }
    ("no".into(), "yes".into())
}

struct Kept {
    params: Params,
    fields: Vec<Field>,
    /// Per field, the words of a flag.
    words: Mutex<Vec<(String, String)>>,
}

impl Kept {
    fn text(&self, i: usize, value: &Value) -> String {
        match value {
            Value::Bool(on) => {
                let words = self.words.lock().unwrap_or_else(|e| e.into_inner());
                if *on {
                    words[i].1.clone()
                } else {
                    words[i].0.clone()
                }
            }
            other => self.fields[i].to_text(other),
        }
    }
}

impl Keeper for Kept {
    fn keep(&self, changes: &[(&str, &Value)]) -> Result<(), String> {
        let texts: Vec<(&str, String)> = changes
            .iter()
            .filter_map(|(key, value)| {
                self.fields
                    .iter()
                    .position(|f| f.key() == *key)
                    .map(|i| (*key, self.text(i, value)))
            })
            .collect();
        let pairs: Vec<(&str, &str)> = texts.iter().map(|(k, v)| (*k, v.as_str())).collect();
        self.params.set_all(&pairs).map_err(|why| why.to_string())
    }
}

/// Settings whose values are parameters. Each field is read now; a change by the form is set as
/// a parameter, and a change of the parameter by anyone else (the device's own pages, `param.cgi`,
/// another app) reaches the settings and their listeners.
///
/// The second part of the answer lists what could not be read or does not fit its field, as
/// sentences. Such a field shows its default until the parameter is set.
///
/// A flag keeps the words the parameter has: yes and no, on and off, true and false, 1 and 0.
/// A field of a parameter the app may not change should be `read_only()`.
pub fn form(params: &Params, fields: Vec<Field>) -> (Arc<Settings>, Vec<String>) {
    let mut wrong = Vec::new();
    let mut values = Vec::new();
    let mut words = Vec::new();
    for field in &fields {
        let mut pair = ("no".to_string(), "yes".to_string());
        values.push(match params.get(field.key()) {
            Err(why) => {
                wrong.push(why.to_string());
                None
            }
            Ok(text) => {
                pair = words_of(&text);
                let value = field.from_text(&text);
                if value.is_none() {
                    wrong.push(format!(
                        "The parameter {} holds \"{text}\", which {} cannot show",
                        field.key(),
                        field.label()
                    ));
                }
                value
            }
        });
        words.push(pair);
    }
    let kept = Kept {
        params: params.clone(),
        fields: fields.clone(),
        words: Mutex::new(words),
    };
    let (settings, unfit) = Settings::kept_by(fields.clone(), values, Box::new(kept));
    wrong.extend(unfit);
    let settings = Arc::new(settings);
    for field in fields {
        let (target, shown) = (settings.clone(), field.clone());
        let heard = params.on_change(field.key(), move |name, text| {
            // A value the field cannot show is left out: the form keeps what it had.
            if let Some(value) = shown.from_text(text) {
                let _ = target.adopt(name, value);
            }
        });
        if let Err(why) = heard {
            wrong.push(why.to_string());
        }
    }
    (settings, wrong)
}

/// Adds `GET <path>` at the level `read` and `PUT <path>` at the level `write` for a form made
/// with [`form`]: point `<ak-params src="...">` at it.
pub fn form_routes(
    app: App,
    read: Level,
    write: Level,
    path: &str,
    settings: Arc<Settings>,
) -> App {
    routes_at(app, read, write, path, settings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    fn fields() -> Vec<Field> {
        vec![
            Field::text("Greeting", "Greeting"),
            Field::number("Level", "Level", 0.0, 100.0),
            Field::flag("Loud", "Loud"),
            Field::flag("Armed", "Armed"),
            Field::choice("Mode", "Mode", &[("day", "Day"), ("night", "Night")]),
            Field::text("root.Brand.ProdShortName", "Model").read_only(),
        ]
    }

    fn params() -> Params {
        Params::stand_in(
            "demo",
            &[
                ("Greeting", "hello"),
                ("Level", "30"),
                ("Loud", "yes"),
                ("Armed", "OFF"),
                ("Mode", "night"),
                ("root.Brand.ProdShortName", "AXIS Q1656"),
            ],
        )
    }

    #[test]
    fn a_form_reads_the_parameters_by_kind() {
        let (s, wrong) = form(&params(), fields());
        assert!(wrong.is_empty(), "{wrong:?}");
        assert_eq!(s.text("Greeting"), "hello");
        assert_eq!(s.number("Level"), 30.0);
        assert!(s.flag("Loud"));
        assert!(!s.flag("Armed"));
        assert_eq!(s.text("Mode"), "night");
        assert_eq!(s.text("root.Brand.ProdShortName"), "AXIS Q1656");
    }

    #[test]
    fn a_change_of_the_form_is_set_as_a_parameter_in_its_own_words() {
        let p = params();
        let (s, _) = form(&p, fields());
        s.set(&[
            ("Level", Value::Number(55.0)),
            ("Loud", Value::Bool(false)),
            ("Armed", Value::Bool(true)),
            ("Greeting", Value::Text("good day".into())),
        ])
        .unwrap();
        assert_eq!(p.get("Level").unwrap(), "55");
        assert_eq!(p.get("Loud").unwrap(), "no");
        assert_eq!(p.get("Armed").unwrap(), "ON");
        assert_eq!(p.get("Greeting").unwrap(), "good day");
        assert_eq!(
            s.set(&[("root.Brand.ProdShortName", Value::Text("x".into()))])
                .unwrap_err(),
            "Model cannot be changed"
        );
        assert_eq!(p.get("root.Brand.ProdShortName").unwrap(), "AXIS Q1656");
    }

    #[test]
    fn a_change_of_the_parameter_reaches_the_form_and_its_listeners() {
        let p = params();
        let (s, _) = form(&p, fields());
        let (tx, rx) = mpsc::channel();
        s.on_change(move |s| tx.send(s.number("Level")).unwrap());
        p.set("Level", "70").unwrap(); // as the device's own page would
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), 70.0);
        p.set("Level", "a lot").unwrap(); // not a number: the form keeps what it had
        p.set("Level", "71").unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), 71.0);
    }

    #[test]
    fn what_cannot_be_read_or_shown_is_said_and_gets_the_default() {
        let p = Params::stand_in("demo", &[("Level", "many"), ("Mode", "dusk")]);
        let (s, wrong) = form(
            &p,
            vec![
                Field::number("Level", "Level", 0.0, 100.0).default(5.0),
                Field::choice("Mode", "Mode", &[("day", "Day"), ("night", "Night")]),
                Field::text("Missing", "Missing"),
            ],
        );
        assert_eq!(s.number("Level"), 5.0);
        assert_eq!(s.text("Mode"), "day");
        assert_eq!(wrong.len(), 3, "{wrong:?}");
        assert!(
            wrong[0].contains("Level") && wrong[0].contains("many"),
            "{wrong:?}"
        );
    }
}

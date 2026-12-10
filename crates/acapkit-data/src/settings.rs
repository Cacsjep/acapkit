//! Settings: what the user sets, with a kind, limits and a default per field.

use crate::Folder;
use acapkit_http::{document, error, App, Level, Request};
use acapkit_json::{self as json, Value};
use std::sync::{Arc, Mutex};

/// The largest settings document a page may send.
const LARGEST: usize = 64 * 1024;

#[derive(Debug, Clone)]
enum Kind {
    Text { max: usize, lines: usize },
    Number { min: f64, max: f64, step: f64, unit: String },
    Flag,
    Choice(Vec<(String, String)>),
    Secret { max: usize },
}

/// One setting. Made with [`Field::text`], [`Field::number`], [`Field::flag`] or
/// [`Field::choice`], then given a hint, a group and a default.
#[derive(Debug, Clone)]
pub struct Field {
    key: String,
    label: String,
    hint: String,
    group: String,
    kind: Kind,
    default: Value,
    /// The default as the app gave it, before it was put onto the step: a step set afterwards puts it
    /// onto that one, so the order of `default` and `step` does not matter.
    asked: Option<Value>,
    read_only: bool,
    /// The field is shown only while another field has one of these values.
    when: Option<(String, Vec<String>)>,
}

impl Field {
    fn new(key: &str, label: &str, kind: Kind, default: Value) -> Field {
        // A dot is for the full path of a camera parameter: root.Brand.ProdShortName.
        assert!(!key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.'), "the key \"{key}\" may hold letters, digits, _ and . only");
        Field { key: key.into(), label: label.into(), hint: String::new(), group: String::new(), kind, default, asked: None, read_only: false, when: None }
    }

    /// A line of text, 200 characters at most unless [`Field::max`] says otherwise.
    pub fn text(key: &str, label: &str) -> Field {
        Field::new(key, label, Kind::Text { max: 200, lines: 1 }, Value::Text(String::new()))
    }

    /// A number between `min` and `max`. The default is `min`.
    pub fn number(key: &str, label: &str, min: f64, max: f64) -> Field {
        assert!(min <= max, "{key}: the smallest value is above the largest");
        Field::new(key, label, Kind::Number { min, max, step: 1.0, unit: String::new() }, Value::Number(min))
    }

    /// On or off. The default is off.
    pub fn flag(key: &str, label: &str) -> Field {
        Field::new(key, label, Kind::Flag, Value::Bool(false))
    }

    /// One of several, each given as (value, what the user reads). The default is the first.
    pub fn choice(key: &str, label: &str, options: &[(&str, &str)]) -> Field {
        assert!(!options.is_empty(), "{key}: a choice needs options");
        let first = options[0].0.to_string();
        Field::new(key, label, Kind::Choice(options.iter().map(|(v, l)| (v.to_string(), l.to_string())).collect()), Value::Text(first))
    }

    /// A text that is never sent to a page: a password, a token. The form shows an empty field;
    /// what the user types there takes the place of what is kept. 200 characters at most unless
    /// [`Field::max`] says otherwise.
    pub fn secret(key: &str, label: &str) -> Field {
        Field::new(key, label, Kind::Secret { max: 200 }, Value::Text(String::new()))
    }

    /// The field is shown and cannot be changed: a value the app only reports.
    pub fn read_only(mut self) -> Field {
        self.read_only = true;
        self
    }

    /// The key.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// What the user reads beside the field.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The value a text stands for in this field: "25" is a number in a number field, "yes",
    /// "on", "true" and "1" are on in a flag. `None` when the text is none of this field's kind.
    /// For values kept as text elsewhere, such as camera parameters.
    pub fn from_text(&self, text: &str) -> Option<Value> {
        match &self.kind {
            Kind::Number { .. } => text.trim().parse::<f64>().ok().filter(|n| n.is_finite()).map(Value::Number),
            Kind::Flag => match text.trim().to_ascii_lowercase().as_str() {
                "yes" | "on" | "true" | "1" => Some(Value::Bool(true)),
                "no" | "off" | "false" | "0" | "" => Some(Value::Bool(false)),
                _ => None,
            },
            Kind::Text { .. } | Kind::Choice(_) | Kind::Secret { .. } => Some(Value::Text(text.to_string())),
        }
    }

    /// A value as text: a number without needless decimals, a flag as "yes" or "no".
    pub fn to_text(&self, value: &Value) -> String {
        match value {
            Value::Text(text) => text.clone(),
            Value::Bool(on) => if *on { "yes" } else { "no" }.to_string(),
            other => other.to_json(),
        }
    }

    /// Shows the field only while the field `key` has one of `values`: a setting that belongs
    /// to one choice of another. A flag is "true" or "false", a number as it is written. The
    /// value is kept and checked all the same; only the form leaves the field out. When the
    /// field `key` is left out itself, this one is too: a field can hang on one that hangs on a third.
    pub fn when(mut self, key: &str, values: &[&str]) -> Field {
        assert!(key != self.key && !values.is_empty(), "{}: a field depends on another field and at least one value", self.key);
        self.when = Some((key.into(), values.iter().map(|v| v.to_string()).collect()));
        self
    }

    /// A sentence under the field.
    pub fn hint(mut self, hint: &str) -> Field {
        self.hint = hint.into();
        self
    }

    /// The heading the field is shown under. Fields with the same group stand together.
    pub fn group(mut self, group: &str) -> Field {
        self.group = group.into();
        self
    }

    /// The most characters of a text.
    pub fn max(mut self, characters: usize) -> Field {
        if let Kind::Text { max, .. } | Kind::Secret { max } = &mut self.kind {
            *max = characters;
        }
        self
    }

    /// Makes a text a field of several lines, this many high.
    pub fn lines(mut self, count: usize) -> Field {
        if let Kind::Text { lines, .. } = &mut self.kind {
            *lines = count.max(1);
        }
        self
    }

    /// The distance between two numbers the user can set: 1 for whole numbers, 0.1 for tenths.
    pub fn step(mut self, by: f64) -> Field {
        assert!(by > 0.0, "{}: a step is above zero", self.key);
        if let Kind::Number { step, .. } = &mut self.kind {
            *step = by;
        }
        let asked = self.asked.take().unwrap_or_else(|| self.default.clone());
        self.default(asked)
    }

    /// What a number counts: "fps", "s", "%".
    pub fn unit(mut self, word: &str) -> Field {
        if let Kind::Number { unit, .. } = &mut self.kind {
            *unit = word.into();
        }
        self
    }

    /// The value before the user sets one: a `&str`, an `f64` or a `bool`, fitting the kind.
    pub fn default(mut self, value: impl Into<Value>) -> Field {
        let value = value.into();
        match self.check(&value) {
            Ok(checked) => (self.default, self.asked) = (checked, Some(value)),
            Err(why) => panic!("the default of {} does not fit: {why}", self.key),
        }
        self
    }

    /// The value as it is kept, or a sentence that says why it is refused.
    fn check(&self, value: &Value) -> Result<Value, String> {
        let name = &self.label;
        match (&self.kind, value) {
            (Kind::Text { max, lines }, Value::Text(text)) => {
                if text.chars().count() > *max {
                    return Err(format!("{name} may be {max} characters long at most"));
                }
                if *lines == 1 && text.contains(['\n', '\r']) {
                    return Err(format!("{name} is one line"));
                }
                Ok(value.clone())
            }
            (Kind::Number { min, max, step, .. }, Value::Number(n)) => {
                if n < min || n > max {
                    return Err(format!("{name} is between {} and {}", Value::Number(*min).to_json(), Value::Number(*max).to_json()));
                }
                // Onto the step, counted from the smallest value, and without the dust of the division.
                let stepped = min + ((n - min) / step).round() * step;
                Ok(Value::Number((stepped.min(*max) * 1e9).round() / 1e9))
            }
            (Kind::Secret { max }, Value::Text(text)) => {
                if text.chars().count() > *max {
                    return Err(format!("{name} may be {max} characters long at most"));
                }
                if text.contains(['\n', '\r']) {
                    return Err(format!("{name} is one line"));
                }
                Ok(value.clone())
            }
            (Kind::Flag, Value::Bool(_)) => Ok(value.clone()),
            (Kind::Choice(options), Value::Text(text)) => {
                if options.iter().any(|(v, _)| v == text) {
                    Ok(value.clone())
                } else {
                    Err(format!("{name} has no choice \"{text}\""))
                }
            }
            (Kind::Text { .. } | Kind::Choice(_) | Kind::Secret { .. }, _) => Err(format!("{name} is a text")),
            (Kind::Number { .. }, _) => Err(format!("{name} is a number")),
            (Kind::Flag, _) => Err(format!("{name} is true or false")),
        }
    }

    fn to_json(&self) -> String {
        let mut out = format!("{{\"key\":{},\"label\":{}", json::string(&self.key), json::string(&self.label));
        let mut add = |name: &str, value: String| out.push_str(&format!(",\"{name}\":{value}"));
        if !self.hint.is_empty() {
            add("hint", json::string(&self.hint));
        }
        if !self.group.is_empty() {
            add("group", json::string(&self.group));
        }
        match &self.kind {
            Kind::Text { max, lines } => {
                add("kind", json::string("text"));
                add("max", max.to_string());
                if *lines > 1 {
                    add("lines", lines.to_string());
                }
            }
            Kind::Number { min, max, step, unit } => {
                add("kind", json::string("number"));
                add("min", Value::Number(*min).to_json());
                add("max", Value::Number(*max).to_json());
                add("step", Value::Number(*step).to_json());
                if !unit.is_empty() {
                    add("unit", json::string(unit));
                }
            }
            Kind::Flag => add("kind", json::string("flag")),
            Kind::Secret { max } => {
                add("kind", json::string("secret"));
                add("max", max.to_string());
            }
            Kind::Choice(options) => {
                add("kind", json::string("choice"));
                let list: Vec<String> = options.iter().map(|(v, l)| format!("{{\"value\":{},\"label\":{}}}", json::string(v), json::string(l))).collect();
                add("options", json::list(&list));
            }
        }
        if self.read_only {
            add("readonly", "true".to_string());
        }
        if let Some((key, values)) = &self.when {
            let values: Vec<String> = values.iter().map(|v| json::string(v)).collect();
            add("when", format!("{{\"key\":{},\"in\":{}}}", json::string(key), json::list(&values)));
        }
        // The default of a secret is not a thing to show.
        add("default", if matches!(self.kind, Kind::Secret { .. }) { json::string("") } else { self.default.to_json() });
        out.push('}');
        out
    }
}

type Listener = Box<dyn Fn(&Settings) + Send + Sync>;

/// Something other than a file of the app that keeps settings: camera parameters, for one.
pub trait Keeper: Send + Sync {
    /// Keeps the values that changed, each with its key. They have been checked. A refusal is a
    /// sentence for the user; nothing changes then.
    fn keep(&self, changes: &[(&str, &Value)]) -> Result<(), String>;
}

enum Kept {
    Memory,
    File(Folder, String),
    By(Box<dyn Keeper>),
}

/// The fields and their values. Share it with `Arc`: the routes change it and the app reads it.
pub struct Settings {
    fields: Vec<Field>,
    values: Mutex<Vec<Value>>,
    kept: Kept,
    listeners: Mutex<Vec<Listener>>,
}

impl Settings {
    /// Settings that live only as long as the app runs. Every value is its default.
    pub fn new(fields: Vec<Field>) -> Settings {
        for (i, field) in fields.iter().enumerate() {
            assert!(!fields[..i].iter().any(|f| f.key == field.key), "the key \"{}\" is used twice", field.key);
        }
        let values = fields.iter().map(|f| f.default.clone()).collect();
        Settings { fields, values: Mutex::new(values), kept: Kept::Memory, listeners: Mutex::new(Vec::new()) }
    }

    /// Settings kept in a file of the folder. What the file holds is checked like a change by the
    /// user: a value that no longer fits (the app was updated and a limit moved) gives way to the
    /// default, and a key the app no longer has is dropped. The second part of the answer says
    /// what was wrong with the file, when something was; the app goes on with defaults then.
    pub fn open(fields: Vec<Field>, folder: &Folder, file: &str) -> (Settings, Option<String>) {
        let mut settings = Settings::new(fields);
        settings.kept = Kept::File(folder.clone(), file.to_string());
        let wrong = match folder.read(file) {
            Ok(None) => None,
            Err(why) => Some(why),
            Ok(Some(text)) => match json::parse(&text) {
                Err(why) => Some(format!("{file} is set aside and defaults are used. {why}")),
                Ok(saved) => {
                    let mut values = settings.values.lock().unwrap_or_else(|e| e.into_inner());
                    for (i, field) in settings.fields.iter().enumerate() {
                        if let Some(Ok(value)) = saved.get(&field.key).map(|v| field.check(v)) {
                            values[i] = value;
                        }
                    }
                    None
                }
            },
        };
        (settings, wrong)
    }

    /// Settings kept by something else. `values` holds what is kept now, one per field in the
    /// order of the fields; `None`, or a value that does not fit, gives the default. The second
    /// part of the answer names the values that did not fit.
    pub fn kept_by(fields: Vec<Field>, values: Vec<Option<Value>>, keeper: Box<dyn Keeper>) -> (Settings, Vec<String>) {
        assert_eq!(fields.len(), values.len(), "one value per field");
        let mut settings = Settings::new(fields);
        settings.kept = Kept::By(keeper);
        let mut unfit = Vec::new();
        {
            let mut now = settings.values.lock().unwrap_or_else(|e| e.into_inner());
            for (i, value) in values.into_iter().enumerate() {
                match value.map(|v| settings.fields[i].check(&v)) {
                    Some(Ok(value)) => now[i] = value,
                    Some(Err(why)) => unfit.push(format!("{} is kept with a value that does not fit: {why}", settings.fields[i].key)),
                    None => {}
                }
            }
        }
        (settings, unfit)
    }

    /// Takes a value that was changed where the settings are kept, by someone else: it is
    /// checked, not kept again, and the listeners hear of it. A read-only field takes it too.
    pub fn adopt(&self, key: &str, value: Value) -> Result<(), String> {
        {
            let i = self.fields.iter().position(|f| f.key == key).ok_or_else(|| format!("There is no setting \"{key}\""))?;
            let value = self.fields[i].check(&value)?;
            let mut values = self.values();
            if values[i] == value {
                return Ok(());
            }
            values[i] = value;
        }
        for listener in self.listeners.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            listener(self);
        }
        Ok(())
    }

    fn values(&self) -> std::sync::MutexGuard<'_, Vec<Value>> {
        // A panic in another thread does not make the values wrong: they are replaced whole.
        self.values.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The value of a field. An unknown key is a mistake in the app and stops it.
    pub fn get(&self, key: &str) -> Value {
        let i = self.fields.iter().position(|f| f.key == key).unwrap_or_else(|| panic!("there is no setting \"{key}\""));
        self.values()[i].clone()
    }

    /// The value of a text or a choice.
    pub fn text(&self, key: &str) -> String {
        self.get(key).as_str().unwrap_or_else(|| panic!("the setting \"{key}\" is not a text")).to_string()
    }

    pub fn number(&self, key: &str) -> f64 {
        self.get(key).as_f64().unwrap_or_else(|| panic!("the setting \"{key}\" is not a number"))
    }

    pub fn flag(&self, key: &str) -> bool {
        self.get(key).as_bool().unwrap_or_else(|| panic!("the setting \"{key}\" is not a flag"))
    }

    /// Changes values. All of them are checked first; if one is refused, nothing changes and the
    /// sentence says which and why. Then the file is written, and only then the listeners hear.
    pub fn set(&self, changes: &[(&str, Value)]) -> Result<(), String> {
        {
            let mut values = self.values();
            let mut next = values.clone();
            for (key, value) in changes {
                let i = self.fields.iter().position(|f| f.key == *key).ok_or_else(|| format!("There is no setting \"{key}\""))?;
                if self.fields[i].read_only {
                    return Err(format!("{} cannot be changed", self.fields[i].label));
                }
                next[i] = self.fields[i].check(value)?;
            }
            if next == *values {
                return Ok(());
            }
            match &self.kept {
                Kept::Memory => {}
                Kept::File(folder, file) => folder.write(file, &self.values_json(&next)).map_err(|why| format!("The settings could not be kept. {why}"))?,
                Kept::By(keeper) => {
                    let changed: Vec<(&str, &Value)> = self.fields.iter().zip(next.iter()).zip(values.iter()).filter(|((_, new), old)| new != old).map(|((f, new), _)| (f.key.as_str(), new)).collect();
                    keeper.keep(&changed).map_err(|why| format!("The settings could not be kept. {why}"))?;
                }
            }
            *values = next;
        }
        for listener in self.listeners.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            listener(self);
        }
        Ok(())
    }

    /// Calls `listener` after every change, on the thread that made the change. Keep it short.
    pub fn on_change(&self, listener: impl Fn(&Settings) + Send + Sync + 'static) {
        self.listeners.lock().unwrap_or_else(|e| e.into_inner()).push(Box::new(listener));
    }

    fn values_json(&self, values: &[Value]) -> String {
        let members: Vec<String> = self.fields.iter().zip(values).map(|(f, v)| format!("{}:{}", json::string(&f.key), v.to_json())).collect();
        format!("{{{}}}", members.join(","))
    }

    /// `{"fields":[...],"values":{...}}`: what `<ak-params>` builds its form from. A secret is
    /// sent as an empty text, with `"set": true` on its field when one is kept.
    pub fn to_json(&self) -> String {
        let values = self.values();
        let fields: Vec<String> = self
            .fields
            .iter()
            .zip(values.iter())
            .map(|(f, v)| {
                let json = f.to_json();
                if matches!(f.kind, Kind::Secret { .. }) && v.as_str().is_some_and(|t| !t.is_empty()) {
                    format!("{},\"set\":true}}", &json[..json.len() - 1])
                } else {
                    json
                }
            })
            .collect();
        let shown: Vec<Value> = self.fields.iter().zip(values.iter()).map(|(f, v)| if matches!(f.kind, Kind::Secret { .. }) { Value::Text(String::new()) } else { v.clone() }).collect();
        format!("{{\"fields\":{},\"values\":{}}}", json::list(&fields), self.values_json(&shown))
    }

    /// Takes the changes a page sent: a JSON object of keys and values.
    fn take(&self, request: &Request) -> Result<(), (u16, String)> {
        if request.body.len() > LARGEST {
            return Err((413, "The settings are too large".into()));
        }
        let text = std::str::from_utf8(&request.body).map_err(|_| (400, "The settings are not text".to_string()))?;
        let sent = json::parse(text).map_err(|why| (400, why))?;
        let members = sent.members().ok_or((400, "The settings are sent as an object of keys and values".to_string()))?;
        let changes: Vec<(&str, Value)> = members.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
        // A refused value is the user's to correct; a file that cannot be written is the camera's trouble.
        self.set(&changes).map_err(|why| (if why.starts_with("The settings could not be kept") { 500 } else { 422 }, why))
    }
}

/// Adds `GET settings` at the level `read` and `PUT settings` at the level `write`:
/// `api/view/settings` and `api/admin/settings` for a viewer who may look and an administrator
/// who may change. PUT takes an object with the keys to change and answers with all of it.
pub fn routes(app: App, read: Level, write: Level, settings: Arc<Settings>) -> App {
    routes_at(app, read, write, "settings", settings)
}

/// The same under another last word of the address, for an app with more than one form:
/// `routes_at(app, Level::Viewer, Level::Admin, "camera", ...)` gives `api/admin/camera`.
pub fn routes_at(app: App, read: Level, write: Level, path: &str, settings: Arc<Settings>) -> App {
    let for_read = settings.clone();
    let app = app.get(read, path, "The app's settings: every field with its kind, limits and value, for the form.", move |_, _| document(for_read.to_json()));
    // Who may change may also read at the same address, so that a form needs one address only.
    let app = if read == write {
        app
    } else {
        let for_form = settings.clone();
        app.get(write, path, "The app's settings, for the form of those who may change them.", move |_, _| document(for_form.to_json()))
    };
    app.put(write, path, "Changes settings. Body: a JSON object of keys and new values. A value that does not fit is refused with a sentence and nothing changes.", move |request, _| match settings.take(request) {
        Ok(()) => document(settings.to_json()),
        Err((status, why)) => error(status, &why),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_folder;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn fields() -> Vec<Field> {
        vec![
            Field::text("name", "Name").max(10).default("Door"),
            Field::number("fps", "Frames per second", 1.0, 30.0).unit("fps").default(25.0),
            Field::number("gain", "Gain", 0.0, 1.0).step(0.1),
            Field::flag("sound", "Sound").group("More"),
            Field::choice("mode", "Mode", &[("day", "Day"), ("night", "Night")]).hint("When it runs"),
            Field::text("note", "Note").lines(3),
        ]
    }

    #[test]
    fn a_default_stays_whatever_comes_first_default_or_step() {
        let first = Settings::new(vec![Field::number("speed", "Speed", 0.001, 1.0).default(0.02).step(0.005)]);
        let then = Settings::new(vec![Field::number("speed", "Speed", 0.001, 1.0).step(0.005).default(0.02)]);
        assert_eq!(first.number("speed"), 0.021);
        assert_eq!(then.number("speed"), 0.021);
        let plain = Settings::new(vec![Field::number("n", "N", 2.0, 9.0).step(0.5)]);
        assert_eq!(plain.number("n"), 2.0);
    }

    #[test]
    fn a_secret_is_kept_and_never_shown_and_a_read_only_field_is_not_changed() {
        let s = Settings::new(vec![Field::secret("token", "Token").max(8), Field::text("model", "Model").default("Q1656").read_only()]);
        assert!(s.to_json().contains("\"kind\":\"secret\"") && !s.to_json().contains("\"set\":true"));
        s.set(&[("token", Value::Text("abc".into()))]).unwrap();
        assert_eq!(s.text("token"), "abc");
        let shown = s.to_json();
        assert!(shown.contains("\"set\":true") && shown.contains("\"token\":\"\"") && !shown.contains("abc"), "{shown}");
        assert!(shown.contains("\"readonly\":true"), "{shown}");
        assert_eq!(s.set(&[("token", Value::Text("much too long".into()))]).unwrap_err(), "Token may be 8 characters long at most");
        assert_eq!(s.set(&[("model", Value::Text("x".into()))]).unwrap_err(), "Model cannot be changed");
        s.adopt("model", Value::Text("P3265".into())).unwrap();
        assert_eq!(s.text("model"), "P3265", "what changed where it is kept is taken");
    }

    #[test]
    fn starts_with_defaults_and_reads_typed() {
        let s = Settings::new(fields());
        assert_eq!(s.text("name"), "Door");
        assert_eq!(s.number("fps"), 25.0);
        assert!(!s.flag("sound"));
        assert_eq!(s.text("mode"), "day");
    }

    #[test]
    fn checks_every_change_and_changes_all_or_nothing() {
        let s = Settings::new(fields());
        assert_eq!(s.set(&[("fps", Value::Number(31.0))]).unwrap_err(), "Frames per second is between 1 and 30");
        assert_eq!(s.set(&[("name", Value::Text("A name too long".into()))]).unwrap_err(), "Name may be 10 characters long at most");
        assert_eq!(s.set(&[("name", Value::Text("a\nb".into()))]).unwrap_err(), "Name is one line");
        assert_eq!(s.set(&[("mode", Value::Text("dusk".into()))]).unwrap_err(), "Mode has no choice \"dusk\"");
        assert_eq!(s.set(&[("sound", Value::Text("yes".into()))]).unwrap_err(), "Sound is true or false");
        assert_eq!(s.set(&[("fps", Value::Text("5".into()))]).unwrap_err(), "Frames per second is a number");
        assert_eq!(s.set(&[("nope", Value::Null)]).unwrap_err(), "There is no setting \"nope\"");
        assert!(s.set(&[("fps", Value::Number(5.0)), ("mode", Value::Text("dusk".into()))]).is_err());
        assert_eq!(s.number("fps"), 25.0, "one refused value keeps all others from changing");
        s.set(&[("fps", Value::Number(4.6)), ("gain", Value::Number(0.34)), ("note", Value::Text("a\nb".into()))]).unwrap();
        assert_eq!(s.number("fps"), 5.0, "a number goes onto its step");
        assert_eq!(s.number("gain"), 0.3);
        assert_eq!(s.text("note"), "a\nb");
    }

    #[test]
    fn keeps_values_in_a_file_and_reads_them_again() {
        let folder = test_folder("settings");
        let (s, wrong) = Settings::open(fields(), &folder, "settings.json");
        assert_eq!(wrong, None);
        s.set(&[("name", Value::Text("Gate".into())), ("sound", Value::Bool(true))]).unwrap();
        let (again, wrong) = Settings::open(fields(), &folder, "settings.json");
        assert_eq!(wrong, None);
        assert_eq!(again.text("name"), "Gate");
        assert!(again.flag("sound"));
        // A value that no longer fits and a key that is gone do no harm.
        folder.write("settings.json", r#"{"name":"Gate","fps":99,"old":1,"mode":"night"}"#).unwrap();
        let (moved, wrong) = Settings::open(fields(), &folder, "settings.json");
        assert_eq!(wrong, None);
        assert_eq!(moved.number("fps"), 25.0);
        assert_eq!(moved.text("mode"), "night");
        folder.write("settings.json", "{half").unwrap();
        let (fresh, wrong) = Settings::open(fields(), &folder, "settings.json");
        assert!(wrong.unwrap().starts_with("settings.json is set aside and defaults are used."));
        assert_eq!(fresh.text("name"), "Door");
        let _ = std::fs::remove_dir_all(folder.path());
    }

    #[test]
    fn tells_listeners_after_a_change_only() {
        let s = Settings::new(fields());
        let heard = Arc::new(AtomicUsize::new(0));
        let count = heard.clone();
        s.on_change(move |now| {
            assert_eq!(now.text("name"), "Gate", "a listener may read the settings");
            count.fetch_add(1, Ordering::Relaxed);
        });
        s.set(&[("name", Value::Text("Gate".into()))]).unwrap();
        s.set(&[("name", Value::Text("Gate".into()))]).unwrap();
        let _ = s.set(&[("fps", Value::Number(99.0))]);
        assert_eq!(heard.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn describes_itself_for_the_form() {
        let s = Settings::new(fields());
        let doc = json::parse(&s.to_json()).unwrap();
        let list = doc.get("fields").and_then(Value::as_list).unwrap();
        assert_eq!(list.len(), 6);
        assert_eq!(list[1].to_json(), r#"{"key":"fps","label":"Frames per second","kind":"number","min":1,"max":30,"step":1,"unit":"fps","default":25}"#);
        assert_eq!(list[3].to_json(), r#"{"key":"sound","label":"Sound","group":"More","kind":"flag","default":false}"#);
        assert_eq!(list[4].get("options").and_then(Value::as_list).unwrap()[1].to_json(), r#"{"value":"night","label":"Night"}"#);
        assert_eq!(list[5].get("lines").and_then(Value::as_f64), Some(3.0));
        assert_eq!(doc.get("values").unwrap().get("name").and_then(Value::as_str), Some("Door"));
    }

    #[test]
    fn a_field_can_belong_to_one_choice_of_another() {
        let field = Field::number("gain", "Gain", 0.0, 10.0).when("mode", &["night", "dusk"]);
        assert_eq!(field.to_json(), r#"{"key":"gain","label":"Gain","kind":"number","min":0,"max":10,"step":1,"when":{"key":"mode","in":["night","dusk"]},"default":0}"#);
        // It is kept and checked whatever the other field says.
        let s = Settings::new(vec![Field::choice("mode", "Mode", &[("day", "Day"), ("night", "Night")]), field]);
        assert!(s.set(&[("gain", Value::Number(4.0))]).is_ok());
        assert!(s.set(&[("gain", Value::Number(40.0))]).is_err());
        assert_eq!(s.number("gain"), 4.0);
    }

    #[test]
    fn takes_what_a_page_sends() {
        let s = Settings::new(fields());
        let put = |body: &str| s.take(&Request::new("PUT", "/api/admin/settings", &[], body.as_bytes()));
        assert_eq!(put(r#"{"fps":12,"sound":true}"#), Ok(()));
        assert_eq!(s.number("fps"), 12.0);
        assert_eq!(put(r#"{"fps":0}"#), Err((422, "Frames per second is between 1 and 30".into())));
        assert_eq!(put("[1]").unwrap_err().0, 400);
        assert_eq!(put("{").unwrap_err().0, 400);
    }
}

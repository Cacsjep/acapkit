//! A license key of the app's vendor, checked on the device without calling home.
//!
//! The kit does not sell anything and knows no vendor. An app names its vendor's public keys and
//! the page where a key is got; the vendor signs keys with the private key that only the vendor
//! has. The kit checks a key on the device: the signature, the app, the device's serial number and
//! the end of a demo. Nothing goes over the network, so a key works on a device without internet.
//!
//! A key is one line of text:
//!
//! ```text
//! AK1.<payload>.<signature>
//! ```
//!
//! `payload` is a JSON object in base64url without padding, `signature` the Ed25519 signature
//! (base64url, 64 bytes) of the ASCII text `AK1.<payload>`. The payload:
//!
//! | Key | Value |
//! | --- | --- |
//! | `app` | the app's `name` from `acap.json` |
//! | `serial` | the device's serial number, twelve hexadecimal digits in capitals |
//! | `kind` | `"paid"` or `"demo"` |
//! | `until` | the last day the key is good for, `YYYY-MM-DD`; required for a demo, left out for a key without an end |
//! | `key` | the name of the vendor's signing key, so that a vendor can change keys |
//! | `issued` | the day it was made, `YYYY-MM-DD` (shown only) |
//!
//! Other keys are allowed and ignored. `reference/license.md` says how a vendor makes keys.
//!
//! ```no_run
//! use acapkit_license::License;
//! use std::sync::Arc;
//! # let vapix: Option<Arc<acapkit_vapix::Vapix>> = None;
//! let license = License::new("metaviz")
//!     .key("v1", "11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo")
//!     .page("https://example.com/license?app=metaviz&serial={serial}");
//! let license = match vapix {
//!     Some(vapix) => license.serial_from(acapkit_license::serial_from_vapix(vapix)),
//!     None => license,
//! };
//! let license = Arc::new(license.keep_in(acapkit_data::Folder::app().unwrap()).open());
//! if license.allowed() { /* the part that is sold */ }
//! ```
//!
//! The serial number is read through `acapkit-vapix`, which needs `App::dbus(acapkit_vapix::DBUS_METHOD)`.
//! The key the user enters is kept in the app's data folder as `license.key`.
//!
//! For development, licensing can be switched off when the app is built: `"license": "off"` in
//! `acap.json` (the kit's build turns on this crate's feature `off`; on a PC
//! `cargo run --features acapkit-license/off`). Every state is then [`State::Off`] and the app runs
//! without a key. Nothing on the device can switch it: a package is built with licensing or
//! without. The kit's build names such a package `*_license_off.eap` and refuses to make a release
//! from a tag with it. [`OFF`] says how this binary was built.
//!
//! What this does not do: it does not stop a device whose clock is set back from running a demo
//! longer, and it cannot take a key back once it is given out. The code is open, so the protection
//! is only the vendor's private key.

use acapkit_data::Folder;
use acapkit_http::{document, error, App, Level, Request};
use acapkit_json as json;
use ed25519_dalek::{Signature, VerifyingKey};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The first part of every key: the version of the format.
pub const FORMAT: &str = "AK1";
/// The file in the app's data folder that holds the entered key.
pub const FILE: &str = "license.key";
/// Whether this binary was built with licensing off (the feature `off`): for development only.
pub const OFF: bool = cfg!(feature = "off");
/// The longest key that is taken, in characters.
const MAX_KEY: usize = 2048;
/// How long the app waits before it asks the device for its serial number again after a failure.
const SERIAL_AGAIN: Duration = Duration::from_secs(30);

/// A day of the calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Day(i64);

impl Day {
    /// The day from `YYYY-MM-DD`.
    pub fn parse(text: &str) -> Option<Day> {
        let b = text.as_bytes();
        if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
            return None;
        }
        let number = |r: std::ops::Range<usize>| text.get(r).filter(|s| s.bytes().all(|c| c.is_ascii_digit())).and_then(|s| s.parse::<i64>().ok());
        let (y, m, d) = (number(0..4)?, number(5..7)?, number(8..10)?);
        let days_in_month = [31, if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        if !(1..=12).contains(&m) || d < 1 || d > days_in_month[(m - 1) as usize] {
            return None;
        }
        // Days since 1970-01-01 (Howard Hinnant's days_from_civil).
        let y = if m <= 2 { y - 1 } else { y };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        Some(Day(era * 146097 + doe - 719468))
    }

    /// Today by the device's clock, in UTC.
    pub fn today() -> Day {
        let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        Day(seconds.div_euclid(86_400))
    }

    /// The day as `YYYY-MM-DD`.
    pub fn text(self) -> String {
        let z = self.0 + 719468;
        let era = z.div_euclid(146097);
        let doe = z - era * 146097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
        format!("{y:04}-{m:02}-{d:02}")
    }

    /// The days from `self` to `later`.
    pub fn until(self, later: Day) -> i64 {
        later.0 - self.0
    }
}

/// Paid or a demo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Paid,
    Demo,
}

impl Kind {
    /// The word in the key and in the answer of the route.
    pub fn word(self) -> &'static str {
        match self {
            Kind::Paid => "paid",
            Kind::Demo => "demo",
        }
    }
}

/// What a key says, once its signature is checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    pub app: String,
    pub serial: String,
    pub kind: Kind,
    /// The last day it is good for. `None`: no end.
    pub until: Option<Day>,
    /// The name of the signing key.
    pub key: String,
    pub issued: Option<Day>,
}

/// Reads a key and checks its signature with the vendor's keys. Does not look at the app, the
/// device or the day: [`License`] does that. The error is a sentence for the user.
pub fn read(text: &str, keys: &[(String, VerifyingKey)]) -> Result<Grant, String> {
    const BROKEN: &str = "This is not a license key. Copy the whole key, it starts with AK1.";
    let text: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if text.len() > MAX_KEY {
        return Err(BROKEN.into());
    }
    let mut parts = text.split('.');
    let (Some(format), Some(payload), Some(signature), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return Err(BROKEN.into());
    };
    if format != FORMAT {
        return Err(if format.starts_with("AK") { "This license key is of a newer kind than this version of the app knows. Update the app.".into() } else { BROKEN.into() });
    }
    let bytes = base64url(payload).ok_or(BROKEN)?;
    let signature: [u8; 64] = base64url(signature).and_then(|s| s.try_into().ok()).ok_or(BROKEN)?;
    let value = json::parse(std::str::from_utf8(&bytes).map_err(|_| BROKEN)?).map_err(|_| BROKEN)?;
    let text_of = |key: &str| value.get(key).and_then(|v| v.as_str()).map(str::to_string);
    let key = text_of("key").ok_or(BROKEN)?;
    let Some((_, public)) = keys.iter().find(|(name, _)| *name == key) else {
        return Err("This license key was not made for this app. Check that it is the key for this app.".into());
    };
    let signed = format!("{FORMAT}.{payload}");
    if public.verify_strict(signed.as_bytes(), &Signature::from_bytes(&signature)).is_err() {
        return Err("This license key is not valid. It was changed or typed wrong: copy it again as it came.".into());
    }
    // From here on the vendor made the key; what does not fit is the vendor's mistake.
    let kind = match text_of("kind").as_deref() {
        Some("paid") => Kind::Paid,
        Some("demo") => Kind::Demo,
        _ => return Err("This license key names no kind the app knows. Ask the vendor for a new key.".into()),
    };
    let day = |name: &str| match text_of(name) {
        None => Ok(None),
        Some(text) => Day::parse(&text).map(Some).ok_or_else(|| format!("This license key has a wrong date in \"{name}\". Ask the vendor for a new key.")),
    };
    let until = day("until")?;
    if kind == Kind::Demo && until.is_none() {
        return Err("This demo key has no end. Ask the vendor for a new key.".into());
    }
    Ok(Grant { app: text_of("app").unwrap_or_default(), serial: text_of("serial").unwrap_or_default().to_ascii_uppercase(), kind, until, key, issued: day("issued")? })
}

/// Decodes base64url, with or without padding.
fn base64url(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=');
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut bits, mut have) = (0u32, 0u32);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        } as u32;
        bits = bits << 6 | v;
        have += 6;
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
            bits &= (1 << have) - 1;
        }
    }
    // Left-over bits that are not zero, or one character alone, are not base64.
    (have < 6 && bits == 0).then_some(out)
}

/// A public key from its base64 or base64url text (32 bytes, as `openssl` and the kit's
/// `license keygen` print them). The error is a sentence for the author of the app.
pub fn public_key(text: &str) -> Result<VerifyingKey, String> {
    let bytes: [u8; 32] = base64url(text.trim()).and_then(|b| b.try_into().ok()).ok_or_else(|| format!("\"{text}\" is not a public key: 32 bytes in base64 are needed"))?;
    VerifyingKey::from_bytes(&bytes).map_err(|_| format!("\"{text}\" is not an Ed25519 public key"))
}

/// The serial number of a device: twelve hexadecimal digits in capitals, without separators.
pub fn serial_number(text: &str) -> Option<String> {
    let s: String = text.chars().filter(|c| !matches!(c, ':' | '-' | ' ')).collect::<String>().to_ascii_uppercase();
    (s.len() == 12 && s.bytes().all(|c| c.is_ascii_hexdigit())).then_some(s)
}

/// Reads the device's serial number through VAPIX (`basicdeviceinfo.cgi`).
pub fn serial_from_vapix(vapix: Arc<acapkit_vapix::Vapix>) -> impl Fn() -> Result<String, String> + Send + Sync + 'static {
    move || {
        let body = br#"{"apiVersion":"1.0","context":"license","method":"getProperties","params":{"propertyList":["SerialNumber"]}}"#;
        let answer = vapix.post("/axis-cgi/basicdeviceinfo.cgi", "application/json", body).map_err(|e| format!("The device did not say its serial number: {}", e.message))?;
        let doc = json::parse(&answer.text()).map_err(|_| "The device's answer about its serial number could not be read".to_string())?;
        let text = doc.get("data").and_then(|d| d.get("propertyList")).and_then(|p| p.get("SerialNumber")).and_then(|s| s.as_str()).unwrap_or("");
        serial_number(text).ok_or_else(|| "The device gave no serial number".to_string())
    }
}

/// How the app stands, by the kept key, this device and today.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// A paid key for this app and device. `until` is its end, if it has one.
    Licensed { until: Option<Day>, issued: Option<Day> },
    /// A demo that still runs. `days_left` counts today: 1 on the last day.
    Demo { until: Day, days_left: i64, issued: Option<Day> },
    /// No key was entered.
    Missing,
    /// The key's last day has passed.
    Expired { kind: Kind, until: Day },
    /// The key is for another device.
    OtherDevice { serial: String },
    /// The key is for another app of the vendor.
    OtherApp { app: String },
    /// The kept key could not be read or its signature is wrong.
    Invalid { why: String },
    /// The device did not say its serial number, so no key can be checked.
    NoSerial { why: String },
    /// Licensing is off in this build ([`OFF`]): the app runs without a key. For development only.
    Off,
}

impl State {
    /// Whether the part that is sold may run.
    pub fn allowed(&self) -> bool {
        matches!(self, State::Licensed { .. } | State::Demo { .. } | State::Off)
    }

    /// The word in the answer of the route.
    pub fn word(&self) -> &'static str {
        match self {
            State::Licensed { .. } => "licensed",
            State::Demo { .. } => "demo",
            State::Missing => "missing",
            State::Expired { .. } => "expired",
            State::OtherDevice { .. } => "other-device",
            State::OtherApp { .. } => "other-app",
            State::Invalid { .. } => "invalid",
            State::NoSerial { .. } => "no-serial",
            State::Off => "off",
        }
    }

    /// One sentence for the user.
    pub fn sentence(&self) -> String {
        match self {
            State::Licensed { until: None, .. } => "Licensed for this device".into(),
            State::Licensed { until: Some(day), .. } => format!("Licensed for this device until {}", day.text()),
            State::Demo { days_left: 1, .. } => "Demo, ends today".into(),
            State::Demo { days_left, .. } => format!("Demo, {days_left} days left"),
            State::Missing => "No license. Enter a license key, or get a demo key".into(),
            State::Expired { kind: Kind::Demo, until } => format!("The demo ended on {}. Enter a license key", until.text()),
            State::Expired { until, .. } => format!("The license ended on {}. Enter a new license key", until.text()),
            State::OtherDevice { .. } => "The license key is for another device. Enter the key for this device's serial number".into(),
            State::OtherApp { .. } => "The license key is for another app. Enter the key for this app".into(),
            State::Invalid { why } => why.clone(),
            State::NoSerial { why } => format!("The license cannot be checked: {why}"),
            State::Off => "Licensing is off in this build, for development. The app runs without a key".into(),
        }
    }
}

type SerialSource = Box<dyn Fn() -> Result<String, String> + Send + Sync>;
/// The serial number once known, and the last failure to read it with its time.
type SerialCache = (Option<String>, Option<(Instant, String)>);

/// The app's license: the vendor's keys, the page where a key is got, the device's serial number
/// and the key the user entered. Built once at the start and shared as `Arc<License>`.
pub struct License {
    app: String,
    keys: Vec<(String, VerifyingKey)>,
    page: Option<String>,
    folder: Option<Folder>,
    source: Option<SerialSource>,
    serial: Mutex<SerialCache>,
    kept: Mutex<Option<String>>,
}

impl License {
    /// `app` is the app's `name` from `acap.json`; a key must name it.
    pub fn new(app: &str) -> License {
        License { app: app.to_string(), keys: Vec::new(), page: None, folder: None, source: None, serial: Mutex::new((None, None)), kept: Mutex::new(None) }
    }

    /// A public key of the vendor, by the name a key gives in `"key"`. Give several while a vendor
    /// changes keys. A text that is not a public key stops the app with the reason: that is the
    /// author's mistake, found on the first start and by `cargo test`.
    pub fn key(mut self, name: &str, public: &str) -> License {
        match public_key(public) {
            Ok(key) => self.keys.push((name.to_string(), key)),
            Err(why) => panic!("{why}"),
        }
        self
    }

    /// The vendor's page where a key or a demo key is got. `{serial}` and `{app}` in it are
    /// replaced, so the page can fill in the form.
    pub fn page(mut self, address: &str) -> License {
        self.page = Some(address.to_string());
        self
    }

    /// Where the serial number comes from: [`serial_from_vapix`] on a device.
    pub fn serial_from(mut self, source: impl Fn() -> Result<String, String> + Send + Sync + 'static) -> License {
        self.source = Some(Box::new(source));
        self
    }

    /// A fixed serial number: for a PC and for tests.
    pub fn serial(mut self, serial: &str) -> License {
        self.serial = Mutex::new((serial_number(serial), None));
        self
    }

    /// The folder that keeps the entered key ([`FILE`]). Without one the key lives until the app stops.
    pub fn keep_in(mut self, folder: Folder) -> License {
        self.folder = Some(folder);
        self
    }

    /// Reads the kept key. Call once, after the builder calls.
    pub fn open(self) -> License {
        if let Some(text) = self.folder.as_ref().and_then(|f| f.read(FILE).ok().flatten()) {
            *self.kept.lock().unwrap() = Some(text.trim().to_string()).filter(|t| !t.is_empty());
        }
        self
    }

    /// The device's serial number, or why it is not known. Asked again 30 seconds after a failure.
    pub fn serial_number(&self) -> Result<String, String> {
        let mut serial = self.serial.lock().unwrap();
        if let Some(s) = &serial.0 {
            return Ok(s.clone());
        }
        if let Some((when, why)) = &serial.1 {
            if when.elapsed() < SERIAL_AGAIN || self.source.is_none() {
                return Err(why.clone());
            }
        }
        let Some(source) = &self.source else {
            return Err("this app does not know where to read the serial number".into());
        };
        match source() {
            Ok(s) => match serial_number(&s) {
                Some(s) => {
                    serial.0 = Some(s.clone());
                    Ok(s)
                }
                None => Err(Self::failed(&mut serial, "the device gave no serial number".into())),
            },
            Err(why) => Err(Self::failed(&mut serial, why)),
        }
    }

    fn failed(serial: &mut SerialCache, why: String) -> String {
        serial.1 = Some((Instant::now(), why.clone()));
        why
    }

    /// How a key stands on this device on a given day.
    pub fn check(&self, key: &str, today: Day) -> State {
        let serial = match self.serial_number() {
            Ok(s) => s,
            Err(why) => return State::NoSerial { why },
        };
        let grant = match read(key, &self.keys) {
            Ok(g) => g,
            Err(why) => return State::Invalid { why },
        };
        if grant.app != self.app {
            return State::OtherApp { app: grant.app };
        }
        if grant.serial != serial {
            return State::OtherDevice { serial: grant.serial };
        }
        match (grant.kind, grant.until) {
            (kind, Some(until)) if today > until => State::Expired { kind, until },
            (Kind::Demo, Some(until)) => State::Demo { until, days_left: today.until(until) + 1, issued: grant.issued },
            (_, until) => State::Licensed { until, issued: grant.issued },
        }
    }

    /// How the app stands now.
    pub fn state(&self) -> State {
        self.state_on(Day::today())
    }

    /// How the app stands on a given day.
    pub fn state_on(&self, today: Day) -> State {
        if OFF {
            return State::Off;
        }
        match self.kept.lock().unwrap().clone() {
            None => match self.serial_number() {
                Ok(_) => State::Missing,
                Err(why) => State::NoSerial { why },
            },
            Some(key) => self.check(&key, today),
        }
    }

    /// Whether the part that is sold may run now. Cheap enough to ask before each piece of work.
    pub fn allowed(&self) -> bool {
        self.state().allowed()
    }

    /// Takes a key the user entered. A key that would not let the app run on this device today is
    /// refused with a sentence and the kept key stays.
    pub fn enter(&self, key: &str) -> Result<State, String> {
        let key: String = key.chars().filter(|c| !c.is_whitespace()).collect();
        if key.is_empty() {
            return Err("Enter a license key".into());
        }
        let state = self.check(&key, Day::today());
        // With licensing off a key is still checked, so that a key can be tried in a development
        // build; it is kept only when it would let the app run with licensing on.
        if !state.allowed() {
            return Err(state.sentence());
        }
        if let Some(folder) = &self.folder {
            folder.write(FILE, &key).map_err(|why| format!("The license key could not be kept: {why}"))?;
        }
        *self.kept.lock().unwrap() = Some(key);
        Ok(if OFF { State::Off } else { state })
    }

    /// Forgets the entered key.
    pub fn remove(&self) -> Result<State, String> {
        if let Some(folder) = &self.folder {
            folder.remove(FILE).map_err(|why| format!("The license key could not be removed: {why}"))?;
        }
        *self.kept.lock().unwrap() = None;
        Ok(self.state())
    }

    /// The answer of the routes: `{ state, allowed, sentence, kind, until, daysLeft, issued, serial, app, page }`.
    pub fn to_json(&self) -> String {
        self.json_of(&self.state())
    }

    fn json_of(&self, state: &State) -> String {
        let text = |t: Option<String>| t.map(|t| json::string(&t)).unwrap_or_else(|| "null".into());
        let day = |d: Option<Day>| text(d.map(Day::text));
        let (kind, until, days_left, issued) = match state {
            State::Licensed { until, issued } => (Some(Kind::Paid), *until, None, *issued),
            State::Demo { until, days_left, issued } => (Some(Kind::Demo), Some(*until), Some(*days_left), *issued),
            State::Expired { kind, until } => (Some(*kind), Some(*until), None, None),
            _ => (None, None, None, None),
        };
        let serial = self.serial_number().ok();
        let page = self.page.as_ref().map(|p| p.replace("{serial}", serial.as_deref().unwrap_or("")).replace("{app}", &self.app));
        format!(
            "{{\"state\":{},\"allowed\":{},\"sentence\":{},\"kind\":{},\"until\":{},\"daysLeft\":{},\"issued\":{},\"serial\":{},\"app\":{},\"page\":{},\"entered\":{}}}",
            json::string(state.word()),
            state.allowed(),
            json::string(&state.sentence()),
            text(kind.map(|k| k.word().to_string())),
            day(until),
            days_left.map(|d| d.to_string()).unwrap_or_else(|| "null".into()),
            day(issued),
            text(serial),
            json::string(&self.app),
            text(page),
            self.kept.lock().unwrap().is_some(),
        )
    }
}

/// Adds `GET license` at the level `read`, and `GET`, `PUT` and `DELETE license` at the level
/// `write`: `api/view/license` and `api/admin/license` for `<ak-license>`. PUT takes
/// `{ "key": "AK1..." }`; a key that does not let the app run here is refused with 422 and a
/// sentence. DELETE forgets the entered key.
pub fn routes(app: App, read: Level, write: Level, license: Arc<License>) -> App {
    let for_read = license.clone();
    let app = app.get(read, "license", "The app's license: whether it may run on this device, a demo's days left, the device's serial number and the vendor's page for a key.", move |_, _| document(for_read.to_json()));
    let app = if read == write {
        app
    } else {
        let for_form = license.clone();
        app.get(write, "license", "The app's license, for those who may enter a key.", move |_, _| document(for_form.to_json()))
    };
    let for_put = license.clone();
    let app = app.put(write, "license", "Enters a license key. Body: { \"key\": \"AK1...\" }. A key that does not let the app run on this device is refused with a sentence and the kept key stays.", move |request: &Request, _| {
        let body = String::from_utf8_lossy(&request.body);
        let key = json::parse(&body).ok().and_then(|v| v.get("key").and_then(|k| k.as_str()).map(str::to_string));
        let Some(key) = key else { return error(400, "Send the license key as { \"key\": \"...\" }") };
        match for_put.enter(&key) {
            Ok(state) => document(for_put.json_of(&state)),
            Err(why) if why.starts_with("The license key could not be kept") => error(500, &why),
            Err(why) => error(422, &why),
        }
    });
    app.delete(write, "license", "Forgets the entered license key. The app no longer runs the part that is sold.", move |_, _| match license.remove() {
        Ok(state) => document(license.json_of(&state)),
        Err(why) => error(500, &why),
    })
}

#[cfg(test)]
mod tests;

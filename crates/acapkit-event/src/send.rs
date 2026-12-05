//! Events of the app's own, through `libaxevent.so.1` (opened at run time).
//! Signatures from ax_event_handler.h, ax_event_key_value_set.h and ax_event.h of ACAP Native SDK 12.
//!
//! The two kinds every app needs are one line each:
//!
//! ```no_run
//! # fn main() -> Result<(), String> {
//! let events = acapkit_event::Events::open("DoorBell", "Door Bell")?;
//!
//! // An event with a state: it is on or off, and a rule of the camera can hold while it is on.
//! let open = events.stateful("DoorOpen", "Door is open").declare()?;
//! open.set(true)?;
//!
//! // An event without a state: it just happens.
//! let ring = events.stateless("Ring", "Bell was pressed").declare()?;
//! ring.fire()?;
//! # Ok(()) }
//! ```
//!
//! Both land under `tnsaxis:CameraApplicationPlatform/<App>/<Event>`, where the camera's rule
//! pages list them with their nice names. More keys are added on the way to `declare()`:
//! `.source("door", "Door", "front")` says which thing the event is about, `.data("count",
//! "Presses", 0)` adds a value. `send()` sends exactly the keys it is given, for events where
//! each send carries its own set.

use acapkit_dl::library;
use acapkit_glib::{main_loop, take_error, GError};
use std::collections::HashSet;
use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Ptr = *mut c_void;
type Failure = *mut *mut GError;
type OnDeclared = unsafe extern "C" fn(c_uint, *mut c_void);

// AXEventValueType.
const INT: c_int = 0;
const BOOL: c_int = 1;
const DOUBLE: c_int = 2;
const STRING: c_int = 3;

library! {
    AxEvent {
        fn ax_event_handler_new() -> Ptr;
        fn ax_event_key_value_set_new() -> Ptr;
        fn ax_event_key_value_set_free(Ptr);
        fn ax_event_key_value_set_add_key_value(Ptr, *const c_char, *const c_char, *const c_void, c_int, Failure) -> c_int;
        fn ax_event_key_value_set_mark_as_source(Ptr, *const c_char, *const c_char, Failure) -> c_int;
        fn ax_event_key_value_set_mark_as_data(Ptr, *const c_char, *const c_char, Failure) -> c_int;
        fn ax_event_key_value_set_add_nice_names(Ptr, *const c_char, *const c_char, *const c_char, *const c_char, Failure) -> c_int;
        fn ax_event_new2(Ptr, Ptr) -> Ptr;
        fn ax_event_free(Ptr);
        fn ax_event_handler_declare(Ptr, Ptr, c_int, *mut c_uint, Option<OnDeclared>, *mut c_void, Failure) -> c_int;
        fn ax_event_handler_undeclare(Ptr, c_uint, Failure) -> c_int;
        fn ax_event_handler_send_event(Ptr, c_uint, Ptr, Failure) -> c_int;
    }
}

/// A value of a key.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i32),
    Double(f64),
    Text(String),
}

impl From<bool> for Value {
    fn from(v: bool) -> Value {
        Value::Bool(v)
    }
}
impl From<i32> for Value {
    fn from(v: i32) -> Value {
        Value::Int(v)
    }
}
impl From<f64> for Value {
    fn from(v: f64) -> Value {
        Value::Double(v)
    }
}
impl From<&str> for Value {
    fn from(v: &str) -> Value {
        Value::Text(v.to_string())
    }
}
impl From<String> for Value {
    fn from(v: String) -> Value {
        Value::Text(v)
    }
}

#[derive(Clone)]
struct KeyDef {
    name: String,
    nice: String,
    value: Value,
    source: bool,
}

/// The numbers of the declarations the camera has registered. A callback gets a number, never a pointer.
static READY: Mutex<Option<HashSet<usize>>> = Mutex::new(None);
static NEXT: Mutex<usize> = Mutex::new(0);

unsafe extern "C" fn on_declared(_declaration: c_uint, user_data: *mut c_void) {
    READY.lock().unwrap().get_or_insert_with(HashSet::new).insert(user_data as usize);
}

struct Inner {
    lib: AxEvent,
    handler: Ptr,
    /// One call into the library at a time.
    turn: Mutex<()>,
    app: String,
    app_nice: String,
}

// The handler is only used under `turn`.
unsafe impl Send for Inner {}
unsafe impl Sync for Inner {}

/// The app's connection to the camera's event system.
#[derive(Clone)]
pub struct Events(Arc<Inner>);

fn plain(name: &str) -> bool {
    !name.is_empty() && name.len() <= 60 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') && !name.as_bytes()[0].is_ascii_digit()
}

fn c(text: &str) -> CString {
    CString::new(text.replace('\0', " ")).unwrap_or_default()
}

/// A key/value set that is freed when it goes out of scope.
struct Set<'a>(&'a AxEvent, Ptr);

impl Drop for Set<'_> {
    fn drop(&mut self) {
        unsafe { (self.0.ax_event_key_value_set_free)(self.1) }
    }
}

const TNSAXIS: &CStr = c"tnsaxis";

impl Set<'_> {
    /// Adds a key with its value. The library copies what it is given during the call.
    unsafe fn add(&self, key: &str, space: Option<&CStr>, value: &Value) -> Result<(), String> {
        let key = c(key);
        let space = space.map_or(std::ptr::null(), |s| s.as_ptr());
        let mut e = std::ptr::null_mut();
        let ok = match value {
            Value::Bool(v) => {
                let v = *v as c_int;
                (self.0.ax_event_key_value_set_add_key_value)(self.1, key.as_ptr(), space, (&v as *const c_int).cast(), BOOL, &mut e)
            }
            Value::Int(v) => (self.0.ax_event_key_value_set_add_key_value)(self.1, key.as_ptr(), space, (v as *const i32).cast(), INT, &mut e),
            Value::Double(v) => (self.0.ax_event_key_value_set_add_key_value)(self.1, key.as_ptr(), space, (v as *const f64).cast(), DOUBLE, &mut e),
            Value::Text(v) => {
                let v = c(v);
                (self.0.ax_event_key_value_set_add_key_value)(self.1, key.as_ptr(), space, v.as_ptr().cast(), STRING, &mut e)
            }
        };
        if ok == 0 {
            return Err(take_error(e).1);
        }
        Ok(())
    }

    /// Nice names only help a person read the list of events: a failure here is no failure of the declaration.
    unsafe fn nice(&self, key: &str, space: Option<&CStr>, key_name: Option<&str>, value_name: Option<&str>) {
        let key = c(key);
        let (key_name, value_name) = (key_name.map(c), value_name.map(c));
        let pointer = |text: &Option<CString>| text.as_ref().map_or(std::ptr::null(), |t| t.as_ptr());
        (self.0.ax_event_key_value_set_add_nice_names)(self.1, key.as_ptr(), space.map_or(std::ptr::null(), |s| s.as_ptr()), pointer(&key_name), pointer(&value_name), std::ptr::null_mut());
    }
}

impl Events {
    /// `app` is the app's part of the topic (letters, digits, `_`), `nice` the name people see.
    /// Fails where the library is missing, as on a PC: the app then reports events as missing.
    pub fn open(app: &str, nice: &str) -> Result<Events, String> {
        if !plain(app) {
            return Err(format!("\"{app}\" cannot be a part of a topic: use letters, digits and _"));
        }
        main_loop()?;
        let lib = AxEvent::open("libaxevent.so.1")?;
        let handler = unsafe { (lib.ax_event_handler_new)() };
        if handler.is_null() {
            return Err("ax_event_handler_new gave no handler".into());
        }
        Ok(Events(Arc::new(Inner { lib, handler, turn: Mutex::new(()), app: app.into(), app_nice: nice.into() })))
    }

    /// An event with a state, on or off. Its state key is the boolean `active`, off at the start.
    pub fn stateful(&self, name: &str, nice: &str) -> Builder {
        Builder { events: self.clone(), name: name.into(), nice: nice.into(), stateless: false, keys: vec![KeyDef { name: "active".into(), nice: "Active".into(), value: Value::Bool(false), source: false }] }
    }

    /// An event without a state: it just happens.
    pub fn stateless(&self, name: &str, nice: &str) -> Builder {
        Builder { events: self.clone(), name: name.into(), nice: nice.into(), stateless: true, keys: Vec::new() }
    }
}

/// An event on its way to being declared.
pub struct Builder {
    events: Events,
    name: String,
    nice: String,
    stateless: bool,
    keys: Vec<KeyDef>,
}

impl Builder {
    /// A source key: which thing the event is about (a door, a port, a channel). A rule can ask for one value of it.
    pub fn source(mut self, key: &str, nice: &str, value: impl Into<Value>) -> Builder {
        self.keys.push(KeyDef { name: key.into(), nice: nice.into(), value: value.into(), source: true });
        self
    }

    /// A data key: something the event tells. `value` is its value at the start and fixes its type.
    pub fn data(mut self, key: &str, nice: &str, value: impl Into<Value>) -> Builder {
        self.keys.retain(|k| k.name != key);
        self.keys.push(KeyDef { name: key.into(), nice: nice.into(), value: value.into(), source: false });
        self
    }

    /// The state at the start, for an event with a state.
    pub fn initial(mut self, on: bool) -> Builder {
        if let Some(k) = self.keys.iter_mut().find(|k| k.name == "active") {
            k.value = Value::Bool(on);
        }
        self
    }

    /// Declares the event to the camera. An event with a state says its state once, as soon as
    /// the camera has registered it.
    pub fn declare(self) -> Result<Declared, String> {
        if !plain(&self.name) {
            return Err(format!("\"{}\" cannot be a part of a topic: use letters, digits and _", self.name));
        }
        if let Some(bad) = self.keys.iter().find(|k| !plain(&k.name)) {
            return Err(format!("\"{}\" cannot be a key: use letters, digits and _", bad.name));
        }
        let inner = &self.events.0;
        let number = {
            let mut next = NEXT.lock().unwrap();
            *next += 1;
            *next
        };
        let mut native = 0;
        unsafe {
            let _turn = inner.turn.lock().unwrap();
            let set = Set(&inner.lib, (inner.lib.ax_event_key_value_set_new)());
            topic_keys(&set, &inner.app, &self.name)?;
            set.nice("topic1", Some(TNSAXIS), None, Some(&inner.app_nice));
            set.nice("topic2", Some(TNSAXIS), None, Some(&self.nice));
            let mut e = std::ptr::null_mut();
            for key in &self.keys {
                set.add(&key.name, None, &key.value)?;
                let name = c(&key.name);
                let mark = if key.source { inner.lib.ax_event_key_value_set_mark_as_source } else { inner.lib.ax_event_key_value_set_mark_as_data };
                if mark(set.1, name.as_ptr(), std::ptr::null(), &mut e) == 0 {
                    return Err(take_error(e).1);
                }
                set.nice(&key.name, None, Some(&key.nice), None);
            }
            if (inner.lib.ax_event_handler_declare)(inner.handler, set.1, self.stateless as c_int, &mut native, Some(on_declared), number as *mut c_void, &mut e) == 0 {
                return Err(take_error(e).1);
            }
        }
        let declared = Declared(Arc::new(DeclaredInner { events: self.events.clone(), native, number, name: self.name, stateless: self.stateless, keys: self.keys }));
        if !declared.0.stateless {
            // Said from a thread of its own: the camera registers a declaration a moment later.
            let first = declared.clone();
            let _ = std::thread::Builder::new().name("event-state".into()).spawn(move || {
                if let Err(e) = first.send(&[]) {
                    eprintln!("events: the first state of {}: {e}", first.0.name);
                }
            });
        }
        Ok(declared)
    }
}

unsafe fn topic_keys(set: &Set, app: &str, name: &str) -> Result<(), String> {
    set.add("topic0", Some(TNSAXIS), &Value::Text("CameraApplicationPlatform".into()))?;
    set.add("topic1", Some(TNSAXIS), &Value::Text(app.into()))?;
    set.add("topic2", Some(TNSAXIS), &Value::Text(name.into()))
}

struct DeclaredInner {
    events: Events,
    native: c_uint,
    number: usize,
    name: String,
    stateless: bool,
    /// The keys with their values at the start.
    keys: Vec<KeyDef>,
}

impl Drop for DeclaredInner {
    fn drop(&mut self) {
        let inner = &self.events.0;
        unsafe {
            let _turn = inner.turn.lock().unwrap();
            (inner.lib.ax_event_handler_undeclare)(inner.handler, self.native, std::ptr::null_mut());
        }
        if let Some(ready) = READY.lock().unwrap().as_mut() {
            ready.remove(&self.number);
        }
    }
}

/// A declared event. It stays declared as long as a copy of this lives.
#[derive(Clone)]
pub struct Declared(Arc<DeclaredInner>);

impl Declared {
    /// The topic as the event picker and a subscription write it.
    pub fn topic(&self) -> String {
        format!("tnsaxis:CameraApplicationPlatform/{}/{}", self.0.events.0.app, self.0.name)
    }

    /// Turns an event with a state on or off.
    pub fn set(&self, on: bool) -> Result<(), String> {
        if self.0.stateless {
            return Err(format!("{} has no state: use fire()", self.0.name));
        }
        self.send(&[("active", Value::Bool(on))])
    }

    /// Lets an event without a state happen.
    pub fn fire(&self) -> Result<(), String> {
        self.send(&[])
    }

    /// Sends the event with exactly the data keys given here. The source keys go along as
    /// declared, unless one is given here with another value (another door, another port).
    /// With no keys at all, an event with a state says its start state.
    pub fn send(&self, values: &[(&str, Value)]) -> Result<(), String> {
        let d = &self.0;
        let inner = &d.events.0;
        if let Some((unknown, _)) = values.iter().find(|(k, _)| !d.keys.iter().any(|def| def.name == *k)) {
            return Err(format!("{} has no key \"{unknown}\"", d.name));
        }
        // The camera registers a declaration a moment after it was made; an event before that is lost.
        let asked = Instant::now();
        while !READY.lock().unwrap().as_ref().is_some_and(|ready| ready.contains(&d.number)) {
            if asked.elapsed() > Duration::from_secs(3) {
                return Err("the camera has not registered the event yet".into());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        unsafe {
            let _turn = inner.turn.lock().unwrap();
            let set = Set(&inner.lib, (inner.lib.ax_event_key_value_set_new)());
            topic_keys(&set, &inner.app, &d.name)?;
            for def in &d.keys {
                match values.iter().find(|(k, _)| *k == def.name) {
                    Some((_, value)) => set.add(&def.name, None, value)?,
                    None if def.source => set.add(&def.name, None, &def.value)?,
                    None if values.is_empty() && !d.stateless => set.add(&def.name, None, &def.value)?,
                    None => {}
                }
            }
            // No time stamp: the library sets the current time. The event has its own copy of the set.
            let event = (inner.lib.ax_event_new2)(set.1, std::ptr::null_mut());
            if event.is_null() {
                return Err("ax_event_new2 gave no event".into());
            }
            let mut e = std::ptr::null_mut();
            let sent = (inner.lib.ax_event_handler_send_event)(inner.handler, d.native, event, &mut e);
            (inner.lib.ax_event_free)(event);
            if sent == 0 {
                return Err(take_error(e).1);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_topics_and_keys_are_plain() {
        assert!(plain("DoorOpen") && plain("door_1"));
        assert!(!plain("") && !plain("Door open") && !plain("1door") && !plain("tns:x"));
    }

    #[test]
    fn on_a_pc_events_are_missing_with_a_reason() {
        if cfg!(not(target_arch = "aarch64")) {
            assert!(Events::open("Demo", "Demo").is_err());
            assert!(Events::open("Not plain", "Demo").err().unwrap().contains("letters"));
        }
    }
}

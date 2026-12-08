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
use acapkit_glib::{main_loop, on_main_loop, take_error, take_string, GError};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

type Ptr = *mut c_void;
type Failure = *mut *mut GError;
type OnDeclared = unsafe extern "C" fn(c_uint, *mut c_void);
type OnEvent = unsafe extern "C" fn(c_uint, Ptr, *mut c_void);
type OnUnsubscribed = unsafe extern "C" fn(c_uint, *mut c_void, *mut GError);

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
        fn ax_event_handler_subscribe(Ptr, Ptr, *mut c_uint, OnEvent, *mut c_void, Failure) -> c_int;
        fn ax_event_handler_unsubscribe(Ptr, c_uint, Failure) -> c_int;
        fn ax_event_get_key_value_set(Ptr) -> *const c_void;
        fn ax_event_get_time_stamp2(Ptr) -> Ptr;
        fn ax_event_key_value_set_get_value_type(*const c_void, *const c_char, *const c_char, *mut c_int, Failure) -> c_int;
        fn ax_event_key_value_set_get_integer(*const c_void, *const c_char, *const c_char, *mut c_int, Failure) -> c_int;
        fn ax_event_key_value_set_get_boolean(*const c_void, *const c_char, *const c_char, *mut c_int, Failure) -> c_int;
        fn ax_event_key_value_set_get_double(*const c_void, *const c_char, *const c_char, *mut f64, Failure) -> c_int;
        fn ax_event_key_value_set_get_string(*const c_void, *const c_char, *const c_char, *mut *mut c_char, Failure) -> c_int;
    }
    optional {
        // Not in AXIS OS 11.11 (measured on a Q1700-LE); in 12.11.
        fn ax_event_handler_unsubscribe_and_notify(Ptr, c_uint, Option<OnUnsubscribed>, *mut c_void, Failure) -> c_int;
    }
}

library! {
    /// The two functions that read a time stamp.
    Dates {
        fn g_date_time_to_unix(Ptr) -> i64;
        fn g_date_time_get_microsecond(Ptr) -> c_int;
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
    dates: Dates,
    handler: Ptr,
    /// One call into the library at a time.
    turn: &'static Mutex<()>,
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

    /// As `add`, for a key that is a C string already and a namespace that may be null.
    unsafe fn add_spaced(&self, key: &CStr, space: *const c_char, value: &Value) -> Result<(), String> {
        let space = (!space.is_null()).then(|| CStr::from_ptr(space));
        self.add(&key.to_string_lossy(), space, value)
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
        let dates = Dates::open("libglib-2.0.so.0")?;
        let handler = *HANDLER.get_or_init(|| unsafe { (lib.ax_event_handler_new)() } as usize) as Ptr;
        if handler.is_null() {
            return Err("ax_event_handler_new gave no handler".into());
        }
        let _ = FREE.set(lib.ax_event_free);
        Ok(Events(Arc::new(Inner { lib, dates, handler, turn: &TURN, app: app.into(), app_nice: nice.into() })))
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

// ---- Subscriptions ----

/// An event that arrived.
#[derive(Debug, Clone, PartialEq)]
pub struct Arrived {
    /// When it happened, in milliseconds since 1970.
    pub time: f64,
    /// The keys of the filter with the values the event carries. A key the event does not have is left out.
    pub values: Vec<(String, Value)>,
}

impl Arrived {
    pub fn value(&self, key: &str) -> Option<&Value> {
        self.values.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    /// `{"time": <ms>, "values": {"key": value, ...}}`
    pub fn to_json(&self) -> String {
        let values: Vec<String> = self
            .values
            .iter()
            .map(|(k, v)| {
                let value = match v {
                    Value::Bool(b) => b.to_string(),
                    Value::Int(i) => i.to_string(),
                    Value::Double(d) if d.is_finite() => d.to_string(),
                    Value::Double(_) => "null".into(),
                    Value::Text(t) => acapkit_json::string(t),
                };
                format!("{}:{}", acapkit_json::string(k), value)
            })
            .collect();
        format!("{{\"time\":{},\"values\":{{{}}}}}", self.time.round(), values.join(","))
    }
}

/// A key as the filter names it (`tnsaxis:topic1`, `port`) and as the library wants it.
struct FilterKey {
    name: String,
    key: CString,
    space: Option<CString>,
}

struct Shared {
    events: Events,
    keys: Vec<FilterKey>,
    queue: Mutex<VecDeque<Arrived>>,
    arrived: Condvar,
}

/// The subscriptions by our own number. A callback gets a number, never a pointer.
static SUBSCRIPTIONS: Mutex<Option<HashMap<usize, Arc<Shared>>>> = Mutex::new(None);
/// `ax_event_free`, for an event that arrives when its subscription is no longer in the table.
static FREE: OnceLock<unsafe extern "C" fn(Ptr)> = OnceLock::new();
/// The one event handler of the app. The library gives every handler its own numbers, so with
/// two of them every declaration has the number 1: it is made once and never freed.
static HANDLER: OnceLock<usize> = OnceLock::new();
/// One call with the handler at a time, whichever `Events` it comes from.
static TURN: Mutex<()> = Mutex::new(());
/// The most events that wait in one subscription; the oldest goes when a new one comes.
const QUEUE: usize = 256;

unsafe extern "C" fn on_event(_subscription: c_uint, event: Ptr, user_data: *mut c_void) {
    let shared = SUBSCRIPTIONS.lock().unwrap().as_ref().and_then(|all| all.get(&(user_data as usize)).cloned());
    let Some(shared) = shared else {
        // The subscription is just ending. The receiver of the callback frees the event all the same.
        if let Some(free) = FREE.get() {
            free(event);
        }
        return;
    };
    let inner = &shared.events.0;
    let copy = read(inner, event, &shared.keys);
    // The receiver of the callback frees the event.
    (inner.lib.ax_event_free)(event);
    let mut queue = shared.queue.lock().unwrap();
    if queue.len() >= QUEUE {
        queue.pop_front();
    }
    queue.push_back(copy);
    shared.arrived.notify_all();
}

unsafe extern "C" fn on_unsubscribed(_subscription: c_uint, _user_data: *mut c_void, error: *mut GError) {
    if !error.is_null() {
        // The error is ours to free.
        eprintln!("events: unsubscribe: {}", take_error(error).1);
    }
}

/// Copies the values of `keys` out of a native event. Runs on the GLib thread.
unsafe fn read(inner: &Inner, event: Ptr, keys: &[FilterKey]) -> Arrived {
    let lib = &inner.lib;
    let set = (lib.ax_event_get_key_value_set)(event);
    let mut values = Vec::new();
    for k in keys {
        let (key, space) = (k.key.as_ptr(), k.space.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()));
        let mut kind: c_int = -1;
        let mut e = std::ptr::null_mut();
        if set.is_null() || (lib.ax_event_key_value_set_get_value_type)(set, key, space, &mut kind, &mut e) == 0 {
            // The event does not have this key.
            if !e.is_null() {
                take_error(e);
            }
            continue;
        }
        let none = std::ptr::null_mut();
        let value = match kind {
            INT => {
                let mut v: c_int = 0;
                ((lib.ax_event_key_value_set_get_integer)(set, key, space, &mut v, none) != 0).then_some(Value::Int(v))
            }
            BOOL => {
                let mut v: c_int = 0;
                ((lib.ax_event_key_value_set_get_boolean)(set, key, space, &mut v, none) != 0).then_some(Value::Bool(v != 0))
            }
            DOUBLE => {
                let mut v: f64 = 0.0;
                ((lib.ax_event_key_value_set_get_double)(set, key, space, &mut v, none) != 0).then_some(Value::Double(v))
            }
            STRING => {
                let mut v: *mut c_char = std::ptr::null_mut();
                // The string is a copy that is ours to free.
                ((lib.ax_event_key_value_set_get_string)(set, key, space, &mut v, none) != 0 && !v.is_null()).then(|| Value::Text(take_string(v)))
            }
            // An element item (XML) has no simple form.
            _ => None,
        };
        if let Some(value) = value {
            values.push((k.name.clone(), value));
        }
    }
    // The time stamp belongs to the event (ax_event_free releases it).
    let stamp = (lib.ax_event_get_time_stamp2)(event);
    let time = if stamp.is_null() {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
    } else {
        (inner.dates.g_date_time_to_unix)(stamp) as f64 * 1000.0 + ((inner.dates.g_date_time_get_microsecond)(stamp) / 1000) as f64
    };
    Arrived { time, values }
}

impl Events {
    /// Subscribes to the events that match `filter`: keys with a value must have it, keys with
    /// `None` only say that their value is wanted. A filter comes from `Event::filter()` or from
    /// the value of `<ak-event-picker>`. Topic keys carry their namespace: `tnsaxis:topic1`.
    pub fn subscribe(&self, filter: &[(String, Option<Value>)]) -> Result<Subscription, String> {
        let inner = &self.0;
        let mut keys = Vec::new();
        for (name, _) in filter {
            let (space, key) = match name.split_once(':') {
                Some((space, key)) => (Some(c(space)), key),
                None => (None, name.as_str()),
            };
            if key.is_empty() {
                return Err("A key of a filter must not be empty".into());
            }
            keys.push(FilterKey { name: name.clone(), key: c(key), space });
        }
        let number = {
            let mut next = NEXT.lock().unwrap();
            *next += 1;
            *next
        };
        let shared = Arc::new(Shared { events: self.clone(), keys, queue: Mutex::new(VecDeque::new()), arrived: Condvar::new() });
        // In the table before the library knows it: the first event can come during the call.
        SUBSCRIPTIONS.lock().unwrap().get_or_insert_with(HashMap::new).insert(number, shared.clone());
        let mut native = 0;
        let made = unsafe {
            let set = Set(&inner.lib, (inner.lib.ax_event_key_value_set_new)());
            let mut result = Ok(());
            for ((_, value), k) in filter.iter().zip(&shared.keys) {
                let space = k.space.as_ref().map_or(std::ptr::null(), |s| s.as_ptr());
                let mut e = std::ptr::null_mut();
                let added = match value {
                    // No value: any value. The library takes a null pointer with the type string.
                    None => (inner.lib.ax_event_key_value_set_add_key_value)(set.1, k.key.as_ptr(), space, std::ptr::null(), STRING, &mut e),
                    Some(value) => {
                        result = set.add_spaced(&k.key, space, value);
                        1
                    }
                };
                if added == 0 {
                    result = Err(take_error(e).1);
                }
                if result.is_err() {
                    break;
                }
            }
            if result.is_ok() {
                let mut e = std::ptr::null_mut();
                if (inner.lib.ax_event_handler_subscribe)(inner.handler, set.1, &mut native, on_event, number as *mut c_void, &mut e) == 0 {
                    result = Err(take_error(e).1);
                }
            }
            result
        };
        if let Err(why) = made {
            if let Some(all) = SUBSCRIPTIONS.lock().unwrap().as_mut() {
                all.remove(&number);
            }
            return Err(why);
        }
        // The camera takes a moment to make the subscription active and the library does not say
        // when (measured on AXIS OS 12: 7 to 12 ms). An event sent before that is missed.
        std::thread::sleep(Duration::from_millis(30));
        Ok(Subscription { shared, number, native })
    }
}

/// A running subscription. It ends when this is dropped.
pub struct Subscription {
    shared: Arc<Shared>,
    number: usize,
    native: c_uint,
}

impl Subscription {
    /// The next event, waiting for it at most `wait`.
    pub fn next(&self, wait: Duration) -> Option<Arrived> {
        let until = Instant::now() + wait;
        let mut queue = self.shared.queue.lock().unwrap();
        loop {
            if let Some(event) = queue.pop_front() {
                return Some(event);
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            queue = self.shared.arrived.wait_timeout(queue, left).unwrap().0;
        }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if let Some(all) = SUBSCRIPTIONS.lock().unwrap().as_mut() {
            all.remove(&self.number);
        }
        let inner = &self.shared.events.0;
        if let Some(unsubscribe) = inner.lib.ax_event_handler_unsubscribe_and_notify {
            // Not ax_event_handler_unsubscribe: it blocks on the main loop, which another thread runs.
            unsafe { unsubscribe(inner.handler, self.native, Some(on_unsubscribed), std::ptr::null_mut(), std::ptr::null_mut()) };
        } else {
            // An older AXIS OS has only the one that waits for the main loop: call it there.
            let (events, native) = (self.shared.events.clone(), self.native);
            let _ = on_main_loop(move || unsafe {
                (events.0.lib.ax_event_handler_unsubscribe)(events.0.handler, native, std::ptr::null_mut());
            });
        }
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
    fn an_arrived_event_as_json() {
        let a = Arrived { time: 1700000000123.4, values: vec![("port".into(), Value::Int(3)), ("active".into(), Value::Bool(true)), ("name".into(), Value::Text("a\"b".into()))] };
        assert_eq!(a.to_json(), "{\"time\":1700000000123,\"values\":{\"port\":3,\"active\":true,\"name\":\"a\\\"b\"}}");
        assert_eq!(a.value("port"), Some(&Value::Int(3)));
    }

    #[test]
    fn on_a_pc_events_are_missing_with_a_reason() {
        if cfg!(not(target_arch = "aarch64")) {
            assert!(Events::open("Demo", "Demo").is_err());
            assert!(Events::open("Not plain", "Demo").err().unwrap().contains("letters"));
        }
    }
}

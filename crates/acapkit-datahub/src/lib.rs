//! The Device Data Hub of AXIS OS: named topics that apps and the device itself write data to and
//! read data from. The device publishes its scene metadata there (object tracks, frames), and two
//! apps can talk to each other through a topic of their own. It takes the place of the Message
//! Broker (Metadata Broker), which AXIS OS 13 no longer has.
//!
//! This crate binds every function of the client library (libdevice-data-hub-client-c.so.0,
//! headers datahub/client.h, common.h, writer.h and subscriber.h of ACAP Native SDK 12.11.0). The
//! library is opened at run time, so an app starts on a device without it and says so.
//!
//! What the app needs:
//! - AXIS OS 12.11 or later, and a manifest with `schemaVersion` 2.2.0 or later.
//! - `resources.deviceDataHub.enabled` in the manifest: `App::data_hub()` writes it.
//! - For a topic of its own, an entry in the access list that says who may do what with it:
//!   `App::data_hub_topic(..)`. Topic names start with a domain turned round that is yours
//!   (`com.example.myapp.state.v1`); `com.axis` belongs to Axis.
//!
//! ```no_run
//! use acapkit_datahub::{Hub, Subscription, Topic};
//! let hub = Hub::connect("myapp").expect("the data hub");
//! // Read what the device says about the scene.
//! let tracks = hub.subscriber("tracks").expect("a subscriber");
//! tracks.on_data(|sample| println!("{} at {} ms: {}", sample.topic, sample.time_ms, sample.json));
//! tracks.subscribe(&Subscription::to("com.axis.scene.object_track.v1")).expect("subscribe");
//! // Write to a topic of the app's own.
//! hub.ensure(&Topic::new("com.example.myapp.state.v1", "What the app sees")).expect("the topic");
//! let writer = hub.writer("state", "com.example.myapp.state.v1").expect("a writer");
//! writer.write(None, r#"{"people":3}"#, None).expect("write");
//! ```
//!
//! Listeners run on threads of the library. Keep them short: copy what is needed and do the work
//! elsewhere. The header does not say whether one client may be called from several threads at
//! once, so every call here waits for the one before it on the same object.
//!
//! Seen on a camera (AXIS P3265-V, AXIS OS 12.11): data must be a JSON object, anything else is
//! taken and never arrives; a subscription needs a topic name in every filter; a topic the
//! manifest does not name is refused with code 23; a topic stays after the app that made it has
//! stopped. `reference/datahub.md` of the kit has all of it, with the topics of the device.

mod standin;
mod sys;

use acapkit_json as json;
use standin::Fake;
use std::collections::BTreeMap;
use std::ffi::{c_char, CStr, CString};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use sys::{Lib, Ptr};

/// Why the data hub refused. The codes are those of `DHErrorCode`.
#[derive(Debug, Clone, PartialEq)]
pub struct Refused {
    pub code: u32,
    /// The library's own words.
    pub message: String,
    /// What was asked for, as a sentence for a user.
    pub sentence: String,
}

impl Refused {
    fn new(code: u32, sentence: &str, message: &str) -> Refused {
        Refused { code, message: message.into(), sentence: sentence.into() }
    }
    /// There is no such topic (code 7).
    pub fn no_topic(&self) -> bool {
        self.code == INVALID_TOPIC
    }
    /// The topic or the instance is there already (codes 12 and 19).
    pub fn exists(&self) -> bool {
        matches!(self.code, TOPIC_EXISTS | INSTANCE_EXISTS)
    }
    /// The manifest does not allow it (codes 11, 23 and 27).
    pub fn not_allowed(&self) -> bool {
        matches!(self.code, AUTHENTICATION_FAILED | AUTHORIZATION_FAILED | CREDENTIAL_ERROR)
    }
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.message.is_empty() {
            write!(f, "{}", self.sentence)
        } else {
            write!(f, "{}: {}", self.sentence, self.message)
        }
    }
}

impl std::error::Error for Refused {}

// DHErrorCode, all of them.
pub const INVALID_PARAMS: u32 = 0;
pub const DATA_TOO_BIG: u32 = 1;
pub const NOT_CONNECTED: u32 = 2;
pub const ALREADY_CONNECTED: u32 = 3;
pub const UNKNOWN_ERROR: u32 = 4;
pub const INTERNAL_ERROR: u32 = 5;
pub const INVALID_ID: u32 = 6;
pub const INVALID_TOPIC: u32 = 7;
pub const NOT_INITIALIZED: u32 = 8;
pub const MAX_CLIENTS: u32 = 9;
pub const MAX_CONNECTIONS: u32 = 10;
pub const AUTHENTICATION_FAILED: u32 = 11;
pub const TOPIC_EXISTS: u32 = 12;
pub const MAX_TOPIC: u32 = 13;
pub const CONNECTION_ERROR: u32 = 14;
pub const INVALID_DATA: u32 = 15;
pub const INVALID_INSTANCE: u32 = 16;
pub const INVALID_KEYS: u32 = 17;
pub const INVALID_SUBSCRIPTION: u32 = 18;
pub const INSTANCE_EXISTS: u32 = 19;
pub const INSTANCES_NOT_SUPPORTED: u32 = 20;
pub const MAX_INSTANCES: u32 = 21;
pub const MAX_SUBSCRIPTIONS: u32 = 22;
pub const AUTHORIZATION_FAILED: u32 = 23;
pub const MAX_PRODUCTIONS: u32 = 24;
pub const INVALID_PRODUCTION: u32 = 25;
pub const INVALID_REQUEST: u32 = 26;
pub const CREDENTIAL_ERROR: u32 = 27;

/// How much the library writes about itself (`DHLogLevel`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LogLevel {
    Off = 0,
    Critical = 1,
    Error = 2,
    Warning = 3,
    Info = 4,
    Debug = 5,
    Trace = 6,
}

/// Where it writes (`DHLogTarget`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LogTarget {
    Console = 0,
    Syslog = 1,
}

/// One value of the keys that name an instance.
#[derive(Debug, Clone, PartialEq)]
pub enum Key {
    Text(String),
    Whole(i64),
}

/// The keys that name one instance of a topic: `Keys::new().whole("videoChannel", 1)`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Keys(pub Vec<(String, Key)>);

impl Keys {
    pub fn new() -> Keys {
        Keys(Vec::new())
    }
    pub fn text(mut self, name: &str, value: &str) -> Keys {
        self.0.retain(|(n, _)| n != name);
        self.0.push((name.into(), Key::Text(value.into())));
        self
    }
    pub fn whole(mut self, name: &str, value: i64) -> Keys {
        self.0.retain(|(n, _)| n != name);
        self.0.push((name.into(), Key::Whole(value)));
        self
    }
    pub fn get(&self, name: &str) -> Option<&Key> {
        self.0.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }
    /// The same keys with the same values, in any order.
    pub fn same(&self, other: &Keys) -> bool {
        self.0.len() == other.0.len() && self.0.iter().all(|(n, v)| other.get(n) == Some(v))
    }
    /// `{"videoChannel":1,"zone":"door"}`
    pub fn to_json(&self) -> String {
        let members: Vec<String> = self
            .0
            .iter()
            .map(|(n, v)| {
                format!(
                    "{}:{}",
                    json::string(n),
                    match v {
                        Key::Text(t) => json::string(t),
                        Key::Whole(w) => w.to_string(),
                    }
                )
            })
            .collect();
        format!("{{{}}}", members.join(","))
    }
}

/// One instance of a topic: a part of its data with keys of its own, such as one video channel.
#[derive(Debug, Clone, PartialEq)]
pub struct Instance {
    pub topic: String,
    pub keys: Keys,
    /// What the writer said about it when it made it. Often empty.
    pub info: String,
}

/// One piece of data of a topic.
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub topic: String,
    pub id: u64,
    /// It was kept by the hub and is handed over now, not written this moment.
    pub historical: bool,
    /// When the writer says it is from, in milliseconds since 1970.
    pub time_ms: i64,
    /// The data, as JSON.
    pub json: String,
}

/// The definition of a topic, in the form the device takes (seen on AXIS OS 12.11):
/// `Topic::new("com.example.myapp.state.v1", "What the app sees").key_whole("channel").keep(3)`.
#[derive(Debug, Clone, PartialEq)]
pub struct Topic {
    pub name: String,
    pub description: String,
    pub version: String,
    /// A JSON schema of the data, as JSON text. `{}` allows anything.
    pub schema: String,
    /// The names of the keys, and whether each is a whole number (else a text).
    pub keys: Vec<(String, bool)>,
    /// How many samples the hub keeps for those who subscribe later, per instance. 0 keeps none.
    pub kept: u32,
    pub max_instances: u32,
}

impl Topic {
    /// A topic without keys that keeps nothing: who subscribes later gets only what is written
    /// from then on.
    pub fn new(name: &str, description: &str) -> Topic {
        Topic { name: name.into(), description: description.into(), version: "1.0.0".into(), schema: "{}".into(), keys: Vec::new(), kept: 0, max_instances: 0 }
    }
    pub fn version(mut self, version: &str) -> Topic {
        self.version = version.into();
        self
    }
    /// The JSON schema the data follows, as JSON text.
    pub fn schema(mut self, schema: &str) -> Topic {
        self.schema = schema.into();
        self
    }
    /// A key that is a whole number, such as a video channel. A topic with keys has instances.
    pub fn key_whole(mut self, name: &str) -> Topic {
        self.keys.push((name.into(), true));
        self
    }
    /// A key that is a text.
    pub fn key_text(mut self, name: &str) -> Topic {
        self.keys.push((name.into(), false));
        self
    }
    /// The hub keeps the last `samples` of every instance (1 to 128) and hands them to those who
    /// subscribe with `from_oldest()`.
    pub fn keep(mut self, samples: u32) -> Topic {
        self.kept = samples.clamp(1, 128);
        self
    }
    /// How many instances the topic may have (up to 512). Without it a topic with keys gets 32.
    pub fn max_instances(mut self, instances: u32) -> Topic {
        self.max_instances = instances.min(512);
        self
    }
    /// The definition as the device takes it.
    pub fn to_json(&self) -> String {
        let keys: Vec<String> = self.keys.iter().map(|(name, whole)| format!("{{\"name\":{},\"type\":\"{}\"}}", json::string(name), if *whole { "integer" } else { "string" })).collect();
        let instances = if self.keys.is_empty() { 0 } else if self.max_instances == 0 { 32 } else { self.max_instances };
        let qos = if self.kept > 0 { format!("{{\"durability\":\"CACHED\",\"max_instances\":{instances},\"max_samples\":{}}}", self.kept) } else { format!("{{\"durability\":\"VOLATILE\",\"max_instances\":{instances}}}") };
        format!("{{\"topic_name\":{},\"description\":{},\"version\":{},\"data_schema\":{},\"keys\":[{}],\"qos\":{}}}", json::string(&self.name), json::string(&self.description), json::string(&self.version), if self.schema.trim().is_empty() { "{}" } else { self.schema.trim() }, keys.join(","), qos)
    }
}

/// One filter of a subscription. It needs at least one topic name: the device refuses a filter
/// without ("At least one topic filter must be provided"). Instances and expressions narrow it:
/// on a camera a filter with a topic and the expression `.n > 3` let through only the data of
/// that topic with `n` above 3. Several filters are alternatives.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Filter {
    pub topics: Vec<String>,
    pub instances: Vec<Keys>,
    pub expressions: Vec<String>,
}

/// What a subscriber asks for: `Subscription::to("com.axis.scene.object_track.v1")`.
#[derive(Debug, Clone, PartialEq)]
pub struct Subscription {
    pub filters: Vec<Filter>,
    pub topic_updates: bool,
    pub instance_updates: bool,
    pub data: bool,
    pub from_oldest: bool,
}

impl Default for Subscription {
    fn default() -> Self {
        Subscription { filters: Vec::new(), topic_updates: false, instance_updates: false, data: true, from_oldest: false }
    }
}

impl Subscription {
    pub fn new() -> Subscription {
        Subscription::default()
    }
    /// The data of one topic, from now on.
    pub fn to(topic: &str) -> Subscription {
        Subscription::new().topic(topic)
    }
    fn last(&mut self) -> &mut Filter {
        if self.filters.is_empty() {
            self.filters.push(Filter::default());
        }
        self.filters.last_mut().expect("a filter")
    }
    /// Adds a topic name to the filter.
    pub fn topic(mut self, name: &str) -> Subscription {
        self.last().topics.push(name.into());
        self
    }
    /// Adds an instance to the filter.
    pub fn instance(mut self, keys: Keys) -> Subscription {
        self.last().instances.push(keys);
        self
    }
    /// Adds an expression over the data to the filter. The header allows `()`, `==`, `!=`, `>`,
    /// `>=`, `<=`, `<`, `and`, `or`, `not` and `has()`, with fields written `.field.subfield`.
    pub fn expression(mut self, expression: &str) -> Subscription {
        self.last().expressions.push(expression.into());
        self
    }
    /// Starts another filter: what follows goes into it.
    pub fn another_filter(mut self) -> Subscription {
        self.filters.push(Filter::default());
        self
    }
    /// Also the data the hub has kept, oldest first, before what is written from now on.
    pub fn from_oldest(mut self) -> Subscription {
        self.from_oldest = true;
        self
    }
    /// Also hear when a topic is made or deleted.
    pub fn topic_updates(mut self) -> Subscription {
        self.topic_updates = true;
        self
    }
    /// Also hear when an instance is made or deleted.
    pub fn instance_updates(mut self) -> Subscription {
        self.instance_updates = true;
        self
    }
    /// No data, only the updates asked for.
    pub fn no_data(mut self) -> Subscription {
        self.data = false;
        self
    }
}

fn lib() -> Result<&'static Lib, String> {
    static LIB: OnceLock<Result<Lib, String>> = OnceLock::new();
    LIB.get_or_init(|| Lib::open(sys::FILE)).as_ref().map_err(Clone::clone)
}

fn c(text: &str, sentence: &str) -> Result<CString, Refused> {
    CString::new(text).map_err(|_| Refused::new(INVALID_PARAMS, sentence, "A text must not hold a zero byte"))
}

unsafe fn text(s: *const c_char) -> String {
    if s.is_null() {
        String::new()
    } else {
        CStr::from_ptr(s).to_string_lossy().into_owned()
    }
}

/// Copies a `DHError` into Rust and destroys it.
unsafe fn refused(lib: &Lib, error: Ptr, sentence: &str) -> Refused {
    if error.is_null() {
        return Refused::new(UNKNOWN_ERROR, sentence, "The library gave no reason");
    }
    let out = Refused::new((lib.dh_error_get_code)(error), sentence, &text((lib.dh_error_get_message)(error)));
    (lib.dh_error_destroy)(error);
    out
}

/// The library's keys for the length of one call.
struct NativeKeys<'a> {
    lib: &'a Lib,
    ptr: Ptr,
}

impl<'a> NativeKeys<'a> {
    unsafe fn make(lib: &'a Lib, keys: Option<&Keys>, sentence: &str) -> Result<NativeKeys<'a>, Refused> {
        let Some(keys) = keys else { return Ok(NativeKeys { lib, ptr: std::ptr::null_mut() }) };
        let native = NativeKeys { lib, ptr: (lib.dh_instance_keys_create)() };
        for (name, value) in &keys.0 {
            let c_name = c(name, sentence)?;
            let mut error: Ptr = std::ptr::null_mut();
            let ok = match value {
                Key::Text(t) => {
                    let c_value = c(t, sentence)?;
                    (lib.dh_instance_keys_add_string)(native.ptr, c_name.as_ptr(), c_value.as_ptr(), &mut error)
                }
                Key::Whole(w) => (lib.dh_instance_keys_add_integer)(native.ptr, c_name.as_ptr(), *w, &mut error),
            };
            if !ok {
                return Err(refused(lib, error, sentence));
            }
        }
        Ok(native)
    }
}

impl Drop for NativeKeys<'_> {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { (self.lib.dh_instance_keys_destroy)(self.ptr) };
        }
    }
}

type OnConnection = Arc<dyn Fn(bool) + Send + Sync>;
type OnData = Arc<dyn Fn(&Sample) + Send + Sync>;
type OnTopic = Arc<dyn Fn(&str, bool) + Send + Sync>;
type OnInstance = Arc<dyn Fn(&Instance, bool) + Send + Sync>;
type OnWanted = Arc<dyn Fn(u64, bool) + Send + Sync>;

enum Client {
    Device { lib: &'static Lib, ptr: usize },
    StandIn(Arc<Fake>),
}

struct HubInner {
    name: String,
    client: Client,
    /// One call at a time on the client.
    calls: Mutex<()>,
    on_connection: Mutex<Option<OnConnection>>,
    /// The names and kinds (true: a whole number) of the keys of each topic, from its definition.
    key_names: Mutex<BTreeMap<String, Vec<(String, bool)>>>,
    /// What the library's listeners of writers and subscribers that are gone pointed to. The
    /// headers promise only for the client that destroying it waits for running listeners, so
    /// these few bytes stay until the client is destroyed. Their closures are dropped at once.
    kept: Mutex<Vec<Box<dyn std::any::Any + Send>>>,
    /// A stand-in: the topics of its own the app may make, as its manifest would name them.
    allowed: Option<Vec<String>>,
}

impl HubInner {
    /// One call at a time on the device's client. Not in a stand-in: its listeners run on the
    /// caller's thread and may call back.
    fn one(&self) -> Option<MutexGuard<'_, ()>> {
        matches!(self.client, Client::Device { .. }).then(|| lock(&self.calls))
    }
}

unsafe impl Send for HubInner {}
unsafe impl Sync for HubInner {}

impl Drop for HubInner {
    fn drop(&mut self) {
        if let Client::Device { lib, ptr } = &self.client {
            // Waits until listeners that are running have returned.
            unsafe { (lib.dh_client_destroy)(*ptr as Ptr) };
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A connection to the data hub. Cheap to copy. It is closed when the last copy, writer and
/// subscriber of it are gone.
#[derive(Clone)]
pub struct Hub {
    inner: Arc<HubInner>,
}

unsafe extern "C" fn connection_changed(state: u32, user: Ptr) {
    let inner = &*(user as *const HubInner);
    let listener = lock(&inner.on_connection).clone();
    if let Some(listener) = listener {
        listener(state == 1);
    }
}

impl Hub {
    /// Makes a client with this name and connects it. The device takes the app's own user as the
    /// one who asks, so nothing is to be logged in with; the manifest must switch the data hub on.
    pub fn connect(name: &str) -> Result<Hub, Refused> {
        let hub = Hub::open(name)?;
        hub.reconnect()?;
        Ok(hub)
    }

    /// Makes a client without connecting it: for setting `on_connection` or `log` first. Then
    /// `reconnect()`.
    pub fn open(name: &str) -> Result<Hub, Refused> {
        let sentence = "The data hub could not be opened";
        let lib = lib().map_err(|why| Refused::new(NOT_INITIALIZED, sentence, &why))?;
        let c_name = c(name, sentence)?;
        let mut error: Ptr = std::ptr::null_mut();
        let ptr = unsafe { (lib.dh_client_create)(c_name.as_ptr(), &mut error) };
        if ptr.is_null() {
            return Err(unsafe { refused(lib, error, sentence) });
        }
        let hub = Hub::with(name, Client::Device { lib, ptr: ptr as usize }, None);
        // The listener gets the hub's inner part, which stays where it is for as long as the client lives.
        let mut error: Ptr = std::ptr::null_mut();
        if !unsafe { (lib.dh_client_set_connection_update_callback)(ptr, connection_changed, Arc::as_ptr(&hub.inner) as Ptr, &mut error) } {
            return Err(unsafe { refused(lib, error, sentence) });
        }
        Ok(hub)
    }

    /// A data hub in memory, for a PC and for tests: topics, instances, kept samples, writers and
    /// subscribers in one process. Expressions over the data are not worked out: they let
    /// everything through. Every stand-in is a hub of its own. Its listeners run on the thread
    /// that wrote or subscribed, not on a thread of their own as on the device. A topic that
    /// starts with `com.axis.` cannot be made, as on the device.
    pub fn stand_in(name: &str) -> Hub {
        Hub::with(name, Client::StandIn(Arc::new(Fake::default())), None)
    }

    /// A stand-in that, like the device, lets the app make only the topics its manifest names:
    /// give the names the app declares with `App::data_hub_topic`. Any other is refused with
    /// code 23, so a missing declaration shows on a PC already.
    pub fn stand_in_allowing(name: &str, topics: &[&str]) -> Hub {
        Hub::with(name, Client::StandIn(Arc::new(Fake::default())), Some(topics.iter().map(|t| t.to_string()).collect()))
    }

    /// Another client of the same stand-in, as a second app would be.
    pub fn stand_in_beside(&self, name: &str) -> Hub {
        match &self.inner.client {
            Client::StandIn(fake) => Hub::with(name, Client::StandIn(fake.clone()), None),
            Client::Device { .. } => panic!("only a stand-in has clients beside it"),
        }
    }

    fn with(name: &str, client: Client, allowed: Option<Vec<String>>) -> Hub {
        Hub { inner: Arc::new(HubInner { name: name.into(), client, calls: Mutex::new(()), on_connection: Mutex::new(None), key_names: Mutex::new(BTreeMap::new()), kept: Mutex::new(Vec::new()), allowed }) }
    }

    /// The name the client was made with.
    pub fn name(&self) -> &str {
        &self.inner.name
    }

    /// Connects, also again after `disconnect` or a lost connection.
    pub fn reconnect(&self) -> Result<(), Refused> {
        let _one = self.inner.one();
        if let Client::Device { lib, ptr } = &self.inner.client {
            let mut error: Ptr = std::ptr::null_mut();
            if !unsafe { (lib.dh_client_connect)(*ptr as Ptr, &mut error) } {
                return Err(unsafe { refused(lib, error, "The data hub could not be connected to") });
            }
        }
        Ok(())
    }

    /// Disconnects. Writers and subscriptions made with this client are of no use afterwards.
    pub fn disconnect(&self) -> Result<(), Refused> {
        let _one = self.inner.one();
        if let Client::Device { lib, ptr } = &self.inner.client {
            let mut error: Ptr = std::ptr::null_mut();
            if !unsafe { (lib.dh_client_disconnect)(*ptr as Ptr, &mut error) } {
                return Err(unsafe { refused(lib, error, "The data hub could not be disconnected from") });
            }
        }
        Ok(())
    }

    /// Whether the client is connected now.
    pub fn connected(&self) -> bool {
        match &self.inner.client {
            Client::Device { lib, ptr } => unsafe { (lib.dh_client_get_connection_state)(*ptr as Ptr) == 1 },
            Client::StandIn(_) => true,
        }
    }

    /// Calls `listener(connected)` when the connection is made or lost. Only note the state in
    /// it: `connect` and `reconnect` hold the client while the library calls, so a listener that
    /// asks the hub would wait for itself.
    pub fn on_connection(&self, listener: impl Fn(bool) + Send + Sync + 'static) {
        *lock(&self.inner.on_connection) = Some(Arc::new(listener));
    }

    /// How much the library writes about itself, and where.
    pub fn log(&self, level: LogLevel, target: LogTarget) -> Result<(), Refused> {
        let _one = self.inner.one();
        if let Client::Device { lib, ptr } = &self.inner.client {
            let mut error: Ptr = std::ptr::null_mut();
            if !unsafe { (lib.dh_client_set_logging)(*ptr as Ptr, level as u32, target as u32, &mut error) } {
                return Err(unsafe { refused(lib, error, "The logging of the data hub could not be set") });
            }
        }
        Ok(())
    }

    /// The names of all topics the hub has.
    pub fn topics(&self) -> Result<Vec<String>, Refused> {
        let _one = self.inner.one();
        match &self.inner.client {
            Client::Device { lib, ptr } => unsafe {
                let mut error: Ptr = std::ptr::null_mut();
                let list = (lib.dh_client_get_topic_list)(*ptr as Ptr, &mut error);
                if list.is_null() {
                    // No list and no reason is an empty hub.
                    return if error.is_null() { Ok(Vec::new()) } else { Err(refused(lib, error, "The topics could not be listed")) };
                }
                let names = (0..(lib.dh_topic_list_get_count)(list)).map(|i| text((lib.dh_topic_list_get_name)(list, i))).collect();
                (lib.dh_topic_list_destroy)(list);
                Ok(names)
            },
            Client::StandIn(fake) => Ok(fake.topics_list()),
        }
    }

    /// The definition of a topic, as JSON.
    pub fn topic(&self, name: &str) -> Result<String, Refused> {
        let sentence = format!("The topic {name} could not be read");
        let _one = self.inner.one();
        match &self.inner.client {
            Client::Device { lib, ptr } => unsafe {
                let c_name = c(name, &sentence)?;
                let mut error: Ptr = std::ptr::null_mut();
                let topic = (lib.dh_client_get_topic)(*ptr as Ptr, c_name.as_ptr(), &mut error);
                if topic.is_null() {
                    return Err(refused(lib, error, &sentence));
                }
                let mut error: Ptr = std::ptr::null_mut();
                let definition = (lib.dh_topic_get_json_definition)(topic, &mut error);
                let out = if definition.is_null() { Err(refused(lib, error, &sentence)) } else { Ok(text(definition)) };
                (lib.dh_topic_destroy)(topic);
                out
            },
            Client::StandIn(fake) => fake.definition(name).ok_or_else(|| Refused::new(INVALID_TOPIC, &sentence, "Topic does not exist")),
        }
    }

    /// Makes a topic from its definition, a JSON text, and gives its name. One that exists is
    /// refused (`Refused::exists`). The manifest must allow the app the topic.
    pub fn create_topic(&self, definition: &str) -> Result<String, Refused> {
        let sentence = "The topic could not be made";
        let _one = self.inner.one();
        match &self.inner.client {
            Client::Device { lib, ptr } => unsafe {
                let c_definition = c(definition, sentence)?;
                let mut error: Ptr = std::ptr::null_mut();
                let topic = (lib.dh_client_create_topic)(*ptr as Ptr, c_definition.as_ptr(), &mut error);
                if topic.is_null() {
                    return Err(refused(lib, error, sentence));
                }
                let name = text((lib.dh_topic_get_name)(topic));
                (lib.dh_topic_destroy)(topic);
                Ok(name)
            },
            Client::StandIn(fake) => fake.create(definition, self.inner.allowed.as_deref()).map_err(|(code, why)| Refused::new(code, sentence, why)),
        }
    }

    /// Makes a topic from a file with its definition.
    pub fn create_topic_from_file(&self, path: &std::path::Path) -> Result<String, Refused> {
        let sentence = "The topic could not be made";
        match &self.inner.client {
            Client::Device { lib, ptr } => unsafe {
                let _one = self.inner.one();
                let c_path = c(&path.to_string_lossy(), sentence)?;
                let mut error: Ptr = std::ptr::null_mut();
                let topic = (lib.dh_client_create_topic_from_file)(*ptr as Ptr, c_path.as_ptr(), &mut error);
                if topic.is_null() {
                    return Err(refused(lib, error, sentence));
                }
                let name = text((lib.dh_topic_get_name)(topic));
                (lib.dh_topic_destroy)(topic);
                Ok(name)
            },
            Client::StandIn(_) => {
                let definition = std::fs::read_to_string(path).map_err(|why| Refused::new(INVALID_PARAMS, sentence, &why.to_string()))?;
                self.create_topic(&definition)
            }
        }
    }

    /// Makes the topic unless it is there. A topic outlives the app that made it, so an app asks
    /// for this at every start.
    pub fn ensure_topic(&self, name: &str, definition: &str) -> Result<(), Refused> {
        match self.topic(name) {
            Ok(_) => Ok(()),
            Err(why) if why.no_topic() => match self.create_topic(definition) {
                Err(why) if !why.exists() => Err(why),
                _ => Ok(()),
            },
            Err(why) => Err(why),
        }
    }

    /// Makes the topic a `Topic` describes unless it is there.
    pub fn ensure(&self, topic: &Topic) -> Result<(), Refused> {
        self.ensure_topic(&topic.name, &topic.to_json())
    }

    /// Deletes a topic.
    pub fn delete_topic(&self, name: &str) -> Result<(), Refused> {
        let sentence = format!("The topic {name} could not be deleted");
        lock(&self.inner.key_names).remove(name);
        let _one = self.inner.one();
        match &self.inner.client {
            Client::Device { lib, ptr } => unsafe {
                let c_name = c(name, &sentence)?;
                let mut error: Ptr = std::ptr::null_mut();
                if !(lib.dh_client_delete_topic)(*ptr as Ptr, c_name.as_ptr(), &mut error) {
                    return Err(refused(lib, error, &sentence));
                }
                Ok(())
            },
            Client::StandIn(fake) => fake.delete(name).map_err(|(code, why)| Refused::new(code, &sentence, why)),
        }
    }

    /// The instances of a topic. A topic without keys has none.
    pub fn instances(&self, topic: &str) -> Result<Vec<Instance>, Refused> {
        let sentence = format!("The instances of {topic} could not be listed");
        if let Client::StandIn(fake) = &self.inner.client {
            return fake.instances(topic).ok_or_else(|| Refused::new(INVALID_TOPIC, &sentence, "Topic does not exist"));
        }
        let names = self.key_names(topic);
        let _one = self.inner.one();
        let Client::Device { lib, ptr } = &self.inner.client else { unreachable!() };
        unsafe {
            let c_topic = c(topic, &sentence)?;
            let mut error: Ptr = std::ptr::null_mut();
            let list = (lib.dh_client_get_topic_instances)(*ptr as Ptr, c_topic.as_ptr(), &mut error);
            if list.is_null() {
                if error.is_null() {
                    return Ok(Vec::new());
                }
                // A topic without keys has no instances: the device says so with code 20.
                let why = refused(lib, error, &sentence);
                return if why.code == INSTANCES_NOT_SUPPORTED { Ok(Vec::new()) } else { Err(why) };
            }
            let out = (0..(lib.dh_topic_instance_list_get_count)(list)).map(|i| read_instance(lib, (lib.dh_topic_instance_list_get)(list, i), &names)).collect();
            (lib.dh_topic_instance_list_destroy)(list);
            Ok(out)
        }
    }

    /// The names of the keys of a topic, read from its definition once. The library hands keys
    /// over by name only, so without the names an instance's keys cannot be read.
    fn key_names(&self, topic: &str) -> Vec<(String, bool)> {
        if let Some(names) = lock(&self.inner.key_names).get(topic) {
            return names.clone();
        }
        let names: Vec<(String, bool)> = self
            .topic(topic)
            .ok()
            .and_then(|definition| json::parse(&definition).ok())
            .and_then(|d| d.get("keys").and_then(|k| k.as_list()).map(|keys| keys.iter().filter_map(|k| Some((k.get("name")?.as_str()?.to_string(), k.get("type").and_then(|t| t.as_str()) != Some("string")))).collect()))
            .unwrap_or_default();
        lock(&self.inner.key_names).insert(topic.to_string(), names.clone());
        names
    }

    /// Something that writes data to one topic.
    pub fn writer(&self, name: &str, topic: &str) -> Result<Writer, Refused> {
        let sentence = format!("A writer for {topic} could not be made");
        let on_wanted: Arc<Mutex<Option<OnWanted>>> = Arc::new(Mutex::new(None));
        let _one = self.inner.one();
        let ptr = match &self.inner.client {
            Client::Device { lib, ptr } => unsafe {
                let (c_name, c_topic) = (c(name, &sentence)?, c(topic, &sentence)?);
                let mut error: Ptr = std::ptr::null_mut();
                let writer = (lib.dh_client_create_writer)(*ptr as Ptr, c_name.as_ptr(), c_topic.as_ptr(), &mut error);
                if writer.is_null() {
                    return Err(refused(lib, error, &sentence));
                }
                (lib.dh_writer_set_consumer_match_update_callback)(writer, wanted_changed, Arc::as_ptr(&on_wanted) as Ptr);
                writer as usize
            },
            Client::StandIn(fake) => {
                if fake.definition(topic).is_none() {
                    return Err(Refused::new(INVALID_TOPIC, &sentence, "Topic does not exist"));
                }
                0
            }
        };
        Ok(Writer { inner: Arc::new(WriterInner { hub: self.inner.clone(), name: name.into(), topic: topic.into(), ptr, calls: Mutex::new(()), on_wanted }) })
    }

    /// Something that reads data. Set its listeners, then `subscribe`.
    pub fn subscriber(&self, name: &str) -> Result<Subscriber, Refused> {
        let sentence = "A subscriber could not be made";
        let listeners = Arc::new(Listeners { hub: Arc::downgrade(&self.inner), data: Mutex::new(None), topic: Mutex::new(None), instance: Mutex::new(None) });
        let _one = self.inner.one();
        let (ptr, fake_id) = match &self.inner.client {
            Client::Device { lib, ptr } => unsafe {
                let c_name = c(name, sentence)?;
                let mut error: Ptr = std::ptr::null_mut();
                let subscriber = (lib.dh_client_create_subscriber)(*ptr as Ptr, c_name.as_ptr(), &mut error);
                if subscriber.is_null() {
                    return Err(refused(lib, error, sentence));
                }
                let user = Arc::as_ptr(&listeners) as Ptr;
                let mut error: Ptr = std::ptr::null_mut();
                let set = (lib.dh_subscriber_set_data_callback)(subscriber, data_arrived, user, &mut error)
                    && (lib.dh_subscriber_set_topic_update_callback)(subscriber, topic_changed, user, &mut error)
                    && (lib.dh_subscriber_set_instance_update_callback)(subscriber, instance_changed, user, &mut error);
                if !set {
                    let why = refused(lib, error, sentence);
                    (lib.dh_subscriber_destroy)(subscriber);
                    return Err(why);
                }
                (subscriber as usize, 0)
            },
            Client::StandIn(fake) => (0, fake.next_id()),
        };
        Ok(Subscriber { inner: Arc::new(SubscriberInner { hub: self.inner.clone(), name: name.into(), ptr, fake_id, calls: Mutex::new(()), listeners }) })
    }
}

unsafe fn read_keys(lib: &Lib, keys: Ptr, names: &[(String, bool)]) -> Keys {
    let mut out = Keys::new();
    if keys.is_null() {
        return out;
    }
    for (name, whole) in names {
        let Ok(c_name) = CString::new(name.as_str()) else { continue };
        if !(lib.dh_instance_keys_has_key)(keys, c_name.as_ptr()) {
            continue;
        }
        // The definition says the kind; a key that is of the other kind after all is read as that.
        let mut number = 0i64;
        let mut word: sys::Str = std::ptr::null();
        if *whole && (lib.dh_instance_keys_get_integer)(keys, c_name.as_ptr(), &mut number, std::ptr::null_mut()) {
            out = out.whole(name, number);
        } else if (lib.dh_instance_keys_get_string)(keys, c_name.as_ptr(), &mut word, std::ptr::null_mut()) {
            out = out.text(name, &text(word));
        } else if (lib.dh_instance_keys_get_integer)(keys, c_name.as_ptr(), &mut number, std::ptr::null_mut()) {
            out = out.whole(name, number);
        }
    }
    out
}

unsafe fn read_instance(lib: &Lib, instance: Ptr, names: &[(String, bool)]) -> Instance {
    Instance { topic: text((lib.dh_topic_instance_get_topic_name)(instance)), keys: read_keys(lib, (lib.dh_topic_instance_get_keys)(instance), names), info: text((lib.dh_topic_instance_get_info)(instance)) }
}

struct WriterInner {
    hub: Arc<HubInner>,
    name: String,
    topic: String,
    /// The library's writer, 0 in a stand-in.
    ptr: usize,
    calls: Mutex<()>,
    on_wanted: Arc<Mutex<Option<OnWanted>>>,
}

impl WriterInner {
    fn one(&self) -> Option<MutexGuard<'_, ()>> {
        matches!(self.hub.client, Client::Device { .. }).then(|| lock(&self.calls))
    }
}

unsafe impl Send for WriterInner {}
unsafe impl Sync for WriterInner {}

impl Drop for WriterInner {
    fn drop(&mut self) {
        if let Client::Device { lib, .. } = &self.hub.client {
            unsafe { (lib.dh_writer_destroy)(self.ptr as Ptr) };
            // A listener that is still running must find what it points to.
            *lock(&self.on_wanted) = None;
            lock(&self.hub.kept).push(Box::new(self.on_wanted.clone()));
        }
    }
}

unsafe extern "C" fn wanted_changed(production: u64, status: u32, user: Ptr) {
    let listener = lock(&*(user as *const Mutex<Option<OnWanted>>)).clone();
    if let Some(listener) = listener {
        listener(production, status == 1);
    }
}

/// Writes data to one topic. Cheap to copy.
#[derive(Clone)]
pub struct Writer {
    inner: Arc<WriterInner>,
}

impl Writer {
    pub fn name(&self) -> &str {
        &self.inner.name
    }
    pub fn topic(&self) -> &str {
        &self.inner.topic
    }

    fn sentence(&self, what: &str) -> String {
        format!("{what} {}", self.inner.topic)
    }

    /// Writes one piece of data, a JSON object as text. `keys` names the instance it belongs to
    /// and is `None` for a topic without keys; an instance must have been made before (code 16
    /// otherwise). With `None` on a topic with keys the device looks for the keys in the data and
    /// refuses when they are not there (code 15). `time_ms` is when the data is from, in
    /// milliseconds since 1970; `None` is now. A JSON value that is not an object is taken by the
    /// device and never arrives, so it is refused here.
    pub fn write(&self, keys: Option<&Keys>, data: &str, time_ms: Option<i64>) -> Result<(), Refused> {
        let sentence = self.sentence("Nothing could be written to");
        if !data.trim_start().starts_with('{') {
            return Err(Refused::new(INVALID_DATA, &sentence, "The data must be a JSON object"));
        }
        let _one = self.inner.one();
        match &self.inner.hub.client {
            Client::Device { lib, .. } => unsafe {
                let native = NativeKeys::make(lib, keys, &sentence)?;
                let c_data = c(data, &sentence)?;
                let topic_data = (lib.dh_topic_data_create)();
                let mut error: Ptr = std::ptr::null_mut();
                if !(lib.dh_topic_data_set_json_data)(topic_data, c_data.as_ptr(), &mut error) {
                    (lib.dh_topic_data_destroy)(topic_data);
                    return Err(refused(lib, error, &sentence));
                }
                let stamp = match time_ms {
                    Some(ms) => {
                        let stamp = (lib.dh_timestamp_create)();
                        (lib.dh_timestamp_set_with_ms)(stamp, ms);
                        stamp
                    }
                    None => std::ptr::null_mut(),
                };
                let mut error: Ptr = std::ptr::null_mut();
                let ok = (lib.dh_writer_write_data)(self.inner.ptr as Ptr, native.ptr, topic_data, stamp, &mut error);
                (lib.dh_topic_data_destroy)(topic_data);
                if !stamp.is_null() {
                    (lib.dh_timestamp_destroy)(stamp);
                }
                if ok {
                    Ok(())
                } else {
                    Err(refused(lib, error, &sentence))
                }
            },
            Client::StandIn(fake) => fake.write(&self.inner.topic, keys, data, time_ms).map_err(|(code, why)| Refused::new(code, &sentence, why)),
        }
    }

    /// Makes an instance of the topic. `info` says something about it to those who list it.
    /// With `delete_on_disconnect` it goes when this client does.
    pub fn create_instance(&self, keys: &Keys, info: &str, delete_on_disconnect: bool) -> Result<(), Refused> {
        let sentence = self.sentence("An instance could not be made in");
        let _one = self.inner.one();
        match &self.inner.hub.client {
            Client::Device { lib, .. } => unsafe {
                let native = NativeKeys::make(lib, Some(keys), &sentence)?;
                let c_info = c(info, &sentence)?;
                let mut error: Ptr = std::ptr::null_mut();
                if (lib.dh_writer_create_instance)(self.inner.ptr as Ptr, native.ptr, if info.is_empty() { std::ptr::null() } else { c_info.as_ptr() }, delete_on_disconnect, &mut error) {
                    Ok(())
                } else {
                    Err(refused(lib, error, &sentence))
                }
            },
            Client::StandIn(fake) => fake.create_instance(&self.inner.topic, keys, info).map_err(|(code, why)| Refused::new(code, &sentence, why)),
        }
    }

    /// Makes the instance unless it is there.
    pub fn ensure_instance(&self, keys: &Keys, info: &str, delete_on_disconnect: bool) -> Result<(), Refused> {
        match self.create_instance(keys, info, delete_on_disconnect) {
            Err(why) if !why.exists() => Err(why),
            _ => Ok(()),
        }
    }

    /// Deletes one instance.
    pub fn delete_instance(&self, keys: &Keys) -> Result<(), Refused> {
        let sentence = self.sentence("An instance could not be deleted from");
        let _one = self.inner.one();
        match &self.inner.hub.client {
            Client::Device { lib, .. } => unsafe {
                let native = NativeKeys::make(lib, Some(keys), &sentence)?;
                let mut error: Ptr = std::ptr::null_mut();
                if (lib.dh_writer_delete_instance)(self.inner.ptr as Ptr, native.ptr, &mut error) {
                    Ok(())
                } else {
                    Err(refused(lib, error, &sentence))
                }
            },
            Client::StandIn(fake) => fake.delete_instance(&self.inner.topic, Some(keys)).map_err(|(code, why)| Refused::new(code, &sentence, why)),
        }
    }

    /// Deletes every instance of the topic.
    pub fn delete_all_instances(&self) -> Result<(), Refused> {
        let sentence = self.sentence("The instances could not be deleted from");
        let _one = self.inner.one();
        match &self.inner.hub.client {
            Client::Device { lib, .. } => unsafe {
                let mut error: Ptr = std::ptr::null_mut();
                if (lib.dh_writer_delete_all_instances)(self.inner.ptr as Ptr, &mut error) {
                    Ok(())
                } else {
                    Err(refused(lib, error, &sentence))
                }
            },
            Client::StandIn(fake) => fake.delete_instance(&self.inner.topic, None).map_err(|(code, why)| Refused::new(code, &sentence, why)),
        }
    }

    /// Says that this writer can produce data, for one instance or with `None` for all of them,
    /// and gives a number for it. The hub then tells through `on_wanted` whether anyone wants
    /// that data, so that work nobody reads need not be done.
    pub fn register_production(&self, keys: Option<&Keys>) -> Result<u64, Refused> {
        let sentence = self.sentence("A production could not be registered for");
        let _one = self.inner.one();
        match &self.inner.hub.client {
            Client::Device { lib, .. } => unsafe {
                let native = NativeKeys::make(lib, keys, &sentence)?;
                let (mut id, mut error) = (0u64, std::ptr::null_mut());
                if (lib.dh_writer_register_production)(self.inner.ptr as Ptr, native.ptr, &mut id, &mut error) {
                    Ok(id)
                } else {
                    Err(refused(lib, error, &sentence))
                }
            },
            Client::StandIn(fake) => Ok(fake.produce(&self.inner.topic, &self.inner.on_wanted)),
        }
    }

    /// Takes a production back.
    pub fn unregister_production(&self, production: u64) -> Result<(), Refused> {
        let sentence = self.sentence("A production could not be taken back from");
        let _one = self.inner.one();
        match &self.inner.hub.client {
            Client::Device { lib, .. } => {
                let mut error: Ptr = std::ptr::null_mut();
                if !unsafe { (lib.dh_writer_unregister_production)(self.inner.ptr as Ptr, production, &mut error) } {
                    return Err(unsafe { refused(lib, error, &sentence) });
                }
            }
            Client::StandIn(fake) => fake.stop_producing(production),
        }
        Ok(())
    }

    /// Whether anyone wants the data of a production right now.
    pub fn wanted(&self, production: u64) -> Result<bool, Refused> {
        let sentence = self.sentence("It could not be asked who reads");
        let _one = self.inner.one();
        match &self.inner.hub.client {
            Client::Device { lib, .. } => unsafe {
                let (mut status, mut error) = (0u32, std::ptr::null_mut());
                if (lib.dh_writer_get_consumer_match_status)(self.inner.ptr as Ptr, production, &mut status, &mut error) {
                    Ok(status == 1)
                } else {
                    Err(refused(lib, error, &sentence))
                }
            },
            Client::StandIn(fake) => Ok(fake.wanted(&self.inner.topic)),
        }
    }

    /// Calls `listener(production, wanted)` when someone begins or everyone stops reading the
    /// data of a production. Do not keep a copy of this writer inside the listener: the two would
    /// hold each other and never be freed. Keep a `Weak`, or a flag the listener sets.
    pub fn on_wanted(&self, listener: impl Fn(u64, bool) + Send + Sync + 'static) {
        *lock(&self.inner.on_wanted) = Some(Arc::new(listener));
    }
}

struct Listeners {
    hub: std::sync::Weak<HubInner>,
    data: Mutex<Option<OnData>>,
    topic: Mutex<Option<OnTopic>>,
    instance: Mutex<Option<OnInstance>>,
}

struct SubscriberInner {
    hub: Arc<HubInner>,
    name: String,
    ptr: usize,
    fake_id: u64,
    calls: Mutex<()>,
    listeners: Arc<Listeners>,
}

impl SubscriberInner {
    fn one(&self) -> Option<MutexGuard<'_, ()>> {
        matches!(self.hub.client, Client::Device { .. }).then(|| lock(&self.calls))
    }
}

unsafe impl Send for SubscriberInner {}
unsafe impl Sync for SubscriberInner {}

impl Drop for SubscriberInner {
    fn drop(&mut self) {
        match &self.hub.client {
            Client::Device { lib, .. } => {
                unsafe { (lib.dh_subscriber_destroy)(self.ptr as Ptr) };
                // A listener that is still running must find what it points to.
                *lock(&self.listeners.data) = None;
                *lock(&self.listeners.topic) = None;
                *lock(&self.listeners.instance) = None;
                lock(&self.hub.kept).push(Box::new(self.listeners.clone()));
            }
            Client::StandIn(fake) => fake.unsubscribe(self.fake_id),
        }
    }
}

unsafe extern "C" fn data_arrived(sample: Ptr, user: Ptr) {
    let listeners = &*(user as *const Listeners);
    let Some(listener) = lock(&listeners.data).clone() else { return };
    let Ok(lib) = lib() else { return };
    let stamp = (lib.dh_topic_sample_get_timestamp)(sample);
    let data = (lib.dh_topic_sample_get_data)(sample);
    listener(&Sample {
        topic: text((lib.dh_topic_sample_get_topic_name)(sample)),
        id: (lib.dh_topic_sample_get_sample_id)(sample),
        historical: (lib.dh_topic_sample_is_historical)(sample),
        time_ms: if stamp.is_null() { 0 } else { (lib.dh_timestamp_get_as_ms)(stamp) },
        json: if data.is_null() { String::new() } else { text((lib.dh_topic_data_get_json_data)(data)) },
    });
}

unsafe extern "C" fn topic_changed(name: sys::Str, update: u32, user: Ptr) {
    let listeners = &*(user as *const Listeners);
    let listener = lock(&listeners.topic).clone();
    if let Some(listener) = listener {
        listener(&text(name), update == 0);
    }
}

unsafe extern "C" fn instance_changed(instance: Ptr, update: u32, user: Ptr) {
    let listeners = &*(user as *const Listeners);
    let Some(listener) = lock(&listeners.instance).clone() else { return };
    let Ok(lib) = lib() else { return };
    // The names of the keys come from what was read of the topic before. They are not asked for
    // here: a listener must not call into the library.
    let topic = text((lib.dh_topic_instance_get_topic_name)(instance));
    let names = listeners.hub.upgrade().and_then(|hub| lock(&hub.key_names).get(&topic).cloned()).unwrap_or_default();
    listener(&read_instance(lib, instance, &names), update == 0);
}

/// Reads data. Cheap to copy.
#[derive(Clone)]
pub struct Subscriber {
    inner: Arc<SubscriberInner>,
}

impl Subscriber {
    pub fn name(&self) -> &str {
        &self.inner.name
    }

    /// Calls `listener(sample)` for every piece of data the subscription lets through. Do not
    /// keep a copy of this subscriber or of its hub inside the listener: they would hold each
    /// other and never be freed. Writers and other subscribers are fine.
    pub fn on_data(&self, listener: impl Fn(&Sample) + Send + Sync + 'static) {
        *lock(&self.inner.listeners.data) = Some(Arc::new(listener));
    }

    /// Calls `listener(topic, made)` when a topic is made (true) or deleted (false). The
    /// subscription must ask for `topic_updates()`.
    pub fn on_topic(&self, listener: impl Fn(&str, bool) + Send + Sync + 'static) {
        *lock(&self.inner.listeners.topic) = Some(Arc::new(listener));
    }

    /// Calls `listener(instance, made)` when an instance is made or deleted. The subscription
    /// must ask for `instance_updates()`. The keys are filled in for the topics the subscription
    /// names, as far as they exist when `subscribe` is called.
    pub fn on_instance(&self, listener: impl Fn(&Instance, bool) + Send + Sync + 'static) {
        *lock(&self.inner.listeners.instance) = Some(Arc::new(listener));
    }

    /// Begins to read. Set the listeners first. Every filter needs a topic name.
    pub fn subscribe(&self, wanted: &Subscription) -> Result<(), Refused> {
        let sentence = "The subscription could not be made";
        // An instance is handed over with its keys by name only: learn the names of the topics
        // asked for now, because a listener must not ask the hub.
        if wanted.instance_updates && matches!(self.inner.hub.client, Client::Device { .. }) {
            let hub = Hub { inner: self.inner.hub.clone() };
            for topic in wanted.filters.iter().flat_map(|f| &f.topics) {
                hub.key_names(topic);
            }
        }
        let _one = self.inner.one();
        match &self.inner.hub.client {
            Client::Device { lib, .. } => unsafe {
                let options = (lib.dh_subscribe_options_create)();
                let made = (|| {
                    for filter in &wanted.filters {
                        let native = (lib.dh_filter_create)();
                        let filled = (|| {
                            let mut error: Ptr = std::ptr::null_mut();
                            for topic in &filter.topics {
                                let c_topic = c(topic, sentence)?;
                                if !(lib.dh_filter_add_topic_name)(native, c_topic.as_ptr(), &mut error) {
                                    return Err(refused(lib, error, sentence));
                                }
                            }
                            for keys in &filter.instances {
                                let native_keys = NativeKeys::make(lib, Some(keys), sentence)?;
                                if !(lib.dh_filter_add_instance)(native, native_keys.ptr, &mut error) {
                                    return Err(refused(lib, error, sentence));
                                }
                            }
                            for expression in &filter.expressions {
                                let c_expression = c(expression, sentence)?;
                                if !(lib.dh_filter_add_data_expression)(native, c_expression.as_ptr(), &mut error) {
                                    return Err(refused(lib, error, sentence));
                                }
                            }
                            if !(lib.dh_subscribe_options_add_filter)(options, native, &mut error) {
                                return Err(refused(lib, error, sentence));
                            }
                            Ok(())
                        })();
                        (lib.dh_filter_destroy)(native);
                        filled?;
                    }
                    (lib.dh_subscribe_options_set_enable_topic_updates)(options, wanted.topic_updates);
                    (lib.dh_subscribe_options_set_enable_instance_updates)(options, wanted.instance_updates);
                    (lib.dh_subscribe_options_set_enable_data_updates)(options, wanted.data);
                    (lib.dh_subscribe_options_set_start_from)(options, wanted.from_oldest as u32);
                    let mut error: Ptr = std::ptr::null_mut();
                    if (lib.dh_subscriber_subscribe)(self.inner.ptr as Ptr, options, &mut error) {
                        Ok(())
                    } else {
                        Err(refused(lib, error, sentence))
                    }
                })();
                (lib.dh_subscribe_options_destroy)(options);
                made
            },
            Client::StandIn(fake) => {
                let l = &self.inner.listeners;
                fake.subscribe(self.inner.fake_id, wanted.clone(), lock(&l.data).clone(), lock(&l.topic).clone(), lock(&l.instance).clone()).map_err(|(code, why)| Refused::new(code, sentence, why))
            }
        }
    }

    /// Stops reading.
    pub fn unsubscribe(&self) -> Result<(), Refused> {
        let _one = self.inner.one();
        match &self.inner.hub.client {
            Client::Device { lib, .. } => unsafe {
                let mut error: Ptr = std::ptr::null_mut();
                if (lib.dh_subscriber_unsubscribe)(self.inner.ptr as Ptr, &mut error) {
                    Ok(())
                } else {
                    Err(refused(lib, error, "The subscription could not be ended"))
                }
            },
            Client::StandIn(fake) => {
                fake.unsubscribe(self.inner.fake_id);
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    const TOPIC: &str = "com.example.demo.state.v1";
    const DEFINITION: &str = r#"{"topic_name":"com.example.demo.state.v1","description":"A demo","version":"1.0.0","data_schema":{},"keys":[{"name":"channel","type":"integer"}],"qos":{"durability":"CACHED","max_instances":4,"max_samples":3}}"#;

    #[test]
    fn topics_are_made_listed_read_and_deleted() {
        let hub = Hub::stand_in("demo");
        assert!(hub.topic(TOPIC).unwrap_err().no_topic());
        assert_eq!(hub.create_topic(DEFINITION).unwrap(), TOPIC);
        assert!(hub.create_topic(DEFINITION).unwrap_err().exists());
        hub.ensure_topic(TOPIC, DEFINITION).unwrap();
        assert_eq!(hub.topics().unwrap(), vec![TOPIC.to_string()]);
        assert_eq!(hub.topic(TOPIC).unwrap(), DEFINITION);
        assert_eq!(Topic::new(TOPIC, "A demo").key_whole("channel").keep(3).max_instances(4).to_json(), DEFINITION);
        // What the camera refused, the stand-in refuses too.
        assert_eq!(hub.create_topic("{}").unwrap_err().code, INVALID_PARAMS);
        assert_eq!(hub.create_topic(r#"{"topic_name":"com.example.demo.other.v1","description":"No version"}"#).unwrap_err().code, INVALID_PARAMS);
        assert_eq!(hub.create_topic(&DEFINITION.replace("CACHED", "transient").replace("state", "lower")).unwrap_err().code, INVALID_PARAMS);
        assert_eq!(hub.create_topic(&DEFINITION.replace("CACHED", "PERSISTENT").replace("state", "lasting")).unwrap_err().code, INVALID_PARAMS);
        assert!(hub.instances(TOPIC).unwrap().is_empty());
        hub.delete_topic(TOPIC).unwrap();
        assert!(hub.delete_topic(TOPIC).unwrap_err().no_topic());
        assert!(hub.writer("w", TOPIC).is_err());
    }

    #[test]
    fn what_one_client_writes_another_reads_with_history_and_instances() {
        let hub = Hub::stand_in("producer");
        hub.create_topic(DEFINITION).unwrap();
        let writer = hub.writer("w", TOPIC).unwrap();
        let (one, two) = (Keys::new().whole("channel", 1), Keys::new().whole("channel", 2));
        assert_eq!(writer.write(Some(&one), "{}", None).unwrap_err().code, INVALID_INSTANCE, "an instance is made first");
        writer.create_instance(&one, "Entrance", true).unwrap();
        writer.ensure_instance(&one, "Entrance", true).unwrap();
        writer.create_instance(&two, "", true).unwrap();
        assert_eq!(hub.instances(TOPIC).unwrap(), vec![Instance { topic: TOPIC.into(), keys: one.clone(), info: "Entrance".into() }, Instance { topic: TOPIC.into(), keys: two.clone(), info: String::new() }]);
        let production = writer.register_production(None).unwrap();
        assert!(!writer.wanted(production).unwrap());
        writer.write(Some(&one), r#"{"n":1}"#, Some(1000)).unwrap();
        writer.write(Some(&two), r#"{"n":2}"#, Some(2000)).unwrap();
        assert_eq!(writer.write(Some(&one), "not json", None).unwrap_err().code, INVALID_DATA);
        assert_eq!(writer.write(Some(&one), "7", None).unwrap_err().code, INVALID_DATA, "only objects arrive");
        assert_eq!(writer.write(None, r#"{"n":0}"#, None).unwrap_err().code, INVALID_DATA, "without keys the data must hold them");
        assert!(reader_needs_a_topic(&hub));

        let reader = hub.stand_in_beside("consumer").subscriber("r").unwrap();
        let (tx, rx) = mpsc::channel();
        reader.on_data(move |s| tx.send((s.json.clone(), s.historical, s.time_ms)).unwrap());
        reader.subscribe(&Subscription::to(TOPIC).instance(one.clone()).from_oldest()).unwrap();
        assert_eq!(rx.try_recv().unwrap(), (r#"{"n":1}"#.to_string(), true, 1000), "what was kept comes first, and only of the instance asked for");
        assert!(rx.try_recv().is_err());
        assert!(writer.wanted(production).unwrap());
        writer.write(Some(&one), r#"{"n":3}"#, Some(3000)).unwrap();
        writer.write(Some(&two), r#"{"n":4}"#, Some(4000)).unwrap();
        assert_eq!(rx.try_recv().unwrap(), (r#"{"n":3}"#.to_string(), false, 3000));
        assert!(rx.try_recv().is_err());
        reader.unsubscribe().unwrap();
        writer.write(Some(&one), r#"{"n":5}"#, None).unwrap();
        assert!(rx.try_recv().is_err());
        assert!(!writer.wanted(production).unwrap());
        writer.delete_instance(&two).unwrap();
        writer.delete_all_instances().unwrap();
        assert!(hub.instances(TOPIC).unwrap().is_empty());
    }

    fn reader_needs_a_topic(hub: &Hub) -> bool {
        let reader = hub.subscriber("none").unwrap();
        reader.subscribe(&Subscription::new().expression(".n > 3")).unwrap_err().code == INVALID_PARAMS && reader.subscribe(&Subscription::new()).is_err()
    }

    #[test]
    fn updates_of_topics_and_instances_are_heard_when_asked_for() {
        let hub = Hub::stand_in("demo");
        let watcher = hub.subscriber("watch").unwrap();
        let (tx, rx) = mpsc::channel();
        let (t1, t2) = (tx.clone(), tx);
        watcher.on_topic(move |name, made| t1.send(format!("topic {name} {made}")).unwrap());
        watcher.on_instance(move |i, made| t2.send(format!("instance {} {made}", i.keys.to_json())).unwrap());
        watcher.subscribe(&Subscription::to(TOPIC).topic_updates().instance_updates().no_data()).unwrap();
        hub.create_topic(DEFINITION).unwrap();
        let writer = hub.writer("w", TOPIC).unwrap();
        writer.create_instance(&Keys::new().whole("channel", 7), "", false).unwrap();
        hub.delete_topic(TOPIC).unwrap();
        let heard: Vec<String> = rx.try_iter().collect();
        assert_eq!(heard, vec![format!("topic {TOPIC} true"), "instance {\"channel\":7} true".to_string(), format!("topic {TOPIC} false")]);
    }

    #[test]
    fn a_listener_may_call_back_and_a_writer_hears_whether_it_is_wanted() {
        let hub = Hub::stand_in_allowing("demo", &["com.example.demo.echo.v1"]);
        // What the manifest does not name, and what belongs to Axis, cannot be made.
        assert!(hub.ensure(&Topic::new("com.example.demo.other.v1", "Not declared")).unwrap_err().not_allowed());
        assert!(Hub::stand_in("x").ensure(&Topic::new("com.axis.demo.v1", "Not ours")).unwrap_err().not_allowed());
        hub.ensure(&Topic::new("com.example.demo.echo.v1", "Echo").keep(2)).unwrap();
        let writer = hub.writer("w", "com.example.demo.echo.v1").unwrap();
        let (tx, rx) = mpsc::channel();
        writer.on_wanted(move |id, wanted| tx.send((id, wanted)).unwrap());
        let production = writer.register_production(None).unwrap();
        assert!(rx.try_recv().is_err(), "nobody reads yet");
        // The listener writes with the same writer and asks the hub: neither may hang.
        let reader = hub.subscriber("r").unwrap();
        let (again, asked) = (writer.clone(), hub.stand_in_beside("other"));
        let heard = Arc::new(Mutex::new(Vec::new()));
        let list = heard.clone();
        reader.on_data(move |sample| {
            list.lock().unwrap().push(sample.json.clone());
            assert_eq!(asked.topics().unwrap().len(), 1);
            if sample.json == r#"{"n":1}"# {
                again.write(None, r#"{"n":2}"#, None).unwrap();
            }
        });
        reader.subscribe(&Subscription::to("com.example.demo.echo.v1")).unwrap();
        assert_eq!(rx.try_recv().unwrap(), (production, true));
        writer.write(None, r#"{"n":1}"#, None).unwrap();
        assert_eq!(*heard.lock().unwrap(), vec![r#"{"n":1}"#.to_string(), r#"{"n":2}"#.to_string()]);
        reader.unsubscribe().unwrap();
        assert_eq!(rx.try_recv().unwrap(), (production, false));
        writer.unregister_production(production).unwrap();
        reader.subscribe(&Subscription::to("com.example.demo.echo.v1")).unwrap();
        assert!(rx.try_recv().is_err(), "a production taken back is told nothing");
    }

    #[test]
    fn keys_compare_whatever_their_order_and_a_subscription_is_built_in_steps() {
        assert!(Keys::new().whole("a", 1).text("b", "x").same(&Keys::new().text("b", "x").whole("a", 1)));
        assert!(!Keys::new().whole("a", 1).same(&Keys::new().whole("a", 2)));
        let s = Subscription::to("t1").topic("t2").expression(".n > 3").another_filter().topic("t3").from_oldest();
        assert_eq!(s.filters.len(), 2);
        assert_eq!(s.filters[0].topics, vec!["t1", "t2"]);
        assert_eq!(s.filters[0].expressions, vec![".n > 3"]);
        assert!(s.from_oldest && s.data && !s.topic_updates);
    }
}

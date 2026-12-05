//! The camera's parameters, through the parameter library of AXIS OS (libaxparameter.so.1).
//! Signatures from ax_parameter.h and ax_parameter_error.h of ACAP Native SDK 12.11.0. The library
//! is opened at run time. Everything the library can do is here: get, set (at once or several
//! together), add, remove, list, and hear changes.
//!
//! A short name such as `Greeting` is a parameter of this app, in the group that has the app's
//! name. A full path such as `root.Brand.ProdShortName` reaches any parameter of the device that
//! the app's user may see.
//!
//! ```no_run
//! use acapkit_param::{Params, Type};
//! let params = Params::open("myapp").expect("the parameter library");
//! let model = params.get("root.Brand.ProdShortName").unwrap_or_default();
//! // A parameter the manifest does not declare is added once; adding it again is refused.
//! let _ = params.add("Level", "10", &Type::choice(&[("1", "Low"), ("10", "Medium"), ("30", "High")]));
//! params.set("Level", "30").expect("set");
//! params.on_change("Level", |_name, value| println!("the level is now {value}"));
//! # let _ = model;
//! ```
//!
//! The library lets an app read some groups of the device and set none of them (measured on AXIS
//! OS 12.11). [`Params::through`] adds the device's own `param.cgi` as a second way, so that
//! every parameter can be read and set.
//!
//! The library allows one call at a time and forbids calls from inside its callbacks. Both are
//! taken care of here: every call waits for the one before it, and a change is handed to the
//! listener on a thread of this crate, where it may call `get` and `set` freely.

mod form;
mod kind;

pub use form::{form, form_routes};
pub use kind::Type;

use acapkit_dl::{library, symbol};
use acapkit_glib::{glib, main_loop, take_error, take_string, GError};
use std::collections::BTreeMap;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

type Ptr = *mut c_void;

#[repr(C)]
struct GList {
    data: Ptr,
    next: *mut GList,
    prev: *mut GList,
}

type Callback = unsafe extern "C" fn(*const c_char, *const c_char, Ptr);

library! {
    Lib {
        fn ax_parameter_new(*const c_char, *mut *mut GError) -> Ptr;
        fn ax_parameter_free(Ptr);
        fn ax_parameter_add(Ptr, *const c_char, *const c_char, *const c_char, *mut *mut GError) -> c_int;
        fn ax_parameter_remove(Ptr, *const c_char, *mut *mut GError) -> c_int;
        fn ax_parameter_set(Ptr, *const c_char, *const c_char, c_int, *mut *mut GError) -> c_int;
        fn ax_parameter_get(Ptr, *const c_char, *mut *mut c_char, *mut *mut GError) -> c_int;
        fn ax_parameter_list(Ptr, *mut *mut GError) -> *mut GList;
        fn ax_parameter_register_callback(Ptr, *const c_char, Callback, Ptr, *mut *mut GError) -> c_int;
        fn ax_parameter_unregister_callback(Ptr, *const c_char);
    }
}

/// Why the library refused. The codes are those of `AXParameterErrorCode`.
#[derive(Debug, Clone, PartialEq)]
pub struct Refused {
    /// The library's code: 0 invalid argument, 9 could not get, 10 invalid path, 12 does not
    /// exist, 13 already added, 15 could not set. The others are troubles with the device's files.
    pub code: u32,
    /// The library's own words.
    pub message: String,
    /// What was asked for, as a sentence for a user: "The parameter Level could not be set".
    pub sentence: String,
}

impl Refused {
    /// There is no such parameter (codes 9, 10 and 12: the library does not keep them apart well).
    pub fn missing(&self) -> bool {
        matches!(self.code, 9 | 10 | 12)
    }
    /// The parameter was there already (code 13).
    pub fn exists(&self) -> bool {
        self.code == 13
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

/// The codes used by the stand-in and by this crate's own refusals.
pub const INVALID: u32 = 0;
pub const NOT_GOT: u32 = 9;
pub const NO_SUCH: u32 = 12;
pub const ADDED_BEFORE: u32 = 13;
pub const NOT_SET: u32 = 15;

type Listener = Arc<dyn Fn(&str, &str) + Send + Sync>;
/// Asks the device's own web interface: takes a path with its query, gives the answer's text.
type Web = Arc<dyn Fn(&str) -> Result<String, String> + Send + Sync>;

enum Backend {
    /// The device's library and its handle (a pointer).
    Device {
        lib: Lib,
        handle: usize,
        g_list_free: unsafe extern "C" fn(*mut GList),
    },
    /// Parameters in memory, for a PC and for tests.
    StandIn {
        values: BTreeMap<String, String>,
        held: Vec<(String, String)>,
    },
}

// The handle is a pointer of the library. It is used under the lock only, one call at a time, as
// the library asks.
unsafe impl Send for Backend {}

struct Inner {
    app: String,
    backend: Mutex<Backend>,
    listeners: Mutex<Vec<(String, Listener)>>,
    /// Changes on their way to the listeners: (the name the listener was registered with, the value).
    changes: Mutex<Option<Sender<(String, String)>>>,
    /// The second way to a device parameter, when one was given with `through`.
    web: Mutex<Option<Web>>,
}

/// The parameters of the device. Cheap to copy; all copies are the same one.
#[derive(Clone)]
pub struct Params {
    inner: &'static Inner,
}

fn c(text: &str, what: &str) -> Result<CString, Refused> {
    CString::new(text).map_err(|_| Refused {
        code: INVALID,
        message: String::new(),
        sentence: format!("{what} must not hold a zero byte"),
    })
}

impl Params {
    /// Opens the parameters with the app's name, which must be the `appName` of the manifest.
    /// The library allows one handle per process: a second call gives the first one back.
    pub fn open(app_name: &str) -> Result<Params, String> {
        static ONE: OnceLock<Result<Params, String>> = OnceLock::new();
        ONE.get_or_init(|| {
            let lib = Lib::open("libaxparameter.so.1")?;
            let g = glib()?;
            let g_list_free = unsafe { symbol(&g.library, "g_list_free")? };
            // Changes are delivered by the GLib main loop.
            main_loop()?;
            let name = CString::new(app_name)
                .map_err(|_| "The app's name must not hold a zero byte".to_string())?;
            let mut error: *mut GError = std::ptr::null_mut();
            let handle = unsafe { (lib.ax_parameter_new)(name.as_ptr(), &mut error) };
            if handle.is_null() {
                let (code, message) = unsafe { take_error(error) };
                return Err(format!(
                    "The parameters could not be opened ({code}): {message}"
                ));
            }
            Ok(Params::with(
                app_name,
                Backend::Device {
                    lib,
                    handle: handle as usize,
                    g_list_free,
                },
            ))
        })
        .clone()
    }

    /// Parameters in memory, for a PC and for tests. They behave like the device's as far as the
    /// header says: `add` refuses a name that exists, `set` and `remove` one that does not, a set
    /// that is held back is not seen by listeners until one that is not. `root.` paths can be
    /// given with `values` and read, and are refused when set.
    pub fn stand_in(app_name: &str, values: &[(&str, &str)]) -> Params {
        let values = values
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Params::with(
            app_name,
            Backend::StandIn {
                values,
                held: Vec::new(),
            },
        )
    }

    fn with(app: &str, backend: Backend) -> Params {
        // Kept for the life of the process: callbacks of the library point into it.
        let inner: &'static Inner = Box::leak(Box::new(Inner {
            app: app.into(),
            backend: Mutex::new(backend),
            listeners: Mutex::new(Vec::new()),
            changes: Mutex::new(None),
            web: Mutex::new(None),
        }));
        Params { inner }
    }

    fn backend(&self) -> MutexGuard<'static, Backend> {
        self.inner.backend.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The app's name, which is also the name of its parameter group.
    pub fn app(&self) -> &str {
        &self.inner.app
    }

    /// The full path of a name: `Level` gives `root.<App>.Level`, a `root.` path stays.
    pub fn path(&self, name: &str) -> String {
        if name.starts_with("root.") {
            name.to_string()
        } else {
            format!("root.{}.{}", self.inner.app, name)
        }
    }

    /// The value of a parameter: a short name of the app's own, or a full `root.` path.
    pub fn get(&self, name: &str) -> Result<String, Refused> {
        match self.get_here(name) {
            Err(why) if name.starts_with("root.") => match self.web() {
                Some(web) => web_get(&web, name).map_err(|message| Refused { message, ..why }),
                None => Err(why),
            },
            answer => answer,
        }
    }

    /// Lets the parameters of the device that the library keeps from the app go through the
    /// device's own `param.cgi`, with the app's VAPIX account. The library lets an app read a few
    /// groups of the device (`root.Brand`, `root.Properties`, ...) and set none; with this, a
    /// `root.` path the library refuses is read and set the other way. Changes of such a
    /// parameter are not heard: `on_change` is the library's alone.
    pub fn through(&self, vapix: Arc<acapkit_vapix::Vapix>) -> Params {
        self.through_with(move |path| match vapix.get(path) {
            Ok(answer) if answer.status == 200 => Ok(answer.text()),
            Ok(answer) => Err(format!("The camera answered {}", answer.status)),
            Err(why) => Err(why.message),
        })
    }

    /// The same with a way of your own to ask `param.cgi`: `ask` gets a path with its query,
    /// such as `/axis-cgi/param.cgi?action=list&group=root.Network.HostName`, and gives the text
    /// of the answer.
    pub fn through_with(&self, ask: impl Fn(&str) -> Result<String, String> + Send + Sync + 'static) -> Params {
        *self.inner.web.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(ask));
        self.clone()
    }

    fn web(&self) -> Option<Web> {
        self.inner.web.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn get_here(&self, name: &str) -> Result<String, Refused> {
        let refused = |code, message: String| Refused {
            code,
            message,
            sentence: format!("The parameter {name} could not be read"),
        };
        match &mut *self.backend() {
            Backend::Device { lib, handle, .. } => unsafe {
                let c_name = c(name, "A parameter's name")?;
                let mut value: *mut c_char = std::ptr::null_mut();
                let mut error: *mut GError = std::ptr::null_mut();
                if (lib.ax_parameter_get)(*handle as Ptr, c_name.as_ptr(), &mut value, &mut error)
                    == 0
                {
                    let (code, message) = take_error(error);
                    return Err(refused(code, message));
                }
                Ok(take_string(value))
            },
            Backend::StandIn { values, .. } => values
                .get(name)
                .cloned()
                .ok_or_else(|| refused(NOT_GOT, format!("Could not get parameter {name}"))),
        }
    }

    /// Sets a parameter and has the device keep it and tell the listeners before this returns.
    pub fn set(&self, name: &str, value: &str) -> Result<(), Refused> {
        self.put(name, value, true)
    }

    /// Sets several parameters together: the device keeps them and tells the listeners once, after
    /// the last. If one is refused, those before it are set and those after it are not.
    pub fn set_all(&self, changes: &[(&str, &str)]) -> Result<(), Refused> {
        for (i, (name, value)) in changes.iter().enumerate() {
            self.put(name, value, i + 1 == changes.len())?;
        }
        Ok(())
    }

    /// Sets a parameter without having the device keep it: it is kept, and listeners hear of it,
    /// with the next `set`. For several changes that belong together; `set_all` does it for you.
    pub fn set_held(&self, name: &str, value: &str) -> Result<(), Refused> {
        self.put(name, value, false)
    }

    fn put(&self, name: &str, value: &str, sync: bool) -> Result<(), Refused> {
        match self.put_here(name, value, sync) {
            Err(why) if name.starts_with("root.") => match self.web() {
                Some(web) => web_set(&web, name, value).map_err(|message| Refused { message, ..why }),
                None => Err(why),
            },
            answer => answer,
        }
    }

    fn put_here(&self, name: &str, value: &str, sync: bool) -> Result<(), Refused> {
        let refused = |code, message: String| Refused {
            code,
            message,
            sentence: format!("The parameter {name} could not be set"),
        };
        let told = match &mut *self.backend() {
            Backend::Device { lib, handle, .. } => unsafe {
                let c_name = c(name, "A parameter's name")?;
                let c_value = c(value, "A parameter's value")?;
                let mut error: *mut GError = std::ptr::null_mut();
                if (lib.ax_parameter_set)(
                    *handle as Ptr,
                    c_name.as_ptr(),
                    c_value.as_ptr(),
                    sync as c_int,
                    &mut error,
                ) == 0
                {
                    let (code, message) = take_error(error);
                    return Err(refused(code, message));
                }
                Vec::new()
            },
            Backend::StandIn { values, held } => {
                if name.starts_with("root.") {
                    return Err(refused(
                        NOT_SET,
                        "The stand-in sets the app's own parameters only".into(),
                    ));
                }
                if !values.contains_key(name) {
                    return Err(refused(NO_SUCH, format!("Parameter {name} does not exist")));
                }
                values.insert(name.to_string(), value.to_string());
                held.retain(|(n, _)| n != name);
                held.push((name.to_string(), value.to_string()));
                if sync {
                    std::mem::take(held)
                } else {
                    Vec::new()
                }
            }
        };
        // The stand-in tells its listeners the way the device does: after the lock is given back.
        for (name, value) in told {
            self.tell(&name, &value);
        }
        Ok(())
    }

    /// Adds a parameter of the app. A name that exists already is refused (`Refused::exists`),
    /// so an app that adds its parameters at every start ignores that. The name starts with a
    /// letter, holds letters, digits and `_`, and is 32 characters long at most. Parameters the
    /// manifest declares (`App::param`) need not be added.
    pub fn add(&self, name: &str, initial: &str, kind: &Type) -> Result<(), Refused> {
        let refused = |code, message: String| Refused {
            code,
            message,
            sentence: format!("The parameter {name} could not be added"),
        };
        let fits = name.len() <= 32
            && name.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !fits {
            return Err(refused(INVALID, "A name starts with a letter, holds letters, digits and _, and is 32 characters long at most".into()));
        }
        match &mut *self.backend() {
            Backend::Device { lib, handle, .. } => unsafe {
                let (c_name, c_initial, c_kind) = (
                    c(name, "A parameter's name")?,
                    c(initial, "A parameter's value")?,
                    c(&kind.to_string(), "A parameter's type")?,
                );
                let mut error: *mut GError = std::ptr::null_mut();
                if (lib.ax_parameter_add)(
                    *handle as Ptr,
                    c_name.as_ptr(),
                    c_initial.as_ptr(),
                    c_kind.as_ptr(),
                    &mut error,
                ) == 0
                {
                    let (code, message) = take_error(error);
                    return Err(refused(code, message));
                }
                Ok(())
            },
            Backend::StandIn { values, .. } => {
                if values.contains_key(name) {
                    return Err(refused(
                        ADDED_BEFORE,
                        format!("Parameter {name} was already added"),
                    ));
                }
                values.insert(name.to_string(), initial.to_string());
                Ok(())
            }
        }
    }

    /// Adds a parameter unless it is there already. Its value is left alone when it is.
    pub fn ensure(&self, name: &str, initial: &str, kind: &Type) -> Result<(), Refused> {
        match self.add(name, initial, kind) {
            Err(why) if !why.exists() && self.get(name).is_err() => Err(why),
            _ => Ok(()),
        }
    }

    /// Removes a parameter of the app. One that does not exist is refused.
    pub fn remove(&self, name: &str) -> Result<(), Refused> {
        let refused = |code, message: String| Refused {
            code,
            message,
            sentence: format!("The parameter {name} could not be removed"),
        };
        match &mut *self.backend() {
            Backend::Device { lib, handle, .. } => unsafe {
                let c_name = c(name, "A parameter's name")?;
                let mut error: *mut GError = std::ptr::null_mut();
                if (lib.ax_parameter_remove)(*handle as Ptr, c_name.as_ptr(), &mut error) == 0 {
                    let (code, message) = take_error(error);
                    return Err(refused(code, message));
                }
                Ok(())
            },
            Backend::StandIn { values, .. } => values
                .remove(name)
                .map(|_| ())
                .ok_or_else(|| refused(NO_SUCH, format!("Parameter {name} does not exist"))),
        }
    }

    /// The names of the app's own parameters.
    pub fn list(&self) -> Result<Vec<String>, Refused> {
        match &mut *self.backend() {
            Backend::Device {
                lib,
                handle,
                g_list_free,
            } => unsafe {
                let mut error: *mut GError = std::ptr::null_mut();
                let list = (lib.ax_parameter_list)(*handle as Ptr, &mut error);
                if !error.is_null() {
                    let (code, message) = take_error(error);
                    return Err(Refused {
                        code,
                        message,
                        sentence: "The app's parameters could not be listed".into(),
                    });
                }
                // The list and its strings are ours to free. An empty list is a null pointer.
                let mut names = Vec::new();
                let mut at = list;
                while !at.is_null() {
                    names.push(take_string((*at).data.cast()));
                    at = (*at).next;
                }
                if !list.is_null() {
                    g_list_free(list);
                }
                Ok(names)
            },
            Backend::StandIn { values, .. } => Ok(values
                .keys()
                .filter(|k| !k.starts_with("root."))
                .cloned()
                .collect()),
        }
    }

    /// Every parameter of the app with its value.
    pub fn all(&self) -> Result<Vec<(String, String)>, Refused> {
        let mut out = Vec::new();
        for name in self.list()? {
            let value = self.get(&name)?;
            out.push((name, value));
        }
        Ok(out)
    }

    /// Calls `listener(name, value)` after the parameter was changed by anyone: this app, another
    /// one, a user in the device's own pages or through `param.cgi`. `name` is as it was given
    /// here. The listener runs on a thread of this crate and may use the parameters itself.
    /// A second listener for the same name takes the place of the first.
    pub fn on_change(
        &self,
        name: &str,
        listener: impl Fn(&str, &str) + Send + Sync + 'static,
    ) -> Result<(), Refused> {
        self.start_delivery();
        let again = {
            let mut listeners = self
                .inner
                .listeners
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let again = listeners.iter().any(|(n, _)| n == name);
            listeners.retain(|(n, _)| n != name);
            listeners.push((name.to_string(), Arc::new(listener)));
            again
        };
        if again {
            return Ok(()); // the library tells us already
        }
        if let Backend::Device { lib, handle, .. } = &mut *self.backend() {
            unsafe {
                let c_name = c(name, "A parameter's name")?;
                // The callback gets the name back as its user data. It is kept for the life of the
                // process: the header does not say when the library lets go of it.
                let user = Box::leak(Box::new((
                    self.inner as *const Inner as usize,
                    name.to_string(),
                )));
                let mut error: *mut GError = std::ptr::null_mut();
                if (lib.ax_parameter_register_callback)(
                    *handle as Ptr,
                    c_name.as_ptr(),
                    changed,
                    (user as *mut (usize, String)).cast(),
                    &mut error,
                ) == 0
                {
                    let (code, message) = take_error(error);
                    self.inner
                        .listeners
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .retain(|(n, _)| n != name);
                    return Err(Refused {
                        code,
                        message,
                        sentence: format!("Changes of the parameter {name} cannot be heard"),
                    });
                }
            }
        }
        Ok(())
    }

    /// Stops hearing changes of a parameter.
    pub fn off(&self, name: &str) {
        let had = {
            let mut listeners = self
                .inner
                .listeners
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let had = listeners.iter().any(|(n, _)| n == name);
            listeners.retain(|(n, _)| n != name);
            had
        };
        if !had {
            return;
        }
        if let Backend::Device { lib, handle, .. } = &mut *self.backend() {
            if let Ok(c_name) = CString::new(name) {
                unsafe { (lib.ax_parameter_unregister_callback)(*handle as Ptr, c_name.as_ptr()) };
            }
        }
    }

    /// One thread hands changes to the listeners, so that a listener is never run inside the
    /// library's callback, where a call into the library would never return.
    fn start_delivery(&self) {
        let mut changes = self.inner.changes.lock().unwrap_or_else(|e| e.into_inner());
        if changes.is_some() {
            return;
        }
        let (tx, rx) = channel::<(String, String)>();
        let inner = self.inner;
        let made = std::thread::Builder::new()
            .name("params".into())
            .spawn(move || {
                for (name, value) in rx {
                    let listener = inner
                        .listeners
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .iter()
                        .find(|(n, _)| *n == name)
                        .map(|(_, l)| l.clone());
                    if let Some(listener) = listener {
                        listener(&name, &value);
                    }
                }
            });
        if made.is_ok() {
            *changes = Some(tx);
        }
    }

    /// Hands a change to the delivery thread. `name` is the name a listener was registered with.
    fn tell(&self, name: &str, value: &str) {
        if let Some(tx) = self
            .inner
            .changes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            let _ = tx.send((name.to_string(), value.to_string()));
        }
    }

    /// As JSON for a page: `{"app":"myapp","params":{"Level":"30", ...}}`, the app's own parameters.
    pub fn to_json(&self) -> Result<String, Refused> {
        use acapkit_json as json;
        let members: Vec<String> = self
            .all()?
            .iter()
            .map(|(k, v)| format!("{}:{}", json::string(k), json::string(v)))
            .collect();
        Ok(format!(
            "{{\"app\":{},\"params\":{{{}}}}}",
            json::string(&self.inner.app),
            members.join(",")
        ))
    }
}

/// Text as it may stand in a query.
fn coded(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// One parameter through `param.cgi?action=list`: the answer is the line "root.A.B=value", or
/// "# Error: ..." when there is none.
fn web_get(web: &Web, name: &str) -> Result<String, String> {
    let text = web(&format!("/axis-cgi/param.cgi?action=list&group={}", coded(name)))?;
    for line in text.lines() {
        if let Some(value) = line.strip_prefix(name).and_then(|rest| rest.strip_prefix('=')) {
            return Ok(value.trim_end_matches('\r').to_string());
        }
    }
    Err(text.lines().next().unwrap_or("The camera gave no value").trim_start_matches("# ").to_string())
}

/// One parameter through `param.cgi?action=update`: the answer is "OK", or "# Error: ...".
fn web_set(web: &Web, name: &str, value: &str) -> Result<(), String> {
    let text = web(&format!("/axis-cgi/param.cgi?action=update&{}={}", coded(name), coded(value)))?;
    if text.trim() == "OK" {
        Ok(())
    } else {
        Err(text.lines().next().unwrap_or("The camera gave no answer").trim_start_matches("# ").to_string())
    }
}

/// The library's callback, on the GLib thread. It must not call into the library and must not
/// panic: it only passes the change on.
unsafe extern "C" fn changed(_name: *const c_char, value: *const c_char, user: Ptr) {
    if user.is_null() {
        return;
    }
    let (inner, name) = &*(user as *const (usize, String));
    let inner = &*(*inner as *const Inner);
    let value = if value.is_null() {
        String::new()
    } else {
        CStr::from_ptr(value).to_string_lossy().into_owned()
    };
    if let Ok(changes) = inner.changes.lock() {
        if let Some(tx) = changes.as_ref() {
            let _ = tx.send((name.clone(), value));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn the_stand_in_gets_sets_adds_removes_and_lists() {
        let p = Params::stand_in(
            "demo",
            &[
                ("Greeting", "hello"),
                ("root.Brand.ProdShortName", "AXIS Q1656"),
            ],
        );
        assert_eq!(p.get("Greeting").unwrap(), "hello");
        assert_eq!(p.get("root.Brand.ProdShortName").unwrap(), "AXIS Q1656");
        assert!(p.get("Nothing").unwrap_err().missing());
        p.set("Greeting", "good day").unwrap();
        assert_eq!(p.get("Greeting").unwrap(), "good day");
        assert!(p.set("Nothing", "x").unwrap_err().missing());
        assert_eq!(
            p.set("root.Brand.ProdShortName", "x").unwrap_err().code,
            NOT_SET
        );
        p.add("Level", "10", &Type::whole().min(0).max(100))
            .unwrap();
        assert!(p.add("Level", "20", &Type::whole()).unwrap_err().exists());
        assert_eq!(p.get("Level").unwrap(), "10");
        p.ensure("Level", "50", &Type::whole()).unwrap();
        assert_eq!(p.get("Level").unwrap(), "10", "ensure leaves a value alone");
        assert_eq!(
            p.list().unwrap(),
            vec!["Greeting".to_string(), "Level".to_string()]
        );
        assert_eq!(
            p.to_json().unwrap(),
            "{\"app\":\"demo\",\"params\":{\"Greeting\":\"good day\",\"Level\":\"10\"}}"
        );
        p.remove("Level").unwrap();
        assert!(p.remove("Level").unwrap_err().missing());
        assert_eq!(p.path("Greeting"), "root.demo.Greeting");
        assert_eq!(p.path("root.Brand.Brand"), "root.Brand.Brand");
    }

    #[test]
    fn a_name_that_does_not_fit_is_refused_before_the_library_is_asked() {
        let p = Params::stand_in("demo", &[]);
        for name in [
            "",
            "1st",
            "with space",
            "dotted.name",
            "a_name_that_is_much_longer_than_32_characters",
        ] {
            assert_eq!(
                p.add(name, "", &Type::text()).unwrap_err().code,
                INVALID,
                "{name}"
            );
        }
        assert_eq!(p.get("a\0b").unwrap_err().code, NOT_GOT);
    }

    #[test]
    fn listeners_hear_a_set_and_held_ones_only_with_the_next() {
        let p = Params::stand_in("demo", &[("A", "1"), ("B", "1")]);
        let (tx, rx) = mpsc::channel();
        let (ta, tb) = (tx.clone(), tx);
        let inside = p.clone();
        // A listener may use the parameters itself.
        p.on_change("A", move |name, value| {
            ta.send(format!(
                "{name}={value} (B is {})",
                inside.get("B").unwrap()
            ))
            .unwrap()
        })
        .unwrap();
        p.on_change("B", move |name, value| {
            tb.send(format!("{name}={value}")).unwrap()
        })
        .unwrap();
        p.set_held("A", "2").unwrap();
        assert!(
            rx.recv_timeout(Duration::from_millis(150)).is_err(),
            "a held set is not told"
        );
        p.set("B", "5").unwrap();
        let mut heard = vec![
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        ];
        heard.sort();
        assert_eq!(heard, vec!["A=2 (B is 5)".to_string(), "B=5".to_string()]);
        p.off("B");
        p.set_all(&[("A", "3"), ("B", "6")]).unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            "A=3 (B is 6)"
        );
        assert!(
            rx.recv_timeout(Duration::from_millis(150)).is_err(),
            "B is not listened to any more"
        );
    }

    #[test]
    fn a_device_parameter_the_library_refuses_goes_through_param_cgi() {
        use std::sync::Mutex;
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        let p = Params::stand_in("demo", &[("Own", "1"), ("root.Brand.Brand", "AXIS")]).through_with(move |path| {
            log.lock().unwrap().push(path.to_string());
            Ok(match path {
                "/axis-cgi/param.cgi?action=list&group=root.Network.HostName" => "root.Network.HostName=axis-cam\n".into(),
                "/axis-cgi/param.cgi?action=update&root.Network.HostName=front%20door" => "OK\n".into(),
                _ => "# Error: Error -1 getting param in group 'x'\n".into(),
            })
        });
        assert_eq!(p.get("root.Brand.Brand").unwrap(), "AXIS", "what the library gives is not asked twice");
        assert_eq!(p.get("root.Network.HostName").unwrap(), "axis-cam");
        p.set("root.Network.HostName", "front door").unwrap();
        let no = p.get("root.Nothing.There").unwrap_err();
        assert_eq!((no.code, no.message.as_str()), (NOT_GOT, "Error: Error -1 getting param in group 'x'"));
        assert!(p.set("root.Nothing.There", "1").unwrap_err().message.starts_with("Error"));
        assert!(p.get("Missing").unwrap_err().missing(), "the app's own never go the other way");
        assert_eq!(asked.lock().unwrap().len(), 4);
    }

    #[test]
    fn a_refusal_reads_as_a_sentence() {
        let p = Params::stand_in("demo", &[]);
        assert_eq!(
            p.get("Level").unwrap_err().to_string(),
            "The parameter Level could not be read: Could not get parameter Level"
        );
    }
}

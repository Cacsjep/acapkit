//! The camera's SD card and network share, through the storage library of AXIS OS
//! (libaxstorage.so.1). Signatures from ax_storage.h of ACAP Native SDK 12.11.0. The library is
//! opened at run time. The app needs the group "storage" in its manifest: `App::group("storage")`.
//!
//! A storage comes and goes while the app runs: a card is put in, taken out, the share drops.
//! [`Storage::watch`] returns at once and follows it from then on. It asks for the app's own folder
//! on the storage when the storage can be written, and gives the folder back when the storage is
//! about to go away. [`Storage::folder`] is the folder, or a sentence that says why there is none.
//!
//! ```no_run
//! use acapkit_storage::{Storage, SD_CARD};
//! let card = Storage::watch(SD_CARD);
//! match card.folder() {
//!     Ok(folder) => println!("clips go to {}", folder.display()),
//!     Err(why) => println!("{why}"), // "No SD card", "The SD card is being prepared", ...
//! }
//! ```
//!
//! File work is plain `std::fs` inside that folder. Ask for the folder again before each piece of
//! work and do not keep it: after a card was taken out, the old path leads nowhere.
//!
//! An app that keeps files open on the storage (a database, a file it appends to) closes them
//! before the storage goes: with [`Storage::hold_while_leaving`] the device's request to remove it
//! (an unmount, a format) makes the state `Leaving` first, and the storage is given back when the
//! app calls [`Storage::let_go`], or after the time given. A storage that is pulled out is gone at
//! once all the same.

use acapkit_dl::{library, symbol};
use acapkit_glib::{glib, main_loop, on_main_loop, take_error, take_string, GError};
use acapkit_http::{document, App, Level};
use acapkit_json as json;
use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

type Ptr = *mut c_void;

/// The name AXIS OS gives the SD card.
pub const SD_CARD: &str = "SD_DISK";
/// The name AXIS OS gives the network share.
pub const SHARE: &str = "NetworkShare";

#[repr(C)]
struct GList {
    data: Ptr,
    next: *mut GList,
    prev: *mut GList,
}

type Changed = unsafe extern "C" fn(*mut c_char, Ptr, *mut GError);
type SetUp = unsafe extern "C" fn(Ptr, Ptr, *mut GError);
type Released = unsafe extern "C" fn(Ptr, *mut GError);
type Job = unsafe extern "C" fn(Ptr) -> c_int;

library! {
    Lib {
        fn ax_storage_list(*mut *mut GError) -> *mut GList;
        fn ax_storage_subscribe(*mut c_char, Changed, Ptr, *mut *mut GError) -> c_uint;
        fn ax_storage_unsubscribe(c_uint, *mut *mut GError) -> c_int;
        fn ax_storage_setup_async(*mut c_char, SetUp, Ptr, *mut *mut GError) -> c_int;
        fn ax_storage_release_async(Ptr, Released, Ptr, *mut *mut GError) -> c_int;
        fn ax_storage_get_path(Ptr, *mut *mut GError) -> *mut c_char;
        fn ax_storage_get_status(*mut c_char, c_uint, *mut *mut GError) -> c_int;
    }
}

// AXStorageStatusEventId.
const AVAILABLE: c_uint = 0;
const EXITING: c_uint = 1;
const WRITABLE: c_uint = 2;
const FULL: c_uint = 3;

struct Native {
    lib: Lib,
    g_list_free: unsafe extern "C" fn(*mut GList),
    g_idle_add: unsafe extern "C" fn(Job, Ptr) -> c_uint,
}

fn native() -> Result<&'static Native, String> {
    static NATIVE: OnceLock<Result<Native, String>> = OnceLock::new();
    NATIVE
        .get_or_init(|| unsafe {
            let lib = Lib::open("libaxstorage.so.1")?;
            let g = glib()?;
            Ok(Native { lib, g_list_free: symbol(&g.library, "g_list_free")?, g_idle_add: symbol(&g.library, "g_idle_add")? })
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// How a storage stands.
#[derive(Debug, Clone, PartialEq)]
pub enum State {
    /// Not known yet: the first answer comes a moment after `watch`.
    Looking,
    /// The device has no such storage, or no storage library. The sentence says which.
    Unsupported(String),
    /// No card is in the slot, no share is connected.
    Absent,
    /// It is there, and cannot be written.
    ReadOnly,
    /// It is about to go away and must not be used any more.
    Leaving,
    /// The device is preparing the app's folder. This can take a few seconds.
    Preparing,
    /// It could not be set up. The sentence is the device's reason.
    Failed(String),
    /// The app's own folder on the storage.
    Ready(PathBuf),
}

impl State {
    /// One word for a page: looking, unsupported, absent, readonly, leaving, preparing, failed, ready.
    pub fn word(&self) -> &'static str {
        match self {
            State::Looking => "looking",
            State::Unsupported(_) => "unsupported",
            State::Absent => "absent",
            State::ReadOnly => "readonly",
            State::Leaving => "leaving",
            State::Preparing => "preparing",
            State::Failed(_) => "failed",
            State::Ready(_) => "ready",
        }
    }
}

type Listener = Box<dyn Fn(&State) + Send + Sync>;

struct Inner {
    state: State,
    /// The library's handle of the set-up storage (a pointer), 0 when there is none.
    handle: usize,
    full: bool,
    /// The number of the subscription to the storage's changes, 0 when there is none.
    subscription: c_uint,
    /// The app is ending: nothing is set up any more.
    ending: bool,
    /// How long a storage the device wants back is kept for the app to close its files.
    hold: Option<Duration>,
    /// The handle kept while leaving, until `let_go` or the end of `hold`; 0 when there is none.
    kept: usize,
}

/// What to do with the handle when the storage cannot be used any more: (give back now, keep).
/// It is kept only when the device asks for it back (`exiting`) and the app holds it.
fn leaving(handle: usize, exiting: bool, hold: Option<Duration>) -> (usize, usize) {
    if exiting && hold.is_some() { (0, handle) } else { (handle, 0) }
}

/// Gives back what is kept while leaving. On the main loop's thread only.
unsafe fn release_kept(native: &Native, slot: &Slot) {
    let kept = std::mem::take(&mut slot.inner().kept);
    if kept != 0 {
        let mut error = std::ptr::null_mut();
        if (native.lib.ax_storage_release_async)(kept as Ptr, on_release, std::ptr::null_mut(), &mut error) == 0 {
            eprintln!("storage: the {} could not be given back: {}", slot.name(), take_error(error).1);
        }
    }
}

struct Slot {
    id: String,
    /// The id for the library. Kept for the life of the process: the header does not say whether
    /// the library copies the ids it is given.
    c_id: CString,
    inner: Mutex<Inner>,
    listeners: Mutex<Vec<Listener>>,
}

impl Slot {
    // A callback of the library must not panic, so a poisoned lock is used all the same.
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Sets the state and tells the listeners when it is another one. Never called with the lock held.
    fn set(&self, state: State) {
        {
            let mut inner = self.inner();
            if inner.state == state {
                return;
            }
            inner.state = state.clone();
        }
        for listener in self.listeners.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            listener(&state);
        }
    }

    /// What the storage is called in a sentence.
    fn name(&self) -> &str {
        match self.id.as_str() {
            SD_CARD => "SD card",
            SHARE => "network share",
            other => other,
        }
    }
}

/// Every storage that is watched.
static WATCHED: Mutex<Vec<&'static Slot>> = Mutex::new(Vec::new());
/// Storages that are being given back at the end and have not answered yet.
static LEAVING: AtomicUsize = AtomicUsize::new(0);

/// Gives every set-up storage back to the device and ends the subscriptions, as an app must
/// before it ends, and waits up to `wait` for the device to answer. Folders handed out before
/// are of no use afterwards. `acapkit_sys::stop::then` calls it by itself; an app that ends
/// another way calls it first.
pub fn give_back(wait: Duration) {
    let Ok(native) = native() else { return };
    let watched: Vec<&'static Slot> = WATCHED.lock().unwrap_or_else(|e| e.into_inner()).clone();
    for slot in watched {
        LEAVING.fetch_add(1, Ordering::SeqCst);
        // The library is called on the main loop's thread only.
        let asked = on_main_loop(move || unsafe {
            let (held, subscription) = {
                let mut inner = slot.inner();
                inner.ending = true;
                let (handle, kept) = (std::mem::take(&mut inner.handle), std::mem::take(&mut inner.kept));
                (if handle != 0 { handle } else { kept }, std::mem::take(&mut inner.subscription))
            };
            // Give back first; the subscription ends when the device has answered
            // (`on_last_release`), which gets its number as its data.
            if held != 0 {
                slot.set(State::Leaving);
                let mut error = std::ptr::null_mut();
                if (native.lib.ax_storage_release_async)(held as Ptr, on_last_release, subscription as usize as Ptr, &mut error) != 0 {
                    return;
                }
                eprintln!("storage: the {} could not be given back: {}", slot.name(), take_error(error).1);
            }
            unsubscribe(native, subscription);
            LEAVING.fetch_sub(1, Ordering::SeqCst);
        });
        if asked.is_err() {
            LEAVING.fetch_sub(1, Ordering::SeqCst);
        }
    }
    let until = Instant::now() + wait;
    while LEAVING.load(Ordering::SeqCst) > 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
}

unsafe fn unsubscribe(native: &Native, subscription: c_uint) {
    if subscription != 0 {
        let mut error = std::ptr::null_mut();
        if (native.lib.ax_storage_unsubscribe)(subscription, &mut error) == 0 {
            take_error(error);
        }
    }
}

unsafe extern "C" fn on_last_release(data: Ptr, error: *mut GError) {
    if !error.is_null() {
        eprintln!("storage: giving a storage back failed: {}", take_error(error).1);
    } else {
        eprintln!("storage: given back to the device before the app ends");
    }
    if let Ok(native) = native() {
        unsubscribe(native, data as usize as c_uint);
    }
    LEAVING.fetch_sub(1, Ordering::SeqCst);
}

/// One storage of the camera, watched for the life of the app. Cheap to copy.
#[derive(Clone, Copy)]
pub struct Storage(&'static Slot);

fn slot(id: &str, state: State) -> &'static Slot {
    Box::leak(Box::new(Slot { id: id.to_string(), c_id: CString::new(id.replace('\0', "")).unwrap_or_default(), inner: Mutex::new(Inner { state, handle: 0, full: false, subscription: 0, ending: false, hold: None, kept: 0 }), listeners: Mutex::new(Vec::new()) }))
}

impl Storage {
    /// Starts watching a storage: [`SD_CARD`] or [`SHARE`]. Returns at once; the state is
    /// `Looking` until the device has answered. Watching the same storage twice gives the same one.
    pub fn watch(id: &str) -> Storage {
        let mut watched = WATCHED.lock().unwrap_or_else(|e| e.into_inner());
        if watched.is_empty() {
            // When the app is stopped, updated or removed, what it holds is given back first.
            acapkit_sys::stop::before(|| give_back(Duration::from_secs(3)));
        }
        if let Some(slot) = watched.iter().find(|s| s.id == id) {
            return Storage(slot);
        }
        let slot = slot(id, State::Looking);
        watched.push(slot);
        drop(watched);
        match native().and_then(|native| main_loop().map(|()| native)) {
            // The library is only ever called on the thread of the main loop: its callbacks
            // arrive there, and so does this first job.
            Ok(native) => unsafe {
                (native.g_idle_add)(start, slot as *const Slot as Ptr);
            },
            Err(why) => slot.set(State::Unsupported(format!("This device has no storage library the app can use: {why}"))),
        }
        Storage(slot)
    }

    /// A folder that stands in for a storage, always ready: for a PC and for tests.
    pub fn stand_in(id: &str, folder: impl Into<PathBuf>) -> Storage {
        Storage(slot(id, State::Ready(folder.into())))
    }

    pub fn id(&self) -> &str {
        &self.0.id
    }

    pub fn state(&self) -> State {
        self.0.inner().state.clone()
    }

    /// The app's own folder on the storage, or a sentence for the user that says why there is none.
    pub fn folder(&self) -> Result<PathBuf, String> {
        match self.state() {
            State::Ready(folder) => Ok(folder),
            other => Err(sentence(self.0.name(), &other)),
        }
    }

    /// Why there is no folder, as a sentence. Empty when there is one.
    pub fn note(&self) -> String {
        self.folder().err().unwrap_or_default()
    }

    /// The device says nothing more can be written. Files can still be removed.
    pub fn full(&self) -> bool {
        self.0.inner().full
    }

    /// (bytes that can still be written, bytes in all) of the storage, when it is ready.
    pub fn space(&self) -> Option<(u64, u64)> {
        acapkit_sys::space(&self.folder().ok()?)
    }

    /// When the device wants the storage back (an unmount, a format in its settings), keeps it for
    /// up to `most` in the state `Leaving`, so the app can close what it has open there, and gives
    /// it back at [`Storage::let_go`]. Without this it is given back at once. A pulled card is gone
    /// at once all the same. Call it once, right after `watch`.
    pub fn hold_while_leaving(&self, most: Duration) {
        self.0.inner().hold = Some(most);
    }

    /// Gives back a storage kept while leaving (see [`Storage::hold_while_leaving`]). Nothing when
    /// none is kept. The app's files there must be closed: the device removes it then.
    pub fn let_go(&self) {
        let slot = self.0;
        if slot.inner().kept == 0 {
            return;
        }
        if let Ok(native) = native() {
            let _ = on_main_loop(move || unsafe { release_kept(native, slot) });
        }
    }

    /// Calls `listener` with the new state whenever it changes. It runs on the thread of the
    /// storage library: do little in it, and call nothing of this storage from it but `state`.
    pub fn on_change(&self, listener: impl Fn(&State) + Send + Sync + 'static) {
        self.0.listeners.lock().unwrap_or_else(|e| e.into_inner()).push(Box::new(listener));
    }

    /// `{"id", "state", "note", "full", "free", "total"}`: state is one word, note the sentence
    /// for the user (empty when ready), free and total are bytes or null.
    pub fn to_json(&self) -> String {
        let state = self.state();
        let note = if let State::Ready(_) = state { String::new() } else { sentence(self.0.name(), &state) };
        let (free, total) = match self.space() {
            Some((free, total)) => (free.to_string(), total.to_string()),
            None => ("null".into(), "null".into()),
        };
        format!("{{\"id\":{},\"state\":{},\"note\":{},\"full\":{},\"free\":{free},\"total\":{total}}}", json::string(&self.0.id), json::string(state.word()), json::string(&note), self.full())
    }
}

/// Adds `GET api/<level>/<path>`, which says how the storage stands (see [`Storage::to_json`]).
pub fn route(app: App, level: Level, path: &str, storage: Storage) -> App {
    app.get(level, path, "Says how a storage of the camera stands: its state in a word, a sentence for the user, and its room in bytes.", move |_, _| document(storage.to_json()))
}

fn sentence(name: &str, state: &State) -> String {
    // A sentence starts with a capital; "SD card" has one already.
    let the = |rest: &str| format!("The {name} {rest}");
    match state {
        State::Looking => the("is being looked for"),
        State::Unsupported(why) | State::Failed(why) => why.clone(),
        State::Absent if name == "SD card" => "No SD card".into(),
        State::Absent if name == "network share" => "No network share is connected".into(),
        State::Absent => the("is not there"),
        State::ReadOnly => the("cannot be written (write-protected or damaged)"),
        State::Leaving => the("is being removed"),
        State::Preparing => the("is being prepared"),
        State::Ready(_) => String::new(),
    }
}

/// The first job on the main loop's thread: is there such a storage, then subscribe and look.
unsafe extern "C" fn start(data: Ptr) -> c_int {
    let slot = &*(data as *const Slot);
    let Ok(native) = native() else { return 0 };
    let Ok(g) = glib() else { return 0 };
    // The ids of the list belong to the caller: each is freed, and the list.
    let mut error = std::ptr::null_mut();
    let list = (native.lib.ax_storage_list)(&mut error);
    let mut found = false;
    let mut node = list;
    while !node.is_null() {
        let data = (*node).data as *mut c_char;
        if !data.is_null() {
            found |= CStr::from_ptr(data).to_bytes() == slot.id.as_bytes();
            (g.g_free)(data.cast());
        }
        node = (*node).next;
    }
    if !list.is_null() {
        (native.g_list_free)(list);
    }
    if !error.is_null() {
        slot.set(State::Unsupported(format!("The camera's storages cannot be listed: {}", take_error(error).1)));
        return 0;
    }
    if !found {
        slot.set(State::Unsupported(match slot.id.as_str() {
            SD_CARD => "This camera has no SD card slot".into(),
            SHARE => "This camera cannot use a network share".into(),
            other => format!("This camera has no storage called {other}"),
        }));
        return 0;
    }
    let mut error = std::ptr::null_mut();
    let subscription = (native.lib.ax_storage_subscribe)(slot.c_id.as_ptr() as *mut c_char, on_change, data, &mut error);
    if subscription == 0 {
        slot.set(State::Unsupported(format!("The {} cannot be watched: {}", slot.name(), take_error(error).1)));
        return 0;
    }
    slot.inner().subscription = subscription;
    look(native, slot);
    0 // do not run this job again
}

unsafe fn status(native: &Native, slot: &Slot, event: c_uint) -> bool {
    let mut error = std::ptr::null_mut();
    let on = (native.lib.ax_storage_get_status)(slot.c_id.as_ptr() as *mut c_char, event, &mut error) != 0;
    if !error.is_null() {
        take_error(error);
        return false;
    }
    on
}

/// Reads the storage's state and acts on it. Runs on the main loop's thread only; the lock is
/// never held inside the library.
unsafe fn look(native: &Native, slot: &Slot) {
    let (available, writable, exiting) = (status(native, slot, AVAILABLE), status(native, slot, WRITABLE), status(native, slot, EXITING));
    let full = available && status(native, slot, FULL);
    if exiting || !available || !writable {
        let (held, hold) = {
            let mut inner = slot.inner();
            inner.full = full;
            let (now, keep) = leaving(std::mem::take(&mut inner.handle), exiting, inner.hold);
            if keep != 0 {
                inner.kept = keep;
            }
            (now, inner.hold.filter(|_| keep != 0))
        };
        if let Some(most) = hold {
            // The app hears `Leaving` below and closes its files; given back then, or when `most` is over.
            let id = slot.id.clone();
            let _ = std::thread::Builder::new().name("storage-hold".into()).spawn(move || {
                std::thread::sleep(most);
                // Slots live as long as the process: the watched one of this id.
                let found = WATCHED.lock().unwrap_or_else(|e| e.into_inner()).iter().copied().find(|s| s.id == id);
                if let (Some(slot), Ok(native)) = (found, crate::native()) {
                    let _ = on_main_loop(move || unsafe { release_kept(native, slot) });
                }
            });
        }
        slot.set(if exiting {
            State::Leaving
        } else if !available {
            State::Absent
        } else {
            State::ReadOnly
        });
        if held != 0 {
            // Given back at once: the device waits for it before it lets the storage go.
            let mut error = std::ptr::null_mut();
            if (native.lib.ax_storage_release_async)(held as Ptr, on_release, std::ptr::null_mut(), &mut error) == 0 {
                eprintln!("storage: the {} could not be given back: {}", slot.name(), take_error(error).1);
            }
        }
        return;
    }
    {
        let mut inner = slot.inner();
        inner.full = full;
        if inner.ending || matches!(inner.state, State::Ready(_) | State::Preparing) {
            return;
        }
    }
    slot.set(State::Preparing);
    let mut error = std::ptr::null_mut();
    if (native.lib.ax_storage_setup_async)(slot.c_id.as_ptr() as *mut c_char, on_setup, slot as *const Slot as Ptr, &mut error) == 0 {
        slot.set(State::Failed(format!("The {} cannot be used: {}", slot.name(), take_error(error).1)));
    }
}

unsafe extern "C" fn on_change(_id: *mut c_char, data: Ptr, error: *mut GError) {
    let slot = &*(data as *const Slot);
    if !error.is_null() {
        // The error given to a callback is the callee's to free.
        eprintln!("storage: a change of the {} came with an error: {}", slot.name(), take_error(error).1);
        return;
    }
    if let Ok(native) = native() {
        look(native, slot);
    }
}

unsafe extern "C" fn on_setup(storage: Ptr, data: Ptr, error: *mut GError) {
    let slot = &*(data as *const Slot);
    let Ok(native) = native() else { return };
    // Either the storage or the error is set.
    let folder = if !error.is_null() || storage.is_null() {
        Err(take_error(error).1)
    } else {
        let mut error = std::ptr::null_mut();
        let path = (native.lib.ax_storage_get_path)(storage, &mut error);
        if path.is_null() {
            let why = take_error(error).1;
            // Set up, but of no use without its folder: given back, or the device waits for it.
            let mut error = std::ptr::null_mut();
            if (native.lib.ax_storage_release_async)(storage, on_release, std::ptr::null_mut(), &mut error) == 0 {
                take_error(error);
            }
            Err(why)
        } else {
            Ok(PathBuf::from(take_string(path)))
        }
    };
    match folder {
        Ok(_) if slot.inner().ending => {
            // Set up while the app was already ending: given straight back.
            let mut error = std::ptr::null_mut();
            if (native.lib.ax_storage_release_async)(storage, on_release, std::ptr::null_mut(), &mut error) == 0 {
                take_error(error);
            }
            return;
        }
        Ok(folder) => {
            slot.inner().handle = storage as usize;
            slot.set(State::Ready(folder));
        }
        Err(why) => slot.set(State::Failed(format!("The {} cannot be used: {why}", slot.name()))),
    }
    // The storage may have started to go away while it was being set up.
    look(native, slot);
}

unsafe extern "C" fn on_release(_data: Ptr, error: *mut GError) {
    if !error.is_null() {
        eprintln!("storage: giving a storage back failed: {}", take_error(error).1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_why_there_is_no_folder() {
        assert_eq!(sentence("SD card", &State::Absent), "No SD card");
        assert_eq!(sentence("SD card", &State::Preparing), "The SD card is being prepared");
        assert_eq!(sentence("network share", &State::Absent), "No network share is connected");
        assert_eq!(sentence("network share", &State::ReadOnly), "The network share cannot be written (write-protected or damaged)");
        assert_eq!(sentence("SD card", &State::Failed("The SD card cannot be used: busy".into())), "The SD card cannot be used: busy");
    }

    #[test]
    fn a_pc_has_no_storage_and_says_so() {
        // A build machine has no storage library: the app hears a sentence and goes on without.
        let card = Storage::watch(SD_CARD);
        if let State::Unsupported(why) = card.state() {
            assert!(why.contains(".so"), "{why}");
            assert_eq!(card.folder(), Err(why));
            assert!(card.to_json().contains("\"state\":\"unsupported\""), "{}", card.to_json());
        }
        // Watching it again gives the same one.
        assert!(std::ptr::eq(card.0, Storage::watch(SD_CARD).0));
    }

    #[test]
    fn a_stand_in_is_ready_and_tells_its_listeners_nothing() {
        let folder = std::env::temp_dir().join("acapkit-storage-test");
        let card = Storage::stand_in(SD_CARD, &folder);
        assert_eq!(card.folder(), Ok(folder));
        assert_eq!(card.note(), "");
        assert!(card.to_json().starts_with("{\"id\":\"SD_DISK\",\"state\":\"ready\",\"note\":\"\",\"full\":false,"), "{}", card.to_json());
    }

    #[test]
    fn only_a_storage_the_device_asks_back_is_kept() {
        let most = Some(Duration::from_secs(10));
        assert_eq!(leaving(7, true, most), (0, 7), "asked back and held: kept");
        assert_eq!(leaving(7, true, None), (7, 0), "not held: given back at once");
        assert_eq!(leaving(7, false, most), (7, 0), "pulled out or read-only: gone at once");
        let card = Storage::stand_in("Kept", "somewhere");
        card.hold_while_leaving(Duration::from_secs(1));
        card.let_go(); // nothing kept: nothing happens
        assert_eq!(card.0.inner().hold, Some(Duration::from_secs(1)));
    }

    #[test]
    fn listeners_hear_a_change_once() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        let card = Storage::stand_in("Other", "somewhere");
        let heard = Arc::new(AtomicUsize::new(0));
        let count = heard.clone();
        card.on_change(move |_| {
            count.fetch_add(1, Ordering::Relaxed);
        });
        card.0.set(State::Leaving);
        card.0.set(State::Leaving);
        assert_eq!(heard.load(Ordering::Relaxed), 1);
        assert_eq!(card.folder(), Err("The Other is being removed".into()));
    }
}

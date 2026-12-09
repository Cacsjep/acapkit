# Native libraries: opening and calling the camera's C libraries at run time

Binding-level reference. It records how the four projects open each camera library with dlopen,
the exact symbols and Rust signatures they declare, struct layouts, constants, ownership and
threading rules. Behaviour is covered elsewhere: `events.md`, `overlay.md`, `video.md`,
`storage-and-params.md`, `vapix-inside-app.md`. Build side: `build.md`. Manifest permissions:
`manifest.md`.

Provenance is given as (project/path:line). Line numbers refer to the files as read on 2026-12-05.
All signatures below are what the projects declare in Rust, not a copy of the C headers. The
headers themselves were not opened for this file; they live in the build image at
`/opt/axis/acapsdk/sysroots/aarch64/usr/include` (microapp/CLAUDE.md:21-22).

Short names: V = video_acap, I = interstream, M = microapp, NAVE = cameravms.

## 1. The rule: nothing is linked

- Every camera library is opened at run time and never linked, so "the binary starts on any
  device and reports what is missing instead of failing to load" (video_acap/src/dl.rs:1-2).
- A device without a library still runs the app, only without that feature
  (microapp/CLAUDE.md:17-20).
- The build enforces it: `readelf -d $BIN | grep NEEDED` and then
  `grep -qvE 'lib(c|m|dl|pthread|rt|gcc_s)\.so|ld-linux'` fails the build with "the binary is
  linked against a library that not every device has" (video_acap/scripts/build.sh:27-31,
  interstream/scripts/build.sh:17-19, microapp/scripts/build.sh:37-39).
- The only crate used for loading is `libloading = "0.8"` (video_acap/Cargo.toml:27-28,
  interstream/crates/acap/Cargo.toml:21-22, microapp/crates/host/Cargo.toml:24).
- No third-party ACAP wrappers: bindings are written by hand from the SDK headers
  (microapp/CLAUDE.md:21-22). Each binding file names the headers and the SDK version at its top
  (quoted per library below).
- `open()` of a binding returns `Result<_, String>`; the text names the library or the symbol that
  is missing (video_acap/src/dl.rs:4-15, microapp/CLAUDE.md:90-91).
- No larod: a search for "larod" in the sources and docs of all four projects finds nothing.

### 1.1 The two helper sets

V and I use `dl.rs` (the two files are identical, checked with diff). M uses the same two functions
in `glib.rs` and no macro. I carries both files, so `open` and `symbol` exist twice in that crate
(interstream/crates/acap/src/dl.rs:5,13 and interstream/crates/acap/src/glib.rs:33,42).

```rust
// video_acap/src/dl.rs:5-15
pub fn open(name: &str) -> Result<libloading::Library, String> {
    unsafe { libloading::Library::new(name) }.map_err(|e| format!("{name}: {e}"))
}
/// `T` must be the `unsafe extern "C" fn` type of the C declaration.
pub unsafe fn symbol<T: Copy>(library: &libloading::Library, name: &str) -> Result<T, String> {
    library.get::<T>(name.as_bytes()).map(|s| *s).map_err(|e| format!("{name}: {e}"))
}
```

The symbol is copied out of the `libloading::Symbol` as a plain function pointer. It stays valid
only while the `Library` value is alive, so every binding struct keeps the `Library` as a field
(video_acap/src/dl.rs:9, 26-27; microapp/crates/host/src/glib.rs:28-29).

The macro (video_acap/src/dl.rs:19-38):

```rust
#[macro_export]
macro_rules! library {
    ($(#[$meta:meta])* $name:ident { $( fn $f:ident($($a:ty),* $(,)?) $(-> $r:ty)?; )* }) => {
        $(#[$meta])*
        #[allow(non_snake_case)]
        pub struct $name {
            $( pub $f: unsafe extern "C" fn($($a),*) $(-> $r)?, )*
            #[allow(dead_code)]
            pub library: libloading::Library,
        }
        impl $name {
            pub fn open(file: &str) -> Result<Self, String> {
                unsafe {
                    let library = $crate::dl::open(file)?;
                    Ok(Self { $( $f: $crate::dl::symbol(&library, stringify!($f))?, )* library })
                }
            }
        }
    };
}
```

Use: `library! { Lib { fn axo_start(Ptr, *mut AxoErr) -> bool; } }`, then
`Lib::open("libaxoverlay2.so.2")?` and `(lib.axo_start)(..)`. Consequences:

- Field names are the C names. One struct per library.
- Every listed symbol is required. One missing symbol fails the whole `open` with
  `"<symbol>: <reason>"`. There is no optional-symbol form in any project. This matters for
  `axo_match_camera` (section 6) and for symbols newer than the oldest supported OS.
- The macro cannot declare a variadic function. M declares the two variadic curl functions by hand
  (section 14).

M's style without the macro: a struct with short field names and one
`glib::symbol(&library, "c_name")?` per field (microapp/crates/host/src/packages/param.rs:58-64,
74-81). A struct may mix symbols of two libraries, for example axevent plus two GLib date
functions (microapp/crates/host/src/packages/event.rs:306-329).

### 1.2 libc functions are linked, declared with extern "C"

libc is on the allowed list, so its functions are declared directly and no libc crate is used:

| Function | Declaration | Where |
| --- | --- | --- |
| `statvfs` | `fn statvfs(file: *const c_char, buf: *mut StatVfs) -> c_int;` | video_acap/src/sys.rs:139-142, microapp/crates/host/src/packages/storage.rs:320-323 |
| `poll` | `fn poll(fds: *mut PollFd, count: std::ffi::c_ulong, timeout: c_int) -> c_int;` | microapp/crates/host/src/packages/vdo.rs:617-620 |
| `signal` | `fn signal(signal: i32, handler: extern "C" fn(i32)) -> usize;` | interstream/crates/acap/src/main.rs:60-63 |
| `setpriority` | `fn setpriority(which: c_int, who: u32, priority: c_int) -> c_int;` | video_acap/src/bin/videooverlay/convert.rs:118-121 |

Layouts used with them:

```rust
// struct statvfs "on a 64-bit Linux, where every field up to f_namemax is 64 bits wide. The space
// after it is larger than the C structure's rest, to be safe." (video_acap/src/sys.rs:121-137,
// microapp/crates/host/src/packages/storage.rs:303-319)
#[repr(C)]
struct StatVfs {
    f_bsize: u64, f_frsize: u64, f_blocks: u64, f_bfree: u64, f_bavail: u64, f_files: u64,
    f_ffree: u64, f_favail: u64, f_fsid: u64, f_flag: u64, f_namemax: u64, rest: [u64; 8],
}
// free bytes for a normal user = f_bavail * f_frsize; total = f_blocks * f_frsize
// (video_acap/src/sys.rs:148)

// struct pollfd of poll.h (microapp/crates/host/src/packages/vdo.rs:609-616)
#[repr(C)]
struct PollFd { fd: c_int, events: i16, revents: i16 }
const POLLIN: i16 = 1;
```

- The `StatVfs` layout is 64-bit only. M guards it with
  `#[cfg(all(unix, target_pointer_width = "64"))]` and returns a stand-in elsewhere
  (microapp/crates/host/src/packages/storage.rs:300, 336-342). V and I have no guard. A 32-bit
  target (armv7) needs a different struct.
- `signal(15, on_signal); signal(2, on_signal);` with a handler that only stores an atomic flag; a
  thread named "signals" polls the flag every 100 ms and does the real work
  (interstream/crates/acap/src/main.rs:56-58, 116-135).
- `setpriority(0, 0, 15)`: "On Linux, 'process 0' is the calling thread"
  (video_acap/src/bin/videooverlay/convert.rs:119-122).
- An exception to "libc is linked": M's outbound HTTP package also opens `libc.so.6` with dlopen
  to look up `socket`, `getifaddrs`, `freeifaddrs`
  (microapp/crates/host/src/packages/http.rs:1050, 1069-1071).

## 2. Rules that hold for every binding

1. Native memory never outlives a call: "Copy every string, list and error the library returns
   into Rust and free it" (microapp/CLAUDE.md:93-94).
2. Callbacks get a number as user data, never a pointer, "so a late callback of a released
   subscription finds nothing" (microapp/crates/host/src/packages/event.rs:8-9;
   interstream/crates/acap/src/events.rs:67-72). The number is looked up in a table behind a mutex.
   One exception: M's storage setup callback gets a `Box<String>` pointer made with
   `Box::into_raw`, which the callback takes back with `Box::from_raw`; if the call that would
   deliver the callback fails, the caller frees the box itself
   (microapp/crates/host/src/packages/storage.rs:580-586, 642-646).
3. A raw pointer is not `Send`. To hand one to another thread it is cast to `usize`
   (microapp/crates/host/src/glib.rs:101-106; microapp/crates/host/src/packages/storage.rs:373-374;
   video_acap/src/card.rs:65-66, 79).
4. Never hold your own lock while calling into a library that can call back: "The tables' lock is
   never held during a call into the library, because the library may be inside a callback that
   wants the same lock" (microapp/crates/host/src/packages/event.rs:470-471). Same in storage
   (microapp/crates/host/src/packages/storage.rs:465-466) and card (video_acap/src/card.rs:162-163).
5. Callbacks must not panic (release profile is `panic = "abort"`). M's storage uses a lock helper
   that survives a poisoned mutex: `m.lock().unwrap_or_else(|e| e.into_inner())`
   (microapp/crates/host/src/packages/storage.rs:409-412).
6. A call that waits does so in short steps and checks a cancel function: 50 ms for events, 100 ms
   for storage, VAPIX and VDO (microapp/crates/host/src/packages/event.rs:21-22,
   storage.rs:38, vapix.rs:29-30, vdo.rs:55; rule at microapp/CLAUDE.md:79).
7. Process-wide state: the opened library and its handler sit in a `static OnceLock` and are never
   freed, because callbacks need to find them (microapp/crates/host/src/packages/event.rs:237-238,
   338-339; storage.rs:406-407; vdo.rs:518; video_acap/src/card.rs:82).
8. C strings from Rust: `CString::new` fails on an inner NUL. The projects either return an error
   sentence (microapp/crates/host/src/packages/param.rs:105-107) or replace NUL with a space
   (interstream/crates/acap/src/events.rs:98). Literals use `c"..."`
   (interstream/crates/acap/src/axo.rs:183).

## 3. libglib-2.0.so.0

Shared module in M and I (identical files, checked with diff):
microapp/crates/host/src/glib.rs, interstream/crates/acap/src/glib.rs. V has no shared module; its
`vdo.rs` and `card.rs` each declare their own GLib struct, `GError` and `GList`
(video_acap/src/vdo.rs:13-25, 46-52; video_acap/src/card.rs:15-27, 44-52).

Symbols opened:

| Symbol | Rust signature | Where |
| --- | --- | --- |
| `g_free` | `fn(*mut c_void)` | microapp/crates/host/src/glib.rs:24, 51; video_acap/src/vdo.rs:50; video_acap/src/card.rs:48 |
| `g_error_free` | `fn(*mut GError)` | microapp/crates/host/src/glib.rs:25, 52; video_acap/src/vdo.rs:48 |
| `g_list_free` | `fn(*mut GList)` | video_acap/src/vdo.rs:49; microapp/crates/host/src/packages/storage.rs:396, 433; vdo.rs:513, 562 |
| `g_main_loop_new` | `fn(*mut c_void, c_int) -> *mut c_void` (context null, is_running 0) | microapp/crates/host/src/glib.rs:26, 102; video_acap/src/card.rs:49, 130 |
| `g_main_loop_run` | `fn(*mut c_void)` | microapp/crates/host/src/glib.rs:27; video_acap/src/card.rs:50, 138 |
| `g_idle_add` | `fn(SourceFunc, *mut c_void) -> c_uint`, `type SourceFunc = unsafe extern "C" fn(*mut c_void) -> c_int` | microapp/crates/host/src/packages/storage.rs:359-360, 395, 432 |
| `g_date_time_to_unix` | `fn(*mut c_void) -> i64` | microapp/crates/host/src/packages/event.rs:225, 328 |
| `g_date_time_get_microsecond` | `fn(*mut c_void) -> c_int` | microapp/crates/host/src/packages/event.rs:226, 329 |

Extra GLib symbols are looked up in the one shared `Library` through the public field
`Glib.library` (microapp/crates/host/src/glib.rs:28-29), for example
`glib::symbol(&g.library, "g_idle_add")?`.

Layouts:

```rust
// microapp/crates/host/src/glib.rs:16-21 (V declares message as *const c_char,
// video_acap/src/vdo.rs:13-18)
#[repr(C)]
pub struct GError { pub domain: u32, pub code: c_int, pub message: *mut c_char }

// video_acap/src/vdo.rs:20-25, microapp/crates/host/src/packages/storage.rs:346-352, vdo.rs:461-467
#[repr(C)]
struct GList { data: *mut c_void, next: *mut GList, prev: *mut GList }
```

### 3.1 GError convention

- A function with a `GError**` parameter gets `&mut error` where
  `let mut error: *mut GError = std::ptr::null_mut();`. Type alias used:
  `type Error = *mut *mut GError;` (interstream/crates/acap/src/events.rs:23).
- On failure the caller owns the GError. Copy it and free it at once:

```rust
// microapp/crates/host/src/glib.rs:66-77
pub unsafe fn take_error(error: *mut GError) -> (u32, String) {
    if error.is_null() { return (0, "The library gave no reason".into()); }
    let e = &*error;
    let message = if e.message.is_null() { String::new() }
                  else { CStr::from_ptr(e.message).to_string_lossy().into_owned() };
    let code = e.code as u32;
    if let Ok(g) = glib() { (g.g_error_free)(error); }
    (code, message)
}
```

- The return value decides, not the error pointer: a failing call may leave the error null, hence
  the generic text. Some calls return a "false" value that is also a valid answer; then the error
  pointer is checked instead (`ax_storage_get_status`,
  microapp/crates/host/src/packages/storage.rs:521-528; `vdo_stream_get_all`,
  video_acap/src/vdo.rs:100-103).
- Passing a null `GError**` is allowed when the error is not wanted
  (interstream/crates/acap/src/events.rs:119; microapp/crates/host/src/packages/event.rs:399-403;
  vdo.rs:829-830).
- When reusing one error variable for two calls, free and reset it to null between them
  (video_acap/src/vdo.rs:110-119).
- An error handed to a callback as `*mut GError` (not `**`) is the callback's to free in the
  axstorage and axevent callbacks (microapp/crates/host/src/packages/storage.rs:622-628, 640-641,
  677-681; event.rs:463-467).
- `code` is kept as `u32` and passed on to the caller as the error code of the binding
  (microapp/crates/host/src/packages/param.rs:109-112). VDO's "no data" is recognised this way:
  `VDO_ERROR_NO_DATA = 13` (microapp/crates/host/src/packages/vdo.rs:81, 706-709).

### 3.2 Strings and lists

- A string the library allocated for the caller: copy, then `g_free`
  (`take_string`, microapp/crates/host/src/glib.rs:83-92).
- A `GList*` return: walk `next`, take or free each `data` according to the function's rule, then
  `g_list_free(list)` which frees only the list nodes (video_acap/src/vdo.rs:104-137;
  video_acap/src/card.rs:106-122; microapp/crates/host/src/packages/storage.rs:469-487).
- An empty GList is a null pointer. Null with a null error means "no items", not failure
  (video_acap/src/vdo.rs:100-103).

### 3.3 The main loop: one thread for the process

```rust
// microapp/crates/host/src/glib.rs:96-111 (shortened)
pub fn main_loop() -> Result<(), String> {
    static STARTED: OnceLock<Result<(), String>> = OnceLock::new();
    STARTED.get_or_init(|| {
        let g = glib()?;
        let main_loop = unsafe { (g.g_main_loop_new)(std::ptr::null_mut(), 0) } as usize;
        let run = g.g_main_loop_run;
        std::thread::Builder::new().name("glib".into())
            .spawn(move || unsafe { run(main_loop as *mut c_void) }).map(|_| ()) ...
    }).clone()
}
```

- It is the default main context (context argument null). One thread named "glib" runs it for the
  life of the process. The loop is never quit and the loop object is never freed, in any project.
- "Libraries built on GLib that deliver callbacks need the main loop: call
  `crate::glib::main_loop()` in `open()`. Callbacks arrive on that thread; hand their data to the
  run through thread-safe queues." (microapp/CLAUDE.md:109-110)
- Who needs it: axevent (interstream/crates/acap/src/events.rs:127;
  microapp/crates/host/src/packages/event.rs:304) and axstorage
  (microapp/crates/host/src/packages/storage.rs:100).
- Who does not: axoverlay2 ("there are no callbacks and no main loop",
  microapp/crates/host/src/packages/overlay.rs:5), VDO ("There are no callbacks, so the GLib main
  loop is not needed", microapp/crates/host/src/packages/vdo.rs:11), axparameter as used here
  (get and set only, param.rs calls `glib::glib()` but not `main_loop()`,
  microapp/crates/host/src/packages/param.rs:72), GIO's synchronous D-Bus call (vapix.rs calls
  `glib::glib()` only, microapp/crates/host/src/packages/vapix.rs:186), the data hub client
  ("Callbacks run on threads of the library, which needs no GLib main loop",
  microapp/crates/host/src/packages/datahub.rs:11).
- Disagreement: V's `card.rs` does not use a shared loop. It spawns an unnamed thread that
  creates its own `g_main_loop_new(null, 0)` and runs it (video_acap/src/card.rs:101, 130, 138).
  That is still the default context. With a second GLib user in the same process this would be
  two threads running the default context; no project does that. Not verified what happens then.

### 3.4 Running a job on the loop thread

axstorage must be called on the thread that delivers its callbacks. M posts closures with
`g_idle_add` and waits for the answer on a channel:

```rust
// microapp/crates/host/src/packages/storage.rs:444-463 (shortened)
fn on_loop<T: Send + 'static>(&'static self, cancelled: &dyn Fn() -> bool,
        job: impl FnOnce(&'static Native) -> T + Send + 'static) -> Result<T, StorageError> {
    unsafe extern "C" fn run(data: *mut c_void) -> c_int {
        let job = Box::from_raw(data as *mut Box<dyn FnOnce() + Send>);
        job();
        0 // G_SOURCE_REMOVE: run once
    }
    let (tx, rx) = mpsc::channel();
    let job: Box<Box<dyn FnOnce() + Send>> = Box::new(Box::new(move || { let _ = tx.send(job(self)); }));
    unsafe { (self.g_idle_add)(run, Box::into_raw(job).cast()) };
    loop { match rx.recv_timeout(STEP) { ... Timeout if cancelled() => give up ... } }
}
```

- The double box turns the fat `dyn FnOnce` pointer into a thin pointer that fits `void*`.
- Returning 0 from the source function removes the idle source, so the job runs once.
- "A job that is still queued then runs anyway; its result is dropped"
  (microapp/crates/host/src/packages/storage.rs:442-443). The job must therefore be safe to run
  after the caller has gone.
- `g_idle_add` is called from another thread than the loop's. The code relies on that being
  allowed; the source gives no quote for it.

## 4. libgobject-2.0.so.0

One symbol: `g_object_unref: fn(*mut c_void)` (video_acap/src/vdo.rs:54-58, 82;
microapp/crates/host/src/packages/vdo.rs:512, 530, 561). Used to release VDO objects: channels,
streams, maps. M's GIO binding looks `g_object_unref` up in libgio instead, which works because
"the GVariant and GObject functions come from the libraries GIO itself needs"
(microapp/crates/host/src/packages/vapix.rs:156-157, 192).

## 5. libgio-2.0.so.0 (D-Bus, synchronous)

Only M. Purpose: one D-Bus call for the VAPIX service account. Signatures "from
gio/gdbusconnection.h and glib/gvariant.h" (microapp/crates/host/src/packages/vapix.rs:8-9); no
SDK version is named in this file. The method must be listed in the manifest (see `manifest.md`);
what is done with the answer is in `vapix-inside-app.md`.

Symbols (microapp/crates/host/src/packages/vapix.rs:158-200):

| Symbol | Rust signature |
| --- | --- |
| `g_bus_get_sync` | `fn(c_int /*bus type*/, *mut c_void /*cancellable*/, *mut *mut GError) -> Connection` |
| `g_dbus_connection_call_sync` | `fn(Connection, *const c_char /*bus name*/, *const c_char /*object path*/, *const c_char /*interface*/, *const c_char /*method*/, Variant /*parameters, consumed*/, *const c_void /*reply type, null: any*/, c_int /*flags*/, c_int /*timeout ms*/, *mut c_void /*cancellable*/, *mut *mut GError) -> Variant` |
| `g_object_unref` | `fn(*mut c_void)` |
| `g_variant_new_string` | `fn(*const c_char) -> Variant` |
| `g_variant_new_tuple` | `fn(*const Variant, usize) -> Variant` |
| `g_variant_get_type_string` | `fn(Variant) -> *const c_char` |
| `g_variant_get_child_value` | `fn(Variant, usize) -> Variant` |
| `g_variant_get_string` | `fn(Variant, *mut usize) -> *const c_char` |
| `g_variant_unref` | `fn(Variant)` |

`Variant` and `Connection` are `*mut c_void`. Constant: `G_BUS_TYPE_SYSTEM = 1`
(microapp/crates/host/src/packages/vapix.rs:150-151).

Call sequence and ownership (microapp/crates/host/src/packages/vapix.rs:206-249):

1. `bus = g_bus_get_sync(1, null, &mut error)`. Null means failure, take the error.
2. Build the parameters without the variadic `g_variant_new`: `id = g_variant_new_string("default")`,
   `parameters = g_variant_new_tuple(&id, 1)`. This avoids varargs and a format string.
3. `reply = g_dbus_connection_call_sync(bus, "com.axis.HTTPConf1",
   "/com/axis/HTTPConf1/VAPIXServiceAccounts1", "com.axis.HTTPConf1.VAPIXServiceAccounts1",
   "GetCredentials", parameters, null, 0, timeout_ms, null, &mut error)`. The call takes the
   parameters over ("The call takes them over"), so neither `id` nor `parameters` is unreffed by
   the caller. Timeout is clamped to 1..3000 ms.
4. `g_object_unref(bus)` right after the call, on both paths.
5. Null reply: take the error. Otherwise check `g_variant_get_type_string(reply) == "(s)"`,
   `child = g_variant_get_child_value(reply, 0)`, copy `g_variant_get_string(child, null)` (the
   text belongs to the variant; length pointer may be null), `g_variant_unref(child)`, then
   `g_variant_unref(reply)`.

The call blocks the calling thread up to the timeout. It does not need the main loop thread.
The binding struct has no `unsafe impl Send/Sync`; it only holds function pointers and a
`Library`, and no native object is kept between calls.

### 5.1 NAVE: the same call in Go

NAVE does not use GIO. It uses the pure Go library `github.com/godbus/dbus/v5`, "so the build
needs no cgo and the camera no gdbus binary" (cameravms/backend/local.go:10, 21):

```go
// cameravms/backend/local.go:27-37
conn, err := dbus.ConnectSystemBus(dbus.WithContext(ctx))   // 10 s timeout on ctx
defer conn.Close()
obj := conn.Object("com.axis.HTTPConf1", "/com/axis/HTTPConf1/VAPIXServiceAccounts1")
err = obj.CallWithContext(ctx, "com.axis.HTTPConf1.VAPIXServiceAccounts1.GetCredentials", 0, "default").Store(&creds)
```

Pitfall recorded there: use a private connection and close it. "The shared dbus.SystemBus() must
never be closed: two callers closing it under each other fail with 'use of closed network
connection'" (cameravms/backend/local.go:25-26). Both projects ask for the id `"default"`, not
the app name (cameravms/backend/local.go:18-19; microapp/crates/host/src/packages/vapix.rs:6).

## 6. libaxoverlay2.so.2 (axoverlay 2, `axo_*`)

Headers named: "Signatures from axoverlay2.h of ACAP Native SDK 12.11.0" (V and I,
interstream/crates/acap/src/axo.rs:2, video_acap/src/axo.rs:1); "axoverlay2.h and cairo/cairo.h,
ACAP Native SDK 12.5.0" (M, microapp/crates/host/src/packages/overlay.rs:2-3).

Types: `type Ptr = *mut c_void;` for props, match, detailed format and buffer objects;
`type AxoErr = *mut c_void;` "only the library can create and read it"
(interstream/crates/acap/src/axo.rs:11-13).

Constants (interstream/crates/acap/src/axo.rs:15-21; V has the same without `ERR_NOT_AVAILABLE`,
video_acap/src/axo.rs:14-19; M: microapp/crates/host/src/packages/overlay.rs:231-232):

| Name | Value | Meaning as used |
| --- | --- | --- |
| `ERR_WAIT` | 3 | no free buffer right now, try again |
| `ERR_NO_STREAM` | 4 | no matching stream |
| `ERR_NOT_AVAILABLE` | 5 | I only |
| `FORMAT_ARGB32` | 1 | the only pixel format any project uses |
| `FLAGS_NONE` | 0 | |
| `FLAGS_COMPRESSED` | `1 << 1` | for `axo_suggest_detailed_format` |
| `FLAGS_GPU` | `1 << 2` | for `axo_suggest_detailed_format` |

Symbols. Column "who": V = video_acap/src/axo.rs:21-59 (33 symbols), I = interstream/crates/acap/src/axo.rs:23-64,
M = microapp/crates/host/src/packages/overlay.rs:251-275, 345-369.

| Symbol | Rust signature | Who |
| --- | --- | --- |
| `axo_start` | `fn(Ptr, *mut AxoErr) -> bool` (first argument null) | V I M |
| `axo_stop` | `fn(*mut AxoErr) -> bool` | I |
| `axo_create_overlay` | `fn(Ptr /*props*/, Ptr /*match*/, *mut AxoErr) -> c_int` (id, negative on failure) | V I M |
| `axo_remove_overlay` | `fn(c_int, *mut AxoErr) -> bool` | V I M |
| `axo_adjust_overlay` | `fn(c_int, Ptr /*props*/, *mut AxoErr) -> bool` | I M |
| `axo_suggest_detailed_format` | `fn(c_int /*format*/, c_int /*flags*/, *mut AxoErr) -> Ptr` | V I |
| `axo_detailed_format_free` | `fn(Ptr)` | V I |
| `axo_detailed_format_get_aligned_size` | `fn(Ptr, c_uint, c_uint, *mut c_uint, *mut c_uint)` | V I |
| `axo_detailed_format_get_drm_fourcc` | `fn(Ptr) -> u32` | V I |
| `axo_detailed_format_get_drm_modifier` | `fn(Ptr, c_uint /*plane*/) -> u64` | V I |
| `axo_props_new` | `fn() -> Ptr` | V I M |
| `axo_props_free` | `fn(Ptr)` | V I M |
| `axo_props_set_format` | `fn(Ptr, c_int)` | M |
| `axo_props_set_detailed_format` | `fn(Ptr, Ptr)` | V I |
| `axo_props_set_size` | `fn(Ptr, c_uint, c_uint)` | V I M |
| `axo_props_set_position` | `fn(Ptr, f64, f64)` | V I M |
| `axo_props_set_position_reference` | `fn(Ptr, *const c_char)` | V I M |
| `axo_props_set_anchor_point` | `fn(Ptr, f64, f64)` | V I M |
| `axo_props_set_z_priority` | `fn(Ptr, c_int)` | I |
| `axo_props_set_nbr_of_buffers` | `fn(Ptr, c_uint)` | V I |
| `axo_props_set_manual_dma_sync` | `fn(Ptr, bool)` | V I |
| `axo_match_new` | `fn() -> Ptr` | V I M |
| `axo_match_free` | `fn(Ptr)` | V I M |
| `axo_match_camera` | `fn(Ptr, *const c_char)` (called with `"1"`) | V I M |
| `axo_match_stream_id` | `fn(Ptr, c_int)` | V I |
| `axo_get_buffer` | `fn(c_int /*overlay id*/, Ptr /*null*/, *mut AxoErr) -> Ptr` | V I M |
| `axo_submit_buffer` | `fn(Ptr /*buffer*/, Ptr /*null*/, *mut AxoErr) -> bool` | V I M |
| `axo_buffer_get_id` | `fn(Ptr) -> c_ulong` | V I |
| `axo_buffer_get_data` | `fn(Ptr, *mut AxoErr) -> *mut c_char` | V I M |
| `axo_buffer_get_dma_buf_fd` | `fn(Ptr) -> c_int` | V I |
| `axo_buffer_get_byte_size` | `fn(Ptr) -> usize` | V I M |
| `axo_buffer_get_width` | `fn(Ptr) -> c_uint` | V I M |
| `axo_buffer_get_height` | `fn(Ptr) -> c_uint` | V I M |
| `axo_buffer_dma_buf_supported` | `fn() -> bool` | V I |
| `axo_err_get_message` | `fn(AxoErr) -> *const c_char` | V I M |
| `axo_err_get_code` | `fn(AxoErr) -> c_int` | V I M |
| `axo_err_clear` | `fn(*mut AxoErr)` | V I M |

Counts: V 33, I 36 (the inventory said 36 and 39), M 23 (22 in the struct plus `axo_start` looked up apart,
microapp/crates/host/src/packages/overlay.rs:345).

Notes on types: C `bool` is declared as Rust `bool`; positions are `f64`; `c_ulong` for the
buffer id is 64 bits on aarch64 and 32 on armv7.

### 6.1 Disagreement: axo_match_camera

- V and I: "Not in the 12.11 header, but in the library: matches every stream of a video channel,
  also streams that start later. Used by the benchmark app only; the player matches streams by
  number." (interstream/crates/acap/src/axo.rs:47-49, video_acap/src/axo.rs:44). In their
  wrapper it is the `stream: None` branch (interstream/crates/acap/src/axo.rs:194-197).
- I's spec: "`axo_match_camera` is in the restricted header with 'does not work, do not use'";
  streams are matched by number with `axo_match_stream_id` (interstream/SPEC.md:72).
- M uses it as its only way of matching: "Every stream of the first video channel shows the
  overlay, also streams that start later" (microapp/crates/host/src/packages/overlay.rs:486-488),
  bound against SDK 12.5.0.
- Binding consequence: because every symbol of a `library!` struct is required, a firmware without
  `axo_match_camera` would make `Lib::open` fail for V and I even though only the bench uses it.
  Whether any firmware lacks it is not verified.

### 6.2 Calling conventions

Error handling (interstream/crates/acap/src/axo.rs:128-138;
microapp/crates/host/src/packages/overlay.rs:390-399):

```rust
let mut err: AxoErr = std::ptr::null_mut();
if !(lib.axo_remove_overlay)(id, &mut err) {
    let code = (lib.axo_err_get_code)(err) as u32;
    let text = (lib.axo_err_get_message)(err);      // belongs to the error, copy it
    (lib.axo_err_clear)(&mut err);                  // frees it; takes the address of the pointer
}
```

A failing call can leave `err` null; the wrapper then reports code 0 and "The library gave no
reason".

Start and stop:

- `axo_start(null, &mut err)` once per process, right after opening
  (interstream/crates/acap/src/axo.rs:116-126). The library stays started for the life of the
  process.
- `axo_stop(null)` is only called by I, from its signal thread, so overlays leave the picture
  before the process ends (interstream/crates/acap/src/axo.rs:225-228,
  interstream/crates/acap/src/main.rs:130-133). V and M never call it: "the device removes what is
  left of a client when its process ends" (microapp/crates/host/src/packages/overlay.rs:371-372).

Creating an overlay, V and I (interstream/crates/acap/src/axo.rs:164-207):

1. `detailed = axo_suggest_detailed_format(FORMAT_ARGB32, flags, &mut err)`; null is failure.
2. Read `axo_detailed_format_get_drm_fourcc(detailed)` and `..._get_drm_modifier(detailed, 0)`.
3. `axo_detailed_format_get_aligned_size(detailed, width, height, &mut full_w, &mut full_h)`. For
   GPU drawing round both up to a multiple of 16: "The GPU driver may want more than the overlay
   system: 16 x 16 is taken to be enough (Axis example)".
4. `props = axo_props_new()`, then `set_detailed_format(props, detailed)`,
   `set_size(props, full_w, full_h)`, `set_position_reference(props, "channel")`,
   `set_anchor_point(props, ax, ay)`, optionally `set_z_priority(props, z)`,
   `set_position(props, x * 2.0 - 1.0, y * 2.0 - 1.0)`, `set_nbr_of_buffers(props, n)`, and for
   GPU-only buffers `set_manual_dma_sync(props, true)`.
5. `matching = axo_match_new()`, then `axo_match_stream_id(matching, id)` or
   `axo_match_camera(matching, "1")`.
6. `id = axo_create_overlay(props, matching, &mut err)`.
7. Free all three inputs whatever the result: `axo_props_free(props)`, `axo_match_free(matching)`,
   `axo_detailed_format_free(detailed)`. The library does not take them over.
8. `id < 0` is failure.

M's shorter form: `axo_props_set_format(props, AXO_FORMAT_ARGB32)` and no detailed format, no
aligned size, default buffer count (microapp/crates/host/src/packages/overlay.rs:482-496).

Position reference: with `"channel"`, -1 is the left or top edge of the picture and +1 the right
or bottom edge; anchor point (0, 0) is the overlay's own top left corner
(interstream/crates/acap/src/axo.rs:182; microapp/crates/host/src/packages/overlay.rs:406-409).
The reference can only be set at creation: the library refuses it later with "reference can be
set only when overlay is created", so `axo_adjust_overlay` gets props with only the position set
(microapp/crates/host/src/packages/overlay.rs:401-411; interstream/crates/acap/src/axo.rs:211-223).

Buffers:

- `axo_get_buffer(id, null, &mut err)` returns a buffer or null. "Blocks until the device has
  one, or gives ERR_WAIT" (interstream/crates/acap/src/axo.rs:240-250). On `ERR_WAIT` M retries
  in steps for a bounded time (microapp/crates/host/src/packages/overlay.rs:500-521).
- "A buffer that was handed out is always submitted, there is no other way to give it back"
  (interstream/crates/acap/src/axo.rs:252). M submits even when drawing failed
  (microapp/crates/host/src/packages/overlay.rs:577-582).
- `axo_buffer_get_data(buffer, &mut err)` gives CPU-visible memory, null on failure. Size comes
  from `axo_buffer_get_byte_size`, `_get_width`, `_get_height`. "The buffer can be larger than the
  overlay that was asked for (alignment of the hardware)"; M uses `row = width * 4` as the row
  length and checks `row * height <= size` before writing
  (microapp/crates/host/src/packages/overlay.rs:558-568). The pointer is valid until submit; no
  project keeps it longer.
- `axo_buffer_get_dma_buf_fd(buffer)` gives the file descriptor for EGL import (section 12). No
  project closes this fd; ownership is not stated in the sources.

### 6.3 Threading

- No callbacks, no main loop (microapp/crates/host/src/packages/overlay.rs:5).
- V and I: `unsafe impl Send + Sync for Axo` with the comment "The library holds no thread-bound
  state that we know of; one render thread uses it at a time"
  (interstream/crates/acap/src/axo.rs:111-113). I keeps the rule that the render thread is the
  only caller of axoverlay (interstream/crates/acap/src/render.rs:1), apart from `axo_stop` after
  that thread was joined (interstream/crates/acap/src/main.rs:127-132).
- M: every call goes through one mutex around both libraries; only `Send` is declared
  (microapp/crates/host/src/packages/overlay.rs:310-311, 382-383).
- Thread safety of the library itself is an assumption in both, not a quote from the header.

## 7. libvdostream.so.1 (VDO)

Headers named: "vdo-stream.h, vdo-channel.h, vdo-map.h and vdo-types.h of ACAP Native SDK
12.11.0" (video_acap/src/vdo.rs:2); "vdo-channel.h, vdo-stream.h, vdo-buffer.h, vdo-frame.h,
vdo-map.h, vdo-types.h and vdo-error.h, ACAP Native SDK 12.5.0"
(microapp/crates/host/src/packages/vdo.rs:2-3). Opened together with libglib and libgobject
(video_acap/src/vdo.rs:82; microapp/crates/host/src/packages/vdo.rs:528-531).

Channels, streams, maps, buffers and frames are opaque GObjects: `type Object = *mut c_void;`
(microapp/crates/host/src/packages/vdo.rs:469-470).

Symbols. V/I = video_acap/src/vdo.rs:34-44 (I's copy is the same file plus one line,
interstream/crates/acap/src/vdo.rs:35-45). M = microapp/crates/host/src/packages/vdo.rs:475-516.

| Symbol | Rust signature | Who |
| --- | --- | --- |
| `vdo_channel_get` | `fn(c_uint, Errors) -> Object` | V/I M |
| `vdo_channel_get_all` | `fn(Errors) -> *mut GList` | M |
| `vdo_channel_get_id` | `fn(Object) -> c_uint` | M |
| `vdo_channel_get_info` | `fn(Object, Errors) -> Object` (a map) | M |
| `vdo_channel_get_settings` | `fn(Object, Errors) -> Object` (a map) | M |
| `vdo_channel_get_resolutions` | `fn(Object /*channel*/, Object /*filter map or null*/, Errors) -> *mut ResolutionSet` | V/I M |
| `vdo_map_new` | `fn() -> Object` | M |
| `vdo_map_set_uint32` | `fn(Object, *const c_char, u32)` | M |
| `vdo_map_set_double` | `fn(Object, *const c_char, f64)` | M |
| `vdo_map_set_boolean` | `fn(Object, *const c_char, c_int)` | M |
| `vdo_map_set_string` | `fn(Object, *const c_char, *const c_char)` | M |
| `vdo_map_get_uint32` | `fn(Object, *const c_char, u32 /*default*/) -> u32` | V/I M |
| `vdo_map_get_double` | `fn(Object, *const c_char, f64 /*default*/) -> f64` | M |
| `vdo_map_get_boolean` | `fn(Object, *const c_char, c_int /*default*/) -> c_int` | M |
| `vdo_map_get_string` | `fn(Object, *const c_char, *mut usize /*length, may be null*/, *const c_char /*default*/) -> *const c_char` | M |
| `vdo_stream_get_all` | `fn(Errors) -> *mut GList` | V/I |
| `vdo_stream_get_id` | `fn(Object) -> c_uint` | V/I |
| `vdo_stream_new` | `fn(Object /*settings map*/, *const c_void /*VdoBufferFinalizer, null*/, Errors) -> Object` | M |
| `vdo_stream_get_info` | `fn(Object, Errors) -> Object` (a map) | V/I M |
| `vdo_stream_get_settings` | `fn(Object, Errors) -> Object` (a map) | V/I |
| `vdo_stream_get_fd` | `fn(Object, Errors) -> c_int` | M |
| `vdo_stream_start` | `fn(Object, Errors) -> c_int` (0 is failure) | M |
| `vdo_stream_stop` | `fn(Object)` | M |
| `vdo_stream_get_buffer` | `fn(Object, Errors) -> Object` | M |
| `vdo_stream_buffer_unref` | `fn(Object /*stream*/, *mut Object /*buffer*/, Errors) -> c_int` | M |
| `vdo_buffer_get_data` | `fn(Object) -> *mut c_void` | M |
| `vdo_buffer_get_frame` | `fn(Object) -> Object` | M |
| `vdo_frame_get_frame_type` | `fn(Object) -> c_int` | M |
| `vdo_frame_get_sequence_nbr` | `fn(Object) -> c_uint` | M |
| `vdo_frame_get_custom_timestamp` | `fn(Object) -> i64` | M |
| `vdo_frame_get_size` | `fn(Object) -> usize` | M |

Counts: V/I 7, M 28 VDO symbols (the inventory said 29).

Constants (microapp/crates/host/src/packages/vdo.rs:76-81):

| Name | Value |
| --- | --- |
| `VDO_FORMAT_JPEG` | 2 |
| `VDO_FORMAT_YUV` | 3 |
| `VDO_FRAME_TYPE_JPEG` | 16 |
| `VDO_FRAME_TYPE_YUV` | 17 |
| `VDO_BUFFER_STRATEGY_INFINITE` | 4 |
| `VDO_ERROR_NO_DATA` | 13 (GError code) |

No other format numbers (H.264, H.265) appear in any project.

Layout of `VdoResolutionSet`: "a gsize count, then that many pairs of guint32 (width, height)"
(microapp/crates/host/src/packages/vdo.rs:793).

```rust
// video_acap/src/vdo.rs:27-32
#[repr(C)]
pub struct ResolutionSet { count: usize, resolutions: [[u32; 2]; 0] }
// read: std::slice::from_raw_parts((*set).resolutions.as_ptr(), (*set).count)   (:156)
```

M reads the same memory without a struct: count at offset 0, pairs at
`size_of::<usize>()`, with `read_unaligned`, and caps the count at 100
(microapp/crates/host/src/packages/vdo.rs:62, 794-796). The set is freed with `g_free`, not
`g_object_unref` (video_acap/src/vdo.rs:158; microapp/crates/host/src/packages/vdo.rs:482, 797-799).

Map keys seen in use (strings passed to the map functions):

| Map | Key | Type | Where |
| --- | --- | --- | --- |
| stream info, stream settings | `width`, `height` | uint32 | video_acap/src/vdo.rs:122-123 |
| stream settings | `channel`, fallback `input` | uint32 | video_acap/src/vdo.rs:124 |
| stream info | `pitch` | uint32 | microapp/crates/host/src/packages/vdo.rs:911 |
| channel info | `rotation` (uint32), `type` ("input" or "view") | | microapp/crates/host/src/packages/vdo.rs:824-827, 844 |
| channel settings (view area only) | `enabled` (boolean), `name` (string), `framerate` (double) | | microapp/crates/host/src/packages/vdo.rs:824-841 |
| new stream settings | `format` (uint32), `channel`, `width`, `height` (uint32), `subformat` (string, "Y800" or "NV12"), `framerate` (double), `buffer.strategy` (uint32), `socket.blocking` (boolean) | | microapp/crates/host/src/packages/vdo.rs:668, 858-863, 898-904 |
| resolution filter | `format` (uint32) | | microapp/crates/host/src/packages/vdo.rs:783-784 |

The channel map contents are "Seen on a P3265-V, AXIS OS 12.11"
(microapp/crates/host/src/packages/vdo.rs:824).

### 7.1 Ownership

- "A function that returns one hands over a reference that is released with g_object_unref (a
  buffer of a stream with vdo_stream_buffer_unref)" (microapp/crates/host/src/packages/vdo.rs:6-8).
- `vdo_stream_get_all` and `vdo_channel_get_all` return a GList whose items are each the caller's
  to unref; then `g_list_free` (video_acap/src/vdo.rs:128-137;
  microapp/crates/host/src/packages/vdo.rs:816-850).
- Info and settings maps: unref each (video_acap/src/vdo.rs:128-132).
- `vdo_map_get_string` returns text that belongs to the map; copy it, do not free
  (microapp/crates/host/src/packages/vdo.rs:493, 836-840).
- `vdo_map_set_*` copy what they are given during the call (the code passes temporaries,
  microapp/crates/host/src/packages/vdo.rs:591-602).
- A buffer goes back with `vdo_stream_buffer_unref(stream, &mut buffer, &mut error)`; note the
  second argument is the address of the buffer pointer
  (microapp/crates/host/src/packages/vdo.rs:654-662). The data pointer of
  `vdo_buffer_get_data` and the frame of `vdo_buffer_get_frame` are valid while the buffer is
  held; copy before releasing (microapp/crates/host/src/packages/vdo.rs:748, 870-871).
- A stream: `vdo_stream_stop(stream)` then `g_object_unref(stream)`
  (microapp/crates/host/src/packages/vdo.rs:767-773).
- `vdo_channel_get(n)` "also gives an object for a number that no channel has; such a channel
  offers no sizes" (microapp/crates/host/src/packages/vdo.rs:886-887). Do not treat a non-null
  result as proof the channel exists.

### 7.2 Non-blocking frame access

- Set `socket.blocking = false` in the settings before `vdo_stream_new`. Then
  `vdo_stream_get_buffer` returns null with GError code 13 (`VDO_ERROR_NO_DATA`) instead of
  waiting (microapp/crates/host/src/packages/vdo.rs:9-11, 668, 700-711).
- Take `vdo_stream_get_fd(stream, &mut err)` after `vdo_stream_new` and before
  `vdo_stream_start`; an error there is dropped and the fd treated as -1
  (microapp/crates/host/src/packages/vdo.rs:675-685).
- Wait with `poll(&mut PollFd { fd, events: POLLIN, revents: 0 }, 1, 100)`. Readable does not
  mean a whole picture is there: on "no data" sleep 5 ms and poll again
  (microapp/crates/host/src/packages/vdo.rs:720-726).
- `vdo_frame_get_custom_timestamp`: "The default custom timestamp is the time of day in
  microseconds (vdo-frame.h)" (microapp/crates/host/src/packages/vdo.rs:758-760).

More on capture behaviour is in `video.md`.

### 7.3 Threading

- No callbacks, no main loop needed (microapp/crates/host/src/packages/vdo.rs:11).
- V/I: `unsafe impl Send + Sync for Vdo`, "Every call is a request to the video system of its
  own; the library keeps no state per thread" (video_acap/src/vdo.rs:76-78).
- M: `unsafe impl Send for Stream`, "The stream is used by one thread at a time: the run's, or
  the watcher that closes it (behind the mutex of `Session`)"
  (microapp/crates/host/src/packages/vdo.rs:644-646).

## 8. libaxevent.so.1 (axevent)

Headers named: "ax_event_handler.h, ax_event_key_value_set.h and ax_event.h of ACAP Native SDK
12.11.0" (interstream/crates/acap/src/events.rs:2); "ax_event.h, ax_event_handler.h,
ax_event_key_value_set.h, ax_event_types.h, ACAP Native SDK 12.5.0"
(microapp/crates/host/src/packages/event.rs:2-3). Needs the GLib main loop thread (section 3.3).

Types (microapp/crates/host/src/packages/event.rs:188-195):

```rust
type Set = *mut c_void;       // AXEventKeyValueSet
type AxEvent = *mut c_void;   // AXEvent
type Error = *mut *mut GError;
type Get<T> = unsafe extern "C" fn(*const c_void, *const c_char, *const c_char, *mut T, Error) -> c_int;
type Mark = unsafe extern "C" fn(Set, *const c_char, *const c_char, Error) -> c_int;
type OnEvent = unsafe extern "C" fn(c_uint, AxEvent, *mut c_void);
type OnDeclared = unsafe extern "C" fn(c_uint, *mut c_void);
type OnUnsubscribed = unsafe extern "C" fn(c_uint, *mut c_void, *mut GError);
```

`AXEventValueType` (microapp/crates/host/src/packages/event.rs:197-201;
interstream/crates/acap/src/events.rs:26-29): `INT = 0`, `BOOL = 1`, `DOUBLE = 2`, `STRING = 3`.
A further type for XML elements exists and is skipped ("An element item (XML) has no script
form", microapp/crates/host/src/packages/event.rs:418-419); its number is not in the sources.

Symbols. I = interstream/crates/acap/src/events.rs:31-46 (12). M =
microapp/crates/host/src/packages/event.rs:205-226, 306-327 (18 axevent symbols plus 2 of GLib; the
inventory said 19).

| Symbol | Rust signature | Who |
| --- | --- | --- |
| `ax_event_handler_new` | `fn() -> *mut c_void` | I M |
| `ax_event_key_value_set_new` | `fn() -> Set` | I M |
| `ax_event_key_value_set_free` | `fn(Set)` | I M |
| `ax_event_key_value_set_add_key_value` | `fn(Set, *const c_char /*key*/, *const c_char /*namespace or null*/, *const c_void /*value*/, c_int /*type*/, Error) -> c_int` | I M |
| `ax_event_key_value_set_mark_as_source` | `fn(Set, *const c_char /*key*/, *const c_char /*namespace*/, Error) -> c_int` | I |
| `ax_event_key_value_set_mark_as_data` | same shape | I M |
| `ax_event_key_value_set_add_nice_names` | `fn(Set, *const c_char /*key*/, *const c_char /*namespace*/, *const c_char /*key nice name*/, *const c_char /*value nice name*/, Error) -> c_int` | I |
| `ax_event_key_value_set_get_value_type` | `Get<c_int>` | M |
| `ax_event_key_value_set_get_integer` | `Get<c_int>` | M |
| `ax_event_key_value_set_get_boolean` | `Get<c_int>` | M |
| `ax_event_key_value_set_get_double` | `Get<f64>` | M |
| `ax_event_key_value_set_get_string` | `Get<*mut c_char>` | M |
| `ax_event_new2` | `fn(Set, *mut c_void /*GDateTime or null*/) -> AxEvent` | I M |
| `ax_event_free` | `fn(AxEvent)` | I M |
| `ax_event_get_key_value_set` | `fn(AxEvent) -> *const c_void` | M |
| `ax_event_get_time_stamp2` | `fn(AxEvent) -> *mut c_void` (a GDateTime) | M |
| `ax_event_handler_declare` | `fn(*mut c_void /*handler*/, Set, c_int /*stateless*/, *mut c_uint /*declaration out*/, Option<OnDeclared>, *mut c_void /*user data*/, Error) -> c_int` | I M |
| `ax_event_handler_undeclare` | `fn(*mut c_void, c_uint, Error) -> c_int` | I M |
| `ax_event_handler_send_event` | `fn(*mut c_void, c_uint /*declaration*/, AxEvent, Error) -> c_int` | I M |
| `ax_event_handler_subscribe` | `fn(*mut c_void, Set, *mut c_uint /*subscription out*/, OnEvent, *mut c_void /*user data*/, Error) -> c_int` | M |
| `ax_event_handler_unsubscribe_and_notify` | `fn(*mut c_void, c_uint, Option<OnUnsubscribed>, *mut c_void, Error) -> c_int` | M |

All `c_int` returns are gboolean: 0 is failure, then take the GError.

### 8.1 Calling conventions

Adding a value (microapp/crates/host/src/packages/event.rs:350-378):

- "The library copies the value during the call. Text is passed as the string itself, every
  other type as a pointer to the value; no value at all is a null pointer."
- STRING: pass the `char*` itself as the `void*`.
- INT and BOOL: pass a pointer to a `c_int`. DOUBLE: pass a pointer to an `f64`.
- Null value with type STRING: the key is present without a value. In a subscription filter that
  is the wildcard (microapp/crates/host/src/packages/event.rs:353).
- Namespace: a separate argument, null for none. M writes keys as `"tnsaxis:topic1"` and splits at
  the first colon (microapp/crates/host/src/packages/event.rs:164-170); I passes
  `Some(c"tnsaxis")` for topic keys and null for the others
  (interstream/crates/acap/src/events.rs:108, 123, 139-142).

Marking and names (interstream/crates/acap/src/events.rs:155-166): `mark_as_source` and
`mark_as_data` take key and namespace. `add_nice_names` takes key, namespace, a key nice name and
a value nice name; either name may be null; I passes a null error pointer because "a failure here
is no failure of the declaration" (interstream/crates/acap/src/events.rs:118-119).

Declare (interstream/crates/acap/src/events.rs:167-172;
microapp/crates/host/src/packages/event.rs:486-496):

- Third argument: 1 for a stateless event, 0 for a stateful one.
- The library's declaration handle comes back through the `*mut c_uint`.
- The callback `OnDeclared(declaration, user_data)` arrives later on the GLib thread. An event
  sent before it is lost (interstream/crates/acap/src/events.rs:199;
  microapp/crates/host/src/packages/event.rs:103). I waits up to 3 s in 10 ms steps before a send
  (interstream/crates/acap/src/events.rs:200-206); M waits up to 5 s in 5 ms steps inside
  `declare` (microapp/crates/host/src/packages/event.rs:25-26, 104-112).
- The set can be freed right after the declare call (interstream/crates/acap/src/events.rs:171).

Send (interstream/crates/acap/src/events.rs:207-220;
microapp/crates/host/src/packages/event.rs:523-535):

- `event = ax_event_new2(set, null)`: "No time stamp: the library sets the current time. The
  event has its own copy of the set." So free the set as usual.
- `ax_event_handler_send_event(handler, declaration, event, &mut e)`, then always
  `ax_event_free(event)`.

Subscribe (microapp/crates/host/src/packages/event.rs:539-560):

- Put the subscription in your own table before calling the library: "the first event can come
  during the call".
- The filter set can be freed after the call (it is an `Owned` that drops at the end of the
  function).
- The library does not say when the subscription is active: "measured on AXIS OS 12: 7 to 12
  ms". M sleeps a fixed 100 ms after subscribing
  (microapp/crates/host/src/packages/event.rs:23-24, 555-558).

The event callback (microapp/crates/host/src/packages/event.rs:436-453, 385-427):

- Runs on the GLib thread. `user_data` is the subscription's number.
- "The receiver of the callback frees the event": call `ax_event_free(event)` at the end, on
  every path.
- `ax_event_get_key_value_set(event)` belongs to the event; do not free it.
- Reading a key: first `get_value_type(set, key, namespace, &mut kind, &mut e)`; 0 means the
  event has no such key (free the error if set). Then the typed getter with a null error pointer.
- `get_string` returns "a copy that is ours to free": `g_free` after copying.
- `ax_event_get_time_stamp2(event)` returns a GDateTime that "belongs to the event (ax_event_free
  releases it)". Milliseconds since 1970:
  `g_date_time_to_unix(stamp) * 1000 + g_date_time_get_microsecond(stamp) / 1000`. A null stamp
  falls back to the system clock.

Unsubscribe (microapp/crates/host/src/packages/event.rs:578-589):

- Use `ax_event_handler_unsubscribe_and_notify(handler, subscription, Some(on_unsubscribed),
  null, &mut e)`. "Not ax_event_handler_unsubscribe: it blocks on the main loop, which another
  thread runs."
- The `OnUnsubscribed` callback gets a `*mut GError` that is the callback's to free
  (microapp/crates/host/src/packages/event.rs:463-468).
- Remove the subscription from your own table first, so a late event callback finds nothing.

Undeclare: `ax_event_handler_undeclare(handler, declaration, &mut e)`
(interstream/crates/acap/src/events.rs:181; microapp/crates/host/src/packages/event.rs:509).

Handler lifetime: one `ax_event_handler_new()` per process, never freed ("The handler lives as
long as the host", microapp/crates/host/src/packages/event.rs:338). No project binds
`ax_event_handler_free`.

### 8.2 Threading

- `unsafe impl Send + Sync for Native` with: "ax_event_handler.h: 'The functions in this module
  are thread safe.' Key/value sets are not, and each one is made, used and freed inside one call
  on one thread." (microapp/crates/host/src/packages/event.rs:232-235)
- I gives the handler a thread of its own, named "events", that reads an `mpsc` channel, so "the
  render thread never waits for the event system"
  (interstream/crates/acap/src/events.rs:10, 238-241).
- Callbacks arrive on the "glib" thread and only touch a mutex-guarded table plus a condvar
  (microapp/crates/host/src/packages/event.rs:437-449).

Behaviour, topics and listing of events are in `events.md`.

## 9. libaxparameter.so.1 (axparameter)

Only M. "Signatures are from ax_parameter.h, ACAP Native SDK 12.5.0"
(microapp/crates/host/src/packages/param.rs:2).

| Symbol | Rust signature | Where |
| --- | --- | --- |
| `ax_parameter_new` | `fn(*const c_char /*app name*/, *mut *mut GError) -> AxHandle` | param.rs:75 |
| `ax_parameter_free` | `fn(AxHandle)` | param.rs:60, 78 |
| `ax_parameter_get` | `fn(AxHandle, *const c_char /*name*/, *mut *mut c_char /*value out*/, *mut *mut GError) -> c_int` | param.rs:61, 79 |
| `ax_parameter_set` | `fn(AxHandle, *const c_char /*name*/, *const c_char /*value*/, c_int /*do_sync*/, *mut *mut GError) -> c_int` | param.rs:62, 80 |

`AxHandle = *mut c_void` (param.rs:54). Paths are microapp/crates/host/src/packages/param.rs.

- `ax_parameter_new(app_name, &mut error)`: null is failure. The app name is the manifest's
  `appName` (`crate::APP_NAME`, param.rs:30).
- `get`: the value comes back through the out pointer and is the caller's: copy, then `g_free`
  (param.rs:119-124).
- `set(.., 1, ..)`: "do_sync = TRUE: the device applies the value before the call returns"
  (param.rs:133-134).
- 0 return is failure with a GError.
- One handle for the life of the process, every call behind a mutex: `unsafe impl Send for
  Native` with "One handle for the host's lifetime; every call goes through the mutex in
  `Locked`" (param.rs:66-67, 102-103). Freed in `Drop` (param.rs:94-100).
- No callback functions are bound, so the main loop is not started by this package.

Parameter naming and manifest side: `storage-and-params.md`, `manifest.md`.

## 10. libaxstorage.so.1 (axstorage)

V: "Signatures from ax_storage.h of ACAP Native SDK 12.11.0. The app needs the group 'storage'
in its manifest." (video_acap/src/card.rs:1-2). M: "ax_storage.h, ACAP Native SDK 12.5.0"
(microapp/crates/host/src/packages/storage.rs:2).

The same six symbols in both (video_acap/src/card.rs:29-42;
microapp/crates/host/src/packages/storage.rs:355-358, 389-394, 426-431):

| Symbol | Rust signature |
| --- | --- |
| `ax_storage_list` | `fn(*mut *mut GError) -> *mut GList` (items are `char*` storage ids) |
| `ax_storage_subscribe` | `fn(*mut c_char /*storage id*/, SubscriptionCallback, *mut c_void, *mut *mut GError) -> c_uint` (0 is failure) |
| `ax_storage_setup_async` | `fn(*mut c_char /*storage id*/, SetupCallback, *mut c_void, *mut *mut GError) -> c_int` (0 is failure) |
| `ax_storage_release_async` | `fn(AxStorage, ReleaseCallback, *mut c_void, *mut *mut GError) -> c_int` (0 is failure) |
| `ax_storage_get_path` | `fn(AxStorage, *mut *mut GError) -> *mut c_char` |
| `ax_storage_get_status` | `fn(*mut c_char /*storage id*/, c_uint /*AXStorageStatusEventId*/, *mut *mut GError) -> c_int` |

```rust
type AxStorage = *mut c_void;   // opaque
type SubscriptionCallback = unsafe extern "C" fn(*mut c_char /*storage id*/, *mut c_void, *mut GError);
type SetupCallback        = unsafe extern "C" fn(AxStorage, *mut c_void, *mut GError);
type ReleaseCallback      = unsafe extern "C" fn(*mut c_void, *mut GError);
```

`AXStorageStatusEventId` (microapp/crates/host/src/packages/storage.rs:362-366;
video_acap/src/card.rs:54-57): `AVAILABLE = 0`, `EXITING = 1`, `WRITABLE = 2`, `FULL = 3`.

Storage id of the SD card: `"SD_DISK"` (video_acap/src/card.rs:59-60). M's stand-in also names a
`"NetworkShare"` (microapp/crates/host/src/packages/storage.rs:730-731); that id on a real camera
is not verified here.

Ownership:

- `ax_storage_list`: each id string is the caller's (`g_free`), then `g_list_free`
  (video_acap/src/card.rs:106-122; microapp/crates/host/src/packages/storage.rs:468-487).
- The id passed to `subscribe`, `setup_async` and `get_status` is kept alive for the life of the
  process, "because the header does not say whether the library copies the ids it is given". M
  keeps a `CString` in a table whose entries are never removed; V keeps the library's own string
  and never frees it (microapp/crates/host/src/packages/storage.rs:378-381, 503-504;
  video_acap/src/card.rs:78-79, 106).
- `ax_storage_get_path(storage, &mut e)`: the string is the caller's, `g_free` after copying
  (video_acap/src/card.rs:223-228; microapp/crates/host/src/packages/storage.rs:655, 662).
- The GError given to each callback is the callback's to free
  (microapp/crates/host/src/packages/storage.rs:622-623, 640-641, 677).
- In the subscription callback the id "is the library's": copy it, do not free
  (microapp/crates/host/src/packages/storage.rs:622-633).
- In the setup callback "either the storage or the error is set"
  (microapp/crates/host/src/packages/storage.rs:640-641). The `AxStorage` pointer is kept (as a
  `usize`) until `ax_storage_release_async`.
- `ax_storage_get_status` returns a flag; failure is seen only from the error pointer
  (microapp/crates/host/src/packages/storage.rs:521-528).

Threading:

- Callbacks arrive on the GLib main loop thread. M makes every call into axstorage on that
  thread as an idle job (section 3.4): "Every call into axstorage runs on the GLib main loop
  thread (as an idle job), the thread on which the library also delivers its callbacks"
  (microapp/crates/host/src/packages/storage.rs:8-10, 465-466). Whether calls from another thread
  fail is not recorded; the sources only show that the same-thread form works.
- V achieves the same by doing list, subscribe and the first status check on the thread that then
  runs the loop (video_acap/src/card.rs:101-138, 162).
- No `unsafe impl Send/Sync` in either: all native pointers are stored as `usize` or `CString`.
- "Exiting" means the storage is about to go away: release it at once with
  `ax_storage_release_async` (microapp/crates/host/src/packages/storage.rs:634-637;
  video_acap/src/card.rs:166-187). A storage can start exiting while its setup is under way, so
  check again in the setup callback (video_acap/src/card.rs:245-246;
  microapp/crates/host/src/packages/storage.rs:663-672).

File work, limits and the lifetime model are in `storage-and-params.md`.

## 11. libcairo.so.2

I: "Signatures from cairo/cairo.h of ACAP Native SDK 12.11.0"
(interstream/crates/acap/src/sprites.rs:2). M: SDK 12.5.0
(microapp/crates/host/src/packages/overlay.rs:2-3).

Symbols. I = interstream/crates/acap/src/sprites.rs:46-76 (27). M =
microapp/crates/host/src/packages/overlay.rs:278-303, 317-342 (23).

| Symbol | Rust signature | Who |
| --- | --- | --- |
| `cairo_image_surface_create` | `fn(c_int /*format*/, c_int /*width*/, c_int /*height*/) -> Ptr` | I M |
| `cairo_image_surface_get_data` | `fn(Ptr) -> *mut u8` | I M |
| `cairo_image_surface_get_stride` | `fn(Ptr) -> c_int` | I M |
| `cairo_surface_flush` | `fn(Ptr)` | I M |
| `cairo_surface_status` | `fn(Ptr) -> c_int` | I M |
| `cairo_surface_destroy` | `fn(Ptr)` | I M |
| `cairo_create` | `fn(Ptr /*surface*/) -> Ptr` | I M |
| `cairo_destroy` | `fn(Ptr)` | I M |
| `cairo_status` | `fn(Ptr) -> c_int` | I M |
| `cairo_status_to_string` | `fn(c_int) -> *const c_char` | M |
| `cairo_set_operator` | `fn(Ptr, c_int)` | I M |
| `cairo_set_source_rgba` | `fn(Ptr, f64, f64, f64, f64)` | I M |
| `cairo_paint` | `fn(Ptr)` | I M |
| `cairo_set_line_width` | `fn(Ptr, f64)` | I M |
| `cairo_set_line_join` | `fn(Ptr, c_int)` | I |
| `cairo_new_sub_path` | `fn(Ptr)` | I |
| `cairo_move_to` | `fn(Ptr, f64, f64)` | I M |
| `cairo_line_to` | `fn(Ptr, f64, f64)` | I M |
| `cairo_arc` | `fn(Ptr, f64, f64, f64, f64, f64)` | I |
| `cairo_rectangle` | `fn(Ptr, f64, f64, f64, f64)` | M |
| `cairo_close_path` | `fn(Ptr)` | I |
| `cairo_stroke` | `fn(Ptr)` | I M |
| `cairo_stroke_preserve` | `fn(Ptr)` | I |
| `cairo_fill` | `fn(Ptr)` | I M |
| `cairo_select_font_face` | `fn(Ptr, *const c_char /*family*/, c_int /*slant*/, c_int /*weight*/)` | I M |
| `cairo_set_font_size` | `fn(Ptr, f64)` | I M |
| `cairo_font_extents` | `fn(Ptr, *mut FontExtents)` | I M |
| `cairo_text_extents` | `fn(Ptr, *const c_char, *mut TextExtents)` | I |
| `cairo_show_text` | `fn(Ptr, *const c_char)` | I M |

Constants (interstream/crates/acap/src/sprites.rs:16-21;
microapp/crates/host/src/packages/overlay.rs:233-237): `CAIRO_FORMAT_ARGB32 = 0`,
`CAIRO_OPERATOR_SOURCE = 1`, `CAIRO_OPERATOR_OVER = 2`, `CAIRO_FONT_SLANT_NORMAL = 0`,
`CAIRO_FONT_WEIGHT_NORMAL = 0`, `CAIRO_FONT_WEIGHT_BOLD = 1`, `CAIRO_LINE_JOIN_ROUND = 1`. Status 0
is success.

Layouts (interstream/crates/acap/src/sprites.rs:23-44;
microapp/crates/host/src/packages/overlay.rs:239-248):

```rust
#[repr(C)] #[derive(Default)]
pub struct FontExtents { ascent: f64, descent: f64, height: f64, max_x_advance: f64, max_y_advance: f64 }
#[repr(C)] #[derive(Default)]
pub struct TextExtents { x_bearing: f64, y_bearing: f64, width: f64, height: f64, x_advance: f64, y_advance: f64 }
```

The pattern both projects use (interstream/crates/acap/src/sprites.rs:115-144;
microapp/crates/host/src/packages/overlay.rs:418-474):

1. `surface = cairo_image_surface_create(0, w, h)`, `cr = cairo_create(surface)`.
2. Clear to transparent: operator SOURCE, `set_source_rgba(cr, 0, 0, 0, 0)`, `paint`, then
   operator OVER.
3. Draw.
4. `status = cairo_status(cr)`, `cairo_destroy(cr)`; if 0 then `cairo_surface_status(surface)`.
   Creation calls are not null-checked; a failed surface shows up as a non-zero status here.
5. On success `cairo_surface_flush(surface)`, then read `get_data` and `get_stride` and copy row
   by row: source row `y` starts at `data + y * stride`, and stride can be larger than
   `width * 4`.
6. `cairo_surface_destroy(surface)`.

Details:

- An ARGB32 pixel is one native-endian 32-bit word with alpha in the highest byte; I stores
  sprites as `Vec<u32>` (interstream/crates/acap/src/sprites.rs:78-83). Whether cairo's
  premultiplied alpha matches what axoverlay expects is discussed in `overlay.md`.
- `cairo_show_text` and `cairo_text_extents` take UTF-8 C strings. The baseline is the y of
  `move_to`; M adds `extents.ascent` to place text by its top left corner
  (microapp/crates/host/src/packages/overlay.rs:431-435).
- The string of `cairo_status_to_string` "belongs to cairo and is never freed"
  (microapp/crates/host/src/packages/overlay.rs:468-469).
- Font family names used: `"sans-serif"` (microapp/crates/host/src/packages/overlay.rs:425).
  This is cairo's toy text API; no pango or fontconfig symbol is bound.
- Overlay buffers are device memory: "draw in ordinary memory first, then copy the rows"
  (microapp/crates/host/src/packages/overlay.rs:569). No project creates a cairo surface directly
  on an axoverlay buffer.

Threading: I declares `unsafe impl Send + Sync for Painter` with "cairo keeps no state between
calls here: every sprite has a surface and a context of its own"
(interstream/crates/acap/src/sprites.rs:105-107). M serialises cairo together with axoverlay
behind one mutex (microapp/crates/host/src/packages/overlay.rs:310-311).

## 12. libEGL.so.1 and libGLESv2.so.2

Only V (video_acap/src/gl.rs). The head comment names no header or SDK version; the approach is
"the way Axis' axoverlay2-skia example does it" (video_acap/src/gl.rs:1-5). The manifest needs the
linux group `gpu` (see `manifest.md`).

EGL symbols (video_acap/src/gl.rs:15-30), 12:

| Symbol | Rust signature |
| --- | --- |
| `eglGetDisplay` | `fn(Ptr) -> Ptr` |
| `eglInitialize` | `fn(Ptr, *mut c_int, *mut c_int) -> c_uint` |
| `eglBindAPI` | `fn(c_uint) -> c_uint` |
| `eglChooseConfig` | `fn(Ptr, *const c_int, *mut Ptr, c_int, *mut c_int) -> c_uint` |
| `eglCreateContext` | `fn(Ptr, Ptr, Ptr, *const c_int) -> Ptr` |
| `eglCreatePbufferSurface` | `fn(Ptr, Ptr, *const c_int) -> Ptr` |
| `eglMakeCurrent` | `fn(Ptr, Ptr, Ptr, Ptr) -> c_uint` |
| `eglDestroyContext` | `fn(Ptr, Ptr) -> c_uint` |
| `eglDestroySurface` | `fn(Ptr, Ptr) -> c_uint` |
| `eglGetError` | `fn() -> c_int` |
| `eglQueryString` | `fn(Ptr, c_int) -> *const c_char` |
| `eglGetProcAddress` | `fn(*const c_char) -> Ptr` |

GLES symbols (video_acap/src/gl.rs:32-81), 46: `glGetString`, `glGetStringi`, `glGetIntegerv`,
`glGetError`, `glGenTextures`, `glBindTexture`, `glActiveTexture`, `glTexParameteri`,
`glTexImage2D`, `glTexSubImage2D`, `glPixelStorei`, `glDeleteTextures`, `glGenFramebuffers`,
`glBindFramebuffer`, `glFramebufferTexture2D`, `glCheckFramebufferStatus`, `glDeleteFramebuffers`,
`glViewport`, `glScissor`, `glEnable`, `glDisable`, `glClearColor`, `glClear`, `glCreateShader`,
`glShaderSource`, `glCompileShader`, `glGetShaderiv`, `glGetShaderInfoLog`, `glDeleteShader`,
`glCreateProgram`, `glAttachShader`, `glBindAttribLocation`, `glLinkProgram`, `glGetProgramiv`,
`glGetProgramInfoLog`, `glUseProgram`, `glGetUniformLocation`, `glUniform1f`, `glUniform1i`,
`glGenBuffers`, `glBindBuffer`, `glBufferData`, `glVertexAttribPointer`,
`glEnableVertexAttribArray`, `glDrawArrays`, `glFinish`. Type mapping used: GLenum, GLuint,
GLbitfield as `c_uint`; GLint, GLsizei as `c_int`; GLfloat as `f32`; GLboolean as `u8`;
GLsizeiptr as `isize` (see the declarations for each).

Extension functions are not in the symbol table of the library. They are fetched after the
context is current with `eglGetProcAddress` and transmuted; each may be missing
(video_acap/src/gl.rs:145-147, 210-217):

```rust
type CreateImage = unsafe extern "C" fn(Ptr /*display*/, Ptr /*context*/, c_uint /*target*/, Ptr /*buffer*/, *const c_int /*attribs*/) -> Ptr;
type DestroyImage = unsafe extern "C" fn(Ptr, Ptr) -> c_uint;
type ImageTargetTexture = unsafe extern "C" fn(c_uint, Ptr);
// names: "eglCreateImageKHR", "eglDestroyImageKHR", "glEGLImageTargetTexture2DOES"
```

EGL constants (video_acap/src/gl.rs:83-102):

| Name | Value | Name | Value |
| --- | --- | --- | --- |
| `EGL_OPENGL_ES_API` | 0x30A0 | `EGL_SURFACE_TYPE` | 0x3033 |
| `EGL_PBUFFER_BIT` | 0x0001 | `EGL_RENDERABLE_TYPE` | 0x3040 |
| `EGL_OPENGL_ES3_BIT` | 0x0040 | `EGL_NONE` | 0x3038 |
| `EGL_CONTEXT_CLIENT_VERSION` | 0x3098 | `EGL_WIDTH` | 0x3057 |
| `EGL_HEIGHT` | 0x3056 | `EGL_VENDOR` | 0x3053 |
| `EGL_VERSION` | 0x3054 | `EGL_EXTENSIONS` | 0x3055 |
| `EGL_CLIENT_APIS` | 0x308D | `EGL_LINUX_DMA_BUF_EXT` | 0x3270 |
| `EGL_LINUX_DRM_FOURCC_EXT` | 0x3271 | `EGL_DMA_BUF_PLANE0_FD_EXT` | 0x3272 |
| `EGL_DMA_BUF_PLANE0_OFFSET_EXT` | 0x3273 | `EGL_DMA_BUF_PLANE0_PITCH_EXT` | 0x3274 |
| `EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT` | 0x3443 | `EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT` | 0x3444 |

The GL constants are at video_acap/src/gl.rs:104-143.

Context without a window (video_acap/src/gl.rs:170-225):

1. `display = eglGetDisplay(null)` (the default display), `eglInitialize(display, null, null)`.
2. `eglBindAPI(EGL_OPENGL_ES_API)`.
3. `eglChooseConfig(display, [EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE,
   EGL_OPENGL_ES3_BIT, EGL_NONE], &mut config, 1, &mut count)`.
4. `eglCreateContext(display, config, null, [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE])`.
5. `eglCreatePbufferSurface(display, config, [EGL_WIDTH, 1, EGL_HEIGHT, 1, EGL_NONE])`.
6. `eglMakeCurrent(display, surface, surface, context)`.
7. Every EGL boolean is `c_uint`, 0 is failure; the reason is `eglGetError()`.

Importing an overlay buffer as a render target (video_acap/src/gl.rs:266-307):

```rust
let attribs = [
    EGL_WIDTH, width, EGL_HEIGHT, height,
    EGL_LINUX_DRM_FOURCC_EXT, format.fourcc as c_int,
    EGL_DMA_BUF_PLANE0_FD_EXT, fd,
    EGL_DMA_BUF_PLANE0_OFFSET_EXT, 0,
    EGL_DMA_BUF_PLANE0_PITCH_EXT, (width * 4) as c_int,
    EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT, (format.modifier & 0xffff_ffff) as u32 as c_int,
    EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT, (format.modifier >> 32) as u32 as c_int,
    EGL_NONE,
];
let image = create_image(display, null /*no context*/, EGL_LINUX_DMA_BUF_EXT, null, attribs.as_ptr());
```

then `glGenTextures`, `glBindTexture(TEXTURE_2D, t)`, `glEGLImageTargetTexture2DOES(TEXTURE_2D,
image)`, `glGenFramebuffers`, `glBindFramebuffer`, `glFramebufferTexture2D(FRAMEBUFFER,
COLOR_ATTACHMENT0, TEXTURE_2D, t, 0)`, and `glCheckFramebufferStatus == FRAMEBUFFER_COMPLETE`
(0x8CD5). `fd` is `axo_buffer_get_dma_buf_fd`, fourcc and modifier come from
`axo_suggest_detailed_format` (section 6), width and height are the aligned buffer size. Release
order: framebuffer, texture, `eglDestroyImageKHR(display, image)`
(video_acap/src/gl.rs:309-322).

Rules:

- "A context belongs to the thread that created it: create, use and drop a `Gl` on one thread"
  (video_acap/src/gl.rs:7). The capability probe therefore runs on a thread of its own
  (video_acap/src/bin/overlaybench/caps.rs:1-2). `Gl` has no `Send` impl.
- "The display stays initialized for the life of the process" (no `eglTerminate` is bound,
  video_acap/src/gl.rs:179).
- Drop: `eglMakeCurrent(display, null, null, null)`, `eglDestroySurface`, `eglDestroyContext`
  (video_acap/src/gl.rs:385-392).
- `glGetError` is a queue: after reading one error, drain it so the next check reports its own
  (video_acap/src/gl.rs:255-263).
- Strings from `glGetString`, `glGetStringi`, `eglQueryString` belong to the driver: copy, never
  free.

Shaders, timings and limits of the GPU path are in `overlay.md`.

## 13. libOpenCL.so.1

Only V's benchmark, to report whether OpenCL exists. File name `libOpenCL.so.1`
(video_acap/src/bin/overlaybench/caps.rs:67). A missing library is reported as
`{"available":false,"error":...}`, not as a failure. Symbols
(video_acap/src/bin/overlaybench/caps.rs:13-20):

| Symbol | Rust signature |
| --- | --- |
| `clGetPlatformIDs` | `fn(u32, *mut Ptr, *mut u32) -> i32` |
| `clGetPlatformInfo` | `fn(Ptr, u32, usize, *mut c_void, *mut usize) -> i32` |
| `clGetDeviceIDs` | `fn(Ptr, u64, u32, *mut Ptr, *mut u32) -> i32` |
| `clGetDeviceInfo` | `fn(Ptr, u32, usize, *mut c_void, *mut usize) -> i32` |

Constants (caps.rs:22-27): `CL_PLATFORM_VERSION 0x0901`, `CL_PLATFORM_NAME 0x0902`,
`CL_PLATFORM_VENDOR 0x0903`, `CL_DEVICE_NAME 0x102B`, `CL_DEVICE_VERSION 0x102F`,
`CL_DEVICE_TYPE_ALL 0xFFFF_FFFF` (a `u64` bit field). Return 0 is success. Info strings are
written into a caller buffer with the length returned through the last argument. Nothing is
computed with OpenCL in any project.

## 13a. libturbojpeg.so.0 (libjpeg-turbo)

Used by `acapkit-jpeg`. None of the three projects this reference was read from uses it; what
follows was looked up for the kit in December 2026.

- The ACAP Native SDK 12.11.0 (sysroot `aarch64`) holds `usr/include/turbojpeg.h`, `jpeglib.h`,
  `usr/lib/pkgconfig/libturbojpeg.pc` (version 3.1.3) and the cmake files, which name
  `libturbojpeg.so.0.4.0` and `libjpeg.so.62.4.0`. The library files themselves are not in the
  sysroot. Linking against it is therefore not possible, and nothing says the library is part
  of what an app may count on.
- Measured on AXIS P3265-V, AXIS OS 12.11.147: `dlopen` of `libturbojpeg.so.0` and of
  `libjpeg.so.62` succeeds from an app; `libjpeg.so.8` and `libjpeg.so` do not exist.
- The same SDK holds Axis's own JPEG library, `libaxjpeg.so.1` (`axjpeg/axenc.h`,
  `axjpeg/axdec.h`, pkg-config version 0.1.5, copyright 2026): an encoder that takes RGB, BGR,
  ARGB, YUV 4:2:0, NV12, gray and RGB565 from memory or a DMA buffer, with a crop and a
  quality, and a decoder. It opens on the same device. The kit has no crate for it; it is
  newer than libjpeg-turbo on devices, and from which AXIS OS it exists was not looked up.
- `acapkit-jpeg` uses the TurboJPEG functions that exist since libjpeg-turbo 1.4 and are still
  exported by 3.x: `tjInitCompress`, `tjInitDecompress`, `tjDestroy`, `tjCompress2`,
  `tjDecompressHeader3`, `tjDecompress2`, `tjFree`, `tjGetErrorStr`. Sizes of a file are
  `unsigned long`. `tjCompress2` with a null buffer pointer makes the memory itself; it is
  given back with `tjFree`. A handle belongs to no thread but must not be used by two at once.

## 14. Briefly: data hub client and curl (microapp only)

### libdevice-data-hub-client-c.so.0

"Signatures are from the headers in datahub/ (client.h, common.h, subscriber.h, writer.h) of
ACAP Native SDK 12.11.0; the API came with SDK 12.10. The library is opened at start (dlopen),
never linked, so the build image can stay older."
(microapp/crates/host/src/packages/datahub.rs:1-5). This is the practical gain of dlopen: M builds
with the 12.5.0 image and still binds a 12.10 library.

42 `dh_*` symbols, declared at microapp/crates/host/src/packages/datahub.rs:392-440 and looked up
at 454-495. Rules stated in the file's head (datahub.rs:7-20):

- Every object is an opaque pointer. What a `dh_*_create*` or `dh_client_get_*` call returns is
  the caller's to destroy; strings and objects read from another object belong to that object.
- A failing call puts a `DHError` into its `error` parameter, the caller's to destroy
  (`dh_error_get_message`, `dh_error_get_code`, `dh_error_destroy`).
- "Callbacks run on threads of the library, which needs no GLib main loop. A sample is valid only
  during the callback. `dh_client_destroy` blocks until running callbacks have returned, and none
  comes after it."
- "The headers do not promise thread safety, so every call on a client is made by the thread of
  the run that owns it." The connection, subscription and writer wrappers are `Send` only
  (datahub.rs:634, 787, 803).
- Callbacks get a number as user data, looked up in a registry.
- Booleans are declared as Rust `bool`. Enum values used: `DH_CONN_DISCONNECTED = 0`,
  `DH_LOG_ERROR = 2`, `DH_LOG_TARGET_CONSOLE = 0`, `DH_START_FROM_NOW = 0` (datahub.rs:384-388).
- The manifest needs `resources.deviceDataHub` with an ACL (see `manifest.md`).
- The kit binds all functions of the four headers in `acapkit-datahub` (`src/sys.rs`); what the
  device did with them is in `datahub.md`.

### libcurl.so.4

Outbound HTTP for scripts (microapp/crates/host/src/packages/http.rs:1049-1071): 15 curl symbols
(`curl_global_init`, `curl_version`, `curl_easy_init/setopt/getinfo/cleanup/strerror`,
`curl_slist_append/free_all`, `curl_multi_init/add_handle/remove_handle/perform/poll/info_read/cleanup`)
plus `socket`, `getifaddrs`, `freeifaddrs` from `libc.so.6`.

The one hard point is varargs. `curl_easy_setopt` and `curl_easy_getinfo` "are variadic in C ...
and are declared variadic here too, so Rust passes the third argument by the C rules for variable
arguments on every target. What is passed must then have exactly the C type curl reads for that
option: `long` (c_long) for LONG options, `curl_off_t` (i64) for OFF_T options, a pointer for the
rest." (microapp/crates/host/src/packages/http.rs:1010-1015)

```rust
easy_setopt:  unsafe extern "C" fn(Easy, c_int, ...) -> c_int,   // http.rs:1019
easy_getinfo: unsafe extern "C" fn(Easy, c_int, ...) -> c_int,   // http.rs:1020
```

Option numbers are "type base + number": `LONG = 0`, `POINTER = 10000`, `FUNCTION = 20000`,
`OFF_T = 30000` (http.rs:798-802); the list in use is at http.rs:803-829. `#[repr(C)]` layouts for
`CURLMsg`, `curl_sockaddr` and `ifaddrs` are at http.rs:877-905. `curl_global_init(3)` is called
once at open (http.rs:863, 1076).

This is the only variadic binding in the four projects. Everything GLib-based avoids varargs by
choosing the non-variadic function (section 5, step 2).

## 15. Summary table

| Library file | Projects | Needs GLib loop | Callbacks | SDK named |
| --- | --- | --- | --- | --- |
| `libglib-2.0.so.0` | V I M | is the loop | idle jobs | none |
| `libgobject-2.0.so.0` | V I M | no | no | none |
| `libgio-2.0.so.0` | M | no (sync call) | no | none |
| `libaxoverlay2.so.2` | V I M | no | no | 12.11.0 (V, I), 12.5.0 (M) |
| `libvdostream.so.1` | V I M | no | no | 12.11.0 (V, I), 12.5.0 (M) |
| `libaxevent.so.1` | I M | yes | on the glib thread | 12.11.0 (I), 12.5.0 (M) |
| `libaxparameter.so.1` | M | no, as used | none bound | 12.5.0 |
| `libaxstorage.so.1` | V M | yes | on the glib thread | 12.11.0 (V), 12.5.0 (M) |
| `libcairo.so.2` | I M | no | no | 12.11.0 (I), 12.5.0 (M) |
| `libEGL.so.1`, `libGLESv2.so.2` | V | no | no; context bound to its thread | none |
| `libOpenCL.so.1` | V (bench) | no | no | none |
| `libdevice-data-hub-client-c.so.0` | M | no | on library threads | 12.11.0 headers, API from 12.10 |
| `libcurl.so.4` | M | no | write and header callbacks during perform | none |
| `liblarod.so.1` | none of the four; `acapkit-larod` | no | no | larod 3, headers 12.11.0: `larod.md` |

NAVE (Go) opens none of these. It talks to the camera over HTTP and uses godbus for the one
D-Bus call (section 5.1).

## 16. Not verified, and worth testing on a camera

- Whether `axo_match_camera` exists in `libaxoverlay2.so.2` on every AXIS OS 12 firmware, and
  whether it works there. V, I and M bind it as a required symbol; I's spec quotes the header as
  "does not work, do not use".
- Whether axoverlay2 and VDO calls are safe from several threads at once. The `Send + Sync`
  impls rest on "no thread-bound state that we know of".
- Whether axstorage calls made off the GLib thread fail or merely race. M never tries.
- Whether `g_idle_add` from a foreign thread wakes a loop that is idle in `poll` promptly on the
  camera's GLib (M's storage relies on it; the 100 ms wait steps would hide a short delay).
- Two threads running the default main context (V's own loop in `card.rs` next to a shared
  `main_loop()`), should both ever be in one process.
- Who owns the fd from `axo_buffer_get_dma_buf_fd` and whether it must stay open after the EGL
  image is created.
- The `AXEventValueType` number for XML elements, and `ax_event_handler_free` behaviour: neither
  is bound.
- Whether the library copies storage ids given to `ax_storage_subscribe` and
  `ax_storage_setup_async` (both projects keep them alive for ever to be safe).
- All `#[repr(C)]` layouts and `c_ulong` uses on a 32-bit target (armv7). Only aarch64 is built.
- The fixed 100 ms settle time after `ax_event_handler_subscribe` (measured need: 7 to 12 ms on
  AXIS OS 12) on slower devices.

# Storage and parameters

Where an app keeps data on the camera and how: the app's own folder (`localdata`), safe writes,
limits, a key/value file, camera parameters through axparameter, the SD card and the network share
through axstorage, free space, and in short the Device Data Hub.

Sources: `microapp` (param, storage, kv, files), `video_acap` (SD card, upload of clips),
`interstream` (settings file). NAVE (`cameravms`) is Go and is not covered here. Symbol tables are in
`native-libraries.md`, manifest keys in `manifest.md`, the upload protocol in
`http-api-conventions.md`.

## 0. What the kit has for this

`acapkit-data` holds the two parts every app needs. `Folder::app()` is `localdata`: `read`,
`write` (beside and renamed, section 2) and `remove`, with names that cannot lead out of the
folder. `Settings` is a list of fields (text, number, flag, choice) with limits and defaults,
kept in one file of the folder and changed over `GET` and `PUT api/<level>/settings`; `<ak-params>`
builds its form from it. `Files` is a flat folder of files the user brings, with limits (largest
file, all together, count, endings), filled in pieces of 2 MB at most over
`PUT api/<level>/files/<name>?at=&size=`, listed only once whole; `<ak-files>` is its page. Measured on the dev camera (AXIS OS 12.11, December 2026): a change made
in the form was written to `localdata/settings.json` and read back through the proxy. The value was still there after the app was installed again over itself (an update keeps `localdata`). A file of 5 MB went up through the proxy in three pieces in one second and came back byte for byte, as `application/octet-stream` with `Content-Disposition: attachment`.

## 1. The app's own folder: `localdata`

- On the camera the app runs in its own folder; the relative path `localdata/` is "the part that
  survives updates" of the app (microapp/crates/host/src/main.rs:53; microapp/crates/host/src/packages/kv.rs:4-5;
  video_acap/src/bin/videooverlay/player.rs:21-22). All three Rust apps use relative paths and never
  change the working directory. What happens to `localdata` when an app is removed and installed
  again (instead of updated) is not recorded: not verified.
- Create it yourself before the first write: `std::fs::create_dir_all("localdata")`
  (interstream/crates/acap/src/main.rs:77; video_acap/src/bin/videooverlay/main.rs:89).
- It is the camera's flash: "its flash is small and wears out" (video_acap/src/bin/videooverlay/main.rs:40).
  microapp's limits exist "to spare the camera's flash memory" (kv.rs:8).

What each app keeps there:

| App | Path | What | Source |
| --- | --- | --- | --- |
| interstream | `localdata/config.json` | the settings document, 64 KB at most | interstream/crates/acap/src/main.rs:40-42 |
| interstream | `localdata/state.json` | states of the toggle buttons | interstream/crates/acap/src/render.rs:34 |
| videooverlay | `localdata/media/` | uploaded clips when not on the SD card | video_acap/src/bin/videooverlay/player.rs:23 |
| overlaybench | `localdata/media/`, `localdata/results.jsonl` (appended) | clips, one result per line | video_acap/src/bin/overlaybench/bench.rs:27; overlaybench/main.rs:50, :231 |
| microservices | `localdata/files/` | the user's scripts and files | microapp/crates/host/src/main.rs:54 |
| microservices | `localdata/kv.json` | key/value store of all scripts | main.rs:57 |
| microservices | `localdata/inputs.json` | saved inputs per script | main.rs:71 |
| microservices | `localdata/agent.json` | agent settings; the key is never given out | main.rs:73; microapp/CLAUDE.md:188 |

Every path can be overridden on the command line for work on a PC (`--files`, `--kv`, `--inputs`,
`--agent`, `--results`), with `build/dev-*` defaults under `--dev` (microapp main.rs:54-73).

A file from an older version that is no longer used is deleted at start
(`remove_file("localdata/presets.txt")`, video_acap/src/bin/videooverlay/main.rs:129).

## 2. Safe writes

Rule in all apps: write the new content to a file beside the target, then rename it over the target,
so "a power cut leaves the old file or the new one".

interstream (interstream/crates/acap/src/main.rs:75-83):

```rust
fn save_config(config: &Config) -> std::io::Result<()> {
    // Written beside and moved over: a power cut leaves the old file or the new one.
    std::fs::create_dir_all("localdata")?;
    let temporary = format!("{CONFIG}.new");
    let mut file = std::fs::File::create(&temporary)?;
    file.write_all(config.to_json().as_bytes())?;
    file.sync_all()?;
    std::fs::rename(&temporary, CONFIG)
}
```

Variants, and where they differ:

| Where | Temporary name | `sync_all` before rename | On failure |
| --- | --- | --- | --- |
| interstream `save_config` (main.rs:75-83) | `<file>.new` | yes | error to the caller, HTTP answer |
| interstream `save_toggles` (render.rs:261-269) | `<file>.new` | **no** (`fs::write` then `rename`) | logged only |
| microapp `Files::write` (crates/host/src/files.rs:125-137) | `<name>.part~` | yes | temporary removed |
| microapp kv `save` (packages/kv.rs:86-99) | `<file>.part~` | yes | temporary removed |
| microapp inputs `save` (inputs.rs:141-150) | `<file>.part~` | yes | temporary removed |
| microapp agent (agent.rs:289-291), background list (background.rs:111-112) | `.part~` | yes | |

- The inventory `inv-rust.md` says only interstream calls `sync_all`. That is wrong: every microapp
  writer listed above does too.
- One writer at a time: a mutex is held around the save (`saving` in interstream main.rs:50-51, :184;
  `changing` in microapp files.rs:114).
- A broken file at start is not overwritten silently. interstream starts with empty settings and
  logs it (main.rs:65-73); the next save then replaces the broken file. microapp's kv moves a file
  it cannot parse or read to `<file>.bad` first, "so the next save does not replace what is there"
  (kv.rs:56-74).
- Conversion output in video_acap uses the same idea with a hidden name: it writes
  `.<clip>.converting` beside the clip and renames it over the clip when done
  (video_acap/src/bin/videooverlay/convert.rs:187, :215); leftovers of a conversion that was cut off
  are deleted by name pattern (`starts_with('.') && ends_with(".converting")`) every second by the
  converter thread (convert.rs:123-133).
- Uploads in pieces are not written beside: a piece is appended to the file itself, and a write that
  fails removes the whole file, because "A piece that is only partly there (the storage is full)
  would be taken for a clip" (video_acap/src/bin/videooverlay/main.rs:260-268).

## 3. Limits and path checks for files that come from a browser or a script

microapp user files (`localdata/files`, microapp/crates/host/src/files.rs):

| Limit | Value | Line |
| --- | --- | --- |
| `MAX_FILE` | 4 MiB per file; a request body has the same limit | :13-14 |
| `MAX_TOTAL` | 64 MiB for all files together | :16 |
| `MAX_FILES` | 500 files | :17 |
| `MAX_DEPTH` | 6 path parts | :18 |
| path length | 200 characters, 80 per part | :70, :79 |

Path rule (files.rs:67-90): split on `/`; each part non-empty, at most 80 characters, not starting
with `.`, not ending with `.` or a space, only ASCII letters, digits and `. _ - ( )` and space. The
first part must not be `std` (taken by the shipped libraries). Over a limit the answer is HTTP 413
with a sentence ("The files would take more than 64 MB together", files.rs:145-150).

The stricter name rule of video_acap and interstream for single names (clips, button ids): letters,
digits, `.`, `_` and `-` (`assets::plain_name`; video_acap/README.md:111; interstream/SPEC.md:226).

microapp files on an SD card or share (microapp/crates/host/src/packages/storage.rs:29-36, :186-235):

| Limit | Value |
| --- | --- |
| one write, append or read | 4 MiB (`MAX_TEXT`) |
| name with folders | 255 characters (`MAX_NAME`) |
| files listed | 1000 (`MAX_FILES`), folders 32 deep (`MAX_DEPTH`) |

`resolve(root, name, create)` (storage.rs:189-235): the name must be relative, no leading `/`, no
backslash or control character, no empty part, no `.` or `..` part. Then every part of the way is
checked with `symlink_metadata`: a symbolic link anywhere is refused ("leads outside the app's
folder"), so the result is always inside the root. The whole name is checked before the storage is
touched. Missing folders are created for writes. Reading takes `MAX + 1` bytes to detect a file that
is too large "whatever its listed size says" (storage.rs:253-257). Removing the last file of a
folder removes the empty folder too (storage.rs:288-295).

## 4. A key/value store in one file (microapp `kv`)

- One JSON object in `localdata/kv.json`, one member per key; read once at start, kept in memory,
  the whole file rewritten (safely) on every change (microapp/crates/host/src/packages/kv.rs:1-12).
- Limits: key 128 bytes, value 64 KB as JSON text, 1000 keys, file 256 KB (kv.rs:22-28). Error codes
  1 bad key, 2 value too large, 3 too many keys, 4 store full, 5 not saved, 6 not JSON (kv.rs:30-35).
- Values are stored as the JSON text the script made; the module only checks that a value is one
  self-contained piece of JSON "so no value can damage the file around it" (kv.rs:10-12). The reader
  is hand-written (`parse`, no serde).
- One store for all scripts; no native library, so always available (kv.rs:1-2).

## 5. Camera parameters: axparameter

Only microapp uses it (microapp/crates/host/src/packages/param.rs, signatures from `ax_parameter.h`
of SDK 12.5.0, param.rs:1-3). Library `libaxparameter.so.1`, four functions (param.rs:60-62, :74-80):

```rust
ax_parameter_new(app_name: *const c_char, error: *mut *mut GError) -> AXParameter*   // null on failure
ax_parameter_free(handle)
ax_parameter_get(handle, name: *const c_char, value: *mut *mut c_char, error: *mut *mut GError) -> gboolean
ax_parameter_set(handle, name: *const c_char, value: *const c_char, do_sync: gboolean, error: *mut *mut GError) -> gboolean
```

- **Handle**: one per process, created with the manifest's `appName` (`crate::APP_NAME`,
  "microservices") and kept for the life of the process; freed on drop (param.rs:30, :66, :83-99).
- **Locking**: every call goes through one mutex, "Calls into the library are serialized, one at a
  time" (param.rs:102-103, :117, :130). The GLib main loop is not started for it; only GLib itself
  is opened for `g_free` and `g_error_free` (param.rs:72). Parameter change callbacks are not used.
- **Names**: "A short name such as 'Greeting' is a parameter of this app. A full path that starts
  with 'root.' reaches any parameter of the device", for example `root.Brand.ProdShortName`
  (microapp/wit/deps/param/param.wit:15-18).
- **get**: returns non-zero on success and a string that the caller owns; copy it and free it with
  `g_free` (`glib::take_string`) (param.rs:119-124; microapp/crates/host/src/glib.rs:79-92).
- **set**: values are always text. `do_sync = 1` (TRUE): "the device applies the value before the
  call returns" (param.rs:133-134; param.wit:24-25).
- **Errors**: a `GError`; code and message are copied and the error freed with `g_error_free`
  (`glib::take_error`, glib.rs:62-77). The script sees `{ code, message }` from the library
  (param.wit:6-11). The stand-in for a PC answers code 1 "Could not get parameter <name>" and code 2
  "Could not set parameter <name>", and refuses to set `root.` names (param.rs:155-167); whether the
  real library uses the same codes and whether an app may set device parameters is not verified.
- **Declaring an app parameter** in the manifest, under `acapPackageConf.configuration`
  (microapp/app/manifest.json:68-74):

```json
"paramConfig": [
  { "name": "Greeting", "default": "hello", "type": "string" }
]
```

- Device parameters can also be read and written over HTTP with `param.cgi` through the VAPIX
  service account; see `vapix-inside-app.md`. `std/overlays` reads `Properties.Image.Resolution`
  that way and gets the key back as `root.Properties.Image.Resolution`
  (microapp/stdlib/overlays.js:427-431).
- video_acap and interstream use no parameters; their settings are files in `localdata`.

### 5.1 The whole library, and what the dev camera showed

`ax_parameter.h` and `ax_parameter_error.h` of SDK 12.11.0 have nine functions; `acapkit-param`
binds all of them:

```rust
ax_parameter_new(app_name, error) -> AXParameter*            // one per process, app_name = manifest appName
ax_parameter_free(handle)
ax_parameter_add(handle, name, initial_value, type, error) -> gboolean      // fails when it exists
ax_parameter_remove(handle, name, error) -> gboolean                        // fails when it does not
ax_parameter_set(handle, name, value, do_sync, error) -> gboolean
ax_parameter_get(handle, name, value: *mut *mut c_char, error) -> gboolean  // g_free the value
ax_parameter_list(handle, error) -> GList* of char*                         // g_free each, g_list_free; NULL when empty
ax_parameter_register_callback(handle, name, callback(name, value, user), user, error) -> gboolean
ax_parameter_unregister_callback(handle, name)
```

- **Names** (header): a name for `add` starts with a letter, holds letters, digits and `_`, 32
  characters at most. For `get` and `set`, a short name is in the app's own group, `root.Group.Name`
  reaches any parameter "provided that the application has proper access rights".
- **do_sync** (header): with FALSE "the change won't be written to file and callbacks won't be run
  until a new ax_parameter_set() with do_sync set to TRUE is sent". For several changes together.
- **Callbacks** (header): "never call any axparameter method" from one, "this will very likely lead
  to a deadlock"; "there may only be one axparameter call at the time". They need the GLib main
  loop. `acapkit-param` hands each change to a thread of its own and runs the listener there.
- **Types** (header): `string[:maxlen=X]`, `int[:[maxlen=X;][min=Y;][max=Z]]` or
  `int:maxlen=X;range=0,1024-65535`, `bool:no,yes`, `enum:value|Nice name,...`,
  `password[:maxlen=X]` (readable through the library only, not through `param.cgi`). Control words
  in front: `hidden:`, `nosync:`, `readonly:`. Deprecated: `radio:`, `checkbox:`, `textarea`,
  `MACADDR`, `IP`, `IPNAME`, and the words `internal:`, `const:`, `writeonly:`. The type is for the
  device's settings page; values "are not validated".
- **Error codes** (`AXParameterErrorCode`): 0 invalid argument, 1 to 7 file troubles (fd, lock,
  open, format, create, write, link), 8 list, 9 get, 10 invalid path, 11 sync, 12 does not exist,
  13 already added, 14 read group, 15 set, 16 D-Bus set-up, 17 to 20 file troubles (unlink, path,
  sync, rename).

Measured on the dev camera (AXIS P3265-V, AXIS OS 12.11) with the example app `akevents`:

- Parameters declared in the manifest (`paramConfig` with `name`, `default`, `type`) exist when
  the app starts. `ax_parameter_add` at run time works too and the parameter is there after a
  restart.
- The group is the app's name with a capital first letter: `param.cgi?action=list&group=root.Akevents`
  lists `root.Akevents.Greeting=hello` and so on. `ax_parameter_list` gives the short names.
- `ax_parameter_get` with a full path reads device parameters: `root.Brand.ProdShortName`,
  `root.Properties.Firmware.Version`.
- A value set through the library is seen by `param.cgi` at once.
- `param.cgi?action=update&root.Akevents.Level=30` (an administrator, from the browser) reaches a
  callback registered with the short name `Level` within a second and a half.
- **What an app may reach of the device through the library.** Read with a full path: yes for
  `root.Brand.*`, `root.Properties.*`, `root.Layout.DefaultVideoFormat`, `root.Storage.S0.DiskID`,
  `root.HTTPS.Port`; refused (code 9, "Failed to get parameter") for `root.Network.*`,
  `root.Time.TimeZone`, `root.Image.I0.Appearance.Resolution`, `root.ImageSource.I0.Sensor.Brightness`,
  `root.System.Language`, `root.Audio.NbrOfConfigs`, `root.StreamProfile.MaxGroups`,
  `root.IOPort.I0.Name`, `root.Bandwidth.Limit`, although an administrator reads them with
  `param.cgi`. Set with a full path: refused for every one tried (code 15, "Failed to set
  parameter"), also for one that can be read and with its own value.
- **The other way.** `param.cgi` with the app's VAPIX service account reads and sets them:
  `action=list&group=root.Network.Bonjour.FriendlyName` gave the value, `action=update&...` set
  it (answer `OK`), and the camera's own list showed the change. A path that does not exist
  answers `# Error: Error -1 getting param in group '...'`. `Params::through(vapix)` does this
  for every `root.` path the library refuses. Changes of such a parameter are not heard.
- Not tried: reading a `password` parameter through `param.cgi`.

## 6. SD card and network share: axstorage

Library `libaxstorage.so.1`, the same six functions in both users (video_acap/src/card.rs:33-42;
microapp/crates/host/src/packages/storage.rs:389-394), from `ax_storage.h` of SDK 12.11.0 and 12.5.0:

```rust
ax_storage_list(error: *mut *mut GError) -> *mut GList                 // list of char* ids
ax_storage_subscribe(id: *mut c_char, cb: Changed, user: Ptr, error) -> c_uint   // 0: failed
ax_storage_setup_async(id: *mut c_char, cb: SetUp, user: Ptr, error) -> c_int    // 0: failed
ax_storage_release_async(storage: Ptr, cb: Released, user: Ptr, error) -> c_int  // 0: failed
ax_storage_get_path(storage: Ptr, error) -> *mut c_char                // g_free it
ax_storage_get_status(id: *mut c_char, event: c_uint, error) -> c_int  // non-zero: true

type Changed  = unsafe extern "C" fn(id: *mut c_char, user: Ptr, error: *mut GError);
type SetUp    = unsafe extern "C" fn(storage: Ptr, user: Ptr, error: *mut GError);
type Released = unsafe extern "C" fn(user: Ptr, error: *mut GError);
```

Manifest: the app's user needs the group `storage`
(`"resources": { "linux": { "user": { "groups": ["storage"] } } }`; video_acap/player-app/manifest.json:5-8;
microapp/app/manifest.json:9-13; card.rs:2).

### What the kit has for this, and what was measured with it

`acapkit-storage`: `Storage::watch(SD_CARD)` returns at once and follows the storage on the kit's one
GLib main loop (every call into the library is made on that thread; the first is posted with
`g_idle_add`). `folder()` is the app's folder or a sentence for the user. `Files::following` of
`acapkit-data` asks for the folder with every request, and `Limits.reserve` keeps room free.
`App::group("storage")` makes the build write the group into the manifest.
Without more, a storage the device asks back (`AX_STORAGE_EXITING_EVENT`: an unmount or a format in
the camera's settings) is given back at once, while the app may still have files open on it. With
`hold_while_leaving(most)` the kit keeps it in the state `Leaving` until `let_go()` or until `most` is
over, so the app closes them first; a card that is pulled out is gone at once all the same.

Measured with the example app on the dev camera (AXIS P3265-V, AXIS OS 12.11, a 128 GB card,
December 2026):

- About two seconds after the app started the state was `ready`; `statvfs` on the app's folder gave
  125.3 GB in all and 107.4 GB free. What the folder's path looks like was not written down here
  on purpose: ask for it, do not build it.
- 6 MB sent by `<ak-files>` in pieces of 2 MB were on the card after 1.5 s and came back byte for
  byte. Removing the file answered 200.
- Not tried: taking the card out while the app runs, a write-protected card, a full card, the
  network share. Those states come from the two older apps' code, not from a measurement of the kit.
- Right after an install the camera's proxy answered 503 for the app's page for a moment, until
  the app listened again.

### Ids

- "A camera usually has two: `SD_DISK` and `NetworkShare`. They are listed even when no card is
  inserted and no share is connected, with `available` false" (microapp/wit/deps/storage/storage.wit:39-41).
  `SD_DISK` is "The name AXIS OS gives the SD card" (card.rs:59-60).
- `ax_storage_list` returns a `GList` whose strings belong to the caller: free each with `g_free`
  and the list with `g_list_free` (card.rs:106-122; storage.rs:468-487). `GList` is
  `{ data: *mut c_void, next: *mut GList, prev: *mut GList }` (card.rs:22-27).
- Keep the id string you pass to `subscribe`, `setup_async` and `get_status` alive for the life of
  the process, "because the header does not say whether the library copies the ids it is given"
  (storage.rs:379-381). video_acap keeps the pointer from the list and never frees it
  (card.rs:78-79, :106); microapp keeps a `CString` per storage in a map whose entries are never
  removed (storage.rs:397, :503-504).
- A camera without the id `SD_DISK` in the list is reported as "This camera has no SD card slot"
  (card.rs:127-129).

### Status

`ax_storage_get_status(id, event, &error)` with the `AXStorageStatusEventId` values
(card.rs:54-57; storage.rs:362-366):

| Value | Name | Meaning as used |
| --- | --- | --- |
| 0 | AVAILABLE | present and usable: a card is inserted, the share is connected |
| 1 | EXITING | about to go away (unmount, card removal): "must not be used any more" (storage.rs:634) |
| 2 | WRITABLE | files can be written |
| 3 | FULL | nothing more can be written; files can still be removed (storage.wit:25-26). Not read by video_acap |

- The subscription callback only says "something changed" for an id; read the statuses again in it
  (card.rs:206-213, :164-165; storage.rs:624-638). The `GError` given to a callback is the callee's
  to free (storage.rs:622-623).
- microapp reports a disk as available and writable only when it is not exiting (storage.rs:542).

### Set up, use, release

1. When AVAILABLE and WRITABLE (video_acap) or on the first file call that names the storage
   (microapp): `ax_storage_setup_async(id, on_setup, user, &error)`; returns 0 with an error when it
   could not start (card.rs:197-203; storage.rs:580-588).
2. In `on_setup(storage, user, error)`: either the storage or the error is set. Call
   `ax_storage_get_path(storage, &error)`: that is **the app's own folder on the storage**; copy the
   string and `g_free` it (card.rs:215-230; storage.rs:642-662). Every app has its own folder on a
   storage (storage.wit:46-47). What the path looks like is not written down: not verified.
3. Look at EXITING once more right after the setup, "The card may have started to go away while it
   was being set up" (card.rs:245-246; storage.rs:663-672).
4. File work is plain `std::fs` inside that folder (storage.rs:16).
5. When the storage announces EXITING (or, in video_acap, also when it is no longer available or
   writable): `ax_storage_release_async(storage, on_release, user, &error)` at once
   (card.rs:166-187; storage.rs:13-15, :635-637, :612-619). Setting up again happens when it is back.

microapp keeps a storage set up for the life of the process, not per script run: "setting up takes a
moment, a run is short, and a release that is still under way would get in the way of the next run"
(storage.rs:11-15). "The first call of a storage can take a few seconds while the device prepares
the folder" (storage.wit:48-49).

microapp also guards the folder while a call works in it: a `busy` mutex is held by the file call
and taken by the release, so the release waits for the call to finish (storage.rs:401-402,
:598-610, :718-724).

### Threading: the GLib main loop

axstorage delivers its callbacks on a GLib main loop, and the projects call it from that thread.

| | video_acap `card.rs` | microapp `storage.rs` |
| --- | --- | --- |
| Loop | its own: `g_main_loop_new(NULL, 0)` and `g_main_loop_run` on a thread spawned by `card::start()`, which first lists and subscribes on that same thread (card.rs:100-139) | the shared one: `glib::main_loop()` starts one thread named "glib" that runs the default loop for the life of the process (microapp/crates/host/src/glib.rs:94-111; storage.rs:99-100) |
| Calls into the library | all on that thread: in `start` before the loop runs, later only from callbacks (`look` "Runs on the GLib thread only", card.rs:162-163) | every call is posted to the loop thread as an idle job with `g_idle_add(run, boxed_job)`; the job returns 0 (`G_SOURCE_REMOVE`) so it runs once (storage.rs:8-10, :442-463) |
| Waiting for a result | none; `card()` only reads a state behind a mutex (card.rs:89-97) | the caller waits on a channel in steps of 100 ms and gives up with code 108 when the run was stopped; "A job that is still queued then runs anyway; its result is dropped" (storage.rs:442-463) |
| Locks | "the lock is never held inside the library" (card.rs:162-163) | "None of them holds a lock while it is inside the library" (storage.rs:465-466) |
| State | statics `NATIVE: OnceLock`, `STATE: Mutex` (card.rs:82-83) | `static NATIVE: OnceLock<Native>` with a map of slots, a condvar for setup changes (storage.rs:398-407) |

Two GLib loops in one process (video_acap's own plus a shared one) were never run together; acapkit
plans one loop (G:\acapkit\SPEC.md, section 6, `acapkit-glib`).

Callback user data: microapp passes the storage id as a boxed `String` to `setup_async` and frees it
in the callback (or at once when the call fails) (storage.rs:580-587, :646). Callbacks must not
panic; the mutex helper ignores poisoning for that reason (storage.rs:409-412).

### Error codes seen by a script (microapp)

0 to 5 from the library (`AXStorageErrorCode`, meanings not listed in the source), 100 no such
storage, 101 not available, 102 not writable, 103 full, 104 file name not allowed, 105 too large,
106 file not found, 107 file error, 108 the run ended while waiting (storage.rs:45-54;
storage.wit:7-9).

### What the user sees for the SD card (video_acap)

`card()` answers the folder or one of these sentences (card.rs:89-97, :104, :125-135, :169-175, :195,
:202, :241):

- "The SD card is being looked for" (before the first answer)
- "This camera has no storage library the app can use: <reason>"
- "The camera's storages cannot be listed: <reason>"
- "This camera has no SD card slot"
- "The SD card cannot be watched: <reason>"
- "No SD card"
- "The SD card cannot be written (write-protected or damaged)"
- "The SD card is being removed"
- "The SD card is being prepared"
- "The SD card cannot be used: <reason>"

The sentence travels as `note` of the storage in `GET api/storage`
(video_acap/src/bin/videooverlay/main.rs:82-87, :212). "A clip on the SD card stops with an error
when the card is taken out while it plays" (video_acap/README.md:166).

### Stand-in on a PC

microapp `--dev`: one storage `SD_DISK` in `<temp>/microservices-storage` and a `NetworkShare` that
is not available (storage.rs:730-757). video_acap has no stand-in.

## 7. Flash or SD card: the choice in the video player

`stores()` builds the list on every request, SD card first, "it is the one to use when it is there"
(video_acap/src/bin/videooverlay/main.rs:79-94):

| Store | Folder | Free | Total |
| --- | --- | --- | --- |
| `sd` ("SD card") | the folder from `card::card()` | `statvfs` free minus `CARD_RESERVE` (32 MiB) | of the file system |
| `flash` ("Camera") | `localdata/media` | `min(FLASH_LIMIT - used, statvfs free - FLASH_RESERVE)` | `FLASH_LIMIT` |

Constants (main.rs:40-44): `FLASH_LIMIT = 200 MiB` for all clips in the camera's own storage,
`FLASH_RESERVE = 16 MiB` "Left free for the camera itself", `CARD_RESERVE = 32 MiB` for other
writers on the card. The converter keeps `RESERVE = 32 MiB` free as well (convert.rs:21, :183).

Upload of a piece, `PUT api/media/<name>?offset=<n>[&store=sd|flash&size=<bytes>]`
(main.rs:214-270; video_acap/README.md:72-76, :102):

- Offset 0 starts the file and chooses the store: the named one, or the first usable (the SD card
  if it can be used). A named store that cannot be used answers 409 with its note; an unknown id 400.
- A later piece must start where the file ends, in the store the file is in; otherwise 409 with
  "The file is <n> bytes long: continue there".
- "The whole file must fit before its first piece is taken": with offset 0 the need is
  `max(size, body length)`, and a file of the same name that is replaced gives its room back.
  When it does not fit: **507** with a sentence that names need, room and store, "before a byte of
  it is kept". A later piece that does not fit removes the partial file.
- A piece is at most 4 MiB (`http::MAX_BODY`, video_acap/src/http.rs:13); a larger body gets 413,
  after the server has read and thrown away what the sender still sends (up to 64 MB, read timeout
  1 s), because "An answer before it is done reaches a browser behind the camera's proxy as 502 Bad
  Gateway" (http.rs:96-101).
- Uploading a clip that is playing answers 409 (main.rs:219).
- Measured upload speed through the camera's web server in 4 MB pieces: about 6 MB/s
  (video_acap/docs/poc-results.md:89-90).
- A conversion needs room for its output beside the file; without it the clip is marked "Not
  converted for the camera: that needs about X beside the file, and Y are free" (convert.rs:183-186).

## 8. Free space: `statvfs` without a libc crate

Declared by hand and linked from libc (allowed by the build's link check, see `build.md`). The same
struct appears twice (video_acap/src/sys.rs:118-149; microapp/crates/host/src/packages/storage.rs:299-333):

```rust
// struct statvfs of bits/statvfs.h on a 64-bit Linux, where every field up to f_namemax is
// 64 bits wide. The space after it is larger than the C structure's rest, to be safe.
#[repr(C)]
struct StatVfs {
    f_bsize: u64, f_frsize: u64, f_blocks: u64, f_bfree: u64, f_bavail: u64,
    f_files: u64, f_ffree: u64, f_favail: u64, f_fsid: u64, f_flag: u64, f_namemax: u64,
    rest: [u64; 8],
}
extern "C" { fn statvfs(file: *const c_char, buf: *mut StatVfs) -> c_int; }   // 0: ok
```

- Free for a program without special rights: `f_bavail * f_frsize`; total: `f_blocks * f_frsize`
  (sys.rs:148; storage.rs:332).
- **This layout is only right on 64 bit.** microapp guards it with
  `#[cfg(all(unix, target_pointer_width = "64"))]` and has a stand-in otherwise (storage.rs:300,
  :335-342); video_acap's `sys::space` has no guard. An armv7 build needs a different struct
  (G:\acapkit\SPEC.md, section 6, decision 7).
- Used bytes of a folder are summed from the files, not taken from `statvfs` (`sum`,
  video_acap/src/bin/videooverlay/main.rs:84, :90).

## 9. Device Data Hub (short)

The kit's own crate, with everything measured on a camera, is described in `datahub.md`. What
follows is what microapp recorded before that. One sentence below is corrected by the
measurement: a topic does not go when its writer closes; it stays until it is deleted.

A message channel, not storage: "It is not stored: a subscription that starts later does not get it"
(microapp/wit/deps/datahub/datahub.wit, `publish`). Only microapp uses it
(microapp/crates/host/src/packages/datahub.rs:1-24):

- Library `libdevice-data-hub-client-c.so.0`, functions `dh_*`; headers of SDK 12.11.0, "the API came
  with SDK 12.10". Opened at run time, so the build image can stay older (microapp builds with SDK
  12.5.0). The Message Broker library (libmdb) is not used.
- Callbacks run on threads of the library; **no GLib main loop is needed**. A sample is valid only
  during the callback. `dh_client_destroy` blocks until running callbacks have returned.
- "The headers do not promise thread safety, so every call on a client is made by the thread of the
  run that owns it."
- Payloads are JSON text. A topic must be created, with a definition, before it can be written, and
  it exists only while a writer for it is open.
- Topics of the device start with `com.axis.`, for example `com.axis.device.cpu.utilization.v1`
  (datahub.wit, `topics`); scene metadata is read from
  `mdb.com.axis.analytics_scene_description.v0.beta` (microapp/CLAUDE.md:180).
- An app may publish only below its own name, `acap.<appName>.`, "and on AXIS OS 12 only on the
  topics that the app's manifest names" (datahub.wit, `writer`). Manifest
  (microapp/app/manifest.json:19-48):

```json
"deviceDataHub": {
  "enabled": true,
  "accessControlList": [
    { "topics": ["acap.microservices.topic1", "...", "acap.microservices.topic16"],
      "usernames": ["acap-microservices"],
      "operations": ["all"] }
  ]
}
```

- Limits in microapp: a subscription queues at most 64 messages or 2 MB, oldest dropped and counted;
  16 subscriptions and 16 writers per run (datahub.rs:36-40).
- Error codes: 1000 plus the hub's own code; 1000 a value is not valid, 1002 not connected, 1007 the
  topic does not exist, 1012 the topic exists, 1023 the device does not allow it
  (datahub.wit `error`; datahub.rs:52-55).

## 10. Open questions for a real camera

- Does `localdata` survive removing and installing an app again, and how large may it grow before
  the camera complains? Only "survives updates" is recorded.
- The path `ax_storage_get_path` returns, and whether two apps can see each other's folders.
- Whether the library copies storage ids (both projects avoid the question by never freeing them).
- The library's error codes 0 to 5 of axstorage.
- `NetworkShare`: only listed and typed in the WIT; no project records a test with a connected share.
- Behaviour of an open file when the card is pulled without the EXITING notice.

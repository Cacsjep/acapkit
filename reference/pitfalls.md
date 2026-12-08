# Pitfalls: everything that already cost time

A flat checklist of the incidents and hard limits recorded in the four projects (`microapp`,
`video_acap`, `interstream`, `cameravms` = NAVE). Each entry has four parts: Symptom, Cause, Fix,
Source. Every source was read at the cited line. Measured numbers come from one device unless
said: an AXIS P3265-V (ARTPEC-8, AXIS OS 12.11) (video_acap/docs/poc-results.md:3-4,
interstream/docs/poc-results.md:3).

Detail on each topic is in the other files of this reference: `platform.md`, `manifest.md`,
`build.md`, `native-libraries.md`, `events.md`, `video.md`, `overlay.md`, `vapix-inside-app.md`,
`storage-and-params.md`, `http-api-conventions.md`, `ui-patterns.md`.

## 1. Platform and the camera's web server

### 1.1 Inline scripts do not run
- Symptom: a `script` element with code in the page does nothing on the camera.
- Cause: the camera's Content-Security-Policy has `script-src 'self'` (full text, measured: platform.md section 2).
- Fix: every script is a file, also the small one that sets the theme before the first paint. No
  `eval` either: microapp reads values out of script text with a reader of its own.
- Source: microapp/CLAUDE.md:136-137, microapp/CLAUDE.md:171-173, microapp/ui/index.html:11-12,
  interstream/ui/index.html:8.
- Open: every `html/redirect.html` has an inline script and is in use
  (microapp/app/html/redirect.html:30, cameravms/backend/html/redirect.html:31). Why that works is
  not stated in the sources; not verified.

### 1.2 The page cannot reach another host
- Symptom: a `fetch` from the page to an outside service fails.
- Cause: the policy also has `connect-src 'self'`.
- Fix: send the request to the app, which makes the outside call
  (`POST api/agent/chat`, `POST api/agent/fetch`).
- Source: microapp/CLAUDE.md:186-187, microapp/crates/host/src/agent.rs:3-4.

### 1.3 A client is blocked for minutes after repeating one URL
- Symptom: requests to the camera start failing for minutes; with a strict client the camera
  answers 403 to everything before any password was sent.
- Cause: `System.PreventDoSAttack` (mod_evasive) blocks a client after about 5 requests to the
  same URL in 30 s.
- Fix: repeated calls carry a changing query (`?n=<time>`); retries are slow and grow; events come
  over one SSE stream instead of polling; scripts make few calls; a backend that talks to other
  cameras counts what it sent per method and URL (budget 4 per 30 s) and waits instead of sending
  the fifth.
- Source: cameravms/CLAUDE.md:168-171, microapp/CLAUDE.md:131-132, microapp/ui/src/main.js:12-14,
  video_acap/deploy.ps1:7-8, cameravms/backend/digest.go:31-33,199-204,
  cameravms/backend/ptz.go:23-28, interstream/SPEC.md:401-402.

### 1.4 What counts as "the same URL": the projects disagree
- Symptom: uncertainty whether a changing query really helps.
- Cause: two statements in the same project. "Six requests to one path with different queries in a
  second were not blocked, so the whole URL counts" (cameravms/CLAUDE.md:169-170,
  cameravms/backend/ptz.go:24-25). Against it: AXIS OS "does not count the query as part of the
  path" (cameravms/backend/api.go:230-231).
- Fix: do both. Use the changing query (all camera apps rely on it), and also keep the number of
  calls to one path low: read several parameter groups in one `param.cgi` call with a comma list
  (cameravms/backend/api.go:234), and give a periodic check a path nothing else uses with at most
  3 calls per 30 s (cameravms/backend/clock.go:16-17).
- Source: as cited. Worth one clean test on a camera.

### 1.5 Requests over the loopback address were never blocked
- Symptom: none; a fact to know when pacing.
- Cause: the app's own calls to the host camera come over the loopback address; bursts there were
  never blocked on a camera that has the protection on.
- Fix: NAVE does not pace the host camera, only remote ones.
- Source: cameravms/backend/digest.go:216-220.

### 1.6 `EventSource` retries at once and gets the client blocked
- Symptom: after one SSE error the page is blocked by the camera.
- Cause: the browser's default retry repeats the same URL quickly.
- Fix: on `onerror` close the source and open a new one after 3 to 5 s, with a changing query.
- Source: video_acap/ui/src/main.js:285-291, video_acap/player-ui/src/main.js:500,507.
  interstream does not do this (interstream/ui/src/main.js:228).

### 1.7 A reverse proxy target with a sub-path is wrong
- Symptom: routes are not found behind the proxy.
- Cause: "The camera forwards the full proxy path": the app receives `/local/<app>/<apiPath>/...`.
- Fix: targets stay at the root (`http://localhost:<port>`); the app strips the mount
  `/local/<app>/` itself. In NAVE that mount check is also the role split: an admin route reached
  through another proxy path is 403.
- Source: cameravms/CLAUDE.md:167, cameravms/CLAUDE.md:22,84-85.

### 1.8 An answer sent before the upload has ended becomes 502
- Symptom: the browser shows "502 Bad Gateway" instead of the app's 413 with its sentence.
- Cause: the app answered while the sender was still sending; the camera's proxy turns that into
  502.
- Fix: on 413 read and throw away what still comes (64 MB at most, read timeout 1 s), then answer.
- Source: video_acap/src/http.rs:96-103.

### 1.9 Server-sent events must not be buffered, and a dead reader must not hold a thread
- Symptom: events arrive late or in lumps; a stream thread never ends.
- Cause: proxies buffer; a reader that stops taking data blocks the writer.
- Fix: head `Content-Type: text/event-stream`, `Cache-Control: no-store, no-transform`,
  `X-Accel-Buffering: no`, `Connection: close`; write timeout 10 s on the socket.
- Source: video_acap/src/http.rs:112-115.

### 1.10 The old page shows after an update
- Symptom: after installing a new version the browser runs the old UI.
- Cause: cached page files.
- Fix: `Cache-Control: no-store` by default; only files with hashed names under `assets/` may be
  kept. NAVE also sends no ETag and no Last-Modified.
- Source: video_acap/src/http.rs:179, microapp/CLAUDE.md:151-152, cameravms/backend/api.go:401,
  cameravms/CLAUDE.md:21.

### 1.11 A page of another site could post to the app
- Symptom: none seen; a hole to close.
- Cause: the browser sends the camera's login with cross-site requests.
- Fix: every request that changes state must name the camera's own host in `Origin` (compared with
  `X-Forwarded-Host` or `Host`). The projects disagree on a request without `Origin`: video_acap
  and interstream let it pass (scripts, the camera's own event rules), microapp refuses it unless
  started with `--dev`. NAVE also checks WebSocket upgrades.
- Source: video_acap/src/http.rs:221-230, microapp/crates/host/src/main.rs:337-348,
  cameravms/CLAUDE.md:85-86.

### 1.12 All apps on a camera share one origin
- Symptom: NAVE opened in the wrong theme, with another app's tile settings.
- Cause: two apps used the same localStorage key.
- Fix: prefix every key with the app's name.
- Source: cameravms/CHANGELOG.md:17, cameravms/src/settings.ts:14-15.

### 1.13 The app can start before the camera's web server answers
- Symptom: the host camera was missing from the device list right after the app started.
- Cause: the first call to the camera's API failed during start-up.
- Fix: retry the first set-up in a loop.
- Source: cameravms/CHANGELOG.md:40, cameravms/backend/main.go:40-43.

### 1.14 The service account works only one way
- Symptom: `param.cgi` answers 401 to the app.
- Cause: the VAPIX service account from D-Bus is honoured only on `127.0.0.12` (not `127.0.0.1`),
  and only when asked for under the id `"default"`, not the app's name.
- Fix: `GetCredentials("default")`, calls to `http://127.0.0.12/...`. On a later 401 ask D-Bus
  again (the account can change after an app update or a reset): microapp once per request, NAVE
  at most once a minute.
- Source: microapp/crates/host/src/packages/vapix.rs:3-6,296-300,
  cameravms/backend/local.go:13-21, cameravms/backend/main.go:47-55, cameravms/CLAUDE.md:24.

### 1.15 A refused stored account must not be retried
- Symptom: a camera locks an account.
- Cause: a backend that keeps retrying with a wrong password.
- Fix: after a refusal send nothing for 10 minutes; a new account clears it. Send the password
  only after a 401 whose realm is `AXIS_<serial>`. Follow no redirects.
- Source: cameravms/backend/digest.go:186-188,196-197, cameravms/CLAUDE.md:25,61,184-187.

### 1.16 Files in `html/` are for admins only
- Symptom: an operator cannot open the UI.
- Cause: "files there are admin-only by default".
- Fix: `html/` holds only `redirect.html`; the app serves the UI itself under `ui/` through a
  reverse proxy path with the wanted access level.
- Source: cameravms/CLAUDE.md:23.

### 1.17 A script from outside leaves things behind
- Symptom: a file and sometimes a run stay on the camera.
- Cause: the helper script was killed from outside (a `timeout`, a background `&`) before it
  cleaned up.
- Fix: stop the run through `api/runs/<id>/stop` and delete the file. In general: a test tidies up
  in `finally`.
- Source: microapp/CLAUDE.md:169-170, microapp/scripts/uicheck.mjs:91-92.

### 1.18 The camera is slow at JavaScript, and has no time zone data in QuickJS
- Symptom: a script that is instant on a PC takes seconds; `new Date()` shows UTC.
- Cause: the camera runs JavaScript about 12 times slower than a PC; the engine has no time zone
  data.
- Fix: no byte-by-byte loops over large data, use built-ins (JSON, fill, indexOf); take local time
  from the camera (`std/time`).
- Source: microapp/CLAUDE.md:149-150, microapp/docs/guide.md:20-23.

## 2. Manifest and packaging

### 2.1 `resources` inside `acapPackageConf` is rejected
- Symptom: `acap-build` rejects the manifest.
- Cause: `resources` is a top-level key beside `acapPackageConf`.
- Fix: put it at the top level.
- Source: microapp/CLAUDE.md:214, interstream/SPEC.md:408-433.

### 2.2 Schema 2.2.0 is missing in SDK 12.5.0
- Symptom: a manifest with `schemaVersion` 2.2.0 does not validate in the SDK 12.5.0 image.
- Cause: that SDK does not bundle the schema file. SDK 12.11 does.
- Fix: copy `application-manifest-schema-v2.2.0.json` into
  `/opt/axis/acapsdk/axis-acap-manifest-tools/schema/schemas/v2/` in the build image.
- Source: microapp/Dockerfile:2-3,25, cameravms/CLAUDE.md:121, interstream/SPEC.md:408.

### 2.3 Renaming an app makes a new app
- Symptom: after a rename the camera shows two apps and the new one has no data.
- Cause: the app id (`appName`) is the identity; the old app and its data stay until removed.
- Fix: choose the id once. Tell users to add their data again and remove the old app.
- Source: cameravms/CLAUDE.md:31, cameravms/CHANGELOG.md:36.

### 2.4 "Axis" in the app's name
- Symptom: none technical.
- Cause: trademark.
- Fix: the name itself does not contain "Axis".
- Source: cameravms/CLAUDE.md:31.

### 2.5 The Device Data Hub refuses the connection
- Symptom: opening the data hub client fails.
- Cause: the manifest does not enable the Device Data Hub.
- Fix: enable it under `resources` with the topics the app may use (see `manifest.md`).
- Source: microapp/crates/host/src/packages/datahub.rs:499-500.

### 2.6 What needs no manifest entry
- Symptom: time lost looking for a permission.
- Cause: none needed: axevent and an outgoing TCP connection work without any entry. The GPU needs
  the group `gpu`, the SD card the group `storage`, overlays `resources.overlay.enabled`.
- Fix: add "whatever the library needs, nothing more".
- Source: interstream/SPEC.md:432-434, video_acap/src/card.rs:2, microapp/CLAUDE.md:100.

### 2.7 The licence file inside the package goes stale
- Symptom: a bundled component is missing from the `.eap`'s `LICENSE`.
- Cause: dependencies changed; media-stream-library bundles Node polyfills that do not show up in
  the dependency list.
- Fix: keep `backend/LICENSE` in step by hand (`go version -m` on the binary, the library's source
  map).
- Source: cameravms/CLAUDE.md:125-127.

## 3. Build and toolchain

### 3.1 The SDK environment script fails under cargo
- Symptom: linking fails when the linker is a script that sources the SDK environment.
- Cause: cargo sets `LD_LIBRARY_PATH`, and the SDK's `environment-setup*` script refuses to run
  with it.
- Fix: read the compiler line from the SDK environment once, when the image is built, into a
  wrapper `/usr/local/bin/acap-cc`, and set
  `CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=/usr/local/bin/acap-cc`. Where the environment is
  needed inside the build, source it in a subshell after `unset LD_LIBRARY_PATH`.
- Source: video_acap/Dockerfile:16-21, microapp/Dockerfile:27-32, microapp/CLAUDE.md:140-141,
  video_acap/scripts/build.sh:15-16.

### 3.2 Build scripts need a native compiler
- Symptom: crates with a build script do not compile in the SDK image.
- Cause: the SDK image has only the cross compiler.
- Fix: `apt-get install gcc libc6-dev` in the image. For C code that must be cross-compiled set
  only the target-specific variables `CC_aarch64_unknown_linux_gnu` and
  `AR_aarch64_unknown_linux_gnu`, so build scripts that run on the build machine keep the native
  compiler. Check that the SDK gave a compiler at all.
- Source: video_acap/Dockerfile:11-12, video_acap/scripts/build.sh:13-17,
  microapp/scripts/build.sh:27-32.

### 3.3 A linked camera library keeps the app from starting on another device
- Symptom: the binary does not load on a device that lacks a library.
- Cause: the library was linked instead of opened at run time.
- Fix: open every camera library with dlopen; the build fails when `readelf -d` shows a `NEEDED`
  entry other than `lib(c|m|dl|pthread|rt|gcc_s).so` and `ld-linux`.
- Source: video_acap/scripts/build.sh:25-32, microapp/CLAUDE.md:17-20.

### 3.4 `docker images -q` and PowerShell 5.1
- Symptom: the build script stops on a harmless message.
- Cause: "a failing native command with redirected errors stops Windows PowerShell 5.1".
- Fix: ask whether the image exists with `docker images -q <name>` and test the output; check
  `$LASTEXITCODE` after native commands.
- Source: video_acap/build.ps1:8-12, microapp/build.ps1:10.

### 3.5 Paths get rewritten by Git Bash
- Symptom: `docker exec` receives Windows paths.
- Cause: MSYS path conversion.
- Fix: `export MSYS_NO_PATHCONV=1` in the script.
- Source: video_acap/scripts/docker-build.sh:6.

### 3.6 The precompiled WebAssembly engine does not load
- Symptom: the host refuses the precompiled engine, or a run overflows.
- Cause: a precompiled engine only loads with the same wasmtime version and settings;
  `max_wasm_stack` must stay below the async stack size (2 MB).
- Fix: one `engine_config.rs` shared by the host and the precompiler; wasmtime pinned.
- Source: microapp/CLAUDE.md:138-139, microapp/crates/host/src/engine_config.rs:1-2,8-10.

### 3.7 `go.mod` must be at the repository root
- Symptom: goxisbuilder's build fails.
- Cause: its Dockerfile expects `go.mod` at the root.
- Fix: keep it there, with the app folder passed as `-appdir`.
- Source: cameravms/CLAUDE.md:133-134.

### 3.8 Only one build may use the camera at a time
- Symptom: tests of two agents disturb each other.
- Cause: one camera, several working copies.
- Fix: `bash scripts/camera-lock.sh acquire <who>` before install and test, release after;
  `BUILDER=<name>` gives each copy its own build container and cache.
- Source: microapp/CLAUDE.md:117-121.

## 4. Deploy

### 4.1 An interrupted upload removes the app
- Symptom: after a cancelled install the app is gone from the camera.
- Cause: installing takes over 2 minutes when the camera is busy; cutting it short "leaves no app
  at all".
- Fix: the upload has a 10 minute timeout (`curl -m 600`); let the deploy script finish.
- Source: cameravms/CLAUDE.md:172-173, microapp/CLAUDE.md:144, video_acap/deploy.ps1:32-33.

### 4.2 Unsigned packages are refused
- Symptom: the upload is refused.
- Cause: AXIS OS 12 refuses unsigned apps by default.
- Fix: first `config.cgi?action=set&name=AllowUnsigned&value=true` under
  `/axis-cgi/applications/`, or the switch "Allow unsigned apps" on the Apps page.
- Source: video_acap/deploy.ps1:27-28, video_acap/README.md:41-42.

### 4.3 Answers that look like errors and are not
- Symptom: the script reports an error on stop or start.
- Cause: stopping an app that is not running or not installed gives an error; `Error: 6` on start
  means it already runs.
- Fix: ignore both; only the upload's answer must start with `OK`.
- Source: video_acap/deploy.ps1:29-30,36-37.

### 4.4 `curl -F` with an absolute path on Windows
- Symptom: the upload sends nothing useful.
- Cause: `curl -F` wants a relative path on Windows.
- Fix: `Set-Location $PSScriptRoot` and `-F packfil=@build/<file>.eap`.
- Source: cameravms/CLAUDE.md:174, video_acap/build.ps1:6, video_acap/deploy.ps1:33.

### 4.5 WebSocket tests with curl
- Symptom: the upgrade fails from the command line.
- Cause: curl's defaults.
- Fix: `--http1.1` and Basic auth.
- Source: cameravms/CLAUDE.md:174.

### 4.6 The test ran against the old page
- Symptom: a check after a deploy shows old behaviour.
- Cause: hash-only navigation does not reload a page.
- Fix: reload explicitly after a deploy.
- Source: cameravms/CLAUDE.md:178.

## 5. Native libraries and threading

### 5.1 Callbacks never arrive
- Symptom: axevent or axstorage callbacks are not called.
- Cause: libraries built on GLib deliver callbacks on the GLib main loop; nobody runs it.
- Fix: one thread named "glib" runs the default main loop for the life of the process
  (`main_loop()` behind a `OnceLock`); call it in the package's `open()`. Hand callback data to
  other threads through thread-safe queues.
- Source: microapp/CLAUDE.md:109-110, microapp/crates/host/src/glib.rs:94-110.

### 5.2 A late callback touches freed memory
- Symptom: none recorded; the rule prevents a callback that arrives late from touching freed memory.
- Cause: the callback's user data was a pointer.
- Fix: user data is a number that is looked up in a table, "so a late callback of a released
  subscription finds nothing". Also: a raw pointer is not `Send`, so the loop object is handed to
  its thread as a number.
- Source: microapp/crates/host/src/packages/event.rs:8-9,
  interstream/crates/acap/src/events.rs:67, microapp/crates/host/src/glib.rs:101-102.

### 5.3 axstorage calls from the wrong thread
- Symptom: none recorded; the rule the binding follows.
- Cause: axstorage is asynchronous and delivers its callbacks on the GLib main loop; calls belong
  on the same thread.
- Fix: run every axstorage call as an idle job on the loop thread (`g_idle_add`) and wait for the
  result in steps of 100 ms. Keep a storage set up for the life of the process, not per use: a
  release still under way gets in the way of the next set-up. Release at once when the storage
  announces "exiting".
- Source: microapp/crates/host/src/packages/storage.rs:5-15,442-462,634.

### 5.4 A waiting call cannot be stopped
- Symptom: Stop does nothing while a script is inside a host call.
- Cause: a run cannot be interrupted inside a native call.
- Fix: every wait is done in short steps (100 ms or less; events use 50 ms) and returns when the
  run is cancelled.
- Source: microapp/CLAUDE.md:78-79, microapp/crates/host/src/packages/event.rs:21-22.

### 5.5 Native memory outlives the call
- Symptom: none recorded; the rule every binding follows.
- Cause: strings, lists and errors of a library kept by pointer.
- Fix: copy every string, list and error into Rust and free it at once (`take_error`,
  `take_string`).
- Source: microapp/CLAUDE.md:93-94.

### 5.6 Closing the shared D-Bus connection (Go)
- Symptom: "use of closed network connection".
- Cause: two callers closed the shared `dbus.SystemBus()` under each other.
- Fix: open a private connection with `dbus.ConnectSystemBus` and close that one.
- Source: cameravms/backend/local.go:25-27.

### 5.7 The data hub client blocks on destroy
- Symptom: a close call hangs for a moment.
- Cause: `dh_client_destroy` blocks until running callbacks have returned. A sample is valid only
  during the callback. The headers promise no thread safety.
- Fix: copy the sample in the callback; make every call on a client from the thread that owns it.
  This library needs no GLib main loop.
- Source: microapp/crates/host/src/packages/datahub.rs:8-15,643.

### 5.8 The WebAssembly engine's Rust code needs a random seed import
- Symptom: the engine traps at start.
- Cause: Rust hash maps ask for `wasi:random/insecure-seed`; every WASI import that is not
  provided traps.
- Fix: the host provides that one import.
- Source: microapp/CLAUDE.md:77,215.

## 6. Events

### 6.1 An event sent right after declaring is lost
- Symptom: the first event never arrives.
- Cause: the device registers a declaration a moment later and reports it through the declaration
  callback.
- Fix: wait for the callback before sending. microapp's `declare` waits up to 5 s in 5 ms steps
  and gives "The device did not register the event in time"; interstream's `send` waits up to 3 s
  in 10 ms steps.
- Source: microapp/crates/host/src/packages/event.rs:25-26,103-112,
  interstream/crates/acap/src/events.rs:199-206, interstream/SPEC.md:366-368.

### 6.2 A subscriber misses an event sent at once
- Symptom: a script that subscribes and then sends does not get its own event.
- Cause: the device takes a moment to make a subscription active and the library does not say
  when (measured on AXIS OS 12: 7 to 12 ms).
- Fix: `subscribe` sleeps 100 ms before it returns.
- Source: microapp/crates/host/src/packages/event.rs:23-24,555-558.

### 6.3 The first event can arrive during `subscribe`
- Symptom: an event for a subscription the table does not know yet.
- Cause: the callback can run before `ax_event_handler_subscribe` returns.
- Fix: enter the subscription into the table before the call.
- Source: microapp/crates/host/src/packages/event.rs:543-544.

### 6.4 `ax_event_handler_unsubscribe` blocks
- Symptom: unsubscribe hangs.
- Cause: the plain call "blocks on the main loop, which another thread runs".
- Fix: use `ax_event_handler_unsubscribe_and_notify`.
- Source: microapp/crates/host/src/packages/event.rs:578-586.

### 6.5 A filter with a key the event lacks never matches
- Symptom: a subscription waits forever, without any error.
- Cause: the filter named a key the event does not have (an agent copied `active` from the virtual
  input example onto an Object Analytics event). Only a state has `active`.
- Fix: read the event's real keys first with GetEventInstances (`events()` of `std/vapix`), which
  also gives a ready filter.
- Source: microapp/CLAUDE.md:206-208, microapp/docs/guide.md:61-64.

### 6.6 Events of an app started later are missing from the list
- Symptom: the picker does not show an event of a newly started app.
- Cause: the event list was read earlier.
- Fix: read GetEventInstances again each time the picker opens.
- Source: cameravms/backend/api.go:923-924.

### 6.7 One event per thing that should be picked in a rule
- Symptom: a rule cannot pick one button.
- Cause: one declaration for all buttons.
- Fix: one declaration per button with the button id as a source key and nice names; the camera
  then lists them as "Interactive Stream > Button pressed" with the ids as source values.
- Source: interstream/SPEC.md:354-361, interstream/docs/poc-results.md:15-16.
- Not tested there: a rule of the camera that reacts to one (interstream/docs/poc-results.md:17,69).

### 6.8 Sending must not hold up drawing
- Symptom: none recorded; a design rule.
- Cause: the event call waits (see 6.1).
- Fix: a sender thread with a queue; the render thread never waits for the event system.
- Source: interstream/crates/acap/src/events.rs:10, interstream/SPEC.md:369-370.

## 7. Video and overlay

### 7.1 The player library never starts the element and sets `src` late
- Symptom: after a gap the next clip never starts; an element that played before is paused again.
- Cause: media-stream-library sets the element's source only when the first frames arrive, and
  never calls `play()`. A `v-if` that removed the `video` element in gaps made it worse.
- Fix: keep the `video` mounted, autoplay muted, call `play()` on `onSourceOpen`; when a pipeline
  is stopped before its socket opened, close it when `ready` resolves.
- Source: cameravms/CLAUDE.md:160-162, cameravms/src/video.ts:35-38.

### 7.2 A new source in the same `video` flashes black
- Symptom: changing resolution, profile or sound blanks the tile.
- Cause: the element is reset for the new source.
- Fix: two stacked video elements; the new stream starts in the back one and swaps to the front
  on its first picture (15 s timeout). Archive and broken streams restart in place.
- Source: cameravms/CLAUDE.md:163-165, cameravms/src/components/VideoTile.vue:207.

### 7.3 Recordings arrive at 1x
- Symptom: fast playback does not get faster.
- Cause: the camera sends at normal speed unless asked.
- Fix: the RTSP `PLAY` request carries `Scale: <speed>`; "the camera honours it (4x measured)".
- Source: cameravms/CLAUDE.md:166, cameravms/src/video.ts:55-56.

### 7.4 A stream stops delivering without closing
- Symptom: a frozen picture, no error.
- Cause: the connection stays open.
- Fix: a timer every 2 s; 10 s without `currentTime` progress counts as broken.
- Source: video_acap/player-ui/src/live.js:39-45.

### 7.5 Live retries get the client blocked
- Symptom: the camera blocks the browser after a few failed starts.
- Cause: see 1.3.
- Fix: waits grow to 30 s; streams stop while the tab is hidden; a stream that is not H.264 is
  not retried.
- Source: microapp/CLAUDE.md:157-160, microapp/ui/src/main.js:1171-1175,1191,
  cameravms/src/components/VideoTile.vue:65.

### 7.6 An overlay is cut off or has the wrong size on another stream
- Symptom: a widget drawn for 1920 x 1080 is cut off in a smaller stream, or looks larger there.
- Cause: "One pixel of the buffer is one pixel of each stream"; an overlay matched to the camera
  has one pixel size for all streams.
- Fix: one overlay per stream, sized for that stream and placed by fractions of the picture; ask
  VDO for the open streams. microapp keeps one overlay for all streams and makes the stream size
  an input of the script; its live view asks for the default resolution for that reason.
- Source: microapp/crates/host/src/packages/overlay.rs:5-10, video_acap/src/vdo.rs:4-6,
  video_acap/README.md:132-133, microapp/CLAUDE.md:157-159, microapp/docs/guide.md:95-96.

### 7.7 `axo_match_camera`: the projects disagree
- Symptom: uncertainty which match call to use.
- Cause: interstream's spec quotes the restricted header: `axo_match_camera` "does not work, do
  not use", and matches by stream id (interstream/SPEC.md:72). microapp calls
  `axo_match_camera("1")` for every overlay and it shows on the tested camera
  (microapp/crates/host/src/packages/overlay.rs:7-10,488). video_acap and interstream still call
  it when no stream id is given (video_acap/src/axo.rs:187,
  interstream/crates/acap/src/axo.rs:196).
- Fix: prefer `axo_match_stream_id`; treat `axo_match_camera` as working on the P3265-V with AXIS
  OS 12 but warned against by the header.
- Source: as cited.

### 7.8 Asking VDO for the streams is too slow for the frame loop
- Symptom: the frame loop misses pictures.
- Cause: "asking takes too long for the time between two pictures".
- Fix: a thread of its own asks twice a second; one failed answer changes nothing.
- Source: video_acap/src/bin/videooverlay/player.rs:242-247,
  interstream/crates/acap/src/render.rs:187, interstream/SPEC.md:60.

### 7.9 Drawing with the GPU costs a fixed 14 to 19 ms a frame
- Symptom: full HD GPU drawing takes about 16 ms whatever is drawn.
- Cause: the wait for the GPU (`glFinish`) before the buffer is submitted; the buffers are
  submitted next, so the GPU must be done.
- Fix: fine at 25 updates a second, too much for 50. For small things draw with the CPU: a whole
  1920 x 1080 buffer written by the CPU took 4.9 ms. Do all streams, then wait once.
- Source: video_acap/docs/poc-results.md:63-64,80-81,
  video_acap/src/bin/videooverlay/player.rs:517-518, interstream/SPEC.md:56-57,61.

### 7.10 A full RGBA upload per frame costs the camera's own stream frames
- Symptom: the camera's stream drops to 23.5 or 24.6 pictures a second, with gaps up to 460 ms.
- Cause: a 1920 x 1080 RGBA texture upload takes 9.5 to 9.8 ms per frame.
- Fix: upload luma and half-size chroma planes and convert in a shader (3.8 to 4.0 ms, nothing
  dropped). Never upload full pictures per frame; make sprites once and keep them.
- Source: video_acap/docs/poc-results.md:65-66,74-79, interstream/SPEC.md:58.

### 7.11 Ordinary H.264 does not decode in real time on the CPU
- Symptom: a full HD H.264 high profile clip loses 150 of 1001 pictures at 193 % of a core.
- Cause: software decoding on four Cortex-A53 cores.
- Fix: convert uploads to MPEG-2 without B-frames in a transport stream (0 dropped at about one
  core); constrained H.264 baseline also works. B-frames in MPEG-2 cost more (21 % against 15 %
  of the whole CPU).
- Source: video_acap/docs/poc-results.md:94-103, video_acap/README.md:49-53,143-151.

### 7.12 Only 7 overlays of one app per stream
- Symptom: the 8th overlay on a stream is refused with `TooManyOverlays`.
- Cause: a limit of the device (measured on one model). Across streams no limit was met
  (8 streams x 7 = 56).
- Fix: neighbours share an overlay when there are more things than overlays; the app tries 6,
  then 3, then 1 button overlays when the camera says "too many".
- Source: interstream/docs/poc-results.md:25,63-64, interstream/crates/acap/src/render.rs:35,457.

### 7.13 A new stream stalls every stream
- Symptom: the cursor stands still on all streams for 90 to 320 ms (once 1980 ms) when a stream
  appears.
- Cause: overlays were created and sprites drawn on the render thread.
- Fix (proposed, not built): create and paint on a helper thread; one worker per stream, because
  each stream costs about 2 ms a tick and 8 streams take 16 ms.
- Source: interstream/docs/poc-results.md:51-57.

### 7.14 `axo_get_buffer` can say "wait" or "no stream" in normal operation
- Symptom: a redraw is skipped.
- Cause: `AXO_ERR_WAIT` (3) and `AXO_ERR_NO_STREAM` (4) are normal answers.
- Fix: a change that got no buffer stays wanted and is tried at the next tick; a stream that is
  gone takes its overlays with it. A buffer that was handed out is always submitted. Use 2
  buffers: a submitted buffer stays shown until the next one.
- Source: interstream/SPEC.md:70-71,312, interstream/crates/acap/src/render.rs:617,648,
  video_acap/src/axo.rs:210.

### 7.15 The position reference can only be set at creation
- Symptom: moving an overlay fails.
- Cause: "reference can be set only when overlay is created".
- Fix: set the reference ("channel": -1 to +1) when creating; later set only the position with
  `axo_adjust_overlay`, which needs no redraw and took 0.9 to 1.0 ms a call (longest 9 ms).
- Source: microapp/crates/host/src/packages/overlay.rs:401-408, interstream/SPEC.md:67,295-296,
  interstream/docs/poc-results.md:24.

### 7.16 What is drawn is in every recording
- Symptom: buttons and cursor show up in recordings.
- Cause: an overlay is burnt into the stream.
- Fix: limit the overlay to chosen streams; say so to the user.
- Source: interstream/SPEC.md:230-231,509-511.

### 7.17 Overlays stay in the picture when the app is stopped
- Symptom: none recorded; the aim is that "nothing of ours stays in the picture" when the camera stops the app.
- Cause: nothing removed the overlays before the process ended.
- Fix: handle signals 15 and 2: stop the render thread, call `axo_stop`, exit. (microapp relies
  on the device dropping overlays when the client's connection ends.)
- Source: interstream/crates/acap/src/main.rs:115-122, interstream/SPEC.md:298,
  microapp/crates/host/src/packages/overlay.rs:7-8.

### 7.18 The measuring script disturbed the measurement
- Symptom: 43 of 50 scripted clicks fired.
- Cause: the measuring script blocked the scripted mouse in the same process (and that run also
  had the 1980 ms stall; which of the two it was is not known).
- Fix: run the load generator as its own process.
- Source: interstream/docs/poc-results.md:60-62, interstream/scripts/bench.mjs:47.

### 7.19 Scene metadata has no class at first
- Symptom: `kind` of a tracked object is empty.
- Cause: the scene description sends `class` only once the object is classified. With nothing in
  view an empty frame comes about every 2 s; with an object ten frames a second.
- Fix: handle an empty kind.
- Source: microapp/CLAUDE.md:180-183.

## 8. Storage

### 8.1 A piece of an upload must continue where the file ends
- Symptom: 409 on an upload piece.
- Cause: pieces of at most 4 MB arrive in order: offset 0 starts the file, each further piece
  must start at the file's end.
- Fix: the client continues from the offset the answer names; give `size=` with offset 0 so a
  file that does not fit is refused with 507 before a byte is kept.
- Source: video_acap/src/bin/videooverlay/main.rs:214,241, video_acap/README.md:74-76,102.
- Side fact: the offset makes every upload URL different, which also keeps the client clear of
  the request blocking (video_acap/scripts/upload.mjs:37).

### 8.2 The SD card goes away
- Symptom: a clip on the SD card stops with an error when the card is taken out while it plays.
- Cause: the storage announced that it goes away.
- Fix: give the folder back when the card is about to go away; ask for it again when it is back.
- Source: video_acap/README.md:166, video_acap/src/card.rs:4-6.

### 8.3 An empty SD slot is not a fault
- Symptom: a warning on a camera that works fine with a network share.
- Cause: `disks/list.cgi` always lists the SD slot.
- Fix: hide an empty slot when another storage works; a share that was never set up is not a
  storage of the camera.
- Source: cameravms/CLAUDE.md:69-72,177, cameravms/backend/vapix.go:215.

### 8.4 Settings files half written
- Symptom: none recorded; the rule all projects follow.
- Cause: writing in place.
- Fix: write a file beside it and rename it over (NAVE keeps a `.bak` too).
- Source: interstream/SPEC.md:198-199, cameravms/backend/store.go:88, cameravms/CLAUDE.md:188.

### 8.5 What the camera's own overlay API makes stays
- Symptom: texts and pictures remain in the video after the script ended.
- Cause: `std/overlays` is the camera's own overlay API (dynamicoverlay.cgi and friends), not the
  app's overlay package.
- Fix: a test removes everything it adds. Also: its API error codes (100 to 321) get 1000 added
  so they do not read as HTTP statuses; mask corners are sent as pixels of the largest resolution.
- Source: microapp/CLAUDE.md:200-205.

## 9. UI and testing

Details and code are in `ui-patterns.md`.

### 9.1 A scripted click passes, a real click fails
- Symptom: `element.click()` opened a menu that a real click did not.
- Cause: a `pointerleave` during the menu's insertion closed it.
- Fix: tests click with `Input.dispatchMouseEvent`; menus close on an outside pointerdown or
  Escape, never on pointerleave.
- Source: cameravms/CLAUDE.md:157-159, cameravms/src/components/VideoTile.vue:361-362,
  microapp/scripts/uicheck.mjs:7,66-69.

### 9.2 A child component jumps to a wrong place (Vue)
- Symptom: a tile with the class `menu` jumped to 232x12.
- Cause: a child component's root element gets the parent's scoped styles.
- Fix: specific root class names.
- Source: cameravms/CLAUDE.md:154-156.

### 9.3 Headless Edge reports the page as hidden
- Symptom: the live view check fails now and then.
- Cause: the live view stops while the page is hidden.
- Fix: run the check once more.
- Source: microapp/CLAUDE.md:161-162.

### 9.4 A UI check disturbs somebody's work
- Symptom: runs start and stop on the camera while the owner works there.
- Cause: the check drives the real app.
- Fix: do not run it against the camera then; take the camera lock.
- Source: microapp/CLAUDE.md:162-163,120-121.

### 9.5 The dev proxy keeps a run alive
- Symptom: a script keeps running after the browser was closed.
- Cause: under `npm run dev:camera` the Vite proxy keeps the run's stream open, so the host does
  not see that nobody reads it.
- Fix: press Stop. On the camera itself a run ends about 15 s after nobody reads its output.
- Source: microapp/CLAUDE.md:212-213,72-73.

### 9.6 A camera claims PTZ and refuses it
- Symptom: an error toast on a fixed camera.
- Cause: "PTZ disabled": digital PTZ switched off.
- Fix: that is "no PTZ", a state, not an error.
- Source: cameravms/CLAUDE.md:175-176, cameravms/backend/ptz.go:446.

### 9.7 Hold to move floods the camera
- Symptom: the client is blocked while holding a PTZ button.
- Cause: a stream of equal requests.
- Fix: one move on press (with a 15 s safety timeout on the camera) and one stop on release.
- Source: cameravms/src/components/PtzControls.vue:11-13, cameravms/backend/ptz.go:25-34.

### 9.8 A change that takes many requests is cut off by the browser
- Symptom: a rule is left half replaced.
- Cause: a rule save is about seven requests to one camera URL; with pacing it can take a minute
  and the browser stops waiting.
- Fix: the backend finishes the change even if the request is cancelled (context without cancel,
  2 minute timeout).
- Source: cameravms/backend/api.go:888-891.

### 9.9 Screenshots of real cameras
- Symptom: none technical.
- Cause: real pictures "show people and homes".
- Fix: screenshots only from fake data.
- Source: cameravms/CLAUDE.md:213-214.

### 9.10 Monaco hover is cut off
- Symptom: the "View Problem" row of a hover is not visible.
- Cause: Monaco fixes the hover's height before it adds that row.
- Fix: `height: auto` for the hover in the stylesheet.
- Source: microapp/CLAUDE.md:142-143.

### 9.11 Scripts are ES modules
- Symptom: a syntax error on a top-level `return`.
- Cause: a module has no top-level `return`.
- Fix: if/else or a function.
- Source: microapp/CLAUDE.md:211, microapp/docs/guide.md:15-16.

## 10. Working with AI agent tools

### 10.1 Heredocs get mangled
- Symptom: quotes and backslashes change in a file written from a heredoc (`\b` became a
  backspace in a README once).
- Cause: the Bash tool mangles heredocs that contain quotes or backslashes.
- Fix: write files with the Write tool; put larger patch scripts in a `.py` file and run it with
  `python -I`.
- Source: cameravms/CLAUDE.md:179-180, microapp/CLAUDE.md:31-32.

### 10.2 Secrets and build output in commits
- Symptom: none yet.
- Cause: credentials files live in the project folder.
- Fix: commit only when the owner asks; never commit `camera.env`, `.env`, `backend/dev.json`,
  `build/`, the built UI.
- Source: microapp/CLAUDE.md:30, cameravms/CLAUDE.md:221-222.

### 10.3 Em dashes
- Symptom: none technical.
- Cause: owner's rule.
- Fix: no em dashes anywhere: UI texts, docs, comments. Use a colon, a comma or two sentences.
- Source: microapp/CLAUDE.md:12-13.

### 10.4 A binding without complete documentation fails the build
- Symptom: the build fails on a doc comment.
- Cause: the interface file is the single source of truth; every function needs a summary,
  `@param`, `@error` and exactly one `@example`.
- Fix: complete the comment.
- Source: microapp/CLAUDE.md:23-24,85-88.

### 10.5 Measurements claimed without being made
- Symptom: none; a habit worth keeping.
- Cause: specs mix measured and assumed numbers.
- Fix: say for every number whether it is measured, a target or unknown, and name the device;
  list what was not tested.
- Source: interstream/SPEC.md:28-29, interstream/docs/poc-results.md:66-70,
  video_acap/docs/poc-results.md:44-52.

## 11. Read in Axis's issue trackers and examples

Read in December 2026 in the issues and discussions of Axis's public repositories and in the
sources of `acap-native-sdk-examples`. Nothing in this part was measured by the kit unless the
entry says so: treat each as a known report and try it. Short names of the sources: NE =
`AxisCommunications/acap-native-sdk-examples`, NS = `acap-native-sdk`, CV =
`acap-computer-vision-sdk-examples`, RS = `acap-rs`, A3 = `acap3-examples`; `#n` is an issue,
`D#n` a discussion.

### 11.1 An app built with a newer SDK does not start on an older AXIS OS
- Symptom: the app installs and never runs. The system log: `/usr/lib/libc.so.6: version
  'GLIBC_2.38' not found`, or the same for `libm`, `libstdc++` (`GLIBCXX_3.4.30`).
- Cause: the C library of a device is the one of its AXIS OS, and the SDK links against the one of
  its own AXIS OS. Axis's rule: an app runs on the AXIS OS of its SDK or later.
- Fix: the kit builds with SDK 12.11 and still runs on 11.11, because a Rust binary that links
  only the C library asks for old versions of its functions (measured: `examples/events` asks for
  at most `GLIBC_2.34`, and AXIS OS 11.11.245 runs it). A crate with C code (a bundled sqlite,
  zstd, ring) can ask for more. `build` prints the newest version the binary asks for and stops
  when it is above 2.34 while `minOs` is below 12.11.
- Source: NE D#59, NS#23, NE#97, NE#194, NE#272, NE#275.

### 11.2 An underscore in the app's name
- Symptom: `param.cgi?action=update` answers `# Error: Error setting 'root.Foo.bar.X'` for an app
  named `Foo_bar`; the camera's settings dialog for the app shows only "Oops".
- Cause: an old part of the device turns the underscore into a dot. Axis will not change it.
- Fix: `new` takes lower-case letters and digits only; `build` warns about a name with `_`. A
  parameter name with `_` could not be changed in the camera's own settings dialog on older
  11.11 builds (fixed in 12.0 and in the latest 11.11).
- Source: A3#61, NE D#224, NE#332.

### 11.3 Several event handlers in one app
- Symptom: every declaration gets the number 1; events are mixed up.
- Cause: more than one `AXEventHandler` was made.
- Fix: `Events::open` makes the handler once per app and gives it to every later call.
- Source: A3#201, A3 D#172.

### 11.4 A key of the type ReferenceToken is a number on older AXIS OS
- Symptom: `AXEventErrorIncompatibleValue`, "The value found is not of the expected type", for
  keys such as `InputToken`, `RelayToken`, `Token`, `Source`.
- Cause: before AXIS OS 12.6 the device holds these as int although the event list calls them
  text.
- Fix: reading asks the value's real type first (`acapkit-event` does). A filter with a chosen
  value for such a key sends text: on 11.11 and 12.0 to 12.5 it may match nothing. **Not tried.**
  Filter without the value and compare after reading.
- Source: NE#329.

### 11.5 `ax_parameter_get` leaks for a parameter that does not exist
- Symptom: memory grows slowly.
- Cause: a bug in the library below AXIS OS 12.7.
- Fix: do not ask in a loop for a name that may be missing.
- Source: NS#76, NE D#394.

### 11.6 The app's user may not read a system parameter
- Symptom: `Authorization failure: client with UID=999 is not allowed to get parameter.`
- Cause: the parameter is readable by operators, and the app's user is in no such group.
- Fix: the reported fix is the group `operator` (`.group("operator")` on the `App`). **Not
  tried** with the kit, which reads such values through `param.cgi` (`Params::through`).
- Source: NE D#389.

### 11.7 A rule of the camera does not react to an app's event
- Symptom: the event shows in the list, a rule with it as condition never fires.
- Cause (found by a user, not confirmed by Axis): every topic key needs the namespace `tnsaxis`
  or `tns1`, no value may be NULL, and at least one value must change from one event to the next.
- Fix: the kit sets namespaces and nice names. A stateless event without data keys sends nothing
  that changes: give it a counter (`.data("count", "Count", 0)`) when a rule should react to it.
  A rule on a kit event was **not tried**.
- Source: NE D#377, NE D#226, NE#368.

### 11.8 The video system gives another size than asked, or none
- Symptom: `Unable to find a suitable buffer for 1280x720 NV12` (CV25), `Create stream failed:
  Invalid argument` (a size above the sensor), a picture with swapped or sheared sides.
- Cause: raw pictures (YUV, RGB) exist only in the sizes the channel lists for that format, and
  the list for raw formats ends at what Axis recommends, below the largest encoded size. With the
  picture rotated by 90 or 270 degrees the video system still reports the unrotated width and
  height.
- Fix: `Capture` reads the smallest and largest raw picture of the channel and brings the wanted
  size between them, in its own shape and with even sides (measured on the P3265-V, where any
  even size from 160 x 90 to 1920 x 1080 is given as asked). On a camera turned by 90 or 270
  degrees its sizes were **not tried**.
- Source: NE#461, NE#182, NE D#451, NE#378, Axis's example `vdo-larod/app/channel_util.c`.

### 11.9 Overlays that silently do not show
- Symptom: every call succeeds and nothing is in the picture.
- Cause: a device that warns "Not enough power, product requires PoE class 4 or higher" hides app
  overlays. One capture mode of one camera (5 MP 4:3 with WDR) failed with
  `com.axis.Overlay2.Error.Internal`.
- Fix: none in code; look at the device's own warnings first.
- Source: NE#13, A3#114, A3#220.

### 11.10 Chips without the overlay library
- Symptom: `libaxoverlay.so.1: cannot open shared object file`.
- Cause: Axoverlay and Axoverlay 2 exist on ARTPEC-7, -8 and -9 only. Ambarella chips (S5L, CV25,
  CV75) have the Bounding Box API instead (`libbbox`, group `video`), which the kit has no crate
  for.
- Fix: `acapkit-axo` reports "missing" there and the app runs without overlays.
- Source: A3#221, NE D#372, Axis's API table.

### 11.11 The log leaves repeated lines out
- Symptom: `Last message '...' repeated 6 times, suppressed by syslog-ng`.
- Cause: the log service drops lines that repeat.
- Fix: a check that counts log lines must make every line different.
- Source: NE#111.

### 11.12 Why an install was refused
- Symptom: the camera's page says only "Unable to install".
- Cause: the reason is in the system log, for example `acapctl error 80: Invalid application
  manifest`. Limits that were reported: 100 MB per upload before AXIS OS 11.1, about 90 MB of
  flash for apps on some models, no install onto the SD card.
- Fix: after a refused `deploy` read the device's log. Never add `embeddedSdkVersion` to a
  manifest: an ARTPEC-6 device with 11.11 then refuses the package ("require at least version
  3.0").
- Source: NE#210, NE#327, NE#48, NE#60.

### 11.13 What an app's user cannot do
- Symptom: `permission denied` for a port below 1024, for `iptables`, for a socket in `/var/run`;
  `mkdir: read-only file system` outside the app's folder.
- Cause: since AXIS OS 12.0 no app runs as root; the app's user has no extra rights, and the
  root file system is read-only. `/tmp` does not survive a restart.
- Fix: keep data in `localdata` (`acapkit-data`), listen on a high port behind the camera's proxy.
- Source: NE D#145, NE D#179, CV#206, A3#75.

### 11.14 A 32-bit build for the wrong kind of ARM
- Symptom: SIGILL (illegal instruction) on an i.MX6 device.
- Cause: a Rust target with NEON or thumb makes C code assume a floating point unit the chip does
  not have.
- Fix: the kit builds `armv7-unknown-linux-gnueabihf`. Do not change the target.
- Source: RS#251.

### 11.15 An event that arrives while its subscription ends
- Symptom: memory grows in an app that subscribes and unsubscribes often.
- Cause: the callback owns every event it is given (`ax_event_free`), also one that comes after
  the app stopped listening.
- Fix: `acapkit-event` frees it (since December 2026).
- Source: Axis's example `axevent/subscribe_to_event`.

### 11.16 Overlays drawn for streams nobody sees them in
- Symptom: more overlays than viewers; the device's limit of overlays is reached early.
- Cause: a stream asked for with `"overlays": "off"`, such as the app's own pictures for
  analysis, is listed like any other.
- Fix: `Vdo::streams` says for each stream whether it takes overlays, and `acapkit-axo` draws
  only for those (since December 2026). Measured on the P3265-V: the streams of viewers still
  get their overlays, and a stream that `Capture` made is listed with overlays off. The same
  list showed a stream of channel 0 (160 x 90) that the camera makes for itself. Axis's example follows streams through the events of stream 0 with the filter "overlay".
- Source: Axis's example `axoverlay2/app/axoverlay2.c`.

### 11.18 Giving a storage back: the order
- Symptom: `ax_storage_release_async` answers "Releasing storage is already in progress", or its
  callback never comes.
- Cause: the subscription was ended (`ax_storage_unsubscribe`) before the release, or right
  after it and before the device answered.
- Fix: release, wait for the callback, then unsubscribe. `acapkit-storage` does this when the
  app stops. Measured on the P3265-V.
- Source: the kit's own measurement, December 2026.

### 11.17 Licences of what is inside the binary
- Symptom: none technical.
- Cause: the binary holds the code of other crates (`libloading`, `flate2`, Rust's own library),
  whose licences ask for their notice in every copy.
- Fix: `build` appends the licence files of every crate inside the binary, and a notice for
  Rust's library, to the package's `LICENSE` (`tools/notices.sh`). A crate without a licence
  file gets a warning in the build and its licence by name.
- Source: RS#270.

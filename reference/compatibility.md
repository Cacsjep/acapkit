# Compatibility: what each part needs from the device and the manifest

One table for an agent that has to answer "will this run on that camera, and what must the manifest
say". Read it before adding a crate to an app.

How to read it:

- **Tried on** is the only column that is measured. Everything was tried on one device: AXIS
  P3265-V (ARTPEC-8, 64-bit ARM), AXIS OS 12.11.147. "12.11" in that column means this device.
- `examples/events` was also tried on other devices in December 2026; section 1a has them. "11.11"
  in the column means the two devices with AXIS OS 11.11 there (32-bit ARM).
- **Needs at least** is what Axis documents or what the manifest forces. Where it says "not known"
  the library is older than every device the kit targets, and no lower bound was looked up.
- **The kit writes** names the `App` call that makes the build put the entry into `manifest.json`.
  Never write the manifest by hand.

## 1. The app as a whole

| Fact | Value |
| --- | --- |
| Architecture | `aarch64` (64-bit ARM) and `armv7hf` (32-bit ARM). `"arch"` in `acap.json` names what `build` makes: one name or a list, `aarch64` when it is left out. `build <app> --arch armv7hf` (or `--arch aarch64,armv7hf`) builds something else once. One package per architecture, `*_aarch64.eap` and `*_armv7hf.eap`; `deploy` asks the device what it is and sends the one that fits. Each architecture has its own build image (`acapkit-build`, `acapkit-build-armv7hf`), made on the first build. Which a device is: `Architecture` in `basicdeviceinfo.cgi`. ARTPEC-6, ARTPEC-7 and i.MX6 devices are `armv7hf`; ARTPEC-8, ARTPEC-9 and Ambarella CV25 and CV75 are `aarch64` |
| Manifest schema | `2.2.0`, written by the build. Axis ties schema 2.0.0 to AXIS OS 12.10 and 2.2.0 to 12.11 |
| `compatibleOsVersions` | `[{ "min": <minOs from acap.json>, "max": "99" }]`. A device refuses to install the app on an OS below `min` only from AXIS OS 12.10 on (Axis); an older one does not look at the field. Axis's own examples write `"max": "13"`; whether the signing service minds `"99"` was **not tried** |
| Lowest `minOs` the kit's own apps use | `12.0` (`examples/events`, the template). Measured: AXIS OS 11.11.245 installs and runs a package with a schema 2.2.0 manifest, and it did so although the package said `min` 12.0. So `min` did not stop the install there; do not count on it to keep an app off an older device. AXIS OS before 11.11 is **not tried** |
| `examples/hub` | `minOs` 12.11, because of the Device Data Hub |
| AXIS OS 13 | Measured on an M2048-LE with 13.0.122: an unsigned package is refused (`upload.cgi` answers `Error: 2`), and "allow unsigned apps" cannot be switched on (`config.cgi` answers "gdbus call failed"). So nothing of the kit ran there: a signed package is needed and was **not tried**. Axis: AXIS OS 13 has no "allow unsigned apps" any more. It takes a signed package, or an unsigned one when the Developer Mode app Axis makes for that one device is installed and the `vendorId` is the same (**not tried**). It requires a schema 2 manifest (the kit has it) and no longer has the Message Broker. All of it: `versions.md`, part 3 |
| `vendorId` | ten hexadecimal digits, given out by Axis (manifest schema 2). `new` takes nothing else, `build` warns about another |
| App name | lower-case letters and digits. `new` refuses `_`, `build` warns: the camera's own parameter pages break on it (`pitfalls.md` 11.2) |
| C library | `build` prints the newest version of the C library the binary asks for and stops above `GLIBC_2.34` while `minOs` is below 12.11. Measured: the examples ask for 2.34 on both architectures, and AXIS OS 11.11.245 runs that (`pitfalls.md` 11.1) |
| Linked libraries | only `libc`, `libm`, `libdl`, `libpthread`, `librt`, `libgcc_s` (and the loader). `build` reads the binary and stops when it needs any other |
| Pages in the binary | `build` compiles with the feature `embed`: the pages are part of the binary. Every app has that feature in its `Cargo.toml` (`embed = []`, from the template); `cargo run` on a PC serves no pages |
| Where cargo runs | `build`: in the kit's container (Docker). `cargo test`, `site`: on this machine |
| Local port | one per app, the third value of `App::new`. Two apps with the same port on one camera: the second does not start |
| Vendor | `vendor` and `vendorId` in `acap.json` are the author's. `new` asks for them and has no default |
| Libraries of the device | opened at run time (`acapkit-dl`), never linked. A missing one does not stop the app: the part says why in `api/view/info`, and `ak-status` shows it |
| Signed package | not made by the kit: Axis signs packages at https://www.axis.com/support/acap-signing, also for open source authors who are not Axis partners (said by the owner, not tried with the kit). `deploy` switches "allow unsigned apps" on. On AXIS OS 12 that setting exists; a device that refuses unsigned apps needs a signed package. A signed file added to a release as `signed_<file>.eap` is the one the app's website offers (the name is read from the owner's other projects; installing a signed package was not tried with the kit) |
| Web page | served by the app behind the camera's reverse proxy at `/local/<appName>/`; no inline scripts, nothing from another host (`platform.md`) |

## 1a. Devices `examples/events` was tried on

Measured in December 2026 with `deploy`, `camcheck --write` and `logs`.

| Device | Chip, architecture | AXIS OS | Result |
| --- | --- | --- | --- |
| P3265-V | ARTPEC-8, `aarch64` | 12.11.147 | everything |
| Q1700-LE | ARTPEC-6, `armv7hf` | 11.11.245 | everything but overlays: the page, live video (H.264, 1280 x 720), declaring, sending and watching events, the event list, settings, files (5 MB sent and read back), parameters and their callback, the log. Overlays are missing, with the reason in `api/view/info` |
| M3057-PLVE Mk II (a fisheye camera) | ARTPEC-7, `armv7hf` | 11.11.245 | the same. The camera has only square sizes: `<ak-live>` asked for 1280 x 720, got 400, and then played the camera's default (2016 x 2016) |
| A9210 (an I/O relay module, no video) | i.MX6SX, `armv7hf` | 12.11.157.2 | nothing ran: the device refuses unsigned packages (`Error: 2`) and `config.cgi` answers "API disabled". **Not tried** with a signed package |
| M2048-LE | Ambarella CV75, `aarch64` | 13.0.122 | nothing ran: AXIS OS 13 takes signed packages only. **Not tried** with a signed package |

What AXIS OS 11.11 does not have (measured on both devices):

- `ax_event_handler_unsubscribe_and_notify` in `libaxevent.so.1`. `acapkit-event` then ends a
  subscription with `ax_event_handler_unsubscribe`, called on the main loop's thread.
- `axo_suggest_detailed_format` and `axo_props_set_z_priority` in the overlay library: the
  Axoverlay 2 functions the kit draws with are not there, so `acapkit-axo` and `acapkit-gl` report
  "missing" and the app runs without overlays.
- The app's user may not read `root.Network.Bonjour.FriendlyName` with `libaxparameter` (a warning
  in the log); `param.cgi` gives it.

**Not tried** on any of these: `examples/hub`, `acapkit-storage` with a card (none had one),
`acapkit-vdo` (`Capture`, `Feed`), `acapkit-larod`, `acapkit-gl`, a device with 12.x on 32-bit ARM
that takes unsigned packages, a radar.

## 2. Crate by crate

| Crate | Library on the device | Manifest entry | The kit writes it with | Needs at least | Tried on |
| --- | --- | --- | --- | --- | --- |
| `acapkit-http` | none | `acapPackageConf.configuration.reverseProxy`, one entry per user level; `settingPage` | the route table itself (`.get`, `.post`, ..) | reverse proxy in the manifest: AXIS OS 11.8 (Axis; 11.11 measured) | 12.11, 11.11 |
| `acapkit-data` | none | none. Files go to `localdata/` of the app | | any | 12.11, 11.11 |
| `acapkit-json`, `acapkit-sys`, `acapkit-assets`, `acapkit-dl` | none | none | | any | 12.11 |
| `acapkit-glib` | `libglib-2.0.so.0` | none | | not known | 12.11 |
| `acapkit-vapix` | `libgio-2.0.so.0` | `resources.dbus.requiredMethods`: `com.axis.HTTPConf1.VAPIXServiceAccounts1.GetCredentials` | `.dbus(acapkit_vapix::DBUS_METHOD)` | VAPIX service account for apps: AXIS OS 11.6 (Axis; 11.11 measured) | 12.11, 11.11 |
| `acapkit-event` | `libaxevent.so.1`, `libglib-2.0.so.0` | none for declaring, sending and subscribing. Listing the camera's events goes through `acapkit-vapix` and needs its entry | `.dbus(acapkit_vapix::DBUS_METHOD)` for the list | AXIS OS 11.11 (measured; older not tried) | 12.11, 11.11 |
| `acapkit-param` | `libaxparameter.so.1` | none to use it. `acapPackageConf.configuration.paramConfig` to have parameters made at install | `.param(name, default, type)` | AXIS OS 11.9 (Axis: Native SDK 1.13; 11.11 measured) | 12.11, 11.11 |
| `acapkit-storage` | `libaxstorage.so.1`, `libglib-2.0.so.0` | `resources.linux.user.groups`: `storage` | `.group("storage")` | Native SDK 1.11 (Axis). Chips (Axis): ARTPEC-7, -8, -9, CV25, CV75, i.MX 6SoloX | 12.11, SD card. Network share **not tried** |
| `acapkit-vdo` | `libvdostream.so.1`, `libglib-2.0.so.0`, `libgobject-2.0.so.0` | none was needed on 12.11 (measured). Axis's examples ask for the group `video` for raw pictures since SDK 12.10, and its notes say "some VDO functions require" it: add `.group("video")` when a device refuses, and say so here. On AXIS OS 13 **not tried** | `.group("video")` | Native SDK 1.0 (Axis). Chips (Axis): ARTPEC-7, -8, -9, CV25, CV75 | 12.11. `Capture` and `Feed` (the camera's pictures as pixels): NV12 at 640 x 360, 1280 x 720 and 1920 x 1080, 30 a second, brightness plane only; `Feed` opening the stream again after its size changed; sizes outside what the channel gives (see the notes). **Not tried**: a camera turned by 90 or 270 degrees, the colour plane, `Pixels::Grey`, a restart of the video system itself. `Pixels::Rgb` and `Pixels::Jpeg`, `Frame::planes`, the time stamps of a frame and the changes of a running stream (`set_fps`, `set_jpeg`) were added for the GenICam Camera Bridge. Measured on 12.11 (P3265-V, December 2026, by the GenICam Camera Bridge): `Capture::start` opens streams of `Pixels::Nv12`, `Pixels::Grey` and `Pixels::Jpeg` (320 x 240, 640 x 360, 1280 x 720 and 1920 x 1080); it refuses `Pixels::Rgb` there. `Frame::planes` of NV12 gives both planes, the colour plane with real values; JPEG pictures are whole baseline JFIF streams. The time stamps of a frame grow from picture to picture, and the UTC one matches the clock of a PC on the same network. `set_fps` on a running stream changes its rate (20 to 5 a second, measured on the pictures' time stamps), `set_jpeg` its compression without a restart (at 1280 x 720 a picture grew from about 109 kB to 467 kB). RGB pictures are **not tried**: no device at hand opens them |
| `acapkit-axo` | `libaxoverlay2.so.2` | `resources.overlay.enabled: true` | `.overlay()` | Axoverlay 2: signatures from SDK 12.11.0. AXIS OS 11.11 does not have these functions (measured): the part reports "missing" there. Axis documents Axoverlay 2 from AXIS OS 12.10 on, for ARTPEC-7, -8 and -9 only: an Ambarella device (CV25, CV75) has no overlay library and gets "missing" too (read, **not tried**). `Layers` and `Stage` draw only for streams that take overlays | 12.11. `Stage::write` (an app's own pixels on every stream): the whole picture and an area, on 1920 x 1080 and 1280 x 720 streams at once |
| `acapkit-gl` | `libEGL.so.1`, `libGLESv2.so.2`, and what `acapkit-axo` and `acapkit-vdo` need | `resources.overlay.enabled: true`, `resources.linux.user.groups`: `gpu` | `.overlay()` and `.group("gpu")` | a GPU with OpenGL ES 3 and `EGL_EXT_image_dma_buf_import`; ARTPEC-8 has one, other chips **not tried**. Axis lists OpenGL ES for ARTPEC-7, -8, -9, not for Ambarella chips, and not for ARTPEC-9 PTZ models that need the GPU themselves | 12.11, ARTPEC-8 (Vivante GC8000ULVX): `Stage::draw` with one texture, and a canvas |
| `acapkit-license` | none (Ed25519 in Rust, the crate `ed25519-dalek`). The serial number through `acapkit-vapix` | the one of `acapkit-vapix` for the serial number | `.dbus(acapkit_vapix::DBUS_METHOD)` | any | **not tried** on a device: `cargo test` and the gallery only (license.md) |
| `acapkit-cairo` | `libcairo.so.2` | none | | Native SDK 1.0; listed for ARTPEC-7, -8, -9 only (Axis) | 12.11 |
| `acapkit-jpeg` | `libturbojpeg.so.0` (libjpeg-turbo) | none | | not known. Axis does not list the library for apps: the Native SDK 12.11.0 holds `turbojpeg.h` and `libturbojpeg.pc` (version 3.1.3) but not the library file, so nothing promises it on a device. The crate uses only functions libjpeg-turbo has had since 1.4. Where the library is missing, `Jpeg::open()` fails with a sentence | 12.11 (the library opens; RGB pictures with a pitch encoded, 4:4:4, and read again on a PC). Decoding on a device, gray pictures and 32-bit ARM **not tried** |
| `acapkit-datahub` | `libdevice-data-hub-client-c.so.0` | `resources.deviceDataHub.enabled: true`; for a topic of its own an `accessControlList` entry | `.data_hub()`, `.data_hub_topic(name, readers)` | **AXIS OS 12.11**, manifest schema 2.2.0; ARTPEC-7, -8, -9, Ambarella CV25, CV75 (Axis) | 12.11 |
| `acapkit-larod` | `liblarod.so.1` | `resources.deepLearningProcessor`: enabled, not required | `.dlpu()` | larod 3, AXIS OS 10.7 (Axis), with device names, not chip numbers; signatures from SDK 12.11.0. Chips with a processor: ARTPEC-8, -9, CV25, CV75, some ARTPEC-7; a model is made per chip (`larod.md`). A device with a deep learning processor for speed, `cpu-tflite` runs without one | 12.11, ARTPEC-8 (`axis-a8-dlpu-tflite`): a detector of 320 x 320, 8 ms a run when the processor is free; 70 loads and drops through one connection; two models of one connection on two threads; `Larod::convert` (NV12 to RGB, smaller, a crop) on `cpu-proc`, `axis-a8-gpu-proc` and `axis-a8-dlpu-proc`. **Not tried**: ARTPEC-9, CV25, CV75, a 32-bit device, a device without a deep learning processor, AXIS OS 11.11 and 13 |

Notes:

- `acapkit-param`: the library lets an app read only some groups of the device (`root.Brand`,
  `root.Properties`, a few more) and set none. `Params::through(vapix)` sends the others through
  `param.cgi`, which then needs the `acapkit-vapix` entry. Measured values: `storage-and-params.md`
  section 5.1.
- `acapkit-vapix`: requests go to the device's local address with the service account. What a
  request may do is what the service account may do; no user password is involved.
- `acapkit-datahub`: every fact, the topics of the device and the errors: `datahub.md`.
- `acapkit-larod`: device names, what a model must bring, and why a run may wait: `larod.md`.
- What each AXIS OS from 11.11 to 13 has, which chip has which library, and the APIs of Axis the
  kit has no crate for (Bounding Box, audio, recordings, certificates, Axis's license key, serial port):
  `versions.md`.
- `acapkit-param`: Axis names the groups `admin`, `operator` and `viewer` as the way to read
  system parameters with the library (`.group("operator")`). **Not tried**; the kit reads them
  through `param.cgi`.
- `acapkit-storage`: when the app is stopped, updated or removed, `acapkit_sys::stop::then` first
  gives every set-up storage back and ends the subscription, as Axis's example does. Measured on
  the P3265-V with its SD card: the device unmounts the app's area and answers within 20 ms, and
  the card is ready again after the next start. An app must call `stop::listen()` and
  `stop::then(..)` for this (the template does). The order matters: the subscription is ended
  after the device answered; ended before, the answer never comes.
- `acapkit-vdo`: `Capture` brings the wanted size into what the channel gives for raw pictures
  (`Vdo::raw_sizes`, `fit`). Measured on the P3265-V: the channel says 160 x 90 to 1920 x 1080;
  any even size between is given as asked, also another shape (1000 x 1000, 360 x 640); 3840 x
  2160 and 641 x 361 were refused with "Invalid argument" and 64 x 36 with "Invalid height 36
  (min 64)" before, and give 1920 x 1080, 640 x 360 and 160 x 90 now. A camera turned by 90 or
  270 degrees was **not tried** (`Vdo::rotation` says how far it is turned; the dev camera says
  180).
- The package's `LICENSE` is the project's licence, and `build` appends the licence files of
  every crate inside the binary and a notice for Rust's own library (`tools/notices.sh`).
  Measured: the example's package names `cfg-if`, `libloading` and Rust's library. In a project
  the kit's crates are listed with the kit's licence.

## 3. Web components

| Component | Talks to | Needs |
| --- | --- | --- |
| `ak-live` | the camera's own video over WebSocket (`rtsp-over-websocket`) | a logged-in user of the camera, viewer or above. H.264 tried; H.265, sound, Firefox and Safari **not tried** |
| `ak-ptz` | `/axis-cgi/com/ptz.cgi` | a device with PTZ and an operator. On the dev camera (no PTZ) it shows "none"; movement on a real PTZ device is **not tried** |
| `ak-log` | `/axis-cgi/admin/systemlog.cgi` | an administrator |
| `ak-event-picker`, `ak-event-log` | the app (`acapkit-event` routes) | an operator |
| `ak-params` | the app (`acapkit-data` or `acapkit-param` routes) | the level of the address in `src` to change (`admin` in docs/llms.txt). A user below it is given the same address of a lower level and can only read, when the app added the routes with a lower read level |
| `ak-files` | the app (`acapkit-data` file routes) | the same: `admin` to change, a lower level lists and downloads |
| `ak-status` | the app (`api/view/info`) and the camera's own device information (`basicdeviceinfo.cgi`, `getAllUnrestrictedProperties`) | a viewer. Measured on 12.11: a viewer account gets both |
| everything else | nothing | a browser with custom elements; tried in Chromium (Edge) only |

## 4. User levels

A route's level is part of its address (`api/view/..`, `api/op/..`, `api/admin/..`) and is checked
by the camera, not by the app: the build writes one reverse proxy entry per level with `access`
`viewer`, `operator` or `admin`. Tried on 12.11 with a user of each level.

## 5. When this table is wrong or does not say

Try it on a device, then change this file in the same commit as the code. If the kit itself is
what does not work or lacks something, open a pull request at
https://github.com/Cacsjep/acapkit (see `CLAUDE.md`, "When something does not work or is missing").

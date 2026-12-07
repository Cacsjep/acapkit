# Compatibility: what each part needs from the device and the manifest

One table for an agent that has to answer "will this run on that camera, and what must the manifest
say". Read it before adding a crate to an app.

How to read it:

- **Tried on** is the only column that is measured. Everything was tried on one device: AXIS
  P3265-V (ARTPEC-8, 64-bit ARM), AXIS OS 12.11.147. Nothing was tried on an older OS, on AXIS OS
  13, on another chip or on 32-bit ARM.
- **Needs at least** is what Axis documents or what the manifest forces. Where it says "not known"
  the library is older than every device the kit targets, and no lower bound was looked up.
- **The kit writes** names the `App` call that makes the build put the entry into `manifest.json`.
  Never write the manifest by hand.

## 1. The app as a whole

| Fact | Value |
| --- | --- |
| Architecture | `aarch64` only. The build makes one package, `*_aarch64.eap`. No armv7hf |
| Manifest schema | `2.2.0`, written by the build. Axis ties schema 2.0.0 to AXIS OS 12.10 and 2.2.0 to 12.11 |
| `compatibleOsVersions` | `[{ "min": <minOs from acap.json>, "max": "99" }]`. The device refuses to install the app on an OS below `min` |
| Lowest `minOs` the kit's own apps use | `12.0` (`examples/events`, the template). **Everything in the kit was tried on AXIS OS 12.11 only.** Whether a device with an OS before 12.11 installs a schema 2.2.0 manifest is **not tried**: the owner has one camera. cameravms ships that way. Until someone tries it, say `minOs` 12.11 for an app that must not fail at install, or try the package on the older device and write the result here |
| `examples/hub` | `minOs` 12.11, because of the Device Data Hub |
| AXIS OS 13 | **not tried**. Axis: AXIS OS 13 requires a schema 2 manifest (the kit has it) and no longer has the Message Broker |
| Linked libraries | only `libc`, `libm`, `libdl`, `libpthread`, `librt`, `libgcc_s` (and the loader). `build` reads the binary and stops when it needs any other |
| Pages in the binary | `build` compiles with the feature `embed`: the pages are part of the binary. Every app has that feature in its `Cargo.toml` (`embed = []`, from the template); `cargo run` on a PC serves no pages |
| Where cargo runs | `build`: in the kit's container (Docker). `cargo test`, `site`: on this machine |
| Local port | one per app, the third value of `App::new`. Two apps with the same port on one camera: the second does not start |
| Vendor | `vendor` and `vendorId` in `acap.json` are the author's. `new` asks for them and has no default |
| Libraries of the device | opened at run time (`acapkit-dl`), never linked. A missing one does not stop the app: the part says why in `api/view/info`, and `ak-status` shows it |
| Signed package | not made by the kit: Axis signs packages at https://www.axis.com/support/acap-signing, also for open source authors who are not Axis partners (said by the owner, not tried with the kit). `deploy` switches "allow unsigned apps" on. On AXIS OS 12 that setting exists; a device that refuses unsigned apps needs a signed package. A signed file added to a release as `signed_<file>.eap` is the one the app's website offers (the name is read from the owner's other projects; installing a signed package was not tried with the kit) |
| Web page | served by the app behind the camera's reverse proxy at `/local/<appName>/`; no inline scripts, nothing from another host (`platform.md`) |

## 2. Crate by crate

| Crate | Library on the device | Manifest entry | The kit writes it with | Needs at least | Tried on |
| --- | --- | --- | --- | --- | --- |
| `acapkit-http` | none | `acapPackageConf.configuration.reverseProxy`, one entry per user level; `settingPage` | the route table itself (`.get`, `.post`, ..) | reverse proxy in the manifest: AXIS OS 11.x, exact version not known | 12.11 |
| `acapkit-data` | none | none. Files go to `localdata/` of the app | | any | 12.11 |
| `acapkit-json`, `acapkit-sys`, `acapkit-assets`, `acapkit-dl` | none | none | | any | 12.11 |
| `acapkit-glib` | `libglib-2.0.so.0` | none | | not known | 12.11 |
| `acapkit-vapix` | `libgio-2.0.so.0` | `resources.dbus.requiredMethods`: `com.axis.HTTPConf1.VAPIXServiceAccounts1.GetCredentials` | `.dbus(acapkit_vapix::DBUS_METHOD)` | VAPIX service account for apps: AXIS OS 11.x, exact version not known | 12.11 |
| `acapkit-event` | `libaxevent.so.1`, `libglib-2.0.so.0` | none for declaring, sending and subscribing. Listing the camera's events goes through `acapkit-vapix` and needs its entry | `.dbus(acapkit_vapix::DBUS_METHOD)` for the list | not known | 12.11 |
| `acapkit-param` | `libaxparameter.so.1` | none to use it. `acapPackageConf.configuration.paramConfig` to have parameters made at install | `.param(name, default, type)` | not known | 12.11 |
| `acapkit-storage` | `libaxstorage.so.1`, `libglib-2.0.so.0` | `resources.linux.user.groups`: `storage` | `.group("storage")` | not known | 12.11, SD card. Network share **not tried** |
| `acapkit-vdo` | `libvdostream.so.1`, `libglib-2.0.so.0`, `libgobject-2.0.so.0` | none | | not known | 12.11. `Capture` and `Feed` (the camera's pictures as pixels): NV12 at 640 x 360, 1280 x 720 and 1920 x 1080, 30 a second, brightness plane only; `Feed` opening the stream again after its size changed. **Not tried**: the colour plane, `Pixels::Grey`, a restart of the video system itself |
| `acapkit-axo` | `libaxoverlay2.so.2` | `resources.overlay.enabled: true` | `.overlay()` | Axoverlay 2: signatures from SDK 12.11.0; whether an older OS has `.so.2` is not known | 12.11. `Stage::write` (an app's own pixels on every stream): the whole picture and an area, on 1920 x 1080 and 1280 x 720 streams at once |
| `acapkit-gl` | `libEGL.so.1`, `libGLESv2.so.2`, and what `acapkit-axo` and `acapkit-vdo` need | `resources.overlay.enabled: true`, `resources.linux.user.groups`: `gpu` | `.overlay()` and `.group("gpu")` | a GPU with OpenGL ES 3 and `EGL_EXT_image_dma_buf_import`; ARTPEC-8 has one, other chips **not tried** | 12.11, ARTPEC-8 (Vivante GC8000ULVX): `Stage::draw` with one texture, and a canvas |
| `acapkit-cairo` | `libcairo.so.2` | none | | not known | 12.11 |
| `acapkit-datahub` | `libdevice-data-hub-client-c.so.0` | `resources.deviceDataHub.enabled: true`; for a topic of its own an `accessControlList` entry | `.data_hub()`, `.data_hub_topic(name, readers)` | **AXIS OS 12.11**, manifest schema 2.2.0; ARTPEC-7, -8, -9, Ambarella CV25, CV75 (Axis) | 12.11 |
| `acapkit-larod` | `liblarod.so.1` | `resources.deepLearningProcessor`: enabled, not required | `.dlpu()` | larod 3 (device names, not chip numbers); signatures from SDK 12.11.0. A device with a deep learning processor for speed, `cpu-tflite` runs without one | 12.11, ARTPEC-8 (`axis-a8-dlpu-tflite`): a detector of 320 x 320, 8 ms a run when the processor is free. **Not tried**: ARTPEC-9, a device without a deep learning processor |

Notes:

- `acapkit-param`: the library lets an app read only some groups of the device (`root.Brand`,
  `root.Properties`, a few more) and set none. `Params::through(vapix)` sends the others through
  `param.cgi`, which then needs the `acapkit-vapix` entry. Measured values: `storage-and-params.md`
  section 5.1.
- `acapkit-vapix`: requests go to the device's local address with the service account. What a
  request may do is what the service account may do; no user password is involved.
- `acapkit-datahub`: every fact, the topics of the device and the errors: `datahub.md`.
- `acapkit-larod`: device names, what a model must bring, and why a run may wait: `larod.md`.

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

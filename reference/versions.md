# AXIS OS versions, chips, and what Axis offers

What an app author must know before promising that an app runs on a device: what each AXIS OS
from 11.11 to 13 has, which chip has which library, and which APIs of Axis the kit has no crate
for.

Unlike the rest of this folder, this file is mostly **read, not measured**: from Axis's
documentation at developer.axis.com/acap (version 13) and developer.axis.com/acap/12, the manifest
schema 2.3.0, the pages at developer.axis.com/computer-vision, and Axis's examples
(`AxisCommunications/acap-native-sdk-examples`, the state of November 2026), all read in December
2026. A sentence that the kit measured says "measured" and names the device. Everything else is
what Axis writes, and was not tried.

## 1. Which SDK, which AXIS OS

- The kit builds with ACAP Native SDK 12.11.0 (`Dockerfile`). Axis's rule: a package runs on the
  AXIS OS of its SDK or later, and "if you want an ACAP application to be compatible with older
  AXIS OS, you need to choose an SDK for an older AXIS OS".
- The kit goes below that on purpose. It works because the binary links nothing but the C
  library and opens every device library at run time. Measured: `examples/events` on AXIS OS
  11.11.245 (`compatibility.md`, 1a). The risk that is left is the C library itself: see
  `pitfalls.md` 11.1 and the check in `build`.
- A package built with SDK 13 does not run on AXIS OS 12 ("It is not compatible with AXIS OS 12
  LTS"). A package built with an older SDK may run on AXIS OS 13 when it keeps the rules of
  part 3. So one package for 11.11, 12 and 13 must come from an SDK 12 build, as the kit's does.
- SDK 12.11.1 exists (a security release for AXIS OS 12.11.147). The kit pins 12.11.0.
- SDK 13 uses `axisecp/acap-native-sdk:13.0.0-<arch>-ubuntu26.04`, and its packaging tool stops
  when `min` of `compatibleOsVersions` is below 13.

## 2. What came when

| AXIS OS | What an app sees |
| --- | --- |
| 10.7 | larod 3 (devices by name) |
| 11.4 | the larod error -15, "no power" |
| 11.6 | the VAPIX service account for apps (`GetCredentials`) |
| 11.8 | the reverse proxy in the manifest (schema 1.5.0) |
| 11.9 | `axparameter` in the Native SDK (1.13) |
| 11.11 (LTS) | Bounding Box API (SDK 1.15). The last AXIS OS for ARTPEC-6, and the last with root for apps |
| 12.0 | no app runs as root; unsigned packages are refused unless "Allow unsigned apps" is switched on |
| 12.1 | event declarations from templates are deprecated |
| 12.2 | ARTPEC-9; the video setting `square` |
| 12.3 | password parameters are masked in the camera's settings dialog |
| 12.4 | `ax_event_handler_unsubscribe_and_notify`; a fix for time on 32-bit ARM; `larodExportModel`; the video settings `resolution` and `timestamp.type` |
| 12.5 | PipeWire for audio |
| 12.6 | manifest schema 1.8.0: `runMode` `respawnOnFailure`, `conditionalGroups`; event keys of the type ReferenceToken are text as the list says |
| 12.7 | `larodBuildTensorDims`, `larodBuildTensorPitches`, `larodConvertVmemFdToDmabuf`; the video setting `image.fit`; a fix for a leak in `ax_parameter_get`; parameter changes in the audit log |
| 12.8 | `vdo_stream_rgb_new`, `vdo_stream_nv12_new`, `vdo_stream_y800_new` |
| 12.9 | AV1 on ARTPEC-9; `ax_parameter_add` takes a full name too |
| 12.10 | Axoverlay 2 (documented from here on); manifest schema 2.0.0 with `compatibleOsVersions`, which devices check from here on; the Device Data Hub as a beta; OpenSSL 3.5 (no TLS 1.1); Axis's examples start to ask for the group `video` |
| 12.11 (LTS) | the Device Data Hub (not compatible with the beta); manifest schema 2.2.0; recording APIs and PTZ control over WebSocket; CV75. Deprecated: the old Axoverlay, axhttp, the PTZ and Audio APIs |
| 13.0 | part 3 |

What this means for an app that must still run on 11.11:

- Bound by the kit and newer than 11.11: `ax_event_handler_unsubscribe_and_notify` (optional,
  with a fallback) and all of Axoverlay 2 (the part is "missing" on 11.11, measured). Everything
  else the kit binds exists since SDK 1.0 to 1.13.
- A function from a row after 11.11 goes into the `optional { .. }` block of `library!`.
- `ax_parameter_add`: give the short name, not the full path.
- The old Axoverlay (`axoverlay.h`, with the D-Bus methods `com.axis.Graphics2.*` and
  `com.axis.Overlay2.*`) is the only documented overlay on 11.11. The kit has no crate for it.
- The Device Data Hub does not exist there. Its forerunner, the Message Broker, is gone in 13.

## 3. AXIS OS 13

Nothing of the kit ran on AXIS OS 13 yet. What Axis says changed:

- **Signing.** The switch "Allow unsigned apps" is gone (measured on an M2048-LE with 13.0.122:
  `config.cgi` answers "gdbus call failed", `upload.cgi` answers `Error: 2`). A device takes a
  signed package, or an unsigned one when the **Developer Mode app** is installed: a package Axis
  makes for one device (its serial number) and one vendor, at
  https://www.axis.com/support/developer-mode-acap for everyone, in the ACAP Service Portal for
  partners. The unsigned app's `vendorId` must be the one of the Developer Mode app. Removing the
  Developer Mode app removes every unsigned app.
- **Signing service.** https://www.axis.com/support/acap-signing, also for authors who are not
  partners. It takes manifests of schema 2 only, checks them against the newest schema 2, and is
  where the vendor and its `vendorId` come from.
- **vendorId.** Ten hexadecimal digits (`^[A-Fa-f0-9]{10}$`) in schema 2. `new` takes nothing
  else; `build` warns about another one.
- **Manifest.** Schema 2.0.0 or later and `compatibleOsVersions` are required (the kit writes
  2.2.0 and the field). Schema 1 and `package.conf` are refused. A deep learning processor and
  overlays must be declared (`.dlpu()`, `.overlay()` do that). Groups, D-Bus methods and the user
  come from fixed lists (part 5).
- **Upgrading a device from 12 to 13** is rolled back when an installed app breaks these rules.
  Apps installed before AXIS OS 12.8 must be installed again on 12.8 or later first.
- **Removed:** the Message Broker, larod 1 and 2 and the `.larod` model format, apps in
  containers, apps on the SD card, `vdo_frame_get_fd`, `vdo_frame_get_is_last_buffer`,
  `vdo_frame_get_opaque`, `vdo_frame_set_header_size`, the crop settings of a video channel.
  ARTPEC-6 is in no API list any more. The kit binds none of the removed functions.
- **Added:** the D-Bus API `com.axis.Certificate1` (schema 2.3.0), `bbox_channels` and
  `bbox_global_new`, the video error 21 (no video), AV1 and AVIF.
- **Memory.** Axis names what all apps together can count on, for cameras with 2 GB, ARTPEC-8 or
  -9 and one sensor: 300 MB at 2 to 5 megapixels, 220 MB at 8 megapixels, 100 MB less with Axis
  Cloud Connect.
- **Scripts in a package** (post-install, pre-uninstall) must start with `#!/bin/sh`, be
  executable, end within 5 minutes, and a failure fails the install. The kit packs none.
- **Still open for the kit:** whether a group is needed for pictures of the video system
  (`video`), whether `liblarod.so.1` keeps its name, whether `"max": "99"` in
  `compatibleOsVersions` is accepted by the signing service (Axis's examples write `"max": "13"`
  and call `max` "a safety guard" against versions that were not tried).

## 4. Chips

| Chip | Architecture | AXIS OS | Overlays | Models (larod) | GPU for apps |
| --- | --- | --- | --- | --- | --- |
| ARTPEC-6 | `armv7hf` | up to 11.11 | old Axoverlay | none | none |
| i.MX 6SoloX, i.MX 6ULL | `armv7hf` | Axis's notes: 11.11; an A9210 (i.MX6SX) had 12.11 (measured) | none (no video) | none | none |
| ARTPEC-7 | `armv7hf` | 12, 13 | Axoverlay, Axoverlay 2, Bounding Box | some devices (Edge TPU or GPU), CPU | OpenGL ES, OpenCL |
| ARTPEC-8 | `aarch64` | 12, 13 | Axoverlay, Axoverlay 2, Bounding Box | processor (DLPU), CPU | OpenGL ES, OpenCL |
| ARTPEC-9 | `aarch64` | from 12.2 | Axoverlay, Axoverlay 2, Bounding Box | processor (DLPU), CPU | OpenGL ES, OpenCL; not on PTZ models that need the GPU themselves |
| Ambarella S5, S5L | `aarch64` | up to 11.11 | Bounding Box only | none | none |
| Ambarella CV25 | `aarch64` | 12, 13 | Bounding Box only | processor (CVflow), CPU | none |
| Ambarella CV75 | `aarch64` | from 12.11 | Bounding Box only | processor, CPU | none |

- Cairo, OpenGL ES, OpenCL and both Axoverlays are listed for ARTPEC-7, -8 and -9 only. So on an
  Ambarella device `acapkit-axo`, `acapkit-gl` and probably `acapkit-cairo` report "missing"
  (**not tried**; the kit met a CV75 only with AXIS OS 13).
- The video system (`acapkit-vdo`) and larod are listed for ARTPEC-7, -8, -9, CV25 and CV75.
- The names of larod's devices and the model each chip takes: `larod.md`.
- Low-memory models (M1134, M1135, P7304) have the GPU switched off for apps.
- Some devices have no video at all (I/O modules, radars, speakers): every video part is then
  "missing", and the Message Broker or Data Hub library can be absent too.

## 5. The manifest, as schema 2.3.0 allows it

`build` writes the manifest; this is what it may contain, for the day a call on `App` is added.

- `appName`: a letter, then letters, digits and `_`, 26 at most. The kit takes lower-case letters
  and digits (`pitfalls.md` 11.2).
- `vendorId`: ten hexadecimal digits.
- `runMode`: `once`, `respawn`, `respawnOnFailure` (from schema 1.8.0, AXIS OS 12.6), `never`.
- `architecture`: `all` (a package without a binary, such as a shell script), `aarch64`,
  `armv7hf`.
- Groups of the app's user (`.group(..)`): `admin`, `operator`, `viewer` (for reading system
  parameters with `libaxparameter`), `audiod`, `pipewire` (audio), `gpu` (OpenGL ES, OpenCL),
  `hidraw`, `ptzadm`, `sdk`, `storage` (`libaxstorage`), `video` (Bounding Box; Axis's examples
  also ask for it for raw pictures of the video system). No other group is accepted.
  `conditionalGroups` asks for a group without failing the install where the device lacks it
  (from AXIS OS 12.6); the kit has no call for it yet.
- D-Bus methods (`.dbus(..)`): `com.axis.HTTPConf1.VAPIXServiceAccounts1.GetCredentials`, and
  methods under `com.axis.Graphics2`, `com.axis.Overlay2`, `com.axis.PTZ2`,
  `com.axis.RecordingNotify1`, `com.axis.RecordingPlayback1`, `com.axis.RecordingSearch1`,
  `com.axis.Certificate1.CertSet`. They need the app's own user: a manifest with a `user` part is
  refused ("acapctl error 80: Invalid application manifest"). The kit writes no `user`.
- `resources.overlay` and `resources.deepLearningProcessor` take `required`. With `true` the
  install fails on a device without the part. The kit writes the overlay without it and the
  processor with `false`: the app starts everywhere and says itself what is missing.
- Reverse proxy entries: `access` is `admin`, `operator`, `viewer` or `anonymous`; the target is
  `http://`, `ws://`, `fcgi://` or `unix:/path`.
- Parameters (`paramConfig`): a name is a letter, then letters, digits and `_`, 32 at most.
- Data Hub topics: lower-case parts with dots, at least three, not starting with `com.axis`;
  a user name is lower-case (`acap-<appName>`), which is one more reason for a lower-case name.
- `compatibleOsVersions`: devices check it from AXIS OS 12.10 on. Measured: 11.11.245 installed a
  package that said `min` 12.0.
- Fields the kit cannot write today: `runOptions`, `vendorUrl`, `appId` with `copyProtection`,
  `httpConfig` (FastCGI), a `settingPage` other than the redirect page, post-install and
  pre-uninstall scripts, extra files beside the binary (`acap-build -a`). Add a key to
  `acap.json` or a call to `App` in the kit when an app needs one.

## 6. What Axis offers and the kit has no crate for

When an app needs one of these, it is a new part of the kit (`CLAUDE.md`, "When something does
not work or is missing"), not code inside the app.

| API | On the device | Manifest | Since | Chips | Note |
| --- | --- | --- | --- | --- | --- |
| Bounding Box | `libbbox` (`bbox.h`) | group `video` | AXIS OS 11.11 | ARTPEC-7, -8, -9, CV25, CV75 | Boxes per view area, coordinates 0 to 1. The only way to draw on Ambarella chips. `bbox_new` takes a variable number of arguments, which `library!` cannot declare as it is |
| Axoverlay (old) | `libaxoverlay` | D-Bus `com.axis.Graphics2.*`, `com.axis.Overlay2.*` | SDK 1.0 | ARTPEC-6 to -9 | Deprecated since 12.11. The way to overlays on 11.11 |
| Audio | PipeWire (`libpipewire-0.3`) | group `pipewire` | 12.5 | devices with audio | Has a main loop of its own, not GLib's |
| Recordings | D-Bus `com.axis.RecordingSearch1`, `RecordingPlayback1`, `RecordingNotify1` | the methods | 12.11 | all | Needs a card with recordings |
| PTZ control | a WebSocket of the device (`ws://127.0.0.12/vapix/ws/v1`), state on Data Hub topics | `GetCredentials` | 12.11 | ARTPEC-9, ARTPEC-7 | `<ak-ptz>` uses `ptz.cgi` |
| Certificates | D-Bus `com.axis.Certificate1` | `com.axis.Certificate1.CertSet.*`, schema 2.3.0 | 13.0 | all | Keys stay in the device's secure chip; 10 sets per app |
| License key | `liblicensekey` and a part that is linked in | `copyProtection.method: "axis"`, `appId` | SDK 1.0 | all | The linked part breaks the kit's rule that nothing is linked: a decision before a crate |
| Serial port | `libaxserialport` | Axis's example: group `admin` | SDK 1.11 | ARTPEC-7, -8, -9 | |
| FastCGI | the camera's web server | `httpConfig`, or a proxy target `fcgi://` | SDK 1.6 | all | No port of the app's own |
| OpenCL | `libOpenCL` | group `gpu` | SDK 1.0 | ARTPEC-7, -8, -9 | OpenCL 1.2 |
| HTTPS to other hosts | `libcurl`, `libssl` of the device | none | 11.10 | all | Versions change with AXIS OS. The kit has no client for other hosts and no TLS |
| Message Broker | `libmdb` | group `metadata` | 11.9 to 12.11 | not every device | Gone in 13: use the Data Hub |
| More of larod and of the video system | | | | | Pre-processing, pictures as model input without a copy, encoded streams, snapshots, RGB: listed in `larod.md` and `video.md` |

No C API exists for I/O ports, PTZ or focus: they are VAPIX calls (`acapkit-vapix`).

## 7. Facts of the platform that fit nowhere else

- **A device with a proxy set.** `HTTP_PROXY`, `HTTPS_PROXY` and `NO_PROXY` reach an app as
  environment variables. The local address of the camera's API, 127.0.0.12, must be in the
  device's "No proxy" list, or the app's own VAPIX calls go to the proxy.
- **VAPIX service accounts.** At most 200 on a device, and gone after a restart: fetch one at
  every start and keep it in memory only (`acapkit-vapix` does).
- **Parameters are not private.** An operator reads them over VAPIX, another app in the same
  group can change them, and changes are written to the audit log unless the type is `password`.
  They survive an update of the app; a changed default does not reach a device that already has
  the app.
- **The log.** Lines of the level debug are not in the camera's web log, only in
  `journalctl -t <appName>`. The name given to `openlog()` must stay the app's name, or
  `systemlog.cgi?appname=` shows nothing.
- **The app is a service.** systemd starts it: it must not fork into the background. It is
  stopped with SIGTERM.
- **Flash wears out.** Write to `localdata` when something changed, not on a timer.
- **Time on 32-bit ARM.** SDK 13 builds with a 64-bit time by default, SDK 12.0 to 12.3 were
  wrong and fixed in 12.4. What a Rust binary for `armv7hf` does after 2038 was **not tried**.
- **Libraries in the SDK image that Axis does not list** "are likely to be removed". The kit
  opens some of the device at run time (cairo, EGL, GLES, GLib): each reports "missing" when it
  is gone, which is the reason nothing is linked.
- **Debugging.** A debugger server needed root and ended with AXIS OS 12.0. From 11.11 on there
  is a developer mode that gives SSH as the app's user; on 13 it is the Developer Mode app of
  part 3.

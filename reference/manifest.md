# manifest.json for a native ACAP

What the five manifests of the four projects contain, field by field, with the mistakes that cost time.
Everything here was read from these files:

| App | Manifest | Lines |
| --- | --- | --- |
| Overlay Bench | video_acap/app/manifest.json | 46 |
| Video Overlay | video_acap/player-app/manifest.json | 47 |
| Interactive Stream | interstream/app/manifest.json | 39 |
| Micro Services | microapp/app/manifest.json | 89 |
| NAVE | cameravms/backend/manifest.json | 28 |

Facts about Axis products that these projects did not establish are not recorded here.

## 1. A complete example

The largest manifest (microapp/app/manifest.json:1-89), with the vendor values replaced by
placeholders and the topic list shortened:

```json
{
  "schemaVersion": "2.2.0",
  "resources": {
    "dbus": {
      "requiredMethods": [
        "com.axis.HTTPConf1.VAPIXServiceAccounts1.GetCredentials"
      ]
    },
    "linux": { "user": { "groups": ["storage"] } },
    "overlay": { "enabled": true },
    "deviceDataHub": {
      "enabled": true,
      "accessControlList": [
        {
          "topics": ["acap.microservices.topic1", "acap.microservices.topic2"],
          "usernames": ["acap-microservices"],
          "operations": ["all"]
        }
      ]
    }
  },
  "acapPackageConf": {
    "setup": {
      "appName": "microservices",
      "friendlyName": "Micro Services",
      "vendor": "<vendor e-mail>",
      "vendorId": "<vendor id>",
      "version": "1.2.0",
      "runMode": "respawn",
      "compatibleOsVersions": [{ "min": "12.0", "max": "99" }]
    },
    "configuration": {
      "settingPage": "redirect.html",
      "paramConfig": [
        { "name": "Greeting", "default": "hello", "type": "string" }
      ],
      "reverseProxy": [
        { "apiPath": "ui", "target": "http://localhost:2719", "access": "admin" },
        { "apiPath": "api", "target": "http://localhost:2719", "access": "admin" }
      ]
    }
  }
}
```

The smallest (interstream/app/manifest.json:1-39) has only `schemaVersion`, `resources.overlay`,
`setup` and `configuration` with `settingPage` and two `reverseProxy` entries.

## 2. What differs between the five

| Field | overlaybench | videooverlay | interstream | microservices | nave |
| --- | --- | --- | --- | --- | --- |
| `friendlyName` | Overlay Bench | Video Overlay | Interactive Stream | Micro Services | NAVE |
| `version` | 0.7.0 | 0.7.0 | 0.1.0 | 1.2.0 | 0.1.3 |
| `runMode` | never | respawn | respawn | respawn | respawn |
| `compatibleOsVersions[0].min` | 12.11 | 12.11 | 12.11 | 12.0 | 12.0 |
| `resources.linux.user.groups` | gpu | gpu, storage | absent | storage | absent |
| `resources.overlay.enabled` | true | true | true | true | absent |
| `resources.dbus.requiredMethods` | absent | absent | absent | GetCredentials | GetCredentials |
| `resources.deviceDataHub` | absent | absent | absent | 16 topics | absent |
| `paramConfig` | absent | absent | absent | `Greeting` | absent |
| local port in `reverseProxy` | 2723 | 2724 | 2725 | 2719 | 2718 |
| `access` values used | admin | admin | admin | admin | operator, admin |

Sources: video_acap/app/manifest.json:3-43, video_acap/player-app/manifest.json:3-44,
interstream/app/manifest.json:3-36, microapp/app/manifest.json:3-86, cameravms/backend/manifest.json:3-25.

Fields that none of the five use: `architecture`, `httpConfig`, `installation`, `copyProtection`.
What happens without them was not tested separately; the packages build and install as they are.
The architecture in the `.eap` file name comes from the SDK image the package is built in
(all Rust builds use the aarch64 image, see build.md).

## 3. Top level

### schemaVersion

All five: `"schemaVersion": "2.2.0"` (line 2 of each manifest).

- SDK 12.11.0 bundles schema 2.2.0 ("schema 2.2.0 (bundled in SDK 12.11)", interstream/SPEC.md:408).
  video_acap and interstream build with that SDK and copy nothing.
- SDK 12.5.0 does not bundle it. NAVE's Dockerfile says: "SDK 12.5.0 bundles manifest schemas up to
  1.7.4 only, but the manifest needs 2.2.0 for compatibleOsVersions" (cameravms/Dockerfile:4-5).
  Both projects that build with 12.5.0 keep `application-manifest-schema-v2.2.0.json` in the
  repository root and copy it into the image:

  ```
  COPY application-manifest-schema-v2.2.0.json /opt/axis/acapsdk/axis-acap-manifest-tools/schema/schemas/v2/
  ```

  (microapp/Dockerfile:25, cameravms/Dockerfile:70). The comments name Axis' guide "Use newer
  manifest schema in old SDK" as the source of this step (microapp/Dockerfile:2-3,
  cameravms/Dockerfile:5-6).
- Consequence for a `.dockerignore`: video_acap ignores everything (`*`, video_acap/.dockerignore:2)
  because its image copies no file. An image that copies the schema file cannot do that.

### resources is a top-level key

`resources` sits beside `acapPackageConf`, not inside it. "acap-build rejects it inside"
(microapp/CLAUDE.md:214). interstream's spec repeats the rule (interstream/SPEC.md:432-433).
All five manifests have it at line 3.

## 4. resources

### resources.linux.user.groups

| Group | Who has it | Needed for | Source |
| --- | --- | --- | --- |
| `storage` | videooverlay, microservices | axstorage (SD card, network share): "The app needs the group \"storage\" in its manifest." | video_acap/src/card.rs:2, video_acap/player-app/manifest.json:8, microapp/app/manifest.json:12 |
| `gpu` | overlaybench, videooverlay | Drawing with the GPU (EGL and OpenGL ES into the overlay buffer). interstream's spec lists "the group `gpu`" as a cost of the GPU variant and leaves it out: "No group `gpu` (nothing uses the GPU), no `storage` (no SD card)". | interstream/SPEC.md:343, interstream/SPEC.md:432, video_acap/app/manifest.json:7 |

No source file of video_acap states the `gpu` requirement in a comment; what fails without the group
is not verified.

### resources.overlay.enabled

`"overlay": { "enabled": true }` is in every app that opens axoverlay: overlaybench, videooverlay,
interstream, microservices (video_acap/app/manifest.json:11-13, video_acap/player-app/manifest.json:12-14,
interstream/app/manifest.json:4-6, microapp/app/manifest.json:16-18). NAVE draws no overlay and has
no such key. What the library answers without the key is not verified.

### resources.dbus.requiredMethods

```json
"dbus": { "requiredMethods": ["com.axis.HTTPConf1.VAPIXServiceAccounts1.GetCredentials"] }
```

(microapp/app/manifest.json:4-8, cameravms/backend/manifest.json:4-6.) This is what lets the app ask
the camera for a service account and call the camera's own API from inside
(microapp/crates/host/src/packages/vapix.rs:5, cameravms/backend/local.go:20). Without the entry
microapp shows its `vapix` package as not available (microapp/crates/host/src/packages/vapix.rs:273).
The call itself is described in vapix-inside-app.md.

**Methods the schema does not list.** Schema 2 lists the D-Bus names an app may ask for (2.2.0:
`Graphics2`, `HTTPConf1...GetCredentials`, `Overlay2`, `RecordingNotify1`, `RecordingPlayback1`,
`RecordingSearch1`), and `acap-build` refuses any other. Schema 1 took any name. The device is
less strict than the SDK: tried on an AXIS P3265-V (ARTPEC-8, AXIS OS 12.11 or later) with the
video object detection library (`libvideo-object-detection-subscriber.so.0`, in the SDK's sysroot
and on the device, but in no list of APIs for new apps):

- without an entry, `video_object_detection_subscriber_subscribe` returns -5 (not authorised);
- a manifest of schema 2.2.0 with `com.axis.VideoObjectDetection1.Scene.SubscribeSocket`,
  `.UnsubscribeSocket` and `.GetAll`, packed with `acap-build --disable-manifest-validation`,
  installs, and the library delivers its scenes;
- the same app with a manifest of schema 1.11.0 (no `vendorId`, no `compatibleOsVersions`,
  `embeddedSdkVersion` 3.0) was refused at the upload with error 27, with and without those methods.

The kit does this with `"dbusUnlisted": ["com.axis.VideoObjectDetection1."]` in `acap.json`: the
manifest is checked without the methods that begin so and packed with them. Not tried: another
device, a signed package (Axis may refuse to sign one).

AXIS OS 13 is stricter than 12. Tried on an AXIS Q1726 (ARTPEC-9, AXIS OS 13.0.122) with the
Developer Mode app installed:

- a package whose manifest names the methods is refused at the install with code 54: the device
  checks the manifest against schema 2.3.0, which lists the same few methods as the SDK;
- the same app without them installs, and the library answers -5: at the install the device writes
  the manifest's `requiredMethods` into a policy of the app that only root can change, and the
  service looks the caller up there.

So one package cannot ask for such a method and install on AXIS OS 13. `"dbusUnlistedPackage":
"os12"` in `acap.json` makes the build pack two: the usual one without the methods, checked against
the schema as any, and `<file>_os12.eap` with them. The app is the same binary in both; it opens
the library at run time and says so when the service answers -5.

### resources.deviceDataHub

microservices only (microapp/app/manifest.json:19-49): `enabled: true` and one access control entry
with `topics` (16 names, `acap.microservices.topic1` to `acap.microservices.topic16`), `usernames`
(`acap-microservices`, that is `acap-` plus the `appName`) and `operations` (`all`).

- "AXIS OS 12 (seen on 12.11) gives an app exactly the topics its manifest names, with no wildcard,
  so a script cannot invent a name there. Keep in step with the manifest."
  (microapp/crates/host/src/packages/datahub.rs:46-49). That is why sixteen fixed names are listed.
- The device refuses the connection when the manifest does not enable the Device Data Hub
  (microapp/crates/host/src/packages/datahub.rs:499).
- Publishing on a topic that is not listed fails with an authorization error; the device's own text
  does not say why, so the host adds the list of allowed names
  (microapp/crates/host/src/packages/datahub.rs:284-285).

### What needs no entry

interstream declares and sends events (axevent) and opens an outgoing TCP connection with no manifest
entry for either: "Neither source app needs a manifest entry for axevent or for an outgoing TCP
connection." (interstream/SPEC.md:433-435). microapp reads video with VDO and has no VDO entry
(microapp/app/manifest.json:3-50).

## 5. acapPackageConf.setup

### appName

Lower case, no separators: `overlaybench`, `videooverlay`, `interstream`, `microservices`, `nave`.
One name is used in four places, so they must agree:

| Use | Example | Source |
| --- | --- | --- |
| URL segment of the app | `https://<camera>/local/<appName>/ui/` | video_acap/deploy.ps1:39 |
| `package=` of the application endpoints | `control.cgi?action=start&package=<appName>` | video_acap/deploy.ps1:30,37 |
| `appname=` of the system log | `systemlog.cgi?appname=<appName>` | video_acap/deploy.ps1:40 |
| name of the binary in the package | `cp "$BIN" "$STAGE/interstream"`; `[[bin]] name = "interstream"` | interstream/scripts/build.sh:28, interstream/crates/acap/Cargo.toml:7-8 |
| the mount the app strips from request paths | `const MOUNT: &str = "/local/microservices/";` | microapp/crates/host/src/main.rs:22 |
| user name of the app on the device data hub | `acap-microservices` | microapp/app/manifest.json:42 |
| axparameter application name | `open(app_name)` | microapp/crates/host/src/packages/param.rs:71 |

### friendlyName and the .eap name

The package file name is made by `acap-build` from `friendlyName` (spaces become `_`), the version
(dots become `_`) and the architecture. Seen on disk:

| friendlyName, version | File |
| --- | --- |
| Video Overlay 0.7.0 | `Video_Overlay_0_7_0_aarch64.eap` |
| Overlay Bench 0.7.0 | `Overlay_Bench_0_7_0_aarch64.eap` |
| Interactive Stream 0.1.0 | `Interactive_Stream_0_1_0_aarch64.eap` |
| Micro Services 1.2.0 | `Micro_Services_1_2_0_aarch64.eap` |
| NAVE 0.1.3 (goxisbuilder adds the SDK) | `NAVE_0_1_3_aarch64_sdk_12.5.0.eap` |

(Folders video_acap/build, interstream/build, microapp/build, cameravms/build; the NAVE suffix is
added at cameravms/Dockerfile:102-104.) The deploy scripts depend on this naming: video_acap picks
`build/Video_Overlay_*.eap` or `build/Overlay_Bench_*.eap` (video_acap/deploy.ps1:15-16).

### vendor and vendorId

The four Rust apps share one vendor e-mail and one `vendorId`; NAVE uses a second pair
(video_acap/app/manifest.json:19-20, cameravms/backend/manifest.json:12-13). The values are not
repeated here. The projects record no rule about what the camera does with them.

### version

Three numbers, `x.y.z`. The manifest does not read it from anywhere else, so every release edits
several files by hand:

| Project | Places |
| --- | --- |
| video_acap | both manifests (line 21, line 22), `Cargo.toml` `[package] version` (video_acap/Cargo.toml:4) |
| interstream | manifest line 14, `[workspace.package] version` (interstream/Cargo.toml:6) |
| microapp | manifest line 57, `[workspace.package] version` (microapp/Cargo.toml:6), `ui/package.json` (microapp/ui/package.json:4) |
| NAVE | manifest line 14, `package.json` (cameravms/package.json:4); `CHANGELOG.md` and the git tag `v<x.y.z>` per the release workflow (cameravms/.github/workflows/build.yaml:117-121) |

The Rust apps report `CARGO_PKG_VERSION` in `api/info`, so a manifest that is ahead of `Cargo.toml`
shows two different versions (the Apps page shows the manifest's).

### runMode

- `respawn`: the camera starts the app and restarts it when it ends. All apps that offer a service
  use it (video_acap/player-app/manifest.json:23, interstream/app/manifest.json:15,
  microapp/app/manifest.json:58, cameravms/backend/manifest.json:15).
- `never`: only the benchmark app (video_acap/app/manifest.json:22). It runs when started by hand or
  by `control.cgi?action=start`.

`deploy.ps1` always calls `action=start` after the upload, for both modes (video_acap/deploy.ps1:37).
Whether an upload alone starts a `respawn` app is not verified.

### compatibleOsVersions

```json
"compatibleOsVersions": [{ "min": "12.11", "max": "99" }]
```

- `min` is `12.11` where the bindings were written against SDK 12.11.0 (video_acap, interstream) and
  `12.0` where the build uses SDK 12.5.0 (microapp, NAVE). The two positions are both in use; neither
  project tested the other's range.
- `max` is always `"99"`, that is "no upper limit".
- The field is the reason schema 2.2.0 is needed at all (cameravms/Dockerfile:4-5).
- video_acap's README states the requirement to the user: "AXIS OS 12.11 or later and a 64-bit ARM
  chip (ARTPEC-8 or ARTPEC-9)" (video_acap/README.md:45).

## 6. acapPackageConf.configuration

### settingPage and redirect.html

`"settingPage": "redirect.html"` in all five. The file is `html/redirect.html` inside the package
folder (video_acap/app/html/redirect.html, cameravms/backend/html/redirect.html) and is the only file
in `html/`. The real page is inside the binary and served by the app under `ui/` (see build.md).

Why the page exists: "The camera's Apps page opens this file (\"Open\"). The page itself is served by
the app under ui/, so this page waits until the app answers and then goes there."
(video_acap/app/html/redirect.html:23-24). NAVE's copy adds that the `html` folder is "admin only",
while `ui/` is reachable by operators too (cameravms/backend/html/redirect.html:24-25).

The script, shortened (video_acap/app/html/redirect.html:33-53):

```js
function go() {
  try { window.top.location.href = new URL('ui/', location.href).href }
  catch (e) { location.href = 'ui/' }
}
function poll() {
  // A changing query: AXIS OS blocks a client that repeats one URL too often.
  fetch('api/info?n=' + Date.now(), { cache: 'no-store', credentials: 'same-origin' })
    .then(function (r) { return r.ok }, function () { return false })
    .then(function (ok) {
      if (ok) return go()
      waited += 1000
      if (waited >= 60000) { /* show "<App> does not answer" */ return }
      setTimeout(poll, 1000)
    })
}
```

Notes:

- It polls once a second for at most 60 s, then shows a failure text with a link to try again.
- It sets `window.top.location`, because the Apps page may show the file in a frame; the `catch`
  covers the case where that is not allowed.
- The Rust apps poll `api/info?n=<time>`. NAVE polls `api/op/settings` with no changing query
  (cameravms/backend/html/redirect.html:39). With the camera's request blocking (see platform.md)
  that is up to 60 identical requests; the Rust form is the one to copy.
- The page carries an inline script although the camera forbids inline scripts in pages
  (microapp/CLAUDE.md:136-137). It works in all five apps, so the policy evidently does not apply to
  this file as it is delivered. Why was not established: not verified.
- The five copies differ only in the app name in the title, heading and failure text; NAVE's also in
  a favicon, the background colour and the polled address (diff of the two files above).

### reverseProxy

Each entry: `apiPath`, `target`, `access`.

```json
{ "apiPath": "ui",        "target": "http://localhost:2718", "access": "operator" },
{ "apiPath": "api/op",    "target": "http://localhost:2718", "access": "operator" },
{ "apiPath": "ws/op",     "target": "ws://localhost:2718",   "access": "operator" },
{ "apiPath": "api/admin", "target": "http://localhost:2718", "access": "admin" }
```

(cameravms/backend/manifest.json:20-25.)

- `apiPath` is the part after `/local/<appName>/`. The Rust apps have two, `ui` and `api`, both
  `admin` (for example interstream/app/manifest.json:25-36). An `apiPath` may contain a slash
  (`api/op`, `ws/op`, `api/admin`).
- `target` is `http://localhost:<port>` or, for a WebSocket path, `ws://localhost:<port>`
  (cameravms/backend/manifest.json:23). The target has no path: "The camera forwards the full proxy
  path; a target with a sub-path is wrong. Keep targets at the root." (cameravms/CLAUDE.md:167).
- Because the full path is forwarded, the app sees `/local/<appName>/api/...` and strips the mount
  itself (microapp/crates/host/src/main.rs:22,104-105).
- `access` values in use: `admin`, `operator`. `viewer` is not used by any of the five; NAVE states
  "Viewer accounts have no access" (cameravms/CLAUDE.md:83).
- All entries of one app point at the same port. The access level of a request is therefore known to
  the app only from the path it came through. NAVE checks that an admin route was reached through
  `api/admin` and answers 403 otherwise (cameravms/CLAUDE.md:84-85, cameravms/backend/api.go:328-341).
- The app listens on `127.0.0.1` only, with the port as a default in code and `--addr` to override:
  `127.0.0.1:2719` (microapp/crates/host/src/main.rs:51), `127.0.0.1:2718`
  (cameravms/backend/main.go:14).
- Ports must be unique among the apps on one camera. In use: 2718 nave, 2719 microservices,
  2723 overlaybench, 2724 videooverlay, 2725 interstream (the `target` lines of the five manifests).
- None of the five uses `httpConfig`; everything goes through `reverseProxy`.

What the proxy passes on about the user and whether a lower level can reach the local port around it
are open questions (acapkit/SPEC.md section 7); see platform.md.

### paramConfig

microservices only (microapp/app/manifest.json:68-74):

```json
"paramConfig": [{ "name": "Greeting", "default": "hello", "type": "string" }]
```

It declares one parameter of the app, which the `param` package reads and writes through axparameter
under the short name `Greeting`; names starting with `root.` reach the device's own parameters
(microapp/crates/host/src/packages/param.rs:148-161). See storage-and-params.md.

## 7. The package folder

What is staged before `acap-build` runs (interstream/scripts/build.sh:25-28, interstream/SPEC.md:452):

```
manifest.json
LICENSE
html/redirect.html
<appName>            the binary, copied in by the build script
```

- `LICENSE` is in every package folder (video_acap/app, video_acap/player-app, interstream/app,
  microapp/app, cameravms/backend) and ships inside the `.eap` (microapp/README.md:76,
  cameravms/README.md:32). It lists the bundled components where there are any.
- No `Makefile` and no source: the Rust builds call `acap-build --build no-build .`, so `acap-build`
  only packs (interstream/scripts/build.sh:32). NAVE's goxisbuilder generates a Makefile and calls
  `acap-build . ${ACAP_FILES}` (cameravms/Dockerfile:79-87).
- `localdata/` is not in the package. It is the app's data folder at run time
  (see storage-and-params.md); NAVE keeps `backend/localdata` out of the build context
  (cameravms/build.ps1:26).

## 8. Checklist

1. `schemaVersion` 2.2.0; with an SDK older than 12.11 copy the schema file into the image.
2. `resources` at the top level, never inside `acapPackageConf`.
3. `appName` equals the binary's name, the `MOUNT` constant, `package=` and `appname=`.
4. `friendlyName` decides the `.eap` name; deploy scripts that pick a package by prefix follow it.
5. A unique local port; the same port in every `reverseProxy` entry and in the code's default.
6. `target` without a path; `ws://` for socket paths.
7. `storage` group for axstorage, `gpu` group for GPU drawing, `overlay.enabled` for axoverlay,
   the D-Bus method for the service account, the data hub topics by name.
8. Version edited in the manifest and in `Cargo.toml` (and the UI's `package.json`).
9. `html/redirect.html` polls a route that exists, with a changing query.

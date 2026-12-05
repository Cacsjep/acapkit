# Calling the camera's own HTTP API (VAPIX) from inside an app

Two projects do this: microapp (Rust, `crates/host/src/packages/vapix.rs`, with the script
library `stdlib/vapix.js` on top) and NAVE (Go, `backend/local.go`, `digest.go`, `vapix.go`,
`rules.go`, `ptz.go`, `clock.go`, `viewareas.go`). video_acap and interstream never call VAPIX
from the app; only their PC scripts do.

Related files: events.md (event listing and action rules in context), platform.md (the request
blocking and the proxy), manifest.md (the D-Bus entry), native-libraries.md (GIO symbols),
video.md (`/rtsp-over-websocket`), build.md (the application endpoints used by deploy).

## 1. The recipe

1. List the D-Bus method in the manifest.
2. Ask the camera over D-Bus for the credentials of the VAPIX service account with the id
   `default`.
3. Send plain HTTP to `127.0.0.12`, port 80, with `Authorization: Basic <base64(user:pass)>`.
4. On a 401, ask D-Bus once more and repeat the request once.

"The way is the one of the ACAP Native SDK example vapix"
(microapp/crates/host/src/packages/vapix.rs:3-6).

## 2. Manifest entry

`resources` is a top-level key (microapp/app/manifest.json:3-8, cameravms/backend/manifest.json:3-7):

```json
"resources": {
  "dbus": { "requiredMethods": ["com.axis.HTTPConf1.VAPIXServiceAccounts1.GetCredentials"] }
}
```

Without it the D-Bus call fails and microapp shows the package as not available
(microapp/crates/host/src/packages/vapix.rs:272-278).

## 3. The D-Bus call

| | Value | Source |
| --- | --- | --- |
| Bus | system bus (`G_BUS_TYPE_SYSTEM` = 1) | microapp/crates/host/src/packages/vapix.rs:150-151 |
| Destination | `com.axis.HTTPConf1` | :144 |
| Object path | `/com/axis/HTTPConf1/VAPIXServiceAccounts1` | :145 |
| Interface | `com.axis.HTTPConf1.VAPIXServiceAccounts1` | :146 |
| Method | `GetCredentials` | :147 |
| Argument | `(s)`: the account id, `"default"` | :149, 214-216 |
| Reply | `(s)`: the text `user:pass` | :236-248 |

The same values in Go: cameravms/backend/local.go:33-34.

Facts that cost time:

- The id must be `default`. An account asked for under another id, such as the app's name, gets
  401 from `param.cgi` (microapp/crates/host/src/packages/vapix.rs:6,
  cameravms/backend/local.go:18-19, cameravms/CLAUDE.md:24).
- The credentials are honoured only on `127.0.0.12`, not on `127.0.0.1`
  (cameravms/backend/local.go:15, microapp/crates/host/src/packages/vapix.rs:5-6).
- The account has administrator rights (microapp/wit/deps/vapix/vapix.wit, comment of `get`).
- The camera makes a new account now and then (an app update, a reset), so a cached value can
  stop working (microapp/crates/host/src/packages/vapix.rs:301, cameravms/backend/main.go:47-48).
- The app can start before the camera's web server is ready. NAVE retries the whole set-up
  (credentials, then device info) every 10 s until it works (cameravms/backend/main.go:41-78).
- Keep the credentials out of scripts, error texts and logs. microapp's error names only the
  D-Bus method and "unexpected answer" (microapp/crates/host/src/packages/vapix.rs:12, 204-205, 247).

With GIO, opened at run time (microapp/crates/host/src/packages/vapix.rs:206-249):

```
bus    = g_bus_get_sync(1, NULL, &error)
id     = g_variant_new_string("default")
params = g_variant_new_tuple(&id, 1)          // "(s)"; the call takes it over
reply  = g_dbus_connection_call_sync(bus, name, path, interface, "GetCredentials",
                                     params, NULL /* any reply type */, 0 /* flags */,
                                     timeout_ms, NULL, &error)
g_object_unref(bus)
// check g_variant_get_type_string(reply) == "(s)"
child  = g_variant_get_child_value(reply, 0)
text   = g_variant_get_string(child, NULL)    // copy it, do not free it
g_variant_unref(child); g_variant_unref(reply)
```

The D-Bus timeout is at most 3 s in microapp (`SETUP_TIMEOUT`, lines 31-32, 207) and 10 s in NAVE
(cameravms/backend/local.go:23). No GLib main loop is needed for this synchronous call
(microapp opens only `glib::glib()`, line 186).

With Go (`github.com/godbus/dbus/v5`, pure Go, no cgo): use a private connection
(`dbus.ConnectSystemBus`) and close it. Never close the shared `dbus.SystemBus()`: two callers
closing it under each other fail with "use of closed network connection"
(cameravms/backend/local.go:20-31).

Answer parsing in both: trim, cut at the first colon, both parts must be non-empty
(microapp/crates/host/src/packages/vapix.rs:244-248, cameravms/backend/local.go:40-45).

## 4. Caching and the 401 rule

- microapp asks once at start, keeps `Basic <base64>` in a `Mutex<Option<String>>`, and on a 401
  answer asks D-Bus again and sends the request a second time; the second answer is returned
  whatever it is (microapp/crates/host/src/packages/vapix.rs:265-305).
- NAVE keeps user and password in the camera object. On a 401 from the host camera it calls
  `relogin`, which asks D-Bus again at most once a minute, and repeats the request once; a second
  401 is "the camera refused the user or password" (cameravms/backend/digest.go:374-389,
  cameravms/backend/main.go:47-56).

## 5. The HTTP client

### microapp: a client of its own on a TCP socket

One request per connection, no TLS, no keep-alive (microapp/crates/host/src/packages/vapix.rs:321-380).

Request as sent (lines 330-342):

```
GET /axis-cgi/param.cgi?action=list&group=Brand HTTP/1.1
Host: 127.0.0.12
Authorization: Basic <base64>
User-Agent: <app name>
Accept: */*
Connection: close
```

A POST adds `Content-Type` (when not empty) and `Content-Length`, then the body.

Rules built in:

- The path is the only part of the request line a caller chooses. It must start with `/` and must
  not contain a space, a control character or a byte outside ASCII, so it cannot end the line and
  add headers or a second request. The content type must not contain control characters either
  (lines 97-116). Callers percent-encode.
- Connect timeout: the caller's remaining time, at most 3 s. Read and write timeouts are 100 ms
  steps in a loop that checks for a stop between steps; `WouldBlock`, `TimedOut` and
  `Interrupted` mean "keep waiting" (lines 29-32, 317-319, 325-327, 348-377). There is no total
  time limit of the client's own: the run's stop is the limit.
- `TCP_NODELAY` is set (line 328).
- Answer framing (lines 449-481): status 1xx is skipped and the real answer follows; 204 and 304
  have no body; `Transfer-Encoding: chunked` is decoded (sizes in hex, text after `;` ignored,
  trailer lines skipped, lines 493-544); otherwise `Content-Length`; with neither the body ends
  when the camera closes the connection.
- Limits: header 64 KB, body 4 MB in either direction; a larger answer is error 5 (lines 26-28,
  129-131, 475, 508, 546).
- Text answers that are not UTF-8 get replacement characters; binary answers use the byte calls
  (lines 92-94, 134-139).
- Any HTTP status is an answer, not an error; an error means no answer came
  (microapp/wit/deps/vapix/vapix.wit, comment of `get`).

Error codes of the package (microapp/crates/host/src/packages/vapix.rs:34-39): 1 wrong path or
content type, 2 no service account, 3 no connection or it broke, 4 the run ended first, 5 answer
too large, 6 not valid HTTP.

Script-facing functions (microapp/wit/deps/vapix/vapix.wit): `get(path)`,
`post(path, body, content-type)`, `post-bytes(path, body, content-type)`, `get-bytes(path)`;
`response { status, content-type, body }`.

Stand-in on a PC (`--dev`): canned answers for `/axis-cgi/param.cgi`, a POST to
`/axis-cgi/basicdeviceinfo.cgi` and a grey JPEG for `/axis-cgi/jpg/image.cgi`; everything else is
404 (microapp/crates/host/src/packages/vapix.rs:563-585).

### NAVE: one camera type for the host camera and remote cameras

`camera { address, user, pass, local, verify, strict, serial }` (cameravms/backend/digest.go:170-194).

| | Host camera (`local`) | Remote camera |
| --- | --- | --- |
| Address | `127.0.0.12` (cameravms/backend/local.go:16) | as the admin typed it, `host` or `host:port` |
| Scheme and port | `http`, 80 (digest.go:248-264) | `https`, 443 unless given |
| Login | always `Basic` with the service account (digest.go:300-302) | digest; Basic only when it is all the camera offers and only over HTTPS (digest.go:321-328) |
| Certificate | none | checked only when the setting `verifyHttps` is on; off by default because cameras carry self-signed certificates (digest.go:266-269) |
| Pacing | none (digest.go:216-221) | when `System.PreventDoSAttack` is on: at most 4 equal requests per 30 s, the fifth waits (digest.go:199-246) |

Shared transport settings (cameravms/backend/digest.go:276-294): no proxy, dial timeout 5 s, TLS
handshake 5 s, response header 20 s, idle connections 2 per host for 60 s, redirects never
followed (Go would carry the `Authorization` header along, also from https to http).

Digest details (cameravms/backend/digest.go:80-168): MD5 or SHA-256 by the `algorithm` field,
`-sess` variants, `qop=auth` with `nc` and a random `cnonce`, `opaque` echoed; the challenge is
kept and reused for later requests.

Retry rules (cameravms/backend/digest.go:331-391):

- One answer to a 401 challenge, never more.
- A stored account that was refused is left alone for 10 minutes, so the camera does not lock the
  account (`refusedFor`, lines 186-188, 196-197, 383-387).
- A stored remote camera must answer 401 with the realm `AXIS_<serial>` of that device before the
  password is sent again, so a device that took over the address never gets it (lines 46-47,
  367-373).
- A camera not added yet (`strict`): the password is only sent after a 401 whose realm is an Axis
  one; a 403 before any password was sent means the camera blocks this client for a while (lines
  29-33, 357-361, 368-370).
- `call` treats any status but 200 as an error and reads at most 16 MB (lines 393-408).
- Error texts never carry the URL or the address, because answers reach operators (lines 49-52).

## 6. The request blocking and what it means here

A camera with `System.PreventDoSAttack` on blocks a client for minutes after about five equal
requests in 30 seconds (cameravms/backend/digest.go:199-200, microapp/stdlib/vapix.js:29-30).

What counts as "equal" is recorded in three ways in NAVE:

- "the whole URL with its query is what counts": six requests to one path with different queries
  within a second were not blocked on the host camera (cameravms/backend/ptz.go:23-25,
  cameravms/CLAUDE.md:168-171). The pacing code keys on method plus path with query
  (cameravms/backend/digest.go:340).
- "it does not count the query as part of the path" (cameravms/backend/api.go:230-231) and "AXIS
  OS counts requests per path, whatever the query" (cameravms/backend/ptz.go:199-200).

The first is the later, measured statement; the other two comments were not updated. Both lead to
the same practice:

- Read every parameter group you need in ONE `param.cgi` call with a comma list
  (cameravms/backend/api.go:234, cameravms/backend/viewareas.go:138).
- Give a repeated check a URL nothing else uses: the clock check uses `time.cgi` three times per
  30 s (cameravms/backend/clock.go:16-17).
- Never send a stream of equal commands: a held PTZ button is one move and one stop
  (cameravms/backend/ptz.go:25-28).
- In scripts, wait a few seconds between rounds (microapp/stdlib/vapix.js:29-30).

Requests over the loopback address were never blocked in bursts on a camera that has the
protection on, so NAVE does not pace the host camera (cameravms/backend/digest.go:216-218).
Whether that holds for every firmware is not verified.

Read the switch itself with the parameter `System.PreventDoSAttack`; any value but `no` is treated
as on (cameravms/backend/api.go:237).

## 7. Catalogue of endpoints the projects call

All paths are on the camera. "JSON API" means the common shape
`{"apiVersion":"1.0","context":"<any text>","method":"<m>","params":{...}}` answered with
`{"data":{...}}` or `{"error":{"code":n,"message":"..."}}` (microapp/stdlib/vapix.js:142-182).
Pass no `apiVersion` for `getSupportedVersions` (line 147).

### 7.1 Parameters: `/axis-cgi/param.cgi`

List:

```
GET /axis-cgi/param.cgi?action=list&group=root.Brand,root.Properties.PTZ
```

- Several groups are separated by commas; `*` stands for any name (`ImageSource.*.Name`).
  microapp puts `root.` in front; NAVE sends the names without it. Both work
  (microapp/stdlib/vapix.js:186-196, cameravms/backend/vapix.go:142-143,
  cameravms/backend/api.go:234).
- Answer: text lines `root.Brand.ProdNbr=<value>`; cut at the first `=`. A line starting with
  `# ` is an error (`# Error: ...`) (microapp/stdlib/vapix.js:200-204). NAVE strips the leading
  `root.` (cameravms/backend/vapix.go:148-153).

Update:

```
GET /axis-cgi/param.cgi?action=update&Network.Bonjour.FriendlyName=<value>
GET /axis-cgi/param.cgi?action=update&Storage.S0.CleanupPolicyActive=fifo&Storage.S0.CleanupMaxAge=30
```

Answer `OK`, otherwise `# Error: ...` (microapp/stdlib/vapix.js:217-225,
cameravms/backend/vapix.go:225-240).

Groups and parameters the projects read:

| Parameter | Used for | Source |
| --- | --- | --- |
| `Brand`, `Brand.ProdNbr`, `Brand.ProdFullName` | model | microapp/stdlib/vapix.js:189-190, video_acap/scripts/bench.mjs:55 |
| `Properties.Firmware.Version`, `Properties.System.Soc`, `Properties.System.SerialNumber` | device row of a benchmark | video_acap/scripts/bench.mjs:55 |
| `Properties.PTZ.PTZ` (`yes`) | has PTZ | microapp/stdlib/vapix.js:426-427, cameravms/backend/ptz.go:203 |
| `Properties.PTZ.DriverModeList` | contains `remote`: only forwards PTZ to another camera | cameravms/backend/ptz.go:222-231 |
| `PTZ.ImageSource.I<n>.PTZEnabled` (`false`) | no PTZ on that source | cameravms/backend/ptz.go:214 |
| `Properties.Audio.Audio` (`yes`) | has audio | cameravms/backend/api.go:235 |
| `Properties.Audio` keys ending `.Source.A<n>.Output` (`yes`) | has an audio output | microapp/stdlib/vapix.js:568-571 |
| `System.PreventDoSAttack` | request blocking on | cameravms/backend/api.go:237 |
| `Image.I<n>.Enabled`, `.Name`, `.Source`, `.Appearance.Rotation` | view areas | cameravms/backend/viewareas.go:50-63 |
| `Properties.Image.I<n>.Resolution`, `Properties.Image.Resolution` | resolutions, comma list `WxH` | cameravms/backend/viewareas.go:76-83 |
| `MediaClip.M<n>.Name`, `.Location`, `.Type` | audio clips | microapp/stdlib/vapix.js:545-558 |
| `Storage.<group>.CleanupPolicyActive`, `.CleanupMaxAge` | retention in days | cameravms/backend/vapix.go:229-231 |
| `Image.I0.Overlay.MaskWindows.Color` | privacy mask colour | microapp/stdlib/overlays.js:486 |

The app's own parameters go through axparameter instead, see storage-and-params.md.

### 7.2 Device information: `/axis-cgi/basicdeviceinfo.cgi`

```
POST /axis-cgi/basicdeviceinfo.cgi
Content-Type: application/json

{"apiVersion":"1.0","context":"nave","method":"getAllProperties"}
```

Answer `data.propertyList` with `ProdNbr`, `ProdFullName`, `ProdShortName`, `ProdType`, `Brand`,
`SerialNumber`, `Version` (the AXIS OS version), `BuildDate`, `HardwareID`, `Architecture`, `Soc`
(microapp/stdlib/vapix.js:234-256). `getProperties` takes `{"propertyList":["ProdNbr"]}` (line
150). NAVE takes the model from `ProdShortName` without the leading "AXIS ", falls back to
`ProdNbr`, and reads the camera's clock from the HTTP `Date` header of the same answer
(cameravms/backend/vapix.go:112-139).

### 7.3 Time: `/axis-cgi/time.cgi`

```
POST /axis-cgi/time.cgi      {"apiVersion":"1.0","context":"nave","method":"getDateTimeInfo"}
```

Answer `data.dateTime` in RFC 3339 with whole seconds. NAVE compares it with the middle of send
and receive time and adds half a second; older firmware without the API is read from the `Date`
header instead (cameravms/backend/clock.go:52-82).

### 7.4 View areas and channels

No call of its own: one `param.cgi` list of `Image,Properties.Image`
(cameravms/backend/viewareas.go:136-146). Rules (cameravms/backend/viewareas.go:12-16, 31-72):

- A channel is one enabled view area `Image.I<n>`; its VAPIX camera number is n+1. That number is
  what RTSP `camera=`, a rule's `camera=` and the `source` of `record/list.cgi` count.
- `Image.I<n>.Enabled=no` leaves it out. No `Image.I<n>` at all, or all disabled: one picture,
  camera 1.
- `Image.I<n>.Source` can list several sensors (a quad or group view); the lowest counts.
- Aspect: the largest resolution of the list, turned for a rotation of 90 or 270; 16:9 when
  nothing is known (lines 108-134).

### 7.5 Stream profiles: `/axis-cgi/streamprofile.cgi`

```
POST  {"apiVersion":"1.0","context":"nave","method":"list","params":{"streamProfileName":[]}}
```

Answer `data.streamProfile[]` with `name` and `parameters`, a query string such as
`videocodec=h264&resolution=1920x1080&fps=15` (cameravms/backend/vapix.go:299-327).

```
POST  {"apiVersion":"1.0","context":"nave","method":"create",
       "params":{"streamProfile":[{"name":"<name>","description":"Created by NAVE","parameters":"videocodec=h264&resolution=1280x720&fps=15"}]}}
```

A refusal comes as `error.message` (cameravms/backend/vapix.go:329-358).

### 7.6 Storage: `/axis-cgi/disks/list.cgi`

```
GET /axis-cgi/disks/list.cgi?diskid=all&schemaversion=1
```

XML `disks>disk` with the attributes `diskid` (`SD_DISK`, `NetworkShare`), `totalsize` and
`freesize` in KB, `cleanupmaxage`, `cleanuppolicy` (`fifo`), `locked`, `full`, `readonly`,
`status` (`OK`, `failed`, `disconnected`, `connected`), `filesystem`, `group` (the parameter
group, for example `S0`) (cameravms/backend/vapix.go:169-222). A `NetworkShare` that is missing
with total size 0 was never set up and is not a storage (lines 215-218). An empty SD slot is not a
fault when another storage works (cameravms/CLAUDE.md, "An empty SD slot").

### 7.7 Recordings

```
GET /axis-cgi/record/list.cgi?recordingid=all&schemaversion=1
GET /axis-cgi/record/list.cgi?starttime=<UTC>&stoptime=<UTC>&diskid=SD_DISK&maxnumberofresults=500&startatresultnumber=0
```

XML `recordings>recording` with `recordingid`, `diskid`, `source`, `recordingtype` (`continuous`
or other), `recordingstatus`, `starttime`, `stoptime` (RFC 3339 with fractions; empty while still
recording) (cameravms/backend/vapix.go:249-282, cameravms/backend/api.go:510-516,
microapp/stdlib/recordings.js:97-126). With a time range the camera cuts start and stop to it;
page with `maxnumberofresults` and `startatresultnumber` (microapp/stdlib/recordings.js:34,
83-111). microapp's first form omits `schemaversion`; NAVE sends it.

```
GET /axis-cgi/record/record.cgi?diskid=SD_DISK&options=<url-encoded stream options>
GET /axis-cgi/record/stop.cgi?recordingid=<id>
GET /axis-cgi/record/remove.cgi?recordingid=<id>
```

Each answers with one XML element named `record`, `stop` or `remove` with `result="OK"` or
`errormsg`; `record` carries the new `recordingid` (microapp/stdlib/recordings.js:66-80, 145-185).

Export as a Matroska file (a streamed download, also usable as a browser link):

```
GET /axis-cgi/record/export/exportrecording.cgi?schemaversion=1&recordingid=<id>&diskid=SD_DISK&exportformat=matroska&starttime=2026-12-01T18:00:00Z&stoptime=2026-12-01T18:00:30Z
```

Times are whole seconds in UTC; NAVE rounds the end up so the last part is not cut off
(cameravms/backend/vapix.go:284-295, microapp/stdlib/recordings.js:197-210). NAVE streams the
answer through to the browser and stores nothing (cameravms/backend/api.go:579-600).

Playing a recording is RTSP with `recordingid=`, see video.md.

### 7.8 PTZ: `/axis-cgi/com/ptz.cgi`

Every command names its channel with `camera=<n>`. Commands answer 204 or 200; a refusal answers
200 with a body `Error: ...` (cameravms/backend/ptz.go:18-21, 178-196).

| Query | Does | Source |
| --- | --- | --- |
| `info=1&camera=1` | lists the commands this channel takes, one `name=...` per line; indented lines are arguments | cameravms/backend/ptz.go:233-247, 444 |
| `query=position` | lines `pan=`, `tilt=`, `zoom=`; a camera without PTZ answers with nothing | microapp/stdlib/vapix.js:462-474 |
| `pan=90&tilt=-20&zoom=1&speed=50` | absolute move; pan and tilt in degrees, zoom 1 to 9999, speed 1 to 100 | microapp/stdlib/vapix.js:476-498 |
| `continuouspantiltmove=<x>,<y>&timeout=15` | move at speeds -100 to 100 until stopped; `timeout` seconds is the safety stop | cameravms/backend/ptz.go:30-35, 316-321 |
| `continuouspantiltmove=0,0` | stop | cameravms/backend/ptz.go:306-308 |
| `rzoom=<steps>` | relative zoom, -9999 to 9999 | cameravms/backend/ptz.go:324-329 |
| `move=home` | home position | cameravms/backend/ptz.go:330-331 |
| `gotoserverpresetname=<name>` | go to a preset; encode a space as `%20`, not `+` | cameravms/backend/ptz.go:332-337 |
| `gotoserverpresetno=<n>` | go to a preset by number | microapp/stdlib/vapix.js:511 |
| `query=presetposcam` | lines `presetposno<n>=<name>` | microapp/stdlib/vapix.js:524-533 |
| `query=presetposall&format=json` | `{"Camera 1": {"presets": ["presetposno1=Home", ...]}}` | cameravms/backend/ptz.go:249-269, 458 |

Lessons:

- A camera has PTZ when `Properties.PTZ.PTZ=yes` and `DriverModeList` has no `remote`
  (cameravms/backend/ptz.go:18-21, 201-231).
- A camera can claim PTZ and refuse it with "PTZ disabled" (digital PTZ off on a fixed camera).
  Treat that as "no PTZ", not as an error (cameravms/backend/ptz.go:445-449,
  microapp/stdlib/vapix.js:445). Status 404 also means no PTZ (microapp/stdlib/vapix.js:445).
- NAVE offers move when `info=1` lists `continuouspantiltmove`, zoom when it lists `rzoom` and
  `zoom`, home when it lists `move`, presets when it lists `gotoserverpresetname`
  (cameravms/backend/ptz.go:455-461).
- Capability answers are cached for a minute (cameravms/backend/ptz.go:37, 271-292).
- For a camera with the request blocking on, NAVE counts equal PTZ requests itself and refuses the
  fifth in 30 s with HTTP 429 before it reaches the camera; a move is only sent when there is
  still room for its stop (cameravms/backend/ptz.go:36, 119-143, 400-404, 355-364).
- A stop is not sent when nothing of ours is moving; one lock per channel keeps a stop from
  overtaking its move (cameravms/backend/ptz.go:58-60, 388-399).

### 7.9 I/O ports

```
POST /axis-cgi/io/portmanagement.cgi   {"apiVersion":"1.0","context":"std/vapix","method":"getPorts"}
POST /axis-cgi/io/portmanagement.cgi   {"apiVersion":"1.0","context":"std/vapix","method":"setPorts","params":{"ports":[{"port":"0","state":"closed"}]}}
```

`getPorts` answers `data.items[]` with `port` (text; "0" is the port labelled 1), `name`,
`usage`, `direction` (`input` or `output`), `state` and `normalState` (`open` or `closed`),
`configurable`. A port is active when state and normal state differ; to make an output active set
the opposite of its normal state (microapp/stdlib/vapix.js:39-42, 358-418).

Older devices without that API (firmware 5 and 6, an I/O module) answer 404; they are switched
with `GET /axis-cgi/io/port.cgi?action=<n>%3A%2F` (active) or `%3A%5C` (inactive), that is
`<n>:/` and `<n>:\`, where n counts from 1 (microapp/stdlib/vapix.js:378-392, 410). This path was
tested against a mock, not a real device (microapp/CLAUDE.md, note on `tests/http-server.mjs`).

### 7.10 Virtual inputs

```
GET /axis-cgi/virtualinput/activate.cgi?schemaversion=1&port=1
GET /axis-cgi/virtualinput/deactivate.cgi?schemaversion=1&port=1
```

XML answer with `<StateChanged>true|false</StateChanged>` or `<ErrorCode>` and
`<ErrorDescription>` (microapp/stdlib/vapix.js:337-349). The resulting event is in events.md.

### 7.11 Event and action web services: `/vapix/services`

SOAP 1.2. Envelope and content type (cameravms/backend/rules.go:33-35):

```
POST /vapix/services
Content-Type: application/soap+xml; charset=utf-8

<?xml version="1.0" encoding="UTF-8"?><soap:Envelope xmlns:soap="http://www.w3.org/2003/05/soap-envelope"><soap:Body>BODY</soap:Body></soap:Envelope>
```

microapp adds `; action=http://www.axis.com/vapix/ws/event1/GetEventInstances` to the content
type instead of a charset (microapp/stdlib/vapix.js:270). A failure is a status other than 200
with `Body>Fault>Reason>Text` (cameravms/backend/rules.go:44-53).

Bodies NAVE sends (`aa` = `http://www.axis.com/vapix/ws/action1`, `aev` =
`http://www.axis.com/vapix/ws/event1`):

| Body | Answer read | Source |
| --- | --- | --- |
| `<aev:GetEventInstances xmlns:aev="..."/>` | the topic tree, see events.md | rules.go:80 |
| `<aa:GetActionRules xmlns:aa="..."/>` | `GetActionRulesResponse>ActionRules>ActionRule` with `RuleID`, `Name`, `Enabled`, `StartEvent>TopicExpression`, `StartEvent>MessageContent`, `Conditions>Condition>(TopicExpression, MessageContent)`, `PrimaryAction` | rules.go:208-219, 240-248 |
| `<aa:GetActionConfigurations xmlns:aa="..."/>` | `ActionConfigurations>ActionConfiguration` with `ConfigurationID`, `TemplateToken`, `Parameters>Parameter` (attributes `Name`, `Value`) | rules.go:221-228, 250-258 |
| `AddActionConfiguration` (below) | `AddActionConfigurationResponse>ConfigurationID` | rules.go:398-410 |
| `AddActionRule` (below) | none read | rules.go:430-433 |
| `<aa:RemoveActionRule xmlns:aa="..."><aa:RuleID>3</aa:RuleID></aa:RemoveActionRule>` | none | rules.go:482 |
| `<aa:RemoveActionConfiguration xmlns:aa="..."><aa:ConfigurationID>9</aa:ConfigurationID></aa:RemoveActionConfiguration>` | none | rules.go:435, 486 |

A recording action (cameravms/backend/rules.go:384-400):

```xml
<aa:AddActionConfiguration xmlns:aa="http://www.axis.com/vapix/ws/action1"><aa:NewActionConfiguration>
 <aa:Name>Motion</aa:Name>
 <aa:TemplateToken>com.axis.action.fixed.recording.storage</aa:TemplateToken>
 <aa:Parameters>
  <aa:Parameter Name="stream_options" Value="camera=1&amp;streamprofile=Recording"/>
  <aa:Parameter Name="storage_id" Value="SD_DISK"/>
  <aa:Parameter Name="pre_duration" Value="3000"/>
  <aa:Parameter Name="post_duration" Value="8000"/>
 </aa:Parameters>
</aa:NewActionConfiguration></aa:AddActionConfiguration>
```

- Templates: `com.axis.action.fixed.recording.storage` ("Record video", pre and post buffer
  around the event) and `com.axis.action.unlimited.recording.storage` ("Record video while the
  rule is active", post duration 0) (rules.go:29-30, 379-382).
- `stream_options` is a query string: `camera=<n>` plus `streamprofile=<name>` or
  `videocodec=h264` (rules.go:367-372). Durations are milliseconds (rules.go:388).
- Values are XML-escaped (rules.go:383-386).

The rule (cameravms/backend/rules.go:411-432):

```xml
<aa:AddActionRule xmlns:aa="http://www.axis.com/vapix/ws/action1" xmlns:wsnt="http://docs.oasis-open.org/wsn/b-2"
    xmlns:tns1="http://www.onvif.org/ver10/topics" xmlns:tnsaxis="http://www.axis.com/2009/event/topics"><aa:NewActionRule>
 <aa:Name>Motion</aa:Name><aa:Enabled>true</aa:Enabled>
 <aa:StartEvent>
  <wsnt:TopicExpression Dialect="http://docs.oasis-open.org/wsn/t-1/TopicExpression/Concrete">tnsaxis:CameraApplicationPlatform/VMD/Camera1ProfileANY</wsnt:TopicExpression>
  <wsnt:MessageContent Dialect="http://www.onvif.org/ver10/tev/messageContentFilter/ItemFilter">boolean(//SimpleItem[@Name="active" and @Value="1"])</wsnt:MessageContent>
 </aa:StartEvent>
 <aa:PrimaryAction>9</aa:PrimaryAction>
</aa:NewActionRule></aa:AddActionRule>
```

For the "while active" template the event goes into `<aa:Conditions><aa:Condition>...` instead of
`aa:StartEvent` (rules.go:423-429).

Lessons (cameravms/backend/rules.go:312-446, 451-490):

- The action service has no update call. To change a rule: add the new action configuration, add
  the new rule, then remove the old rule. If adding the rule fails, remove the configuration just
  added so no unused action stays behind. If removing the old rule fails, log it and report
  success, otherwise the user saves again and makes a third rule.
- Remove an action configuration only when no other rule uses it.
- Keep what your editor does not show: the old rule's own message filter while the trigger is
  unchanged, its other conditions, its stream options while the profile is unchanged, and the
  parameters you do not edit.
- A recording rule is found by its action's template containing `recording`; `unlimited` in the
  template means "while active" (rules.go:284-291).

### 7.12 The camera's own overlays, pictures and masks

Used by microapp's `std/overlays`, which is the camera's overlay API, not axoverlay
(microapp/CLAUDE.md, note on `std/overlays`). Detail belongs to overlay.md; the endpoints:

| Endpoint | Calls | Source |
| --- | --- | --- |
| `POST /axis-cgi/dynamicoverlay/dynamicoverlay.cgi` (JSON API) | `getOverlayCapabilities`, `list` (params `{}`), `addText`, `setText`, `addImage`, `setImage`, `remove` (`{ identity }`); add calls take `camera: 1` | microapp/stdlib/overlays.js:56, 151-238 |
| `GET /axis-cgi/dynamicoverlay.cgi?action=gettext&text_index=<n>` and `action=settext&text_index=<n>&text=<text>` | dynamic texts `#D1` to `#D16` | microapp/stdlib/overlays.js:280, 298 |
| `GET /axis-cgi/overlaymodifiers.cgi` | JSON `data.groups.<group>[].mod`: the modifier codes | microapp/stdlib/overlays.js:252-258 |
| `POST /axis-cgi/manageoverlayimages.cgi` (JSON API) | `listImages`, `supportedFormats`, `deleteImage` (`{ path }`), `getDefaultImage`, `setDefaultImage` | microapp/stdlib/overlays.js:57, 311-415 |
| `POST /axis-cgi/uploadoverlayimage.cgi` | multipart upload, below | microapp/stdlib/overlays.js:343-364 |
| `GET /axis-cgi/privacymask.cgi?query=listpxjson`, `?action=add|update&name=<n>&pxpolygon=<px>`, `?action=remove&name=<n>`, `?action=enable_all|disable_all` | privacy masks; corners in pixels of the largest resolution | microapp/stdlib/overlays.js:58, 451-538 |

The upload is `multipart/form-data` with two parts, in this order
(microapp/stdlib/overlays.js:353-358):

```
--<boundary>
Content-Disposition: form-data; name="json"
Content-Type: application/json

{"apiVersion":"1.0","context":"std/overlays","method":"uploadOverlayImage","params":{"scaleToResolution":false}}
--<boundary>
Content-Disposition: form-data; name="image"; filename="logo.png"
Content-Type: image/png

<bytes>
--<boundary>--
```

The overlay API's own error codes are 100 to 321; microapp adds 1000 so they do not read as HTTP
statuses (microapp/CLAUDE.md, note on `std/overlays`). What these calls make stays on the camera
after the app ends.

### 7.13 Audio clips

```
GET /axis-cgi/mediaclip.cgi?action=play&clip=<id>
GET /axis-cgi/mediaclip.cgi?action=stop
```

Answer text starting with `OK`; a refusal is status 200 or 400 with a text line. Clips are listed
from the parameter group `MediaClip`. Check for an audio output first
(microapp/stdlib/vapix.js:544-606).

### 7.14 Snapshot

```
GET /axis-cgi/jpg/image.cgi?resolution=640x360
```

A JPEG; fetch it as bytes (microapp/wit/deps/vapix/vapix.wit, example of `get-bytes`;
video_acap/scripts/play.mjs:58 uses `resolution=1920x1080` from the PC).

### 7.15 AXIS Object Analytics

Another app's API on the same camera, reachable the same way:

```
POST /local/objectanalytics/control.cgi
{"apiVersion":"1.2","context":"std/vapix","method":"getConfiguration"}
```

Methods used: `getConfiguration`, `getOccupancy`, `getAccumulatedCounts`,
`resetAccumulatedCounts`, each with `{"scenario": <id>}` except the first. Status 404 or 503
means the app is not installed or not running (microapp/stdlib/aoa.js:35, 48-52, 63, 127, 144,
161).

### 7.16 Called from the PC only

- Application install, start, stop and `AllowUnsigned`
  (`/axis-cgi/applications/...`): build.md.
- The app's log: `https://<camera>/axis-cgi/admin/systemlog.cgi?appname=<app>`
  (microapp/CLAUDE.md:131). No project fetches it from inside an app.
- `param.cgi` for a benchmark's device row, one call per group with a changing `n=` query added
  by the script's wrapper (video_acap/scripts/bench.mjs:48-55).

### 7.17 Live video

`/rtsp-over-websocket` is a WebSocket on the same web server. NAVE's backend opens it on the
camera with the stored account and copies bytes both ways (cameravms/backend/relay.go:14-20); for
the host camera that is plain TCP to `127.0.0.12:80`. See video.md.

## 8. Reaching another Axis device

- microapp: `device({ host, user, password, https, insecure, timeoutMs })` of `std/vapix` gives
  the same functions aimed at another device, through the outbound `http` package with digest
  login; a self-signed certificate needs `insecure: true`; default timeout 10 s; 401 means the
  login was refused (microapp/stdlib/vapix.js:616-687). Tested against a mock server only
  (microapp/CLAUDE.md, note on `tests/http-server.mjs`).
- NAVE: section 5. It is "not a generic VAPIX proxy: fixed calls only, and only to the registered
  address of a device id; never a client-chosen host or path" (cameravms/CLAUDE.md, Security and
  access).

## 9. Error mapping worth copying

microapp's library turns answers into `{ code, message }` (microapp/stdlib/vapix.js:19-27):
1 to 6 no answer (the package's codes), 7 answer not understood, 8 the camera lacks the feature,
9 the camera refused with its own text, 10 to 99 an XML API's error code, 100 to 599 the HTTP
status, 1000 and up a JSON API's error code. For a `text/plain` error answer the first line is
added to the message (lines 104-107).

## Open questions

- Whether bursts over `127.0.0.12` are exempt from the request blocking on every firmware.
- Whether the service account can use HTTPS on `127.0.0.12`, and what happens on a camera set to
  HTTPS only. Both projects use plain HTTP on port 80.
- How often the camera replaces the service account, and whether an old one is refused at once.
- Whether `/vapix/services` needs the `action=` part of the content type on any firmware.
- `port.cgi` and `device()` against a real second Axis device.
- The exact text form of `ptz.cgi?info=1` and of `disks/list.cgi` on a real camera (parsers were
  read, no captures are in the repositories).

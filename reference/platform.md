# Platform: AXIS OS and the camera's web server, as an app meets them

What four projects (microapp, video_acap, interstream, cameravms/NAVE) established about the camera's
web server, its proxy, its access levels and its request limits. Every fact names the file it was
taken from. Nothing here comes from general knowledge about Axis products. Development camera in all
sources: a P3265-V with AXIS OS 12 (12.11 in cameravms/CLAUDE.md:145).

Related files: `manifest.md` (the manifest fields), `http-api-conventions.md` (the apps' own API),
`vapix-inside-app.md` (calling the camera from inside), `pitfalls.md` (the flat checklist).

## 1. The shape of an app on the camera

- The app is one process that listens on loopback only. The camera's web server stands in front of
  it, checks the login and forwards (microapp/crates/host/src/main.rs:1-3,
  video_acap/src/http.rs:1-4, cameravms/backend/main.go:14).
- NAVE names the web server: "Login is the host camera's own (Apache in front of every request)"
  (cameravms/CLAUDE.md:82). ptz.go names the request limiter `mod_evasive`
  (cameravms/backend/ptz.go:23).
- Public address of an app: `https://<camera>/local/<appName>/...`
  (interstream/SPEC.md:375, video_acap/README.md:93).
- The page is served by the app itself under `ui/`, the API beside it under `api/`. The page calls
  `../api/...` (microapp/ui/src/main.js:10-11, cameravms/src/api/real.ts:3-7).

Local listen addresses, each a default that `--addr` (Rust) or `-addr` (Go) overrides:

| App | Address | Source |
| --- | --- | --- |
| nave | `127.0.0.1:2718` | cameravms/backend/main.go:14 |
| microservices | `127.0.0.1:2719` | microapp/crates/host/src/main.rs:51 |
| overlaybench | `127.0.0.1:2723` | video_acap/src/bin/overlaybench/main.rs:49 |
| videooverlay | `127.0.0.1:2724` | video_acap/src/bin/videooverlay/main.rs:127 |
| interstream | `127.0.0.1:2725` | interstream/crates/acap/src/main.rs:88 |

Every app needs a port of its own: all apps of a camera share the loopback interface.

## 2. Content security policy

- The camera sends `Content-Security-Policy` with `script-src 'self'`: a `script` element with code
  in the page does not run (microapp/CLAUDE.md:136-137, interstream/SPEC.md:392-393).
- The policy also has `connect-src 'self'`: the page can only talk to the camera, not to another
  host (microapp/CLAUDE.md:186, microapp/crates/host/src/agent.rs:3-4).

What that forces:

- The script that sets the theme before the first paint is a file, not inline:
  `ui/public/theme.js`, one line reading `localStorage` and setting `data-theme`
  (microapp/ui/public/theme.js:1-2, microapp/ui/index.html:11, video_acap/ui/index.html:11).
- No inline script in `index.html` at all (interstream/ui/index.html:8).
- No `eval`: microapp's editor reads the `inputs({...})` object from the script text with a small
  reader of plain values "no eval because of the CSP" (microapp/CLAUDE.md:171-173).
- A page that needs another host goes through the app: microapp's AI panel posts to
  `POST api/agent/chat` and the host adds the provider's address and key and streams the answer
  back (microapp/CLAUDE.md:186-188, microapp/crates/host/src/main.rs:194-197).
- The live video socket `wss://<camera>/rtsp-over-websocket` is the camera's own endpoint on the
  same host, so it passes `connect-src 'self'` (microapp/ui/src/live.js:18). NAVE reaches other
  cameras through its own relay under `ws/op/` for the same reason (cameravms/src/api/real.ts:105-111).

Measured on the dev camera (AXIS OS 12, December 2026, with `examples/events` of acapkit), for an
answer that comes through the reverse proxy:

```
default-src 'self'; frame-ancestors 'self';
connect-src 'self' <the maker's analytics and own hosts> mediastream: blob:;
script-src 'self' <the maker's analytics and own hosts>;
style-src 'self' 'unsafe-inline';
img-src 'self' <the maker's analytics and own hosts> data: blob:;
media-src 'self' mediastream: blob:;
object-src 'none'
```

together with `X-Frame-Options: SAMEORIGIN` and `X-Content-Type-Options: nosniff`.

What follows from it:

- Inline scripts and `eval` do not run. Inline styles and `style` attributes are allowed.
- Pictures may be `data:` and `blob:` addresses. Video and sound may come from `blob:` (media
  source extensions) and from a media stream.
- There is no `worker-src`, so workers fall under `script-src`: a worker must be a file of the app.
  A worker made from a `blob:` address is not allowed.
- There is no `font-src`, so fonts fall under `default-src 'self'`: a font must be a file of the
  app, not a `data:` address.
- The page cannot be shown in a frame of another site.

The files of the package's `html/` folder (`redirect.html`) are answered without any
`Content-Security-Policy` header. That is why the inline `script` element in every
`redirect.html` runs (video_acap/app/html/redirect.html:30-55,
cameravms/backend/html/redirect.html:31-55).

Not verified: whether other models and other AXIS OS versions send the same policy.

## 3. The reverse proxy

Declared in `manifest.json` under `acapPackageConf.configuration.reverseProxy`. One entry
(interstream/app/manifest.json:25-36):

```json
{ "apiPath": "api", "target": "http://localhost:2725", "access": "admin" }
```

- `apiPath` is "API path relative to the ACAP application home path", so `api` becomes
  `/local/<appName>/api` (microapp/application-manifest-schema-v2.2.0.json:686-690).
- `target` must match `^(http://|ws://|fcgi://)+[\w/.-:]+$`: http, WebSocket or FastCGI
  (schema:691-695). A second entry form takes a unix socket (`^(unix:/)+...`) and needs `apiType`
  (schema:660-679). None of the four projects uses fcgi or a unix socket.
- `access` is one of `admin`, `operator`, `viewer`, `anonymous` (schema:696-704). The projects use
  `admin` and `operator` only. `viewer` and `anonymous` are not tested anywhere.
- All three keys are required (schema:707-711).

### 3.1 The whole path is forwarded

The camera forwards the full public path. The app receives `/local/<appName>/api/info`, not
`/api/info`. "The camera forwards the full proxy path; a target with a sub-path is wrong. Keep
targets at the root." (cameravms/CLAUDE.md:167). So:

- Targets are always `http://localhost:<port>` with no path (all five manifests, for example
  cameravms/backend/manifest.json:21-24).
- Every app strips its mount by hand. The Rust apps:

```rust
const MOUNT: &str = "/local/interstream/";
let path = match request.path.find(MOUNT) {
    Some(0) => request.path[MOUNT.len()..].to_string(),
    _ => request.path.trim_start_matches('/').to_string(),
};
```

  (interstream/crates/acap/src/main.rs:39,155-158; the same in
  microapp/crates/host/src/main.rs:22,104-107 and video_acap/src/bin/videooverlay/main.rs:39,182-185).
  The second arm makes the same routes work without the proxy (a PC, the Vite dev server).
- NAVE finds the last API prefix in the path and treats everything before it as the mount
  (cameravms/backend/api.go:328,373-383). See section 4.

### 3.2 WebSocket targets

A WebSocket path needs its own entry with a `ws://` target. NAVE:
`{ "apiPath": "ws/op", "target": "ws://localhost:2718", "access": "operator" }`
(cameravms/backend/manifest.json:23). The schema allows `http://`, `ws://`, `fcgi://` only, so the
proxy speaks plain text to the app also when the browser uses HTTPS (schema:693). The page picks
`wss:` or `ws:` from its own protocol (cameravms/src/api/real.ts:106-110).

### 3.3 What the app sees of a request

- `Host` and `X-Forwarded-Host`. The Rust apps treat `X-Forwarded-Host` as the host the browser
  used, with `Host` as the fallback, and accept a comma list (video_acap/src/http.rs:221-229).
  microapp's comment: "Behind the proxy only the forwarded host counts; the Host header then names
  this host itself" (microapp/crates/host/src/main.rs:342).
- `Origin` as the browser sent it (same sources).
- The login is the camera's business: no app reads `Authorization` or any user header (the only
  headers read are `Origin`, `X-Forwarded-Host`, `Host`, `Content-Length`, `Transfer-Encoding`:
  video_acap/src/http.rs:152-155,226-228; NAVE adds `Upgrade` and the `Sec-WebSocket-*` headers:
  cameravms/backend/api.go:391, cameravms/backend/relay.go:36).
- Measured on the dev camera (AXIS OS 12, December 2026, `node tools/acap.mjs levels` of acapkit):
  the proxy hands the app these headers: `Host`, `Authorization`, `User-Agent`, `Accept`,
  `X-Remote-User`, `X-Remote-User-Group`, `X-Forwarded-For`, `X-Forwarded-Host`,
  `X-Forwarded-Server`, `Connection`.
  - `X-Remote-User` and `X-Remote-User-Group` name the user the camera has verified. Their exact
    values were not read (the check lists names only).
  - `Authorization` is forwarded as the browser sent it. With digest login that is not the
    password, with basic login it is. An app must never log, store or pass on this header.
- Measured the same day with three accounts (administrator, operator, viewer) against the proxy
  paths of `examples/events`: each account gets 200 on the paths of its own level and below, and
  401 on a higher one. An operator on `api/admin` gets 401, a viewer on `api/op` and `api/admin`
  gets 401. The answer for "known user, level too low" is 401, not 403.
- `/axis-cgi/usergroup.cgi` answers for any account with its groups: `operator viewer` for an
  operator, `viewer` for a viewer. A page can read its own level from it.
- Not verified: whether a lower-level user can reach the local port around the proxy. The apps bind
  `127.0.0.1` only, which keeps the network out, not other processes on the camera.

### 3.4 Behaviour that cost time

- A request with a body too large: if the app answers before the sender has finished sending, the
  browser behind the proxy gets "502 Bad Gateway" instead of the app's answer. video_acap therefore
  reads and throws away the rest (up to 64 MB, read timeout 1 s) before it writes the 413
  (video_acap/src/http.rs:96-102). microapp's older server does not do this
  (microapp/crates/host/src/http.rs:84-93). The e2e test checks that a 5 MB piece gets 413 with an
  error body through the proxy (video_acap/scripts/e2e.mjs:128-130).
- Without a login the camera itself answers 401, the app is never asked
  (video_acap/scripts/e2e.mjs:86-87).
- An operator opening an admin path gets 403 (cameravms/CLAUDE.md:77-78). In NAVE's case that 403
  can come from the camera (path access) or from the app (mount check); the first was not tested
  with an operator account: "Not checked yet: an operator account through the proxy"
  (cameravms/CLAUDE.md:196).
- Server-Sent Events pass through the proxy when the app writes
  `Cache-Control: no-store, no-transform` and `X-Accel-Buffering: no` and flushes each event
  (video_acap/src/http.rs:112-113). The e2e test reads three or more events in 3 s through the
  proxy (video_acap/scripts/e2e.mjs:173-175).
- Path traversal: `ui/../../etc/passwd` through the proxy ends in 404 or 400
  (video_acap/scripts/e2e.mjs:96-97). The app looks names up in a fixed table of embedded files, so
  nothing outside can be served (video_acap/src/assets.rs:8-12).
- The Vite dev proxy keeps a stream open after the browser is gone, so a run that depends on "nobody
  reads" is not stopped there (microapp/CLAUDE.md:212-213).
- The camera's own event rules can call an app through the web server on loopback: recipient
  `http://127.0.0.1/local/videooverlay/api/play?...` with an administrator's login, action "Send
  notification through HTTP", method POST (video_acap/README.md:83-87).

## 4. User levels

The camera knows admin, operator and viewer accounts. A proxy path lets through its `access` level
and above (admin through an operator path is used by NAVE; admin through all paths in the Rust apps).

### 4.1 The Rust apps: admin only

Two entries, `ui` and `api`, both `access: "admin"` (interstream/app/manifest.json:25-36,
microapp/app/manifest.json:75-80). The head comment of each main.rs says "after it has checked the
login, admin only" (interstream/crates/acap/src/main.rs:4-5).

### 4.2 NAVE: the proxy path is the level

Manifest (cameravms/backend/manifest.json:20-25):

```json
"reverseProxy": [
  { "apiPath": "ui",        "target": "http://localhost:2718", "access": "operator" },
  { "apiPath": "api/op",    "target": "http://localhost:2718", "access": "operator" },
  { "apiPath": "ws/op",     "target": "ws://localhost:2718",   "access": "operator" },
  { "apiPath": "api/admin", "target": "http://localhost:2718", "access": "admin" }
]
```

All four point at the same port. Because the camera forwards the whole path, a request for
`/local/nave/ui/api/admin/devices` would arrive through the `ui` entry (operator access) and still
contain `/api/admin/`. The backend closes that hole with a mount check: an API route is served only
when it sits directly under `/local/nave` (cameravms/backend/api.go:330-338,383-388):

```go
var apiPrefixes = []string{"/api/op/", "/api/admin/", "/ws/op/"}
const appHome = "/local/nave"
...
mount, route := r.URL.Path[:at], r.URL.Path[at:]   // at = last index of a prefix
if !s.dev && mount != appHome {
    fail(w, http.StatusForbidden, errors.New("this path does not lead to "+route))
    return
}
```

"The backend serves an API route only directly under `/local/nave/` (that mount check IS the role
split)" (cameravms/CLAUDE.md:22).

- Operator may: live, archive, export, device list without addresses or accounts. Admin: everything
  else. "Viewer accounts have no access" (cameravms/CLAUDE.md:82-83).
- The same data at two levels uses two routes: `GET api/op/devices` (reduced) and
  `GET api/admin/devices` (full) (cameravms/backend/api.go:345,357).
- Role probe from the page: `GET api/admin/ping` answers `{"admin":true}`; the page treats a
  non-OK answer as "operator" (cameravms/backend/api.go:356, cameravms/src/api/real.ts:38-42).
  That is for the look of the page only; the path check is what protects.
- The page text for 403 is "Your account may not do this" (cameravms/src/api/real.ts:23).
- The package's `html/` folder is admin-only by default, so a page for operators cannot live there.
  It holds only `redirect.html`, and the real page is served by the app under `ui/`
  (cameravms/CLAUDE.md:23, cameravms/backend/html/redirect.html:24-25).

## 5. Request blocking: `System.PreventDoSAttack`

Symptom: the camera answers "Forbidden" to every page for minutes
(cameravms/deploy.ps1:6-7, cameravms/backend/digest.go:31-33).

What is known:

- With the parameter `System.PreventDoSAttack` on, AXIS OS blocks a client for minutes after about
  5 requests to the same URL in 30 s (cameravms/CLAUDE.md:168-169, microapp/CLAUDE.md:131-132).
- The whole URL with its query counts: "Six requests to one path with different queries in a second
  were not blocked" on the host camera (cameravms/CLAUDE.md:169-170, cameravms/backend/ptz.go:24-25).
- The same 403 appears after failed logins (cameravms/backend/digest.go:31-33,
  cameravms/backend/adddevice.go:67).
- The number is approximate in the sources: "about 5" (CLAUDE.md files), "about four"
  (cameravms/src/components/PtzControls.vue:11). NAVE's backend budgets 4 equal requests per 30 s
  (cameravms/backend/digest.go:201-204, cameravms/backend/ptz.go:35-36).
- Requests from the app to its own camera over loopback were never blocked in bursts, so NAVE does
  not pace the host camera (cameravms/backend/digest.go:216-218). microapp's stdlib still warns
  scripts not to call one function in a fast loop (microapp/stdlib/vapix.js:29-30).
- The parameter can be read: `param.cgi` group `System.PreventDoSAttack`; any value but `no` counts
  as on (cameravms/backend/api.go:234-238).

### 5.1 The changing query

Every repeated request from a browser or a script carries a query value that changes. The name is
`n` everywhere:

| Where | Code | Source |
| --- | --- | --- |
| microapp page | `api(path) + '?n=' + Date.now().toString(36)` | microapp/ui/src/main.js:14 |
| overlaybench, videooverlay pages | `url + (url.includes('?') ? '&' : '?') + 'n=' + Date.now()` | video_acap/ui/src/main.js:38, video_acap/player-ui/src/main.js:38 |
| interstream page | `n=${Date.now()}${counter++}` (a counter too: two calls in one millisecond) | interstream/ui/src/main.js:7-10 |
| redirect.html | `fetch('api/info?n=' + Date.now(), ...)` once a second | video_acap/app/html/redirect.html:38-39 |
| Node helpers | `'n=' + n++` | video_acap/scripts/e2e.mjs:22-26, microapp/scripts/camrun.mjs:35-36 |
| chunked upload | the `offset=` value already makes every URL different | video_acap/scripts/upload.mjs:37 |

The apps ignore the parameter; routing looks at the path only.

Exceptions found in the sources (record of the state, not a recommendation):

- NAVE's page adds no changing query. It polls slowly instead: clocks every 10 s, devices every
  30 s (cameravms/CLAUDE.md:30,60; cameravms/src/api/real.ts:9-18).
- NAVE's `redirect.html` polls `api/op/settings` once a second for up to 60 s without a changing
  query (cameravms/backend/html/redirect.html:39-50). Whether that can trip the block was not
  recorded.
- interstream's `EventSource('../api/events')` has no changing query and no slow retry
  (interstream/ui/src/main.js:228).

### 5.2 Other consequences

- Server-Sent Events: a browser retries a broken `EventSource` at once and again, which the camera
  blocks. overlaybench closes the source in `onerror` and opens a new one after 5 s
  (video_acap/ui/src/main.js:284-292); videooverlay after 3 s
  (video_acap/player-ui/src/main.js:498-508).
- Live video reconnects grow to 30 s (microapp/ui/src/main.js:1172-1175,
  video_acap/ui/src/main.js:320-322, interstream/ui/src/main.js:198-199).
- Prefer a stream to polling: "No polling: the camera blocks a client that asks the same address
  about five times in 30 s" (interstream/SPEC.md:401-402).
- Read several parameter groups in one `param.cgi` call with a comma list
  (cameravms/CLAUDE.md:170-171, cameravms/backend/api.go:230-234).
- A held PTZ button is one move request and one stop request, never a stream of requests
  (cameravms/backend/ptz.go:25-28, cameravms/src/components/PtzControls.vue:11-13). For a protected
  remote camera the backend refuses a command that would go over the budget with 429 before it
  reaches the camera (cameravms/backend/ptz.go:355-358).
- For remote cameras with the protection on, NAVE waits before sending a fifth equal request
  (`pace`, cameravms/backend/digest.go:212-240), keeps what Verify found for 10 minutes so Add does
  not ask again (cameravms/backend/adddevice.go:13-17), and gives the clock check a URL nothing else
  uses at 3 requests per 30 s (cameravms/backend/clock.go:16-21).
- Deploy scripts make few calls on purpose (video_acap/deploy.ps1:7-8).

## 6. Origin checks

The camera has checked the login, but a logged-in browser can be made to send a request by a page of
another site. So every request that changes something is checked against the page's origin. Two
policies exist.

Policy A, a missing `Origin` passes (video_acap, interstream, NAVE):

```rust
pub fn same_origin(request: &Request) -> bool {
    let Some(origin) = request.header("Origin") else { return true };
    let host = origin.split_once("://").map(|(_, h)| h).unwrap_or(origin);
    let named = request.header("X-Forwarded-Host").or(request.header("Host")).unwrap_or("");
    named.split(',').any(|h| h.trim().eq_ignore_ascii_case(host))
}
```

(video_acap/src/http.rs:221-230). Reason given: a request without `Origin` is no browser's
cross-site request but a script or the camera's own event rule, and its login was checked like any
other. NAVE's Go version compares `u.Host` with `r.Host` or `X-Forwarded-Host`
(cameravms/backend/api.go:437-447).

Policy B, a missing `Origin` is refused (microapp):
`let Some(origin) = request.header("Origin") else { return false };`
(microapp/crates/host/src/main.rs:339-345). Consequence: a script must send the header itself;
`camrun.mjs` sets `Origin: https://<camera>` (microapp/scripts/camrun.mjs:33) and the Vite dev proxy
adds it (microapp/ui/vite.config.js:25-26). With `--dev` a second rule applies: no origin, or
`localhost`, `127.0.0.1`, `[::1]` (microapp/crates/host/src/main.rs:349-358).

Common points:

- Applied to every method but GET (interstream/crates/acap/src/main.rs:161,
  microapp/crates/host/src/main.rs:109). So a GET must never change anything.
- NAVE also checks WebSocket handshakes, which are GETs "but carry the viewer's login"
  (cameravms/backend/api.go:390-395).
- Refusal is 403. Texts: "This request does not come from a page of this camera" (video_acap,
  interstream), "Requests must come from the editor page" as plain text (microapp), "request from
  another site refused" (NAVE).
- Verified through the real proxy: `POST api/stop` with `Origin: https://elsewhere.example` gives
  403 (video_acap/scripts/e2e.mjs:90-91).
- Only the host part is compared, not the scheme (video_acap/src/http.rs:227-229).

## 7. Login, cookies and sessions as seen by an app

- The app implements no login, no cookie and no session. The browser's login to the camera covers
  the app's pages and API because they are the same origin (cameravms/src/api/real.ts:6,
  microapp/CLAUDE.md:157-158 "with the browser's own login").
- Pages send `credentials: 'same-origin'` and `cache: 'no-store'` with `fetch`
  (cameravms/src/api/real.ts:14-15, video_acap/ui/src/main.js:40).
- The login the camera asks for is digest or basic "as the camera is set up"; tools use
  `curl --anyauth` (video_acap/README.md:93-94, video_acap/scripts/e2e.mjs:28).
- A page handles 401 and 403 from the camera as its own case: "The camera refused the request. Log
  in as an administrator and reload the page." (microapp/ui/src/main.js:945).
- In a headless browser the login is answered through the DevTools protocol event
  `Fetch.authRequired` (cameravms/CLAUDE.md:147-150).
- All apps of a camera share one origin, so they share `localStorage`. Keys carry the app's name:
  `nave.settings` ("other apps on the same camera share this origin",
  cameravms/src/settings.ts:14-15), `microservices.theme` (microapp/ui/public/theme.js:2).
- Not verified: the cookie or session mechanism of the camera's own web interface. No project
  touches it.

## 8. HTTP and HTTPS

- The proxy target is always plain `http://` or `ws://` on loopback; TLS ends at the camera's web
  server (schema:693).
- A page builds the socket address from its own protocol:
  `(location.protocol === 'https:' ? 'wss://' : 'ws://') + location.host + '/rtsp-over-websocket'`
  (microapp/ui/src/live.js:18).
- The camera's certificate is self-signed in every development setup: `curl -k`, Vite
  `secure: false`, Edge `--ignore-certificate-errors` (video_acap/scripts/e2e.mjs:27,
  microapp/ui/vite.config.js:23, cameravms/CLAUDE.md:148).
- From inside the camera, the VAPIX address is plain HTTP on port 80: `127.0.0.12:80`
  (microapp/crates/host/src/packages/vapix.rs:24-25, cameravms/backend/digest.go:248-262).
- An event rule recipient can use `http://127.0.0.1/local/<app>/...` (video_acap/README.md:83-84).
- Not verified in the four projects: which browser features are missing when the camera is opened
  over plain HTTP (secure context). acapkit/SPEC.md:168-175 lists it as to confirm.

## 9. Loopback addresses

| Address | Use | Source |
| --- | --- | --- |
| `127.0.0.1:<port>` | the app's own listener, target of the proxy | section 1 |
| `127.0.0.1:80` | the camera's web server from inside, with a normal account (event rule recipient) | video_acap/README.md:83-85 |
| `127.0.0.12:80` | the camera's web server for VAPIX service accounts: "Service-account credentials are only honoured on 127.0.0.12, not on 127.0.0.1" | cameravms/backend/local.go:13-16, microapp/crates/host/src/packages/vapix.rs:5-6 |

The service account must be asked for under the id `"default"`: `param.cgi` answers 401 to an
account asked for under another id (cameravms/backend/local.go:18-19). Details in
`vapix-inside-app.md`.

microapp's outbound HTTP package refuses every loopback and own-interface address, because "Local
services (this app's own API, the VAPIX service-account address 127.0.0.12) trust loopback"
(microapp/crates/host/src/packages/http.rs:11-18).

## 10. Process facts

- Working directory: the app's own folder. `localdata/` relative to it is "the part that survives
  updates" (microapp/crates/host/src/main.rs:53-54). It is "readable by the app only"
  (cameravms/CLAUDE.md:89). Details in `storage-and-params.md`.
- The proxy passes on a response header of the app's own (measured on a P3265-V with AXIS OS
  12.11.147 with acapkit's `examples/events`: `X-Akevents-Progress` of `api/view/demo/bytes`
  arrives over HTTPS beside the proxy's own headers).
- The proxy passes on a body that the app sends in pieces (chunked transfer; measured the same
  way: 300,000 lines, 6.2 MB, of `api/view/demo/rows` arrive whole over HTTP/2).
- The proxy and a request that was given up (measured the same way, with a route that waited 12
  seconds and looked at its connection every 100 ms): a client that gave the request up after 2
  seconds (`curl -m 2`, over HTTPS) got nothing, and the app's connection from the proxy stayed
  open for all 12 seconds. So an app does not learn that nobody waits any more: it finishes the
  work and its answer is thrown away. A browser that aborts a request was not tried.
- Log levels: a line on stderr that starts with `<3>` comes back as `[ ERR ]`, one with `<4>` as
  `[ WARNING ]`, every other as `[ INFO ]` (measured on a P3265-V with AXIS OS 12.11.147, with
  `examples/events` of acapkit and its route `demo/log`). `acapkit_sys::log` writes these marks
  when the app runs as a service (the variable `JOURNAL_STREAM` is set).
- Log: the apps write to stderr with `eprintln!` (Rust) or `log.Printf` (Go, with
  `log.SetFlags(0)` because "syslog adds the time"), and read it back at
  `https://<camera>/axis-cgi/admin/systemlog.cgi?appname=<appName>`
  (measured on AXIS OS 12.11: a line is `<time> <host name> [ LEVEL ] <app>[<pid>]: <text>`; the
  host name holds the serial number, so `<ak-log>` leaves it out; six readings of this address
  six seconds apart were all answered)
  (interstream/crates/acap/src/main.rs:138, cameravms/backend/main.go:19, cameravms/CLAUDE.md:145-146).
  No project calls syslog itself.
- Start order: an app can start before the camera's web server is ready. NAVE retries its first
  VAPIX call every 10 s until it works (cameravms/backend/main.go:40-42,76-77).
- After install or start the app needs a moment before it answers. `redirect.html` polls up to
  60 s, once a second, then says "<app> does not answer" (video_acap/app/html/redirect.html:37-50).
- Stopping: interstream installs handlers for signal 15 and 2 through libc `signal`, sets a flag,
  and a thread ends the render thread, calls `axo_stop` and exits with 0, so its overlays leave the
  picture (interstream/crates/acap/src/main.rs:54-63,115-136, interstream/SPEC.md:298). The other
  apps install nothing.
- `runMode: "respawn"` is set in four of five manifests (for example
  interstream/app/manifest.json:15). What exactly triggers a respawn was not measured in the sources.
- The service account can change "(an app update, a reset)": on a refusal ask D-Bus again, at most
  once a minute (cameravms/backend/main.go:47-56).
- The shared D-Bus system bus connection of a library must never be closed by one caller; NAVE opens
  a private connection per call (cameravms/backend/local.go:25-31).

## 11. Installing

- An interrupted upload of a package removes the app from the camera. Installing can take over
  2 minutes when the camera is busy; the deploy script waits 10 minutes
  (cameravms/CLAUDE.md:172-173, microapp/CLAUDE.md:144).
- A renamed `appName` is a new app on the camera; the old one and its data stay until removed
  (cameravms/CLAUDE.md:31).
- After a deploy, reload the page explicitly: hash-only navigation does not reload
  (cameravms/CLAUDE.md:178). The apps answer every page with `Cache-Control: no-store` so the
  browser never shows the old version (video_acap/src/http.rs:179-180, cameravms/backend/api.go:400-401).
- Details of the endpoints in `build.md`.

## 12. Open questions for a real camera

1. Does the proxy pass the user's name or level to the app in a header?
2. Can a process of a lower-level context, or another app, reach `127.0.0.1:<port>` directly?
3. Does `access: "viewer"` and `"anonymous"` behave like the other two?
4. Why does the inline script of `html/redirect.html` run when proxied pages may not have one?
5. Does NAVE's once-a-second poll of one URL in `redirect.html` trip the block when the app is slow
   to start?
6. Are requests from the app to `127.0.0.1` and `127.0.0.12` exempt from the block in general, or
   only in the bursts that were tried?
7. An operator account through NAVE's paths (never checked, cameravms/CLAUDE.md:196).
8. What the browser loses on plain HTTP.

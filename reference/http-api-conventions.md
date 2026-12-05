# HTTP API conventions of the apps

How five apps (microservices, overlaybench, videooverlay, interstream in Rust; NAVE in Go) shape
their own HTTP API behind the camera's reverse proxy. The conventions were never written as one
rule set; this file records what the code does, with the differences. For the proxy, the levels,
the origin check and the request block see `platform.md`.

## 1. Addresses

- Public: `https://<camera>/local/<appName>/` then `ui/...` for the page and `api/...` for the API
  (interstream/SPEC.md:375, video_acap/README.md:93).
- The page calls `../api/<path>` relative to `ui/` (microapp/ui/src/main.js:10-11).
- Each main.rs lists its routes in the head comment
  (interstream/crates/acap/src/main.rs:7-15, video_acap/src/bin/videooverlay/main.rs:6-23).
- NAVE has one prefix per level: `api/op/...`, `api/admin/...`, `ws/op/...`
  (cameravms/backend/api.go:328,345-370).

## 2. The server (Rust apps)

Written by hand, no HTTP crate, the same file at three ages: video_acap/src/http.rs (newest),
interstream/crates/acap/src/http.rs (a copy), microapp/crates/host/src/http.rs (oldest).

- "every connection is one request on its own thread and is closed afterwards"
  (video_acap/src/http.rs:1-4). `serve` blocks in the accept loop and starts one thread named
  `http` per connection (http.rs:70-82). Every answer carries `Connection: close` (http.rs:182).
- Handler type: `Fn(Request) -> Answer + Send + Sync + 'static`, with
  `enum Answer { Full(Response), Stream(Box<dyn FnOnce(&mut TcpStream) + Send>) }` (http.rs:64-73).
- Limits: head 16 KB (`MAX_HEAD`), body 4 MB (`MAX_BODY = 4 * 1024 * 1024`), read timeout 15 s,
  `TCP_NODELAY` (http.rs:11-13,85-86). In microapp `MAX_BODY` is `files::MAX_FILE`, also 4 MB
  (microapp/crates/host/src/http.rs:13).
- A request with `Transfer-Encoding` is refused with 411 "The request must say how long its body
  is"; only `Content-Length` bodies are read (http.rs:152-158).
- A body over the limit gets 413 with the error shape. video_acap first drains what the sender
  still sends, 64 MB at most with a 1 s read timeout, because an early answer reaches the browser
  as 502 from the camera's proxy (http.rs:96-102). microapp does not drain.
- Path is percent-decoded, the query is kept raw; `Request::param(name)` and
  `query_value(query, name)` decode one value (http.rs:27-29,217-219). `+` is not turned into a
  space (http.rs:197-214).
- Header lookup ignores case (http.rs:36-38).
- Reason phrases exist for 200, 400, 403, 404, 405, 409, 413, 507; any other status is sent with
  the phrase "Error" (http.rs:168-178).
- No router. The handler strips the mount, splits on `/` and matches on method and parts:

```rust
match (method, parts.as_slice()) {
    ("GET", ["api", "info"]) => ...,
    ("PUT", ["api", "media", name]) if assets::plain_name(name) => ...,
    ("GET", ["api", "files", file @ ..]) => ...,
    ("GET", ["ui", rest @ ..]) => Answer::Full(assets::file(assets::PLAYER, &rest.join("/"))),
    _ => error(404, "Not found"),
}
```

  (video_acap/src/bin/videooverlay/main.rs:191-298, microapp/crates/host/src/main.rs:113-276).

Headers of every full answer (http.rs:181-189):

```
HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: <n>
[Content-Encoding: gzip]
Cache-Control: no-store
X-Content-Type-Options: nosniff
Connection: close
```

`Cache-Control` is `public, max-age=31536000, immutable` only when `Response.keep` is set, which
happens for embedded files under `assets/` (names with a content hash from Vite); `index.html` is
never kept (http.rs:179-188, video_acap/src/assets.rs:22-24). Embedded files are stored gzipped and
always sent with `Content-Encoding: gzip`, whatever the request says (assets.rs:21-23).

## 3. NAVE's server (Go)

- `net/http` with `http.NewServeMux` and method patterns such as
  `"PUT /api/admin/devices/{id}/disks/{disk}/retention"`; `ReadHeaderTimeout` 10 s
  (cameravms/backend/api.go:344-370, cameravms/backend/main.go:35).
- A wrapper finds the mount, refuses a route reached through another path with 403, sets
  `Cache-Control: no-store`, applies the origin check, then hands the bare route to the mux
  (api.go:372-397).
- Bodies are JSON, read with a 1 MB limit: `json.NewDecoder(io.LimitReader(r.Body, 1<<20))`
  (api.go:324-326). Answers through `writeJSON(w, status, v)` with `Content-Type: application/json`
  and `Cache-Control: no-store` (api.go:313-318).
- The page is embedded with `//go:embed all:ui` and served under `/local/nave/ui/` with
  `no-store`, and with no ETag or Last-Modified, "so the browser always runs the UI of the installed
  version"; `/local/nave/ui` redirects to `/local/nave/ui/` with 302 (api.go:400-435,
  cameravms/backend/ui.go:12-13).
- `src/api/types.ts` is "THE contract between UI and backend" (cameravms/CLAUDE.md:116).

## 4. Shapes

Error: an HTTP status and one JSON object with a sentence for the user.

```json
{ "error": "The file is 1048576 bytes long: continue there" }
```

- Rust: `Response::json(status, format!("{{\"error\":{}}}", json::string(message)))`
  (video_acap/src/bin/videooverlay/main.rs:141-143, microapp/crates/host/src/main.rs:91-93).
- Go: `writeJSON(w, status, map[string]string{"error": err.Error()})` (cameravms/backend/api.go:320-322).
- The server's own errors (400, 411, 413 before a handler runs) use the same shape, "so the page
  can show the sentence" (video_acap/src/http.rs:90-103).
- Exceptions: microapp's origin refusal is plain text, `Response::text(403, "Requests must come
  from the editor page")`, and so is its 404 outside `api/`
  (microapp/crates/host/src/main.rs:110,275). microapp answers `409 {"error":"busy"}` for a second
  run, a code word, not a sentence (main.rs:244). NAVE's relay uses `http.Error` plain text
  (cameravms/backend/relay.go:75-87).

Success without data: `{"ok":true}` (microapp/crates/host/src/main.rs:97,
video_acap/src/bin/overlaybench/main.rs:115, cameravms/backend/api.go:786). Variants: a stop
answers `{"stopping":true}` in microapp (main.rs:269) and the current status in videooverlay
(video_acap/src/bin/videooverlay/main.rs:286-289).

Keys are camelCase: `memoryMb`, `buttonsShown`, `lastError`, `streamError`, `eventsError`,
`overlayError`, `pieceLimit`, `lastConversion`, `scriptMemoryBytes`, `retryIn`, `notConverted`,
`delayP95Ms` (interstream/crates/acap/src/main.rs:165-173,243-261,
video_acap/src/bin/videooverlay/main.rs:193, microapp/crates/host/src/main.rs:206,314). A value
that is absent is `null`, not a missing key (videooverlay main.rs:64,195).

Client side, every page turns the shape into an `Error`:

```js
const body = await response.json().catch(() => ({}))
if (!response.ok) throw new Error(body.error || 'The app answered ' + response.status)
```

(video_acap/ui/src/main.js:39-44, interstream/ui/src/main.js:9-14, cameravms/src/api/real.ts:22-30).

## 5. Requests

- Methods: GET reads, PUT replaces or uploads, DELETE removes, POST acts. Every method but GET
  passes the origin check (interstream/crates/acap/src/main.rs:161). A wrong method on a known path
  falls through to 404, not 405: "play needs POST" gives 404 (video_acap/scripts/e2e.mjs:158-159).
- Small values travel in the query, also for POST:
  `POST api/play?file=clip.mp4&loop=1&opacity=0.8&x=0.6&y=0.6&width=0.35&height=0.35`
  (video_acap/src/bin/videooverlay/main.rs:150-178),
  `POST api/run?mode=..&width=..&height=..&fps=..&seconds=..&alpha=..&buffers=..&compressed=..`
  (video_acap/src/bin/overlaybench/main.rs:181-211), `POST api/run?file=<path>` and
  `POST api/background/<file>?action=start|stop|autostart-on|autostart-off`
  (microapp/crates/host/src/main.rs:219-242), `POST api/files/<path>?to=<new path>` (main.rs:152).
  Reason: the Rust hosts have no JSON reader, "requests carry their values in the query", and an
  event rule of the camera can send such a request as it is
  (video_acap/src/bin/videooverlay/main.rs:22).
- Flags in the query are `1` or `true` (videooverlay main.rs:164).
- Every query value is checked and a wrong one is 400 with a sentence that names the parameter and
  the range: "x must be a number from 0 to 1", "fps must be a whole number from 1 to 60"
  (videooverlay main.rs:154, overlaybench main.rs:185).
- The resource is in the path: `api/media/<name>`, `api/files/<path>`, `api/press/<id>`,
  `api/runs/<id>/stop`, `api/inputs/<file>`, `api/admin/devices/{id}/rules/{rule}`.
- Names in paths are restricted. `plain_name`: 1 to 100 bytes, ASCII letters, digits, `.`, `_`,
  `-`, not starting with a dot (video_acap/src/assets.rs:28-31). A name that fails does not match
  the route and gets 404 (e2e.mjs:124-127).
- Bodies are raw bytes (a file, one piece of an upload) or one JSON document that replaces a
  resource whole: `PUT api/config` (64 KB at most, checked as a whole, the stored document comes
  back; interstream/crates/acap/src/main.rs:175-196), `PUT api/inputs/<file>`
  (microapp/crates/host/src/main.rs:166-176), `PUT api/agent` (main.rs:182-185).
- NAVE sends JSON bodies for everything that changes, for example
  `POST api/op/devices/{id}/ptz` with `{"channel":1,"action":"move","pan":0,"tilt":50}`
  (cameravms/backend/backend_test.go:520), and keeps the query for reads:
  `GET api/op/recordings?channel=`, `GET api/op/devices/{id}/ptz/presets?channel=`
  (cameravms/src/api/real.ts:49,99).
- Repeated requests carry a changing `n=` query that the server ignores (see `platform.md`).

Statuses in use:

| Status | Meaning in these apps | Example |
| --- | --- | --- |
| 200 | every success | |
| 400 | a value is wrong or missing | videooverlay main.rs:284 |
| 403 | origin check, or (NAVE) wrong proxy path | interstream main.rs:162, api.go:386 |
| 404 | unknown route, unknown resource, name not allowed | microapp main.rs:260,273 |
| 409 | the state does not allow it now: playing, a run is going on, wrong offset, name exists | videooverlay main.rs:219,236; overlaybench main.rs:218 |
| 411 | request without Content-Length | http.rs:152-154 |
| 413 | body or file too large | http.rs:159-161, microapp files.rs:116 |
| 422 | NAVE: the camera refused (verify, PTZ) | api.go:697, ptz.go:362 |
| 429 | NAVE: a PTZ command over the budget of a protected camera | ptz.go:358 |
| 500 | the app failed (writing a file, a library error) | videooverlay main.rs:266 |
| 502 | another host failed: NAVE's camera unreachable or refusing, microapp's agent provider | api.go:169-174, microapp main.rs:188 |
| 503 | NAVE: too many relayed streams (16 by default) | relay.go:82-87, main.go:17 |
| 507 | the upload does not fit in the storage | videooverlay main.rs:254 |

401 never comes from an app; it is the camera's answer to a missing login (e2e.mjs:86-87).

## 6. `api/info`

Every Rust app has `GET api/info`: what the app is and what is missing with the reason. A missing
camera library does not stop the app; info says why a feature is off. `redirect.html` polls it to
learn that the app is up.

The keys below are from the code; the values are made-up examples.

interstream (interstream/crates/acap/src/main.rs:165-173):

```json
{ "app": "interstream", "version": "0.1.0",
  "picture": { "width": 1920, "height": 1080 },
  "ready": false,
  "missing": [ { "library": "overlay", "error": "<reason>" } ],
  "eventsError": null, "cores": 4 }
```

videooverlay (video_acap/src/bin/videooverlay/main.rs:192-196):

```json
{ "app": "videooverlay", "version": "0.7.0", "overlay": true, "overlayError": null,
  "cores": 4, "lastConversion": null, "pieceLimit": 4194304,
  "picture": { "width": 1920, "height": 1080 } }
```

overlaybench (video_acap/src/bin/overlaybench/main.rs:83-89):
`{ "app", "version", "modes": [..], "overlay": bool, "overlayError": string|null, "cores" }`.

microservices (microapp/crates/host/src/main.rs:299-326):

```json
{ "name": "Micro Services", "version": "1.2.0", "engine": "QuickJS",
  "memoryBytes": 0, "scriptMemoryBytes": 0,
  "run": { "id": 3, "file": "a.js" },
  "limits": { "memoryBytes": 33554432, "memoryPoolBytes": 67108864, "lines": 1000,
              "outputBytes": 262144, "fileBytes": 4194304 },
  "packages": [ { "name": "param", "version": "0.1.0", "available": true, "reason": null } ] }
```

`run` is `null` when nothing runs; it lets a reloaded page pick a running script up again
(main.rs:308-312). The limits come from run.rs:20-28.

Differences: the key for the app is `app` (an id) in three apps and `name` (the friendly name) in
microapp. "What is missing" has three shapes: `missing: [{library, error}]`, `overlay` plus
`overlayError`, and `packages: [{available, reason}]`. The upload piece size is published as
`pieceLimit` (the inventory's `maxBody` does not exist in the source).

NAVE has no info route. Its `redirect.html` polls `GET api/op/settings`
(cameravms/backend/html/redirect.html:39), and the page asks `GET api/admin/ping`, answer
`{"admin":true}`, to learn the level (cameravms/backend/api.go:356).

## 7. `api/status` and `api/events`

`GET api/status` gives the current state as one JSON object. `GET api/events` gives the same object
again and again as Server-Sent Events, so a page does not poll.

| App | Status object | Event stream |
| --- | --- | --- |
| videooverlay | `{ "session": <session> or null }` (main.rs:311-313) | the status every 500 ms (main.rs:365-373) |
| overlaybench | `{ "run": <summary> or null }` (main.rs:176-179) | every 1000 ms `{ "run", "from", "samples": [new lines] }` (main.rs:242-266) |
| interstream | one flat object (main.rs:235-262) | the status every 500 ms as the default event, and `event: press` at once; the loop wakes every 50 ms (main.rs:265-287) |
| microservices | none; `api/info.run` and `GET api/background` | per run: `GET api/runs/<id>/events` (run.rs:102-140) |
| NAVE | none | none; the page polls `api/op/clocks` every 10 s and devices every 30 s (cameravms/CLAUDE.md:30,60) |

A videooverlay session (video_acap/src/bin/videooverlay/player.rs:79-88):

```json
{ "id": 1, "started": 0,
  "play": { "file": "clip.ts", "loop": false, "x": 0.5, "y": 0.5, "width": 0.4, "height": 0.4, "opacity": 0.8 },
  "phase": "playing", "error": null,
  "video": { "codec": "mpeg2video", "width": 960, "height": 540, "fps": 25, "kbit": 0, "seconds": 3 },
  "shown": 0, "dropped": 0, "fps": 25, "cpu": 3.1, "memoryMb": 20,
  "streams": [ { "width": 1920, "height": 1080 } ] }
```

`phase` is one of `starting`, `playing`, `ended`, `stopped`, `error` (player.rs:52).

interstream's status keys: `now, link {state, address, server, error, since, reports}, cursor {x, y,
look}, hovered, pressed, toggles, buttonsShown, streams [{id, width, height, overlays}],
streamError, counters {since, tick, draw, adjust, paint, create, delay, delayP95Ms, waits, errors,
lastError}, events {error, sent, failed, lastError}, fired, cpu, memoryMb`
(interstream/crates/acap/src/main.rs:243-261).

overlaybench also has `GET api/samples?from=n`, answer `{ "id", "from", "samples": [..] }`, to read
the per-second lines of a run by position (video_acap/src/bin/overlaybench/main.rs:118-128).

## 8. Server-Sent Events in detail

Head written by the server before the handler's closure gets the socket
(video_acap/src/http.rs:112-118):

```
HTTP/1.1 200 OK
Content-Type: text/event-stream
Cache-Control: no-store, no-transform
X-Accel-Buffering: no
Connection: close
```

- "X-Accel-Buffering and no-transform ask proxies to pass every event on at once" (http.rs:112).
- Write timeout 10 s: "A reader that stops taking data must not hold the stream, and with it the
  run, forever" (http.rs:114-115).
- Every event is `data: <one JSON object>\n\n`, written and flushed at once. A failed write ends
  the loop; that is how a closed page is noticed (videooverlay main.rs:367-370).
- No chunked encoding, no `id:` lines, no `retry:` line. `Last-Event-ID` is not used.
- Named events: only interstream, `event: press\ndata: {"id","kind":"pulse"|"toggle","count","active","at"}`
  (interstream/crates/acap/src/main.rs:275). The page reads it with
  `source.addEventListener('press', ...)` and the status with `onmessage`
  (interstream/ui/src/main.js:229-235).
- Ping: microapp's run stream waits on a condvar for at most 2 s (`PING`) and then writes the
  comment `: waiting\n\n`; "a failed write shows the reader is gone" (microapp/crates/host/src/run.rs:33-34,110-125).
  The streams that send the status twice a second need no ping.
- microapp's run events are objects with a `type`: `log` (`level`, `time` in ms, `text`), `notice`,
  `skipped` (`count`), `error` (`message`, `file`, `line`, `column`), `end` (`result`:
  `finished`, `stopped`, `error`, `memory-limit`) (microapp/ui/src/main.js:364-372, run.rs:43).
  The host keeps the newest 1000 lines or 256 KB of a run; a reader that fell behind gets
  `{"type":"skipped","count":n}` first (run.rs:25-28,116-128). A reader always starts from the
  oldest kept event, so a reloaded page sees the output again (run.rs:100-105).
- The stream ends when the run ends; the socket closes after the `end` event (run.rs:134-137).
- An editor run that nobody reads for 15 s is stopped (`UNREAD_LIMIT`, run.rs:31-32).
- `POST api/agent/chat` also answers as a stream: the host relays a provider's stream
  (microapp/crates/host/src/main.rs:194-197).

Client side:

| App | Opening | When it breaks | Source |
| --- | --- | --- | --- |
| overlaybench | `new EventSource(stamp(API + 'events'))` | close, open again after 5 s | video_acap/ui/src/main.js:284-292 |
| videooverlay | `new EventSource(API + 'events?n=' + Date.now())` | close, open again after 3 s | video_acap/player-ui/src/main.js:498-508 |
| interstream | `new EventSource('../api/events')`, no changing query | the browser's own retry | interstream/ui/src/main.js:227-229 |
| microservices | `new EventSource(fresh('runs/' + id + '/events'))` | the run is shown as ended: "Lost the connection to the camera. The script is stopped when nobody reads its output." | microapp/ui/src/main.js:919-922 |

The manual close and slow reopen exists because "The browser would retry at once and again: AXIS OS
blocks that" (video_acap/ui/src/main.js:288). `EventSource` needs no login code: it is same-origin
and uses the browser's login.

## 9. Upload in pieces

A body may be 4 MB at most, so a file arrives in pieces
(video_acap/src/bin/videooverlay/main.rs:12-14,214-269):

```
PUT api/media/<name>?offset=0&store=sd&size=<bytes of the whole file>     first piece
PUT api/media/<name>?offset=4194304                                        every further piece
200 { "size": <bytes there now>, "store": "sd" }
```

Rules of videooverlay:

- `offset=0` starts the file and replaces one of the same name. Every further piece must start
  where the file ends, otherwise `409 {"error":"The file is <n> bytes long: continue there"}`
  (main.rs:233-238). The sentence tells a client where to resume.
- `store` (`sd` or `flash`) is read with the first piece only; without it the first usable storage
  is taken, the SD card first. An unknown id is 400, an unusable one 409 with the reason
  (main.rs:224-232).
- `size` with the first piece lets the server refuse a file that will not fit before a byte is
  kept: 507 with a sentence that names the need, the room and the storage (main.rs:243-255,
  e2e.mjs:114-115). On a later piece that does not fit, the partial file is removed (main.rs:250-252).
- A write error removes the file: "A piece that is only partly there (the storage is full) would be
  taken for a clip", status 500 "The upload was dropped." (main.rs:263-267).
- One piece at a time: a mutex covers "checking where a file ends and adding to it" (main.rs:120-121,217).
- The clip that is playing cannot be overwritten: 409 (main.rs:218-220).
- A piece over 4 MB: 413 from the server itself (e2e.mjs:128-130).
- The piece size is published as `pieceLimit` in `api/info` (main.rs:193-195).

overlaybench has the simple form: `offset` only, 409 on a wrong offset, answer `{"size": n}`
(video_acap/src/bin/overlaybench/main.rs:148-161).

Client (video_acap/player-ui/src/main.js:294-331): pieces of
`Math.min(info.pieceLimit || 4194304, 4194304)`, sent one after the other with `await`; the first
adds `&store=<id>&size=<bytes>`; the room is checked in the page first (`fits`); on any failure
after the first piece the client sends `DELETE api/media/<name>` so no half file stays. From Node
with curl: `-X PUT -H "Content-Type: application/octet-stream" -H "Expect:" --data-binary @piece`,
where the empty `Expect:` header switches off curl's 100-continue wait
(video_acap/scripts/upload.mjs:37-39, e2e.mjs:27-30). The `offset=` value makes every URL
different, so the pieces do not trip the camera's request block (upload.mjs:37).

microapp does not upload in pieces: `PUT api/files/<path>` takes one body of 4 MB at most, with
limits of 500 files and 64 MB in all, each answered with 413 and a sentence
(microapp/crates/host/src/files.rs:116,146,150).

## 10. `redirect.html`

The manifest's `settingPage`. The camera's Apps page opens it; it waits until the app answers and
then goes to `ui/` (video_acap/app/html/redirect.html:23-55):

```js
fetch('api/info?n=' + Date.now(), { cache: 'no-store', credentials: 'same-origin' })
  .then(function (r) { return r.ok }, function () { return false })
  .then(function (ok) {
    if (ok) return go()
    waited += 1000
    if (waited >= 60000) { /* "<App> does not answer", a link to try again */ return }
    setTimeout(poll, 1000)
  })
```

- `go()` sets `window.top.location.href` to `new URL('ui/', location.href).href`, with a fallback
  to `location.href = 'ui/'` (the Apps page may show the file in a frame) (redirect.html:33-36).
- The poll is relative: `api/info` beside the file, so the file is reached under the app's home path.
- NAVE polls `api/op/settings` and has no changing query (cameravms/backend/html/redirect.html:39).
- The file has an inline script; see the note in `platform.md` section 2.

## 11. Development without the proxy

- Rust apps: the mount is optional in the path match, so the same routes answer at
  `http://127.0.0.1:<port>/api/...` (interstream/crates/acap/src/main.rs:155-158).
- Without the cargo feature `embed` the page table is empty and Vite serves the page; the Vite
  proxy rewrites `/api` to `/local/<app>/api` on the camera, adds the login and an `Origin` header
  of the camera (microapp/ui/vite.config.js:19-29).
- microapp `--dev`: stand-in packages, local origins accepted (microapp/crates/host/src/main.rs:52,109,349-358).
- NAVE `-dev`: no host camera, no origin check, no mount check (cameravms/backend/main.go:16,
  cameravms/backend/api.go:50,385,392).

## 12. Differences worth settling in the kit

| Topic | State |
| --- | --- |
| Missing `Origin` | allowed in video_acap, interstream, NAVE; refused in microapp (see `platform.md` section 6) |
| App key in info | `app` (id) vs `name` (friendly name) |
| "What is missing" | three shapes (section 6) |
| Stop answer | `{"ok":true}`, `{"stopping":true}`, or the status |
| Non-JSON errors | microapp 403 and non-API 404, NAVE relay |
| 405 | has a reason phrase but no route returns it; wrong method is 404 |
| SSE reconnect | 5 s, 3 s, browser default, or none |
| 413 draining | only in the newest http.rs |
| Changing query on the stream | missing in interstream |
| JSON bodies | NAVE everywhere; Rust apps only for whole documents |

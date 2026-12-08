# Video: live picture in a browser, VDO inside the app, measured delay and load

What the four projects established about getting the camera's video onto a page, about asking the
camera's video system (VDO) from inside an app, and about what video costs. Provenance is given as
(project/path:line). Related files: `platform.md` (proxy, request blocking, origin checks),
`overlay.md` (drawing into streams), `native-libraries.md` (symbol tables, GLib rules),
`vapix-inside-app.md` (param.cgi and the service account), `pitfalls.md`.

Projects: microapp (Micro Services), video_acap (Video Overlay and Overlay Bench), interstream
(Interactive Stream), cameravms (NAVE). All four show live video the same way: RTSP carried in a
WebSocket, H.264, played through Media Source Extensions (MSE) by the npm package
`media-stream-library` 13 (`^13.3.3` in microapp/ui/package.json:12, video_acap/ui/package.json:11,
video_acap/player-ui/package.json:11, interstream/ui/package.json:11; `^13.0.0` in
cameravms/package.json:13). No project uses MJPEG, WebRTC, WebCodecs or snapshot polling for the
live picture.

## 1. Live video in a browser

### 1.0 What acapkit does (measured December 2026 on the dev camera, AXIS OS 12, Edge)

`<ak-live>` uses no library. `ui/components/live/rtsp.js` speaks RTSP inside the camera's
WebSocket, `frames.js` puts the RTP packets back into pictures, `worker.js` decodes them with
WebCodecs and draws on an offscreen canvas. Measured through `examples/events` with `camcheck`:

- The socket is opened with the subprotocol `binary`. Requests go out as binary messages of RTSP
  text; answers and packets come back as one byte stream (a message boundary means nothing), with
  packets framed as `$`, channel, two bytes of length (RFC 2326, interleaved).
- OPTIONS, DESCRIBE, SETUP with `Transport: RTP/AVP/TCP;unicast;interleaved=0-1`, PLAY. No login
  inside RTSP: the socket carries the browser's login. The session is kept alive with OPTIONS at
  half its timeout.
- H.264 arrives as single units, STAP-A and FU-A. A `VideoDecoder` configured with the codec string
  from the sequence parameter set and no description takes the pictures with start codes (Annex B).
- 1280x720 H.264: first picture well under a second, 50 pictures a second, 0.8 ms to decode,
  nothing dropped. The module worker loads as a file under the camera's content policy (a worker
  made from text would not).
- A headless Edge started with `--disable-gpu` has no H.265 decoder: `<ak-live>` asked for H.265,
  was told so by `VideoDecoder.isConfigSupported`, and went back to H.264 by itself. H.265 on a
  browser that can decode it is not yet seen working.
- MJPEG from `/axis-cgi/mjpg/video.cgi?camera=1&resolution=1280x720` plays in an `<img>` with the
  browser's login.
- Not measured: delay from the lens to the screen, sound, more than one stream at a time, Firefox
  and Safari.

### 1.1 The camera's endpoint: `/rtsp-over-websocket`

- It is the camera's own endpoint at the root of the web server, not a route of the app
  (microapp/ui/src/live.js:1-3).
- The scheme follows the page: `wss://` on an HTTPS page, `ws://` on HTTP. The host is
  `location.host`, so the socket is same origin with the page:

  ```js
  const ws = (location.protocol === 'https:' ? 'wss://' : 'ws://') + location.host + '/rtsp-over-websocket'
  ```
  (microapp/ui/src/live.js:18; the same line in video_acap/ui/src/live.js:18,
  video_acap/player-ui/src/live.js:17, interstream/ui/src/live.js:17)
- Login: "The browser is already logged in to the camera, and the WebSocket uses the same login."
  (microapp/ui/src/live.js:3). The page holds no credentials. microapp/CLAUDE.md:157-158 says the
  same: "with the browser's own login".
- From a program that is not a browser the endpoint asks for a login on the upgrade request. NAVE's
  relay sends `Authorization` on the upgrade and handles a 401 (cameravms/backend/relay.go:41-66).
  For tests with curl: "WebSocket tests need `--http1.1` and Basic auth" (cameravms/CLAUDE.md:174).
- Which user level the endpoint needs (viewer, operator, admin) is not verified in any project.

### 1.2 The RTSP address inside the socket

`rtsp://<host>/axis-media/media.amp?<query>`. The host part is `location.hostname` in the on-camera
apps (microapp/ui/src/live.js:19) and the literal `localhost` in NAVE
(cameravms/src/pages/ViewPage.vue:162); both work, because the socket already ends on the camera
that serves the stream.

Query parameters found in the four projects:

| Parameter | Values used | Where | Notes |
| --- | --- | --- | --- |
| `videocodec` | `h264` | every live.js line 18 or 19; cameravms/src/pages/ViewPage.vue:167 | Always asked for, because the MSE path plays H.264 only (cameravms/src/video.ts:64). NAVE's stream profiles can be `h265` (cameravms/backend/vapix.go:320); such a stream ends in the state `unsupported` |
| `camera` | `1` fixed in microapp, video_acap, interstream; the view area number in NAVE | microapp/ui/src/live.js:19; cameravms/src/pages/ViewPage.vue:160,167 | Counts view areas, numbered n+1 of `Image.I<n>` (cameravms/backend/viewareas.go:12-14). See 2.5 |
| `resolution` | `<width>x<height>` | video_acap/ui/src/live.js:19 (hard-coded `1920x1080`); video_acap/player-ui/src/live.js:18 and interstream/ui/src/live.js:18 (from `GET api/info` `picture`); cameravms/src/components/VideoTile.vue:172 (fitted to the pane) | microapp leaves it out on purpose, see 1.3 |
| `streamprofile` | name of a stream profile on the camera | cameravms/src/pages/ViewPage.vue:166 | Only added when the picked profile still exists on the device. NAVE then adds no `resolution` (cameravms/src/pages/ViewPage.vue:403) |
| `audio` | `0` or `1` | cameravms/src/pages/ViewPage.vue:164,167,173 | `1` only when the device has audio and the user switched sound on for that tile |
| `recordingid` | id of a recording | cameravms/src/pages/ViewPage.vue:173 | Archive playback, see 1.8. Used without `camera` and `videocodec` |
| `fps` | `25` | video_acap/scripts/bench.mjs:74, video_acap/scripts/e2e.mjs:81, interstream/scripts/bench.mjs:44 | Only in the test scripts (plain RTSP on port 554), never in a page |

Examples as the projects send them:

```
rtsp://<host>/axis-media/media.amp?videocodec=h264&camera=1
rtsp://<host>/axis-media/media.amp?videocodec=h264&camera=1&resolution=1920x1080
rtsp://localhost/axis-media/media.amp?camera=2&streamprofile=<name>&videocodec=h264&audio=0
rtsp://localhost/axis-media/media.amp?camera=1&videocodec=h264&audio=0&resolution=1280x720
rtsp://localhost/axis-media/media.amp?recordingid=<id>&audio=0
```

A stream profile's own text has the same parameters, for example
`videocodec=h264&resolution=1920x1080&fps=15` (cameravms/backend/backend_test.go:111).

### 1.3 Which resolution to ask for (the projects disagree, each with a reason)

- microapp: no `resolution`. "The stream has the camera's own resolution: an overlay is drawn in
  pixels of the stream, so this is the picture other viewers get by default."
  (microapp/ui/src/live.js:9-10). microapp draws one overlay size for all streams, so it "is cut
  off on a smaller stream" (microapp/CLAUDE.md:158-159).
- video_acap player and interstream: `resolution=` the largest resolution of channel 1, taken from
  `GET api/info` (`picture`), which the app reads from VDO (video_acap/player-ui/src/live.js:9,18;
  video_acap/src/bin/videooverlay/main.rs:203).
- video_acap bench page: `1920x1080` written into the code (video_acap/ui/src/live.js:19).
- NAVE: the smallest offered resolution that still fills the pane, so small panes cost less
  (cameravms/src/components/VideoTile.vue:46-47,154-170). The rule in `fitSize`: take the pane's
  size in device pixels (times `devicePixelRatio`, times the settled digital zoom), compute the
  picture's width when contained (fit) or covering (fill), need `width * height * 0.9` pixels
  ("a little smaller still looks sharp"), consider only offered sizes with the same shape as the
  largest one (ratio within 0.03), pick the smallest with at least that many pixels, else the
  largest. The pane size is re-measured 300 ms after a resize (VideoTile.vue:143-149) and the zoom
  counts 700 ms after the last wheel step (VideoTile.vue:80-86).

### 1.4 The player, as written in all four `live.js` copies

The four files are one file: video_acap/ui differs from microapp in the RTSP line only;
video_acap/player-ui and interstream are byte-identical and take a `size` argument (checked with
diff). Signature: `play(el, on)` or `play(el, size, on)`, returns a function that stops the stream.
`on` is told `'playing'`, `'closed'` or `'unsupported'` (microapp/ui/src/live.js:6-12).

```js
el.autoplay = true
el.muted = true
const pipeline = new pipelines.Html5VideoPipeline({ ws: { uri: ws }, rtsp: { uri: rtsp }, mediaElement: el })
pipeline.onSdp = (sdp) => {
  const video = sdp && sdp.media && sdp.media.find((m) => m.type === 'video')
  const name = String((video && video.rtpmap && video.rtpmap.encodingName) || '').toUpperCase()
  if (name && name !== 'H264') report('unsupported')
}
const start = () => el.play().catch(() => undefined)
pipeline.onSourceOpen = start
pipeline.onServerClose = closed
if (pipeline.rtsp) pipeline.rtsp.onError = closed
pipeline.ready
  .then(() => {
    if (done) return pipeline.close()
    pipeline.rtsp.play()
  })
  .catch(closed)
```
(microapp/ui/src/live.js:16-37)

The rules behind these lines, each learned the hard way:

1. **The library never starts the element, and sets its source late.** "The library sets the
   element's source when the first frames arrive, and never starts it itself."
   (microapp/ui/src/live.js:26). So the element has `autoplay`, and `el.play()` is called again in
   `onSourceOpen`. On an element that played before, the new source resets it to paused
   (cameravms/src/video.ts:35-38). NAVE's rule: "The `<video>` stays mounted (a `v-if` removed it in
   gaps and the next clip never started), autoplays muted, and is played again on `onSourceOpen`."
   (cameravms/CLAUDE.md:160-162)
2. **Muted, or the browser refuses to autoplay.** The on-camera apps always set `el.muted = true`
   (microapp/ui/src/live.js:17). NAVE mutes unless sound was switched on, and falls back when the
   browser refuses sound before any click:

   ```js
   const start = () =>
     el.play().catch((e) => {
       if (e?.name === 'NotAllowedError' && !el.muted) {
         el.muted = true
         el.play().catch(() => undefined)
       }
     })
   ```
   (cameravms/src/video.ts:66-74). The elements carry `playsinline` (cameravms/src/components/VideoTile.vue:411-412).
3. **Codec check in `onSdp`.** The video media's `rtpmap.encodingName` is compared with `H264`;
   anything else reports `unsupported` (microapp/ui/src/live.js:21-25, cameravms/src/video.ts:60-65:
   "MSE here plays H.264 only"). NAVE names H.265 and AV1 as the cases (cameravms/src/player.ts:10).
   `unsupported` is not retried: "the camera would send the same codec again"
   (cameravms/src/components/VideoTile.vue:230-234).
4. **Stopping during connect.** `pipeline.close()` before the socket is open closes nothing, so
   the `ready` handler checks the `done` flag and closes then: "Stopped while the socket was
   opening: close it now, or it streams on unseen." (microapp/ui/src/live.js:33-34,
   cameravms/src/video.ts:80-81,128)
5. **Errors.** `pipeline.onServerClose`, `pipeline.rtsp.onError` and a rejected `pipeline.ready`
   all report `closed` (microapp/ui/src/live.js:29-30,37).
6. **Watchdog, every 2 s.** A paused element with data (`readyState >= 2`) is played again. Five
   intervals without a change of `el.currentTime` (10 s) count as a broken stream:

   ```js
   let last = el.currentTime, idle = 0
   const watchdog = setInterval(() => {
     if (el.paused && el.readyState >= 2) start()
     if (el.currentTime !== last) { last = el.currentTime; idle = 0 }
     else if (++idle >= 5) closed()
   }, 2000)
   ```
   (microapp/ui/src/live.js:40-46). NAVE's copy returns early when `el.ended`, because a recording
   that played to its end is not broken (cameravms/src/video.ts:92-103).
7. **Stop** sets `done`, clears the watchdog, removes the `playing` listener and calls
   `pipeline.close()` inside a try (microapp/ui/src/live.js:47-52). After `done`, no event reaches
   the caller (line 14).
8. **No reconnect inside the player.** The caller decides (see 1.5).
9. **Loaded on demand.** The library is imported only when a live view opens
   (`await import('./live.js')`, microapp/ui/src/main.js:1140-1192; video_acap/ui/src/main.js:299-352),
   and in NAVE so that the fake-data UI never loads it (cameravms/src/video.ts:1-2). interstream
   imports it statically (interstream/ui/src/main.js:185-206, not lazy).

Markup in the on-camera apps: one `video` element (muted, playsinline) and a state text over it.
To free the element when the user switches the live view off, the bench page calls
`removeAttribute('src')` and `load()` (video_acap/ui/src/main.js:299-352).

### 1.5 Reconnect, per app

Every app waits longer after each failure, and says why: the camera blocks a client that asks too
often (see `platform.md`, PreventDoSAttack). Sources: microapp/ui/src/main.js:1140-1192,
video_acap/ui/src/main.js:299-352, video_acap/player-ui/src/main.js:513-550,
interstream/ui/src/main.js:185-206, cameravms/src/components/VideoTile.vue:65,258-262.

| App | Wait before the next try | After `unsupported` |
| --- | --- | --- |
| microapp | `Math.min(30000, 2000 * 2 ** Math.min(liveFails, 4))` ms with `liveFails` counted from 1: 4, 8, 16, 30, 30 s | stops, shows a sentence, no retry |
| video_acap (both pages) | `liveRetry = Math.min(30000, (liveRetry or 2500) * 2)`: 5, 10, 20, 30 s; reset on `playing` | shows a sentence; the stream is not stopped by this branch |
| interstream | `retry` starts at 2000 ms and doubles to at most 30000 ms; reset on `playing`. The timer is not kept, so it cannot be cancelled | stops, no retry |
| NAVE | `waits = [1, 2, 5, 10, 30]` s, the last one repeated; `attempt` reset on `playing` | closes, state `unsupported`, no retry |

NAVE's states for a pane: `connecting`, `playing`, `reconnecting`, `unsupported`
(cameravms/src/player.ts:5-11). While reconnecting the last picture stays, dimmed
(cameravms/CLAUDE.md:59, `.tile.frozen .box { opacity: 0.35 }` VideoTile.vue:469). An archive
stream that broke resumes where it broke (cameravms/CLAUDE.md:59).

### 1.6 Hidden tab

- All apps stop the stream when `document.hidden` turns true and start again when the page shows
  (`visibilitychange`). microapp: "No stream while nobody looks: the camera encodes video only for
  a page that is shown." It also stops on `pagehide` (microapp/ui/src/main.js:1140-1192).
  video_acap: "A hidden page pulls no stream." (video_acap/ui/src/main.js:299-352). NAVE: "streams
  close while the tab is hidden and reopen when it shows" (cameravms/src/pages/ViewPage.vue:159,245-248).
- A pending retry timer is cleared when the page hides (video_acap) or the start function returns
  early while hidden (microapp, interstream).
- Test trap: "Headless Edge sometimes reports the page as hidden, which stops the live view: a
  failed live check in `uicheck.mjs` is worth one more run." (microapp/CLAUDE.md:161-162)

### 1.7 What NAVE's player adds (cameravms/src/video.ts, VideoTile.vue)

Signature: `play(el, ws, rtsp, offset, on, scale = 1)` returns `{ stop(), stats() }`
(cameravms/src/video.ts:40-47,120-134). Events: `playing`, `ended`, `closed`, `unsupported`.

**Seamless switch with two video elements.** "A new source in the same `<video>` flashes black."
(cameravms/CLAUDE.md:163-165). A tile has two stacked elements, `videoA` and `videoB`; the front
one shows the picture. A live stream that changes while a picture is showing (a new resolution for
a new pane size or zoom, another profile, sound) starts in the back element and is brought to the
front only when it reports `playing` (`switchTo`, `takeOver`; VideoTile.vue:56-64,199-224). Details:

- Only for live, not paused, with a playing front stream: `if (cur?.playing && s && !s.paused &&
  s.offset === undefined && backVideo()) return switchTo(s)` (VideoTile.vue:252-256). Archive and
  broken streams restart in place.
- 15 s timeout: `nextTimer = window.setTimeout(() => r === next && cancelSwitch(true), 15000)`;
  then the stream is started the usual way (VideoTile.vue:207,191-197).
- Any event other than `playing` from the back stream cancels the switch and restarts normally
  (VideoTile.vue:229).
- Each started stream is a `Run { alive, player, playing }`; `alive` turns false when it is
  replaced, so late events of an old stream are ignored (VideoTile.vue:66-67,178-182,228).
- The element that is not in front is muted: `:muted="!controls?.audio || front !== 0"`
  (VideoTile.vue:411-412).

**Statistics** (cameravms/src/video.ts:105-118,133):

- Frames per second from `el.getVideoPlaybackQuality().totalVideoFrames`, sampled every second.
- Bitrate from the bytes that arrive, counted through a private hook of the library:
  `(pipeline as any)._src?.incoming?.on?.('data', (m) => (bytes += m?.data?.length ?? 0))`
  (video.ts:82). This is not public API of media-stream-library; a new version of the library can
  remove it without notice.
- Width and height from `el.videoWidth` and `el.videoHeight`.
- Codec text from the SDP: `rtpmap.encodingName`, and for H.264 the `profile-level-id` of
  `fmtp.parameters`: first byte `42` Baseline, `4d` Main, `58` Extended, `64` High; third byte is
  the level times ten in hex, giving for example "H.264 High 4.1" (video.ts:20-28).
- The tile reads `stats()` once a second while diagnostics are on and shows size, fps, codec,
  bitrate, and "Profile <name>", "Sized for this pane" or "Camera default stream"
  (VideoTile.vue:306-329).

**Digital zoom** (VideoTile.vue:76-136): wheel zooms around the pointer up to 8 times
(`z * Math.exp(-e.deltaY * 0.0015)`), dragging pans, a CSS `transform: translate() scale()` on the
picture box. Not offered on PTZ tiles (ViewPage.vue:404). After the zoom has settled for 700 ms the
stream asks for more pixels through `fitSize`.

**Snapshot** (VideoTile.vue:334-356): draws the video element into a canvas of `videoWidth` x
`videoHeight`, `canvas.toBlob(..., 'image/jpeg', 0.92)`, downloads through a temporary link. No
request goes to the camera.

**Sound**: `audio=1` in the RTSP query and an unmuted front element (ViewPage.vue:164, VideoTile.vue:411).
Switching sound restarts the stream, seamlessly in live.

**Playback rate**: a new source resets `playbackRate`, so both `defaultPlaybackRate` and
`playbackRate` are set on both elements (VideoTile.vue:283-294).

### 1.8 Archive playback in NAVE

- Address: `rtsp://localhost/axis-media/media.amp?recordingid=<id>&audio=0|1`
  (cameravms/src/pages/ViewPage.vue:171-178).
- Start position: `offset` in whole seconds inside the recording, passed as
  `pipeline.rtsp.play(offset ?? 0)` (cameravms/src/video.ts:83; ViewPage.vue:174).
- Speed: the RTSP `PLAY` request carries a `Scale` header, set through the pipeline's config:

  ```js
  const headers = scale !== 1 ? { PLAY: { Scale: String(scale) } } : undefined
  new pipelines.Html5VideoPipeline({ ws: { uri: ws }, rtsp: { uri: rtsp, headers }, mediaElement: el })
  ```
  (cameravms/src/video.ts:55-57). "Recordings arrive at 1x unless `PLAY` carries `Scale: <speed>`;
  the camera honours it (4x measured)." (cameravms/CLAUDE.md:166). The tile also sets the
  element's `playbackRate` to the same speed in archive mode (ViewPage.vue:402). The speed ring
  offers 0.5x to 8x (cameravms/CLAUDE.md:28); only 4x is recorded as measured.
- `ended`: the element's `ended` event is passed on; for a recording it means "played to its end",
  and the playhead moves to the next one (video.ts:88-90; VideoTile.vue:236-240).
- What restarts a stream: the socket address, the RTSP address, `seq` (changes on every seek or
  resume) and `scale`. The offset is not part of it: "it follows the playhead, and a (re)start
  simply begins at the offset of that moment" (VideoTile.vue:174-176; ViewPage.vue:147-153).
- Seeking: the playhead follows a drag at once, the streams follow 300 ms after the drag rests
  (ViewPage.vue:224-236).
- Paused seek: a seek while paused starts the stream, shows one frame, pauses the element and
  closes the stream: "show this one frame, then free the stream" (VideoTile.vue:244-247,269-270).
  Pausing at the position that is already shown keeps the picture and opens nothing.
- The playhead waits for video for up to 8 s while tiles with footage are still starting, and gaps
  without footage are skipped (ViewPage.vue:199-211,238-244,259-263).

### 1.9 NAVE's WebSocket relay (cameravms/backend/relay.go)

Why: NAVE shows cameras other than the one it runs on. A browser page cannot open a socket to
another camera with that camera's login, so the app's backend does it. The page connects to
`ws(s)://<host camera>/local/nave/ws/op/stream/<deviceId>` (cameravms/src/api/real.ts:105-111),
which the camera's reverse proxy forwards to the backend (`"apiPath": "ws/op", "target":
"ws://localhost:2718", "access": "operator"`, cameravms/backend/manifest.json:23). So a `ws://`
target in `reverseProxy` works for WebSocket upgrades.

What it does: "The relay joins the browser's WebSocket to the camera's /rtsp-over-websocket. It
performs the upgrade on the camera with the stored account and then copies bytes in both
directions. Media is never touched." (relay.go:14-15)

Step by step (relay.go:72-116):

1. Look up the device by id; 404 "unknown device".
2. Require `Sec-WebSocket-Key`; else 400.
3. Take a slot of the `relays` channel; when full, 503 "too many streams". The limit is the flag
   `-relays`, default 16 (cameravms/backend/main.go:17).
4. `dialUpgrade` with a 15 s limit: dial (5 s timeout) plain TCP for the host camera or TLS for a
   remote one, send `GET /rtsp-over-websocket` with `Connection: Upgrade`, `Upgrade: websocket` and
   the browser's own `Sec-WebSocket-Key`, `Sec-WebSocket-Version`, `Sec-WebSocket-Protocol`, plus
   `Authorization` when known; 10 s deadline for the answer (relay.go:19-69).
5. On `101 Switching Protocols`: hijack the browser's connection and write the camera's own 101
   answer to it, "its Sec-WebSocket-Accept answers the browser's key" (relay.go:108-111). The relay
   computes nothing of the WebSocket protocol itself.
6. Two `io.Copy` loops; when either side closes, both connections are closed (relay.go:112-115).

Login to the camera (relay.go:41-66, cameravms/backend/digest.go:248-327):

- Host camera (`c.local`): plain HTTP to port 80 of the local address with
  `Authorization: Basic` of the VAPIX service account (digest.go:248-263,297-302;
  cameravms/backend/local.go:13-16). See `vapix-inside-app.md`.
- Remote camera: HTTPS (port 443 unless the address has a port). On a 401 the challenge is learned
  from `WWW-Authenticate` and the upgrade is tried once more; digest is preferred, Basic is taken
  only over HTTPS (relay.go:61-65, digest.go:313-327). A second 401 is an authentication error.
  The certificate is not verified unless the setting says so (digest.go:266-269).
- "a remote camera's HTTPS port is part of its address (`host:port`), video uses it too (RTSP over
  WebSocket), so there is no RTSP port" (cameravms/CLAUDE.md:27).

Protection in front of the relay (cameravms/backend/api.go:328-396,437-447):

- The route is `GET /ws/op/stream/{id}` and is served only when it sits directly under
  `/local/nave`, so it came through the operator proxy path.
- "WebSocket handshakes are GETs but carry the viewer's login, so they are checked too": a request
  with `Upgrade: websocket` must pass the origin check like a state-changing request
  (api.go:390-394). A request without an `Origin` header passes (api.go:439-441).
- The client never chooses a host or path; only the registered address of a device id is dialled
  (cameravms/CLAUDE.md:87-88).

The RTSP address a NAVE page sends through the relay uses `localhost` as host, because from the
far camera's point of view the stream is its own (ViewPage.vue:162).

### 1.10 Vite dev server: proxy for the socket

When the page is served by Vite on the PC, `location.host` is the PC, so the socket has to be
proxied to the camera. video_acap and interstream:

```js
const origin = 'https://' + env.ip
const camera = { target: origin, changeOrigin: true, secure: false, auth: env.username + ':' + env.password, headers: { Origin: origin } }
proxy: {
  '/api': { ...camera, rewrite: (path) => '/local/videooverlay' + path },
  '/axis-cgi': camera,
  '/rtsp-over-websocket': { ...camera, ws: true },
}
```
(video_acap/player-ui/vite.config.js:14-24; the same shape in video_acap/ui/vite.config.js:23 and
interstream/ui/vite.config.js:23). `secure: false` because the camera's certificate is
self-signed; `auth` adds Basic credentials from the local `camera.env`; the `Origin` header makes
the app's origin check pass. microapp proxies the socket only in `--mode camera`; "`npm run dev`
has no picture" (microapp/ui/vite.config.js:11-35, microapp/CLAUDE.md:160). NAVE proxies `/ws`
with `ws: true` to its backend (cameravms/vite.config.ts:18).

### 1.11 The RTSP client of the test scripts (`scripts/rtsp.mjs`)

The same 157-line file in video_acap/scripts and interstream/scripts. It measures a stream without
decoding it and needs only Node.

- `pull({ host, port = 554, path, username, password, nominalFps = 25 })` returns
  `{ ready, stop() }` (rtsp.mjs:14,133-135).
- Transport: plain RTSP on TCP port 554, RTP interleaved in the same connection
  (`Transport: RTP/AVP/TCP;unicast;interleaved=0-1`, rtsp.mjs:126). Interleaved packets start with
  byte `0x24`, then the channel, then a 16-bit length (rtsp.mjs:84-89). Only channel 0 is counted.
- Sequence: `DESCRIBE` (with `Accept: application/sdp`), find the video part's `a=control:`,
  `SETUP` on that track, `PLAY` with `Range: npt=0.000-`, then `OPTIONS` every 20 s as keep-alive
  (rtsp.mjs:117-130).
- Login: digest with MD5, written out, answered after a 401 (rtsp.mjs:29-33,42-52). No `qop`
  handling. The `User-Agent` is the fixed text `overlaybench` in both copies (rtsp.mjs:38).
- A frame ends with the RTP packet whose marker bit is set (`data[1] & 0x80`); the gap between
  frames is taken from RTP timestamps at 90000 per second (rtsp.mjs:65-76).
- `stop()` gives `{ seconds: [{ t, frames, kbit }], frames, bytes, duration, fps, minFps, kbit,
  maxGapMs, gaps, error }`. `gaps` counts frames that came more than 1.5 frame times after the one
  before. The first and last second are left out of the averages when there are more than four
  (rtsp.mjs:9-12,139-154).
- Limit, stated by the author: it "counts delivered frames and bytes. It does not decode the
  video, so it does not prove that every delivered frame carries a new overlay picture"
  (video_acap/docs/poc-results.md:49-51).

Test addresses: `/axis-media/media.amp?videocodec=h264&resolution=1920x1080&fps=25`
(video_acap/scripts/e2e.mjs:81), with `camera=1` in interstream/scripts/bench.mjs:44.

## 2. VDO inside the app (`libvdostream.so.1`)

Two bindings exist. Both open the library at run time (see `native-libraries.md`).

| | video_acap/src/vdo.rs (interstream has the same file) | microapp/crates/host/src/packages/vdo.rs |
| --- | --- | --- |
| Headers | vdo-stream.h, vdo-channel.h, vdo-map.h, vdo-types.h of SDK 12.11.0 (vdo.rs:2) | the same plus vdo-buffer.h, vdo-frame.h, vdo-error.h of SDK 12.5.0 (vdo.rs:2-3) |
| Does | lists running streams, largest resolution of a channel | lists channels, takes JPEG snapshots, reads small grey frames |
| Captures frames | no | yes |
| Errors | `String` | `VdoError { code, message }` |

General rules of the library, from microapp's head comment (vdo.rs:6-11):

- Channels, streams, maps and buffers are GObjects. A function that returns one hands over a
  reference, released with `g_object_unref` (from `libgobject-2.0.so.0`). A buffer of a stream is
  released with `vdo_stream_buffer_unref` instead.
- "There are no callbacks, so the GLib main loop is not needed."
- Every call is its own request to the video system; the binding is marked `Send + Sync` with the
  note "the library keeps no state per thread" (video_acap/src/vdo.rs:76-78).

### 2.1 Listing the running streams (video_acap, interstream)

`Vdo::streams() -> Result<Vec<Stream>, String>` with `Stream { id, width, height, channel }`
(video_acap/src/vdo.rs:60-68,96-141). Needed because an overlay is made of pixels of one stream and
streams of one camera have different sizes (vdo.rs:4-6).

- `vdo_stream_get_all(&mut error)` returns a `GList`. A null list with no error is "no stream at
  all", not a failure (vdo.rs:99-103).
- Per stream: `vdo_stream_get_id`, then two maps, `vdo_stream_get_info` and
  `vdo_stream_get_settings`. Either may fail; the error is freed and the map treated as missing
  (vdo.rs:109-119).
- Size: "The size as it is (info), else as it was asked for (settings)." Keys `width` and
  `height`, read with `vdo_map_get_uint32(map, key, default)` (vdo.rs:120-123).
- Channel: key `channel` of the settings, else key `input`, else 1 (vdo.rs:124).
- A stream with id 0 or without a size (not started yet) is left out (vdo.rs:95,125-127).
- Release: both maps and the stream with `g_object_unref`, the list with `g_list_free`
  (vdo.rs:128-137). The result is sorted by id.

Callers keep only streams of channel 1: "Streams of video channel 1; channel 0 are streams the
camera makes for itself." (video_acap/src/bin/videooverlay/player.rs:254-255,
interstream/crates/acap/src/render.rs:197-198)
Axis's header vdo-stream.h puts it differently: channel 0 is the overview (the whole sensor),
1, 2, .. are the view areas, and the separate key "input" counts sensors.

### 2.2 The camera's own resolution

`Vdo::picture(channel) -> Result<(u32, u32), String>`: `vdo_channel_get(channel, &mut error)`, then
`vdo_channel_get_resolutions(handle, NULL, &mut error)` (a null filter), and the entry with the most
pixels wins (video_acap/src/vdo.rs:143-161). The answer is a `VdoResolutionSet`:

```rust
#[repr(C)]
pub struct ResolutionSet {
    count: usize,
    resolutions: [[u32; 2]; 0],
}
```
(vdo.rs:27-32): a `gsize` count, then that many pairs of `guint32` (width, height). It is freed
with `g_free`, the channel with `g_object_unref`. The apps call `picture(1)` at start and fall back
to 1920 x 1080 when it fails (video_acap/src/bin/videooverlay/player.rs:138,
interstream/crates/acap/src/main.rs:108).

### 2.3 The stream watcher (`Watch`), 500 ms

"The streams of the camera, asked for twice a second on a thread of its own: asking takes too long
for the time between two pictures." (video_acap/src/bin/videooverlay/player.rs:242-243; copied
into interstream/crates/acap/src/render.rs:187-188 with "From the Video Overlay app."). The cost of
one `streams()` call in milliseconds is not written down in either project.

- A thread named `streams` loops with `std::thread::park_timeout(Duration::from_millis(500))`, so
  `unpark` ends the wait early when stopping (player.rs:262-283, 287-295).
- Shared state `Arc<Mutex<(Vec<Stream>, u32, String)>>`: the last good list, how many times in a
  row asking failed, and the last reason. One failed answer keeps the old list
  (player.rs:245-247,272-279).
- `SILENT_LIMIT = 10`: ten failures in a row (5 s) before a clip gives up (player.rs:297-298;
  interstream render.rs:32).
- `ASK_AGAIN = 3 s`: a stream that refused an overlay is asked again after this time
  (player.rs:299-300; render.rs:30).
- There is no event for "a stream appeared"; polling is the only method used.

### 2.4 Channels (microapp)

`channels()` (microapp/crates/host/src/packages/vdo.rs:807-854):

- `vdo_channel_get_all(&mut error)` gives a `GList`; every channel in it is the caller's to release
  (vdo.rs:811-819).
- Per channel: `vdo_channel_get_id`, `vdo_channel_get_info`, `vdo_channel_get_settings` (both with
  a null error pointer).
- Observed keys: "Seen on a P3265-V, AXIS OS 12.11: the info map has "rotation" (uint32) and
  "type" ("input" for the sensor, "view" for a view area); the settings map of a view area has
  "enabled" (boolean), "name" (string) and "framerate" (double), that of the sensor has none of
  them. A view area that is switched off gives no stream." (vdo.rs:824-827)
- A channel whose settings say `enabled` false is skipped (vdo.rs:833-835).
- `vdo_map_get_string(map, key, NULL, NULL)` returns text that belongs to the map; it is copied,
  not freed (vdo.rs:493-494,836-840).
- Resolutions per format: a filter map with `format` set, passed to
  `vdo_channel_get_resolutions(channel, filter, &mut error)` (vdo.rs:781-803). The list is read
  with `read_unaligned`, capped at 100 entries, sorted largest first and deduplicated. microapp
  asks with the JPEG format (vdo.rs:846).
- Numbering, as documented for script authors: "Channel 1 is the first view area, which is what
  the live view of the camera shows. ... Channel 0 is the picture of the sensor before the view
  areas, and further view areas have the numbers from 2. A view area that is switched off is not
  listed." (microapp/wit/deps/vdo/vdo.wit, doc comment of `channels`)
- `vdo_channel_get(n)` "also gives an object for a number that no channel has; such a channel
  offers no sizes", so an empty resolution list is the test for "no such channel" (vdo.rs:886-890).

### 2.5 View areas and camera numbers (NAVE, over VAPIX)

*Measured on the dev camera (AXIS P3265-V, AXIS OS 12.11, December 2026):* a viewer, an operator
and an administrator all get 200 for `param.cgi?action=list&group=Properties.Image`. The answer
holds `Properties.Image.Format` (`jpeg,mjpeg,h264,h265`), `Properties.Image.Resolution`, and per
view area `Properties.Image.I<n>.H264.Resolution`, `.H265.Resolution` and `.JPEG.Resolution`; a
viewer does not get `Properties.Image.I<n>.Resolution`, the others do. `<ak-live
resolutions="camera" codecs="camera">` reads exactly this (ui/components/live/props.js), so it
needs no route of the app and works for every level.

NAVE reads the same facts from parameters, in one `param.cgi` call for the groups
`Image,Properties.Image` (cameravms/backend/viewareas.go:136-146):

- "A channel of this app is one enabled view area of a camera (VAPIX Image.I<n>) ...: RTSP
  camera=, rules' camera= and record/list.cgi's source all count view areas, numbered n+1. A camera
  with one sensor can have several view areas; a multi-sensor camera has one per sensor plus, on
  some models, a quad or group view." (viewareas.go:12-16)
- Per view area n: `Image.I<n>.Enabled` (`no` leaves it out), `Image.I<n>.Name`,
  `Image.I<n>.Source` (the sensor, 0-based; a comma list for a group view, the lowest counts),
  `Image.I<n>.Appearance.Rotation` (viewareas.go:49-66).
- Resolutions: `Properties.Image.I<n>.Resolution`, else `Properties.Image.Resolution`, a comma
  list of `WxH`; sorted largest first, duplicates removed (viewareas.go:74-106).
- Aspect: from the largest resolution, width and height swapped for a rotation of 90 or 270, 16:9
  when nothing is known (viewareas.go:108-134).
- No `Image.I<n>` parameters at all, or every area disabled: one channel, camera 1
  (viewareas.go:40-42,68-70).
- Test cases (cameravms/backend/viewareas_test.go): a P3265-V fixture with one sensor, eight view
  areas, two enabled; four sensors with a quad view where `Image.I4` becomes camera 5; rotation 90
  gives aspect 0.75 for 2592x1944.
- NAVE's channel id is `<deviceId>/<camera number>`; the page splits it and puts the number into
  `camera=` (cameravms/backend/api.go:142, cameravms/src/pages/ViewPage.vue:160).

The two numberings agree on what the projects observed: VDO channel 1 and RTSP `camera=1` are both
the first view area. That VDO channel ids equal RTSP camera numbers for every view area and on
multi-sensor devices is not verified.

### 2.6 Starting a stream and reading frames (microapp)

Settings are a `VdoMap` built with `vdo_map_new` and `vdo_map_set_uint32 / _double / _boolean /
_string` (vdo.rs:581-603). Keys used, with exact names:

| Key | Type | Value | Line |
| --- | --- | --- | --- |
| `format` | uint32 | `VDO_FORMAT_JPEG = 2`, `VDO_FORMAT_YUV = 3` | vdo.rs:76-77,858,898 |
| `channel` | uint32 | channel number | vdo.rs:859,900 |
| `width`, `height` | uint32 | optional for JPEG (left out: the camera chooses) | vdo.rs:860-863,901-902 |
| `subformat` | string | `"Y800"` (brightness only), then `"NV12"` as second try | vdo.rs:894-899 |
| `framerate` | double | 5.0 for the small stream | vdo.rs:45,903 |
| `buffer.strategy` | uint32 | `VDO_BUFFER_STRATEGY_INFINITE = 4` | vdo.rs:80,904 |
| `socket.blocking` | boolean | `false`, set on every stream | vdo.rs:668 |

Other constants: `VDO_FRAME_TYPE_JPEG = 16`, `VDO_FRAME_TYPE_YUV = 17`, `VDO_ERROR_NO_DATA = 13`
(vdo.rs:78-81). Keys read back from a started stream's info map: `width`, `height`, `pitch`
(vdo.rs:907-911). H.264 or H.265 capture through VDO is not used in any project.

Start (vdo.rs:665-687):

```
stream = vdo_stream_new(settings, NULL, &error)      second argument: a VdoBufferFinalizer, unused
fd     = vdo_stream_get_fd(stream, &fd_error)        an error here is freed and ignored, fd stays -1
ok     = vdo_stream_start(stream, &error)            0 means failure
```

Waiting without blocking (vdo.rs:8-11,605-627,699-731):

- With `socket.blocking` false, `vdo_stream_get_buffer` answers the error `VDO_ERROR_NO_DATA`
  (code 13) instead of waiting, "and the stream's file descriptor tells when a buffer is there".
- The app calls libc `poll` on that descriptor with `POLLIN` and a timeout of 100 ms per step, so a
  stop request is noticed. `poll` is declared with `extern "C"`, no libc crate.
- Readable does not always mean a whole picture: on `NO_DATA` after a readable descriptor the code
  sleeps 5 ms and loops (vdo.rs:720-726).
- Without a descriptor (`fd < 0`) it sleeps up to 20 ms and asks the library anyway.
- A call gives up after 5 s with "No picture arrived within 5 seconds" (code 106).

Reading a buffer (vdo.rs:748-765):

- `vdo_buffer_get_frame(buffer)` and `vdo_buffer_get_data(buffer)`; either null is an error.
- `vdo_frame_get_size`, `vdo_frame_get_frame_type`, `vdo_frame_get_sequence_nbr`,
  `vdo_frame_get_custom_timestamp` (i64). "The default custom timestamp is the time of day in
  microseconds (vdo-frame.h)"; divided by 1000 for milliseconds since 1970, with the clock as
  fallback when it is not positive.
- The data pointer is valid only while the buffer is held. The bytes are copied first, then the
  buffer goes back with `vdo_stream_buffer_unref(stream, &mut buffer, &mut error)`
  (vdo.rs:648-663,870-872).

Stop: `vdo_stream_stop(stream)` then `g_object_unref(stream)` (vdo.rs:767-774). "A stream that
failed must be made anew (vdo-stream.h, vdo_stream_get_buffer)" (vdo.rs:296-299).

### 2.7 JPEG snapshot through VDO (microapp)

`jpeg(channel, width, height)` starts a JPEG stream, takes its first picture, copies it and ends
the stream (vdo.rs:856-873). Facts and limits:

- "The camera starts a video stream for every snapshot and ends it again", so snapshots of one run
  are spaced 1 s apart; a call that comes sooner waits (`SNAPSHOT_GAP`, vdo.rs:52-53,252-259).
- Largest size 3840 x 2160 pixels (`MAX_PIXELS`, vdo.rs:37-38) and 4 MB per file
  (vdo.rs:261-263,867-869). Width and height must be given together or both 0 (vdo.rs:240-243).
- The real size is read from the JPEG's frame header, not from what was asked for
  (`jpeg_size`, vdo.rs:423-453); the camera may choose another size.
- The sequence number of a snapshot is usually 0, because it is the first picture of its stream
  (vdo.wit, record `picture`).
- "A stream costs the camera scaler, encoder and memory resources, so a run has at most that one
  kept stream, plus one JPEG stream for the length of a `snapshot` call." (vdo.rs:23-26)

### 2.8 Small grey stream for analysis (microapp)

`look(channel)` (vdo.rs:875-918) and `Grey::luma` (vdo.rs:930-963):

- Size: the smallest JPEG resolution of the channel that has the shape of the whole picture
  ("another shape would cut the sides off") and is at least 240 wide (`LOOK_WIDTH`); else the full
  size (vdo.rs:41-43,877-893).
- Format YUV with subformat `Y800`; when that fails, `NV12`, which has the brightness plane first.
  Only that plane is read.
- 5 pictures a second (`LOOK_RATE`), buffer strategy infinite.
- The stream's info is read after start, because "the camera may have chosen another size". Rows
  are `pitch` bytes apart, with `pitch >= width`; the code checks
  `size >= pitch * (height - 1) + width` before reading (vdo.rs:907-912,946-948).
- Newest picture: wait for one, then take up to 64 more that are already waiting (`SKIP`,
  vdo.rs:56-57,733-746). "The camera sends only a few pictures ahead. When the script did
  something else for a while, those that waited are old": a picture older than 300 ms
  (`STALE_MS = 1500 / LOOK_RATE`) is dropped and the next is taken, up to three times
  (vdo.rs:58-60,934-943).
- At most 200000 brightness values are copied; a larger picture is sampled (vdo.rs:46-47,950-960).
- Lifetime: one such stream per run (`Session`), opened by the first call, closed by a watcher
  thread `vdo-idle` after 5 s without a call (`IDLE`), and when the run ends
  (vdo.rs:169-219). A call for another channel closes the old stream first (vdo.rs:283-285).

Script-facing functions and error codes: microapp/wit/deps/vdo/vdo.wit. Codes 1 to 21 are the
library's (named there: 1 not found, 3 invalid argument, 4 permission denied, 5 not supported,
7 busy); 100 not available, 101 argument, 102 file name, 103 too large, 104 file, 105 storage,
106 no picture in time, 107 run ended, 108 picture unreadable (vdo.rs:64-73).

### 2.9 Rotation and other shapes

- VDO: `rotation` (uint32, degrees) is in a channel's info map (microapp vdo.rs:843-845).
- VAPIX: `Image.I<n>.Appearance.Rotation`; NAVE swaps the aspect for 90 and 270
  (cameravms/backend/viewareas.go:61-64,130-132).
- Overlays on rotated streams are untested: "Rotated streams and streams of another shape than
  the camera's: buttons keep their fractions, so their shape follows the stream's, as in the
  player. Rotation is untested there too." (interstream/SPEC.md:516-517). video_acap: "In a stream
  of another shape than the camera's (4:3 from a 16:9 camera) the clip covers the same fractions of
  the picture, so its shape follows the stream's." (video_acap/README.md:162-163)

## 3. Delay and load: what was measured

All figures are from one camera model. Conditions are quoted with each block. Costs of drawing
overlays as such are in `overlay.md`; here are the figures that concern the stream and the viewer.

### 3.1 Baseline and stream figures (video_acap/docs/poc-results.md)

Conditions: "AXIS P3265-V (ARTPEC-8, Vivante GC8000ULVX, 4 x Cortex-A53), AXIS OS 12.11.147,
1920 x 1080 overlay at 25 updates a second, 60 s per mode, one 1080p25 H.264 stream pulled by the
host script. Dec 4, 2026." (poc-results.md:56-57)

| Mode | App CPU (one core) | Stream as delivered |
| --- | --- | --- |
| idle (no overlay) | 0.3 % | 25 fps, 18 kbit/s |
| full picture drawn by the GPU each frame | 4.6 % | 25 fps, 335 kbit/s |
| full picture written by the CPU each frame | 6.5 % | 25 fps, 303 kbit/s |
| new RGBA texture uploaded each frame (version 0.1.0) | 28 % | 23.5 fps, one second with 1 frame, 2041 kbit/s |
| luma and chroma planes uploaded each frame (0.1.0) | 15.3 % | 24.9 fps, lowest second 22, 3928 kbit/s |

(poc-results.md:60-66). With calm content (version 0.1.1): RGBA upload 24.6 fps, lowest second 12,
longest gap 460 ms, 200 kbit/s; planes 25.0 fps, lowest second 24, 219 kbit/s
(poc-results.md:72-75).

What this says about the stream:

- An idle 1080p25 H.264 stream of a still scene was 18 kbit/s; an animated full-picture overlay
  raised it to about 300 kbit/s, and source pictures that jump raised it to 2 to 4 Mbit/s
  (poc-results.md:62-69). Overlay content is encoded like any other picture content.
- "A full RGBA upload per frame does not [pass]: 9.5 ms, and the camera's own stream loses frames
  with calm content too." (poc-results.md:77-79). Work in the app can cost the camera's stream
  frames.
- 600 s of GPU drawing: 15001 frames, 0 dropped, stream 25 fps (poc-results.md:85-86).
- With a software decoder running (1920 x 1080 clips, 25 fps, 40 s per run): MPEG-2 8 Mbit/s and
  constrained H.264 baseline 4 Mbit/s kept the stream at 25 fps at about one core for the whole
  app (95 to 107 % of a core, device CPU 52 to 54 % of four cores); H.264 high profile 4 Mbit/s
  dropped 150 of 1001 pictures at 193 % of a core, device CPU 77 % (poc-results.md:92-103).
- Upload of a clip through the camera's web server in 4 MB pieces: about 6 MB/s
  (poc-results.md:89-90).

### 3.2 The player's figures (video_acap/README.md:138-151)

Conditions: "AXIS P3265-V, clips of 10 s played once with a viewer on the 1080p stream. Share of
the camera's whole CPU (four cores); no picture was lost in any run and the camera's stream kept
25 a second."

| Clip | App's share of the CPU |
| --- | --- |
| Big Buck Bunny, 1920 x 1080, MPEG-2 without B-frames, 6 Mbit/s | 10 to 12 % |
| Test pattern with noise, 1920 x 1080, MPEG-2 without B-frames, 8 Mbit/s | 15 % |
| The same with B-frames | 21 % |
| 1280 x 720, MPEG-2 without B-frames | 8 % |
| 960 x 540 as a window | 6 to 7 % |
| 960 x 540 window drawn into seven streams at once (320 x 180 to 1920 x 1080) | 8 % |
| H.264 high profile, 1920 x 1080, 4 Mbit/s | 48 %, and 15 % of the pictures lost |

Not measured: "A full HD clip on many streams at once" (README.md:160-161).

### 3.3 Several streams and a new stream (interstream/docs/poc-results.md)

Conditions: "Measured on 2026-12-05 on an AXIS P3265-V (ARTPEC-8, 4 cores, 1920 x 1080 at 25 a
second), app version 0.1.0", scripted mouse from a PC in the same network (poc-results.md:3-4).
"One viewer on 1080p unless said; the camera had a second 1080p stream open at times"
(poc-results.md:34). "The CPU figures include answering the measuring script's status call every
2 s." (poc-results.md:47)

| What | Target | Measured |
| --- | --- | --- |
| Idle, connected, nobody moves | under 0.5 % of a core | 0.5 % (1.0 % with no server, while it tries to connect) |
| Cursor moving all the time | under 3 % | 3.3 % with 3 buttons |
| The same with 7 more streams (8 in all) | under 8 % | 7.4 % |
| Camera's stream while the cursor moves | no frame lost in 60 s | 25.0 a second on average, longest gap 40 ms |
| Tick time | average under 3 ms, longest under 20 ms | 2.0 ms average, 10 ms longest (one stream); average 16 ms on 8 streams |
| Report received to overlay call returned, 95 of 100 | under 40 ms | 35 to 38 ms on one stream, 73 ms on 8 streams |
| Memory | under 30 MB | 8 to 14 MB; 29 MB with 16 buttons on 8 streams |

(poc-results.md:36-45)

Stream-related findings (poc-results.md:51-57):

- "**A new stream stalls everything.** When a stream appears, its overlays are created and its
  sprites drawn on the render thread: 90 to 320 ms, once 1980 ms. In that time the cursor stands
  still on all streams. It happened in most runs, because something on the camera opened a second
  1080p stream again and again. Way out: create and paint on a helper thread."
- "Each stream costs about 2 ms a tick (two calls), so 8 streams take 16 ms and the delay target
  is missed. Way out: one worker per stream".
- Across streams no overlay limit was met with 8 streams (poc-results.md:25).
- What opened that second 1080p stream was not found out. An app that works per stream must
  expect its list to change at any time, without a viewer of its own doing anything.

Earlier statements that the measurements build on (interstream/SPEC.md:52-61, taken from
video_acap): "Asking VDO for the streams takes too long for the time between two pictures"; "Seven
streams at once cost little more than one when the GPU is waited for once", hence the rule "per
tick, do all streams, then wait once". Open risk: "A stream that is slower than 30 a second may
make `axo_get_buffer` wait and hold up the tick for all streams (U7). If so: one worker per
stream." (SPEC.md:514-515)

### 3.4 Where the delay between an action and the viewer's eye goes (interstream/SPEC.md:477-492)

This table is the spec's estimate, not a measurement, except where 3.3 gives a figure:

| Step | Time |
| --- | --- |
| Mouse to report on the wire | up to 8 ms (movement), 0 (button) |
| Network, local | under 1 ms |
| Waiting for the next tick | 0 to 33 ms |
| The tick itself | target under 3 ms (measured 2.0 ms on one stream, see 3.3) |
| Until the camera puts the overlay into a picture | up to one frame, 40 ms at 25 a second |
| Encoder, network, decoder, display of the viewer | "not ours: about 100 to 300 ms in a VMS client, more in a browser" |

"Ours is at most about two frames. The viewer's stream delay is several times that and decides how
it feels. It cannot be changed from inside the camera" (SPEC.md:490-492). No project measured the
end-to-end delay of the MSE player in a browser; the "100 to 300 ms" and "more in a browser" are
not measured values.

### 3.5 Limits of what is known

- One device and system: "Tested on one camera model (ARTPEC-8, AXIS OS 12.11). Nothing is known
  about ARTPEC-9, ARTPEC-7 or AXIS OS 13." (video_acap/README.md:157-158)
- No H.265, AV1 or MJPEG path was tried in a browser by any project; the kit's SPEC lists them as
  to be confirmed (acapkit SPEC.md section 5.3).
- The delay of the stream in a browser, the cost of one `vdo_stream_get_all`, and the cost of a
  VDO capture stream to the camera's own streams were not measured.

## 4. Checklist for a new live view

1. Socket `ws(s)://<location.host>/rtsp-over-websocket`, scheme from `location.protocol`.
2. RTSP `rtsp://<location.hostname>/axis-media/media.amp?videocodec=h264&camera=<n>` plus
   `resolution=` or `streamprofile=`; never both.
3. `autoplay`, `muted`, `playsinline`; call `play()` in `onSourceOpen`; keep the element mounted.
4. Check the codec in `onSdp`; do not retry `unsupported`.
5. In `ready.then`, close the pipeline when stop was already asked for.
6. Watchdog: 2 s interval, 10 s without progress is `closed`; skip when `ended`.
7. Reconnect with growing waits up to 30 s; reset on `playing`.
8. Stop on `visibilitychange` when hidden (and `pagehide`); start again when shown.
9. Change of source while playing: start in a second element, swap on `playing`, give up after 15 s.
10. In the Vite dev server, proxy `/rtsp-over-websocket` with `ws: true`.

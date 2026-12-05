# UI patterns for camera apps

What the four projects established about the page of an ACAP: the design in short, where the page
lives and how it talks to the app, and the UI lessons that cost time. Sources are cited as
(project/path:line). Projects: `cameravms` (NAVE, Vue 3 + TypeScript), `microapp` (Micro Services,
plain JS), `video_acap` (`ui/` = Overlay Bench, `player-ui/` = Video Overlay, plain JS),
`interstream` (plain JS, does not follow the design).

Related files: `platform.md` (content security policy, proxy, request blocking),
`http-api-conventions.md` (routes, error shape, SSE), `video.md` (live view), `pitfalls.md`.

## 1. The design in short

The design is NAVE's: "Every screen is one surface with controls in notches cut from its edge: top
left back / close, top right the secondary action, bottom centre the main control. Lists are
full-width strips, not cards; forms are strips with the editable value in a pocket on the right;
on/off choices are two-part pills." (cameravms/CLAUDE.md:39-41). One accent, yellow `#ffcc33` with
black text; recordings and storage bars blue; delete red; icons are Material Design Icon paths
from `@mdi/js`, nothing is loaded from the network (cameravms/CLAUDE.md:43-44).

### 1.1 Tokens

Dark is `:root`, light is `:root[data-theme='light']` (cameravms/src/style.css:1-63). The camera
apps carry the same block on fewer lines (microapp/ui/src/style.css:1-16,
video_acap/ui/src/style.css:2-17).

| Token | Dark | Light | Notes |
| --- | --- | --- | --- |
| `--bg` | `#000` | `#e9e9ee` | the page; also the colour of a notch |
| `--surface` | `#1c1c1e` | `#fff` | pills, tooltips, floating sheets |
| `--surface-hover` | `#2c2c2e` | `#f4f4f7` | |
| `--panel` | `#09090a` | `#f4f4f7` | the rounded surface of a screen or pane; also the pocket |
| `--group` | `#141416` | `#fff` | row strips |
| `--group-hover` | `#1c1c1f` | `#f0f0f4` | |
| `--sep` | `#26262a` | `#dedee3` | |
| `--field` | `#141416` | `#fff` | the input inside a pocket |
| `--label` | `#0c0c0c` | `#fff` | strip behind a field's label |
| `--strip`, `--strip-hover` | `#0c0c0c`, `#141416` | `#fff`, `#f0f0f4` | rows in lists and tables |
| `--text` | `#fff` | `#000` | |
| `--sec` | `#a1a1a8` | `#636368` | secondary text, labels |
| `--on-bg`, `--on-fg` | `#fff`, `#000` | `#1c1c1e`, `#fff` | the chosen half of a two-part pill |
| `--accent` | `#ffcc33` | `#8a6500` | focus ring, selection |
| `--fill`, `--on-fill` | `#ffcc33`, `#000` | not overridden | primary button |
| `--orange` | `#ff9f0a` | `#a84e00` | warnings |
| `--red` | `#ff6961` | `#c4001a` | errors, delete text |
| `--gap` | `12px` | same | space between surfaces |
| `--inset` | `5px` | same | space between a cut-out control and the surface around it |
| `--r` | `14px` | same | radius of a surface and of a strip |

Where the copies differ:

- `--blue` `#64d2ff` / `#0058b8` and `--mono` exist only in the camera apps
  (microapp/ui/src/style.css:5,7,14); `--green` `#5ed88a` / `#1a7f4b` only in video_acap
  (video_acap/ui/src/style.css:6,15). NAVE has neither.
- `--rec` `#0a84ff`, `--yellow`, `--hover`, `--seg-on`, `--track`, `--track-hl` exist only in NAVE
  (cameravms/src/style.css:16,21-23,29,31).
- Values that are literals everywhere, not tokens: primary hover `#ffd75c`
  (cameravms/src/style.css:102, microapp/ui/src/style.css:68), danger fill `#c4001a`
  (cameravms/src/style.css:190,227, microapp/ui/src/style.css:69), armed danger `#ff3b30`
  (cameravms/src/style.css:228), notch radius 22px (cameravms/src/style.css:83; a local `--pr` in
  microapp/ui/src/style.css:48).
- NAVE's `style.css` is layered: `.group`, `.row`, `.pocket`, `.seg.mini`, `.cap` are defined more
  than once and the later block wins (first `.row` at cameravms/src/style.css:121, effective one at
  :167; `.pocket` at :180 and again at :200). Read the last definition.

Body font, the same in NAVE and the camera apps (cameravms/src/style.css:67-68,
microapp/ui/src/style.css:19-20):

```css
font: 15px/1.3 -apple-system, BlinkMacSystemFont, 'SF Pro Text', 'Segoe UI Variable Text', 'Segoe UI', 'Helvetica Neue', system-ui, sans-serif;
letter-spacing: -0.01em;
```

Focus ring (cameravms/src/style.css:76,176; microapp/ui/src/style.css:25):

```css
:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
/* fields: the ring is inside, because the field sits in a pocket with overflow hidden */
.row input:focus-visible, .row select:focus-visible { outline: none; box-shadow: inset 0 0 0 2px var(--accent); }
```

### 1.2 The notch, model A: on the screen's corners (NAVE)

One `.panel` per screen with a `--gap` margin; notches are children of `.screen` and sit in its
corners. Because the panel has a margin, the notch pads `--gap` on the outside and `--inset` on the
inside (cameravms/src/style.css:78-91,111).

```html
<div class="screen">
  <div class="panel"><main>...</main></div>
  <div class="notch tl"><button class="pill">Done</button></div>
  <div class="notch tr"><button class="pill icon" aria-label="Configure">...</button></div>
  <div class="notch bc"><div class="seg" role="group">...</div></div>
</div>
```

The real CSS, top right corner (cameravms/src/style.css:81-85):

```css
.notch { position: absolute; z-index: 5; display: flex; gap: 8px; padding: var(--gap); background: var(--bg); }
.notch::before, .notch::after { content: ''; position: absolute; width: 14px; height: 14px; pointer-events: none; }
.notch.tr { top: 0; right: 0; padding: var(--gap) var(--gap) var(--inset) var(--inset); border-bottom-left-radius: calc(22px + var(--inset)); }
.notch.tr::before { top: var(--gap); left: -14px; background: radial-gradient(circle at 0 100%, transparent 13.5px, var(--bg) 14px); }
.notch.tr::after { top: 100%; right: var(--gap); background: radial-gradient(circle at 0 100%, transparent 13.5px, var(--bg) 14px); }
```

How it works: the notch is a block in the page colour laid over the surface's corner. Its inner
corner is rounded by `22px + --inset` (pill radius plus the inset). The two 14px pseudo-elements
sit where the notch meets the surface's edge; each is a radial gradient that is transparent inside
a 13.5px circle and page-coloured outside, which draws the inverted (concave) corner of radius
14px = `--r`. Corners that exist: `tr`, `tl`, `bc` (cameravms/src/style.css:83-91). For a side
panel (`.pane`) whose surface reaches the edge, NAVE overrides padding and offsets to make the
notch flush (cameravms/src/style.css:153-154,194-196).

### 1.3 The notch, model B: flush on each pane (camera apps)

The screen is padded by `--gap` and holds several panes; each pane has a `.surface` and its own
notches without outer padding (microapp/ui/src/style.css:30-33,48-56;
video_acap/ui/src/style.css:32-35,49-60).

```css
.screen { height: 100%; box-sizing: border-box; padding: var(--gap); display: flex; gap: var(--gap); overflow: hidden; }
.pane { position: relative; min-height: 0; display: flex; flex-direction: column; }
.surface { flex: 1; min-height: 0; background: var(--panel); border-radius: var(--r); overflow: hidden; position: relative; }
.notch { --pr: 22px; position: absolute; z-index: 5; display: flex; gap: 8px; background: var(--bg); }
.notch.tr { top: 0; right: 0; padding: 0 0 var(--inset) var(--inset); border-bottom-left-radius: calc(var(--pr) + var(--inset)); }
.notch.tr::before { top: 0; left: -14px; background: radial-gradient(circle at 0 100%, transparent 13.5px, var(--bg) 14px); }
.notch.tr::after { top: 100%; right: 0; background: radial-gradient(circle at 0 100%, transparent 13.5px, var(--bg) 14px); }
.notch.sm { --pr: 18px; }
.notch.xs { --pr: 14px; gap: 5px; }
```

`--pr` is the radius of the pill the notch holds: 22 for a 44px pill, 18 for `.small` (36px), 14
for `.tiny` (28px) (microapp/ui/src/style.css:48,56,71,77,80). microapp has `tr` and `bc`;
video_acap adds `tl` (video_acap/ui/src/style.css:54-56).

The two models disagree on what `.screen`, `.pane` and the notch's parent are. A kit has to pick
one primitive that covers both (the notch background is always the colour outside the surface).

### 1.4 Pill, two-part pill, rows and pocket

Pill (cameravms/src/style.css:93-104; the same in microapp/ui/src/style.css:58-80):

```css
.pill { height: 44px; min-width: 44px; box-sizing: border-box; padding: 0 20px; border-radius: 22px;
  background: var(--surface); display: inline-flex; align-items: center; justify-content: center; gap: 8px;
  font-weight: 600; white-space: nowrap; transition: background 0.15s, transform 0.15s; }
.pill:hover:not(:disabled) { background: var(--surface-hover); }
.pill:active:not(:disabled) { transform: scale(0.96); }
.pill.icon { padding: 0; width: 44px; }
.pill.primary { background: var(--fill); color: var(--on-fill); }
```

Variants: `.small` 36px on `--group` (cameravms/src/style.css:187), `.tiny` 28px
(microapp/ui/src/style.css:77), `.danger` `#c4001a` with white, `.danger.armed` `#ff3b30`
(cameravms/src/style.css:227-228), `.lead` for an icon-first label (microapp/ui/src/style.css:66).
A toggle pill is shown as chosen two ways: class `.on` in microapp (microapp/ui/src/style.css:70),
attribute `[aria-pressed='true']` in video_acap (video_acap/ui/src/style.css:73). Disabled is
`opacity: 0.4` on every button (cameravms/src/style.css:75). An icon-only pill needs an
`aria-label`; the tooltip is taken from it (section 6).

Two-part pill `.seg` (cameravms/src/style.css:106-108): 44px high, 3px padding, radius 22; the
chosen button gets `.on` = `--on-bg` / `--on-fg`. `.seg.mini` is 38px on `--field` and sits in a
pocket (cameravms/src/style.css:183-184,207-208). NAVE uses it for every on/off choice.

Rows (effective rules, cameravms/src/style.css:165-171,211,218-219):

```css
.group { display: flex; flex-direction: column; gap: 4px; }
.row { position: relative; min-height: 48px; padding: 0 16px; border-radius: var(--r); background: var(--group); overflow: hidden; }
.row:has(> input, > select, > .pocket) { padding-right: 0; }
button.row:hover:not(:disabled) { background: var(--group-hover); }
.row:not(button) { background: var(--label); color: var(--sec); }
.row:not(button) .val { color: var(--text); }
```

Pocket, the cut in the right end of a strip that holds the control
(cameravms/src/style.css:200-205):

```css
.pocket { flex: none; align-self: stretch; display: flex; align-items: center; gap: 5px; padding: 0 5px; border-radius: 24px 0 0 24px; background: var(--panel); }
.pocket.fill { flex: 0 1 60%; min-width: 0; padding-left: 5px; }
.row .pocket input, .row .pocket select { flex: 1; min-width: 0; align-self: center; height: 38px; padding: 0 16px; border: 0; border-radius: 19px; background-color: var(--field); color: var(--text); }
```

The design rule behind it: "Labels are quieter than values. The value is what gets read and
edited, so it carries the contrast; whether it can be changed is shown by the field shape, not by
its colour." (cameravms/src/style.css:216-217). A field error is a red inset ring and one sentence
under the row (cameravms/src/style.css:221-224).

## 2. Where the page lives and how it reaches the app

- The page is served by the app under `/local/<app>/ui/` and calls `../api/...`
  (microapp/ui/src/main.js:10-11, video_acap/player-ui/vite.config.js:4,
  cameravms/src/api/real.ts:3-7). Never write an absolute `/api/` path in page code.
- Vite: `base: './'` in every project, so built asset addresses are relative
  (microapp/ui/vite.config.js:32, cameravms/vite.config.ts:11, interstream/ui/vite.config.js:8,
  video_acap/ui/vite.config.js:8). Build target `es2022` (video_acap/player-ui/vite.config.js:8).
- The dev server of a camera app proxies `/api` to `/local/<app>` on the camera, plus `/axis-cgi`
  and `/rtsp-over-websocket` with `ws: true`, with `changeOrigin: true, secure: false`, the login
  from `camera.env` and an `Origin` header equal to the camera's address
  (video_acap/player-ui/vite.config.js:14-24). The `Origin` header is there because the app
  refuses state-changing requests from another origin (see `platform.md`).
- NAVE has one proxy path per user level and the page picks the path: `../api/op`, `../ws/op`,
  `../api/admin` (cameravms/src/api/real.ts:3-6). The role is found with one harmless call:
  `GET ../api/admin/ping` succeeds only for an admin (cameravms/src/api/real.ts:38-42).
- The built page is inside the binary and answered with `Cache-Control: no-store`; only files with
  hashed names under `assets/` are cached (microapp/CLAUDE.md:151-152,
  video_acap/src/http.rs:179). NAVE sends no ETag and no Last-Modified, "so the browser always
  runs the UI of the installed version" (cameravms/backend/api.go:401).
- The camera's Apps page opens `html/redirect.html` (the manifest's `settingPage`). It polls
  `api/info?n=<time>` once a second, goes to `ui/` when the app answers (through
  `window.top.location`, falling back to `location`), and after 60 s shows "does not answer" with
  a link to try again (video_acap/player-app/html/redirect.html:23-54). The UI cannot live in
  `html/`: "files there are admin-only by default" (cameravms/CLAUDE.md:23).

### 2.1 No inline scripts

"The camera forbids inline scripts (Content-Security-Policy `script-src 'self'`): no `<script>`
with code in `ui/index.html`." (microapp/CLAUDE.md:136-137). The same note is in
interstream/ui/index.html:8. Consequences seen in the projects:

- The theme must be set before the first paint, so it is a file, `public/theme.js`, loaded with a
  plain script tag in the head (microapp/ui/index.html:11-12):

```js
// Sets the kept theme before the page is drawn, so a light page does not flash dark first.
try { if (localStorage.getItem('microservices.theme') === 'light') document.documentElement.dataset.theme = 'light' } catch (e) { /* nothing kept */ }
```

  (microapp/ui/public/theme.js:1-2). NAVE has no such file: it applies the theme in a
  `watchEffect` after load (cameravms/src/settings.ts:28-29).
- No `eval`: microapp's editor reads a script's `inputs({...})` object with a small reader of
  plain values, "no eval because of the CSP" (microapp/CLAUDE.md:171-173).
- The page may only connect to the camera (`connect-src 'self'`), so a request to another host
  goes through the app (microapp/CLAUDE.md:186-187, microapp/crates/host/src/agent.rs:3-4).
- Not explained by the sources: every `redirect.html` contains an inline script and is in use
  (video_acap/player-app/html/redirect.html:30, microapp/app/html/redirect.html:30,
  cameravms/backend/html/redirect.html:31). Whether the policy differs between the camera's own
  `html/` folder and pages served through the reverse proxy is not verified.

### 2.2 localStorage keys carry the app's name

All apps on one camera share one origin. NAVE once took over another app's theme and tile settings
and opened in the wrong theme (cameravms/CHANGELOG.md:17); its key is now `nave.settings` with the
comment "Its own key: other apps on the same camera share this origin"
(cameravms/src/settings.ts:14-15). The camera apps prefix every key: `microservices.theme`
(microapp/ui/public/theme.js:2), `overlaybench.<name>` (video_acap/ui/src/main.js:26),
`videooverlay.<name>` (video_acap/player-ui/src/main.js:23). Wrap access in try/catch: storage can
be unavailable in a private window (cameravms/src/settings.ts:30-34, microapp/ui/src/main.js:52-53).
Only view preferences are kept there; NAVE keeps the app-wide setting on the camera
(cameravms/CLAUDE.md:48-49).

### 2.3 The fetch wrapper and the changing query

AXIS OS blocks a client that repeats one URL too often (details and the disagreement about what
counts as "the same URL" are in `platform.md` and `pitfalls.md`). Every camera app therefore adds
a changing query to its calls:

```js
// microapp/ui/src/main.js:10-14
const api = (path) => '../api/' + path
const fresh = (path) => api(path) + '?n=' + Date.now().toString(36)

// video_acap/ui/src/main.js:37-44
const stamp = (url) => url + (url.includes('?') ? '&' : '?') + 'n=' + Date.now()
async function call(path, method = 'GET') {
  const response = await fetch(stamp(API + path), { method, cache: 'no-store', credentials: 'same-origin' })
  const body = await response.json().catch(() => ({}))
  if (!response.ok) throw new Error(body.error || 'The app answered ' + response.status)
  return body
}
```

interstream adds a counter to the time so two calls in one millisecond still differ
(interstream/ui/src/main.js:8-14). NAVE's client adds no query (cameravms/src/api/real.ts:9-32);
it polls slowly instead (clocks every 10 s: cameravms/CLAUDE.md:30).

Shared shape of the wrapper: `cache: 'no-store'`, `credentials: 'same-origin'`, the error
sentence taken from the `{ "error": "..." }` body, a fallback sentence with the status. NAVE adds
its own sentences for a 403 ("Your account may not do this") and for no answer at all
(cameravms/src/api/real.ts:19-29).

### 2.4 Server-sent events: never let the browser retry at once

"The browser would retry at once and again: AXIS OS blocks that. Retry slowly instead."
(video_acap/ui/src/main.js:288). The pattern:

```js
function listen() {
  const source = new EventSource(stamp(API + 'events'))
  source.onmessage = (event) => { try { onEvent(JSON.parse(event.data)) } catch (e) { /* a broken line is skipped */ } }
  source.onerror = () => { source.close(); setTimeout(listen, 5000) }
}
```

(video_acap/ui/src/main.js:284-292). Per project:

| Project | URL | On error | Source |
| --- | --- | --- | --- |
| Overlay Bench | `events?n=<ms>` | close, new one after 5 s | video_acap/ui/src/main.js:285-291 |
| Video Overlay | `events?n=<ms>` | close, new one after 3 s | video_acap/player-ui/src/main.js:500,507 |
| microapp, a run | `runs/<id>/events?n=<t>` | close and end the view with "Lost the connection to the camera"; no retry | microapp/ui/src/main.js:362,378-381,919-922 |
| interstream | `../api/events`, no query | none: the browser's default retry | interstream/ui/src/main.js:228 |

interstream's form is the one to avoid. The spec gives SSE as the reason not to poll: "No polling:
the camera blocks a client that asks the same address about five times in 30 s"
(interstream/SPEC.md:401-402).

### 2.5 Live picture: retry with growing waits, stop when hidden

- Retry waits grow up to 30 s, with the comment "the camera blocks a client that asks too often":
  microapp `min(30000, 2000 * 2^min(fails, 4))` ms (microapp/ui/src/main.js:1172-1175); Overlay
  Bench doubles from 5 s to 30 s (video_acap/ui/src/main.js:320-322); interstream doubles from 2 s
  to 30 s (interstream/ui/src/main.js:188,198-199); NAVE waits 1, 2, 5, 10, then 30 s
  (cameravms/src/components/VideoTile.vue:65, cameravms/CLAUDE.md:59).
- "Not H.264" is not retried (microapp/ui/src/main.js:1171, interstream/ui/src/main.js:199,
  cameravms/src/components/VideoTile.vue:230-232).
- Streams stop while the tab is hidden and start again when it shows
  (microapp/ui/src/main.js:1191-1192, cameravms/src/pages/ViewPage.vue:246).
- A stream that delivers nothing without closing: a 2 s timer resumes a paused element and counts
  10 s without `currentTime` progress as broken (video_acap/player-ui/src/live.js:39-45).
- The player details (two stacked video elements, `onSourceOpen`, `Scale`) are in `video.md`.

## 3. States every pane must show

"A pane shows a spinner with a word while it works, an orange warning with a few words when
something is wrong, quiet text when there is simply nothing to show. A camera problem hides every
other state." (cameravms/CLAUDE.md:53-54). NAVE's table (cameravms/CLAUDE.md:56-67):

| Situation | Pane shows | Behaviour |
| --- | --- | --- |
| Stream starting | "Connecting…" | starts when the pane is shown |
| Stream broke | last picture dimmed, "Reconnecting…" | retries after 1, 2, 5, 10, then every 30 s; archive resumes where it broke |
| Camera unreachable | "Camera unreachable" | device poll every 30 s, recovers on its own |
| Stored account refused | "Wrong user or password" | no retries (account lockout) until new credentials are saved |
| Certificate check failed | "Certificate changed" | only with Verify HTTPS on |
| Archive: seeking / starting | "Loading…" | |
| Archive: no recording at the playhead | "No recording" (quiet) | playing skips to the next clip |
| Archive: no usable storage | "No storage" | |
| Tab hidden | | streams close and reopen when it shows |

Rules that came out of real cases:

- Something a device cannot do is a state, not an error toast: a camera that claims PTZ and
  refuses it is "no PTZ" (cameravms/CLAUDE.md:175-176, cameravms/backend/ptz.go:446); an empty SD
  slot is not a fault when another storage works (cameravms/CLAUDE.md:177).
- A full storage is a normal row with an orange bar, not a warning (cameravms/CLAUDE.md:69-71).
- A list that cannot be re-read keeps showing the earlier list with an error line
  (cameravms/src/components/TriggerPicker.vue:17-27).
- A page-wide failure is one `role="alert"` line that disappears after 7 s
  (cameravms/src/App.vue:65, cameravms/src/store.ts:43-46).
- "an operator opening an admin URL gets 403" and the page says "Your account may not do this"
  (cameravms/CLAUDE.md:77-78, cameravms/src/api/real.ts:23).

## 4. Fake data for every state

- NAVE has one object the UI talks to, chosen at build time:

```ts
// Fake data is used by the plain dev server; a built app, or a dev server with VITE_BACKEND set, talks to the backend.
export const fake = import.meta.env.VITE_FAKE === '1' || (import.meta.env.DEV && !import.meta.env.VITE_BACKEND)
export const api: Api = fake ? fakeApi : realApi
```

  (cameravms/src/api/index.ts:5-9). `src/api/types.ts` is "THE contract between UI and backend"
  (cameravms/CLAUDE.md:116). The real player lives in its own file "so the fake-data UI never
  loads the library" (cameravms/src/video.ts:1-2).
- The fake data shows every state on purpose: one camera drops for 5 s every 40 s (Reconnecting),
  one is unreachable, one has a wrong password, one has no SD card, one an unformatted one; in the
  add dialog one address refuses the account, one is not an Axis device, one does not answer
  (cameravms/CLAUDE.md:135-138). `?role=operator` in the address shows the operator view
  (cameravms/src/api/fake.ts:197).
- microapp's way is on the server side: the host runs on a PC with `--dev` and stand-in packages,
  so the editor works without a camera (microapp/CLAUDE.md:125-127,
  microapp/crates/host/src/main.rs:52). `npm run dev` uses that host, `npm run dev:camera` the app
  on the camera. video_acap and interstream have no stand-ins: their dev server always needs a
  camera (video_acap/player-ui/vite.config.js:10).
- Screenshots for a website are taken from the fake data, "never from real cameras: they show
  people and homes" (cameravms/CLAUDE.md:213-214).

## 5. Testing the page

### 5.1 Real mouse events, never `element.click()`

"**Test clicks with real mouse events.** A script `click()` opened the profile menu while a real
click did not (a pointerleave during the menu's insertion closed it). Close menus on an outside
pointerdown / Escape, never on pointerleave." (cameravms/CLAUDE.md:157-159). The code keeps the
reason: "not on leaving the pane: the browser reports a leave while the menu is being inserted,
which closed it at once" (cameravms/src/components/VideoTile.vue:361-362).

The click helper that sends what a hand sends (microapp/scripts/uicheck.mjs:66-69):

```js
const click = async (selector) => {
  const p = await js(`(() => { const r = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 } })()`)
  for (const type of ['mouseMoved', 'mousePressed', 'mouseReleased']) await send('Input.dispatchMouseEvent', { type, x: p.x, y: p.y, button: 'left', buttons: type === 'mousePressed' ? 1 : 0, clickCount: 1 })
}
```

### 5.2 Headless Edge over the DevTools protocol

No Puppeteer or Playwright. The recipe (microapp/scripts/uicheck.mjs:30-90,
microapp/scripts/probe.mjs:11-36, cameravms/CLAUDE.md:147-150):

1. Start Edge: `msedge --headless=new --ignore-certificate-errors --remote-debugging-port=<port>
   --remote-allow-origins=* --user-data-dir=<new temp folder> about:blank`. The scripts add
   `--disable-backgrounding-occluded-windows --disable-renderer-backgrounding
   --disable-features=CalculateNativeWinOcclusion --no-first-run --no-default-browser-check
   --window-size=1500,900` (microapp/scripts/uicheck.mjs:31). Ports in use: 9334 (NAVE notes),
   9335 (uicheck), 9336 (probe).
2. Poll `http://127.0.0.1:<port>/json` until a target of type `page` is listed, then open its
   `webSocketDebuggerUrl` with Node's `WebSocket` (microapp/scripts/uicheck.mjs:39-45).
3. `Page.enable`, `Runtime.enable`, `Log.enable`, `Network.enable`, then
   `Fetch.enable { handleAuthRequests: true }` (microapp/scripts/uicheck.mjs:86-87).
4. Answer the camera's login. With `Fetch` enabled every request pauses, so both events must be
   handled (microapp/scripts/uicheck.mjs:53-54):

```js
if (m.method === 'Fetch.authRequired') send('Fetch.continueWithAuth', { requestId: m.params.requestId, authChallengeResponse: login ? { response: 'ProvideCredentials', ...login } : { response: 'CancelAuth' } })
if (m.method === 'Fetch.requestPaused') send('Fetch.continueRequest', { requestId: m.params.requestId })
```

5. Find requests to another host (the offline rule):
   `Network.requestWillBeSent` whose URL is `http(s)` and whose host differs from the page's is
   collected, and the check "the page asks no other host for anything" fails if any was seen
   (microapp/scripts/uicheck.mjs:55,193).
6. Collect page errors: `Runtime.exceptionThrown` and `Log.entryAdded` with level `error`
   (microapp/scripts/uicheck.mjs:56-57).
7. `Page.navigate`, then wait for a flag the page sets when it is usable: `window.__ready === true`
   (microapp/scripts/uicheck.mjs:89-90, microapp/ui/src/main.js:813).
8. Evaluate with `Runtime.evaluate { expression, awaitPromise: true, returnByValue: true }`; wait
   for a condition by polling every 150 ms (microapp/scripts/uicheck.mjs:60-65).
9. Screenshot: `Page.captureScreenshot { format: 'png' }` (microapp/scripts/probe.mjs:36).
10. Kill the browser in `finally`; exit code 1 when a check failed.

Things that went wrong with it:

- "Headless Edge sometimes reports the page as hidden, which stops the live view: a failed live
  check in `uicheck.mjs` is worth one more run." (microapp/CLAUDE.md:161-162). The three
  backgrounding flags above are in the scripts for that reason (the link between flags and
  symptom is not stated in the source).
- A check that starts and stops things on the camera must not run while somebody works there
  (microapp/CLAUDE.md:162-163). The check works in files of its own and removes them at the end,
  also after a failure (microapp/scripts/uicheck.mjs:6,91-92).
- "Hash-only navigation does not reload a page: after a deploy, reload explicitly before testing."
  (cameravms/CLAUDE.md:178).
- Requests made by a test from inside the page carry the changing query too
  (microapp/scripts/uicheck.mjs:72-73).

## 6. Tooltips

One tooltip element for the whole app replaces the browser's `title` bubbles
(cameravms/src/tooltip.ts:1-79, CSS at cameravms/src/style.css:240-247):

- Shown for `[data-tip]`, for `button[aria-label]` and `a[aria-label]` (icon-only controls need
  no second text), and for `[data-cut]`, which shows the element's own text only while it is cut
  off with an ellipsis (`scrollWidth > clientWidth + 1`) (tooltip.ts:17-27).
- The element is `aria-hidden`: the same words already reach screen readers (tooltip.ts:11).
- Mouse only on hover (`pointerType === 'mouse'`), after 450 ms (tooltip.ts:8,61-66).
- Keyboard: on `focusin` when the target matches `:focus-visible`, after 150 ms (tooltip.ts:71-74).
- Hidden on `pointerout`, `focusout`, `pointerdown`, Escape, any scroll (capture), window blur
  (tooltip.ts:67-79).
- Placed below the element with an 8px gap, above when there is no room; kept 8px inside the
  window (tooltip.ts:29-39).
- No transition under `prefers-reduced-motion` (cameravms/src/style.css:247).

## 7. Press twice to delete

No project has a confirm dialog. A destructive button arms on the first press and acts on the
second.

| Project | First press | Disarms after | Guard against a double click | Source |
| --- | --- | --- | --- | --- |
| NAVE | `.pill.icon.danger` gets `.armed`, the icon becomes a tick, `aria-label` becomes "Press again to ..." | 3 s | none | cameravms/src/pages/DeviceEdit.vue:76-78,157; RuleEdit.vue:87-89; ViewEdit.vue:174-176 |
| microapp | `.fbtn` gets `.armed`, tick icon, `aria-label` "Press again to delete" | 3 s (the list is drawn again) | the second press counts only if more than 500 ms after the first | microapp/ui/src/main.js:459-467 |
| Video Overlay | deletes at once | | | video_acap/player-ui/src/main.js:219-221 |
| interstream | removes the button from the unsaved settings at once | | | interstream/ui/src/main.js:79 |

The style rule: "Delete is always red with a white icon. Pressed once, it brightens and shows a
tick: press again to confirm." (cameravms/src/style.css:226-228).

## 8. Drop-down and menus: the keyboard model

NAVE's `SelectBox` keeps the focus on the button and moves an "active" option in the list
(cameravms/src/components/SelectBox.vue:6,72-112):

- Button: `role="combobox" aria-haspopup="listbox" aria-expanded aria-label`; list
  `role="listbox"`, options `role="option" aria-selected`.
- ArrowDown / ArrowUp move (and open a closed list), Home / End jump, Enter or Space choose,
  Escape closes, Tab closes, a printable key jumps to an option by its first letter.
- The list closes on blur of the button, on a scroll of the page (not of the list itself), and on
  resize (SelectBox.vue:40-46,104).

Menus close on an outside `pointerdown` (capture phase) and on Escape, never on `pointerleave`
(section 5.1; cameravms/src/components/PtzControls.vue:113,118,
cameravms/src/components/VideoTile.vue:361-377).

## 9. The latest request wins

A counter guards every answer that may arrive after a newer question
(cameravms/src/components/TriggerPicker.vue:16-27,
cameravms/src/components/PtzControls.vue:129-141):

```ts
let asked = 0
function reload() {
  const mine = ++asked
  api.conditions(props.deviceId).then(
    (list) => mine === asked && emit('loaded', list),
    (e) => mine === asked && (loadError.value = ...),
  ).finally(() => mine === asked && (loading.value = false))
}
```

microapp uses the same idea for a run's stream: handlers act only `if (run === mine)`
(microapp/ui/src/main.js:922).

## 10. Hold to move: one request on press, one on release

"The camera blocks a client that sends the same request more than about four times in 30 seconds,
so a held button sends one move when it is pressed and one stop when it is let go, never a stream.
The backend adds a safety timeout to the move, so a camera whose stop never comes still stops by
itself." (cameravms/src/components/PtzControls.vue:11-13). The backend's timeout is 15 s
(cameravms/backend/ptz.go:32-34).

- Commands go through a promise queue "so a stop never overtakes its move" (PtzControls.vue:33-39).
- A stop is "always sent after a move, whatever ended the hold": release, `focusout`, window
  `blur`, `pagehide`, a hidden tab, unmount, a change of channel (PtzControls.vue:48-53,104-125,133).
- Keyboard: arrow keys move while held and ignore key repeat (`if (!e.repeat) start(dir)`), `+` /
  `=` and `-` / `_` zoom, Home goes home (PtzControls.vue:73-103).
- A press prevents the default (no text selection, no touch scrolling) and focuses the button
  (PtzControls.vue:66-71).

## 11. A layer over the picture, and fractions as coordinates

A `video` element with `object-fit: contain` letterboxes the picture. A drawing layer must cover
exactly the picture, not the element (microapp/ui/src/shapes.js:22-34):

```js
function place() {
  const box = video.getBoundingClientRect()
  const ratio = video.videoWidth && video.videoHeight ? video.videoWidth / video.videoHeight : 16 / 9
  let w = box.width, h = box.width / ratio
  if (h > box.height) { h = box.height; w = h * ratio }
  size = { w, h }
  svg.style.width = w + 'px'; svg.style.height = h + 'px'
  svg.style.left = (box.width - w) / 2 + 'px'; svg.style.top = (box.height - h) / 2 + 'px'
  svg.setAttribute('viewBox', '0 0 ' + w + ' ' + h)
}
```

- Every position that crosses the API is a fraction of the picture from its top left corner, 0 to
  1: points `[x, y]` rounded to three decimals (microapp/ui/src/shapes.js:2,6), rectangles
  `x, y, width, height` (video_acap/README.md:110-111, interstream/SPEC.md:224-225). The reason:
  an overlay is made of pixels of one stream, and fractions cover the same part of the picture in
  every stream (video_acap/README.md:24-26, interstream/SPEC.md:59).
- The picture's shape comes from `videoWidth / videoHeight` once known (16:9 until then) in
  microapp, and from `api/info` (`picture`) in the video_acap player and interstream
  (interstream/SPEC.md:381).
- microapp's live view asks for the stream's default resolution on purpose, "because an overlay is
  drawn in stream pixels and is cut off on a smaller stream" (microapp/CLAUDE.md:157-159).
- A minimum size keeps a rectangle usable: at least 0.03 each way (interstream/SPEC.md:224-225).

## 12. Vue: a child's root element gets the parent's scoped styles

"A tile with the class `menu` took ViewPage's `.menu` (the Views dropdown, absolute top left) and
jumped to 232x12. Give root classes of components specific names (`menu-open`), and check new ones
against the parent's styles." (cameravms/CLAUDE.md:154-156).

## 13. Wording

- No em dashes anywhere: UI texts, docs, comments. Use a colon, a comma or two sentences
  (microapp/CLAUDE.md:12-13).
- An error is a plain sentence for the user, carried as `{ "error": "<sentence>" }` and shown as
  it is (cameravms/src/api/real.ts:23-29, video_acap/src/http.rs:90-95).
- State words are short: "Connecting…", "Reconnecting…", "Loading…", "No recording"
  (cameravms/CLAUDE.md:58-64).
- The four live views use four different sentences for the same states (for example
  microapp/ui/src/main.js:1171,1174 and video_acap/ui/src/main.js:315,319); a kit should have one.
- A changelog line says what the user gets, not how (cameravms/CHANGELOG.md:5).

## 14. Things that broke, in one list

| What broke | Fix | Source |
| --- | --- | --- |
| Inline script in the page did not run on the camera | scripts are files; theme script in `public/` | microapp/CLAUDE.md:136-137, microapp/ui/index.html:11 |
| App opened in the wrong theme: another app's localStorage key | prefix every key with the app's name | cameravms/CHANGELOG.md:17, cameravms/src/settings.ts:14 |
| Client blocked for minutes after repeating one URL | changing query; slow, growing retries; SSE instead of polling | microapp/ui/src/main.js:12-14, cameravms/CLAUDE.md:168-171 |
| `EventSource` retried at once after an error and got the client blocked | close it and open a new one after 3 to 5 s | video_acap/ui/src/main.js:287-291 |
| A scripted `click()` passed while a real click failed | CDP `Input.dispatchMouseEvent`; menus close on outside pointerdown or Escape, not on pointerleave | cameravms/CLAUDE.md:157-159 |
| A component jumped to a wrong place: its root class matched a scoped rule of the parent | specific root class names | cameravms/CLAUDE.md:154-156 |
| The next clip never started after a gap: `v-if` had removed the `video` element | keep the element mounted; autoplay muted; play again on `onSourceOpen` | cameravms/CLAUDE.md:160-162, cameravms/src/video.ts:35-38 |
| A new source in the same `video` flashed black | two stacked elements, swap on the first picture | cameravms/CLAUDE.md:163-165 |
| Monaco hover was cut: its height is fixed before the "View Problem" row is added | `height: auto` on the hover in `style.css` | microapp/CLAUDE.md:142-143 |
| Live check failed in headless Edge: the page was reported hidden | run once more; backgrounding flags | microapp/CLAUDE.md:161-162 |
| A test after a deploy ran the old page | hash-only navigation does not reload: reload explicitly | cameravms/CLAUDE.md:178 |
| A run kept going after the dev browser was closed | the Vite proxy keeps the stream open: press Stop | microapp/CLAUDE.md:212-213 |
| An overlay drawn for the default stream was cut off in a smaller live view | the live view asks for the default resolution | microapp/CLAUDE.md:157-159 |
| PTZ got the client blocked | one move and one stop per hold | cameravms/src/components/PtzControls.vue:11-13 |
| Error toast for a camera that has PTZ switched off | treat "PTZ disabled" as "no PTZ" | cameravms/CLAUDE.md:175-176 |

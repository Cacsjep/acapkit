# acapkit

One repository that holds everything a camera app (ACAP) is built from: the design, a library of web
components, the Rust crates behind them, the build and deploy tools, and a template for a new app.

It exists because `microapp`, `video_acap`, `interstream` and NAVE each carry their own copy of the
same parts. The inventory behind this spec (December 2026) found the same stylesheet five times, the
live view four times, `deploy.ps1` four times, the reader of `camera.env` ten times, and seven Rust
files that differ by one line between projects.

Status of this document: draft 1. Sections marked **Open** need the owner's decision.

## 1. Goals

1. A new app picks parts instead of copying the last project.
2. A component is a matched pair where that makes sense: a web component in the UI and a Rust crate
   that serves it, with one documented HTTP contract between them.
3. Agent first: an AI agent can build a correct app from the kit's machine-readable descriptions
   alone, without reading the kit's source.
4. A clear step up in quality: every component is usable out of the box, fully controllable from
   other code, keyboard-correct, and shows every state (loading, empty, error, not allowed).

Not goals: a general web framework, support for other camera vendors, parts that belong to one
product (NAVE's archive timeline, microapp's code editor, benchmark charts).

## 2. Rules

These hold for everything in the repository. A check in the build enforces each one that can be checked.

| Rule | What it means | Check |
| --- | --- | --- |
| Offline | No CDN, no remote font, script, icon or image. System fonts, inline SVG icons. Apps take the kit from a local checkout. | Built files are scanned for outside addresses. |
| No caching | The HTTP crate answers everything with `Cache-Control: no-store` unless a route opts in. No service worker. Browser storage holds view preferences only. | A test reads the header on every route of the example apps. |
| No inline scripts | The camera's content security policy is `script-src 'self'`. Styles of shadow roots use constructable stylesheets. | Built HTML is scanned. |
| No linked camera library | Every Axis library is opened at run time. A missing library switches one feature off and `api/info` says why. | `readelf` on the binary allows libc, libm, libdl, libpthread, librt, libgcc_s only. |
| No third-party ACAP wrappers | Bindings are written by hand from the SDK headers; each file names the header and SDK version. | Review. |
| Few dependencies | No async runtime, no HTTP, error or log crate. No UI framework and no helper library such as Lit. One exception: `ed25519-dalek` in `acapkit-license`, because a signature check is not written by hand (owner, 2026-12-12). | Dependency lists are compared with an allow list. |
| Every state is shown | Each component has fake data for every state, and the gallery shows them. Screenshots come from fake data only. | The gallery check opens every state. |
| Documented or it does not build | A component or public Rust item without a complete description fails the build. | The generator of section 8. |
| Wording | Plain sentences. No em dashes anywhere: UI texts, docs, comments. Errors are sentences a user can read. | A scan. |
| Camera facts | See section 9. | Encoded in the tools and crates. |

## 3. Repository layout

```
acapkit/
  SPEC.md  CLAUDE.md  AGENTS.md  README.md
  ui/
    design/        tokens.css, base.css, layout.css: the design, CSS only
    elements/      small controls, no shadow root
    components/    camera components, shadow root
    core/          fetch, events stream, levels, icons, formatters
    fake/          fake data for every component and state
    kit.js         one import that registers everything
  crates/          Rust, one crate per concern (section 6)
  tools/           acap.mjs: build, deploy, logs, new, gallery, check
  template/        a new app
  examples/        one small app per component; also the test on a real camera
  gallery/         the page that shows everything; published to GitHub Pages
  docs/            generated: components.json, routes.json, llms.txt, SKILL.md
```

## 4. Design

The design is NAVE's "inverted border" style: a page in the background colour, rounded surfaces on
it, and notches, which are pieces of the page colour cut into a surface's edge that hold pills.

The same cut is made again inside a pane, smaller. A row is a strip of its own (`.row` in a
`.group`, 4 px apart). What can be changed lies in a pocket: the pane's colour cut into the
strip's end, rounded by half the strip's height, with the control 5 px inside it. A value that
is only read is plain text on the strip. A strip that is pressed as a whole carries a disc in a
cut at its start (what it is) and one at its end (where it leads). A control never floats on a
surface: that rule is what makes pages of different apps look like one thing. Elements follow
it by themselves: a kit control as the last child of a row is its own pocket, and `ak-table`
draws every row as a strip with its discs.

### 4.1 Tokens

One file, `ui/design/tokens.css`. It is the union of the five copies with the disagreements settled:

- Palette, `--gap` 12px, `--inset` 5px, `--r` 14px and the font stack: as they are everywhere today.
- `--green` `#5ed88a`, `--blue` `#64d2ff`, `--red`, `--orange`, `--mono`: from the camera apps.
- New names for values that are typed as literals today: `--danger` (`#c4001a`), `--fill-hover`
  (`#ffd75c`), `--pr` (22px, the radius of a pane).
- Dark is the default. Light is `data-theme="light"` on the root. The first visit follows the
  system setting. The pre-paint script is a file, never inline.

### 4.2 Layout

Today there are two models: notches on the screen's corners (NAVE, Ax Library) and notches on each
pane (the camera apps). The kit has one primitive that covers both: a notch attaches to the corner
of any element marked as a surface holder, whether that is the whole screen or one pane.

- `.screen`: the page, padded by `--gap`, holds panes.
- `.pane`: a region; `.surface` inside it is the rounded panel.
- `.notch` with a corner (`tl`, `tr`, `bl`, `br`, `tc`, `bc`) and a size (default, `sm`, `xs`).
- `.group`, `.row`, `.grow`, `.title`, `.sub`, `.val`: strips. `.pocket` (and `.pocket.fill`),
  `.cut.start`, `.cut.end` with `.go` (and `.go.picked`): the cuts in a strip. `.cap`, `.caprow`
  with `.round`: the caption over a group and its round button.
- `.work`, `.side`, `.scroll`: the common arrangement of a main area and a side column.

Class names keep the words the projects already use. All rules sit in the cascade layer `acapkit`,
so an app's own stylesheet always wins without `!important`. Names that mean different things in
different projects today (`.split`, `.tile`, `.bar`, `.menu`, `.side`, `.head`) get one meaning.

### 4.3 Density

Like Vuetify's `density`, but as an attribute that works on any element and is inherited:
`density="default"`, `"comfortable"`, `"compact"`. It sets five values that every element and
component takes its sizes from. No component has its own density code, and no size of a control is
a typed number.

| | `--ctl` | `--ctl-s` | `--ctl-xs` | `--row` | `--ctl-pad` |
| --- | --- | --- | --- | --- | --- |
| default | 44 | 36 | 28 | 48 | 20 |
| comfortable | 40 | 32 | 26 | 42 | 18 |
| compact | 32 | 28 | 24 | 34 | 14 |

`--ctl` is a button or a search field, `--ctl-s` a control inside a row or a small button,
`--ctl-xs` a badge or a tiny button, `--row` a row of a list. Radii follow as half the height.
Because custom properties are inherited into shadow roots, `density` on the page, on a pane or on
one component all work. The default is for fingers; compact is for a side column or a table with
much in it.

### 4.4 Motion

Motion is part of the design, not decoration added later. Rules:

- Every change a user causes is animated: something appears, leaves, moves, or gives way to a press.
  An animation says where a thing comes from or where it went (a step of a dialog comes in from
  the side it lies on, and leaves to that side).
- Three durations and three curves, as tokens: `--t1` 120 ms (press, hover), `--t2` 200 ms
  (a thing appears), `--t3` 320 ms (a whole view); `--ease`, `--ease-out`, `--ease-spring`.
  Nothing a user waits for is longer than `--t3`.
- Only transform and opacity are animated, so nothing is laid out again while it moves and the
  live picture never stutters because of a menu.
- An animation never blocks: a click during it works, and a new one starts from where the old is.
- A user who asked the system for less motion gets none (the tokens become zero);
  `motion="off"` on an element does the same for a part of a page.
- Ready-made: `.in`, `.pop`, `.stagger`; dialogs and menus open and close animated by themselves;
  views change with the browser's view transitions where it has them.
- Each component shows its motion in the gallery, and the browser check looks that it is there.

To come with the elements: a number that counts to its new value, a list whose rows move to their
new place, a value that flashes when it changed, the skeleton while data is read.

## 5. UI library

Web components, written by hand, no build step required to use them.

- **Elements** are small controls. They have no shadow root and are styled by the design
  stylesheet, so an app adjusts them with normal CSS.
- **Components** are larger and camera-specific. They have a shadow root so an app's styles cannot
  break their inside; they are themed through the tokens and named parts.
- Tag prefix: `ak-`.

The contract every one follows:

- Attributes configure it. Properties and methods let other code drive it. DOM events report what
  happened; every event is listed in its description.
- Works with defaults. Every built-in control can be switched off.
- Slots let an app add its own parts.
- Full keyboard use and the right ARIA roles. Tooltips appear on focus as well as on hover.
- Loading, empty, error and "not allowed" are designed states, never a blank area.
- A destructive action never happens on one click: press twice, or a confirm dialog.

### 5.1 Elements

*Built, December 2026 (`ui/elements/`, styled by `ui/design/elements.css`, all shown in the gallery
with every state and checked by `uicheck` with real mouse and key events):* `ak-switch`, `ak-check`,
`ak-radio`, `ak-seg`, `ak-tabs`, `ak-field` (text, password, search, several lines), `ak-number`,
`ak-slider`, `ak-select`, `ak-menu`, `ak-dialog`, `ak-icon`, `ak-spinner`, `ak-progress`,
`ak-empty`, `ak-banner`, `ak-theme`, and the helpers `toast()`, `confirmDialog()`, `data-tip`,
`data-confirm`. A button stays a real `<button class="pill">`: there is no `ak-button`.
*Built in December 2026:* `ak-color`, `ak-date`, `ak-meter`, `ak-tiles`, `ak-table`, `ak-split`
(`ui/elements/pick.js` and `show.js`), and `ak-chart` (`ui/elements/chart.js`: bars and lines on a canvas, stacked or not, legend with totals, tooltip, average, peak, zoom slider, a second span to compare, PNG; no library). `ak-drop` and `ak-upload` are not needed as tags: `ak-files`
takes dropped files and sends them.

Choices are written the same way everywhere: `<option value="...">` children, or the `options`
property. Every control reports with a `change` event whose detail is the new value.

| Element | Source to build from | State today |
| --- | --- | --- |
| `ak-button` (pill: icon, primary, danger, armed, small, tiny, toggle) | microapp, NAVE | five class names for one idea |
| `ak-seg` segmented control | Ax Library semantics, NAVE look | no arrow keys in NAVE |
| `ak-field` text, password with reveal, search, number with unit | NAVE `Field.vue` | three shapes |
| `ak-number` stepper | none | missing |
| `ak-select` | Ax Library, NAVE `SelectBox.vue` | two keyboard models |
| `ak-menu` | NAVE | no arrow keys |
| `ak-switch`, `ak-check`, `ak-radio` | microapp switch | checkbox and radio group missing |
| `ak-slider` | none | missing |
| `ak-color` | microapp | one copy |
| `ak-tabs` | NAVE `AddDevice.vue` | one copy |
| `ak-tip` tooltip (`data-tip`) | NAVE `tooltip.ts` | not reachable by keyboard in two apps |
| `ak-toast` queue, `ak-banner` | NAVE | all different |
| `ak-dialog`, `ak-confirm`, `data-confirm` press-twice | NAVE, Ax Library | no confirm dialog anywhere |
| `ak-empty`, `ak-spinner`, `ak-progress`, `ak-meter` | video_acap | no ARIA values |
| `ak-group`, `ak-row` settings rows with pocket | NAVE | two row heights |
| `ak-table` | NAVE | columns hard-coded |
| `ak-tiles` figures | video_acap | one copy |
| `ak-split` resize bar | video_acap player | pointer-only in microapp |
| `ak-drop`, `ak-upload` in pieces | video_acap player | one copy |
| `ak-date` date and time | NAVE | one copy |
| `ak-icon` | NAVE `Icon.vue` | paths pasted into every file |
| `ak-theme` switch | microapp | four storage keys |

### 5.2 Camera components

*Built, December 2026:* `ak-event-picker`, `ak-event-log`, `ak-live`, `ak-draw`, `ak-params`, `ak-log`, `ak-files`, `ak-status`, `ak-ptz`. Each
is in the gallery with every state and fake data, described in `docs/components.json`, and checked
by `uicheck`; `ak-event-picker`, `ak-event-log`, `ak-live`, `ak-params`, `ak-log`, `ak-files` and `ak-status` are also checked on the
dev camera by `camcheck`. `ak-params` has the kinds text, number, flag and choice; colour and time wait for `ak-color` and `ak-date`. It keeps its values in the app's own file, or, with `acapkit_param::form`, in camera parameters: the app's own or any of the device, also read-only ones and secrets. `ak-files` works on a folder of the app's data folder; the SD card and network shares wait for `acapkit-storage`. `ak-source` is not needed as a tag: `ak-live` asks the camera for its sizes and codecs itself. *Still to build:*
`acapkit-param` wraps the whole parameter library and was used on the dev camera (parameters from the manifest, one added at run time, device parameters read, a change through `param.cgi` heard by the app). The library keeps most device parameters from an app; `Params::through` reads and sets those through `param.cgi`, which was used on the camera too. `ak-schedule` was dropped: no app needs it. `ak-ptz` speaks to the camera's own address from the page and needs no crate; the dev camera is a fixed one, so on a camera only its state "no PTZ" was seen, and moving was checked against fake answers. `acapkit-storage` (SD card and network
share) is built and was used with a real card in the dev camera; the network share was not tried. The overlay crates
`acapkit-vdo` (streams and sizes), `acapkit-cairo` (drawing) and `acapkit-axo` (overlays, and layers
that follow the streams) are built and were seen in the video of the dev camera; drawing with the
GPU and reading frames from VDO are not.

Each row is a pair: the tag, the crate that serves it, and the lowest user level that may use it.

| Component | What it does | Crate | Level |
| --- | --- | --- | --- |
| `ak-live` | Live picture with controls and hooks (5.3) | `acapkit-vdo` for the source list; the camera for the stream | viewer |
| `ak-draw` | Shapes over a picture: point, line with direction, rectangle (free or aspect-locked), polygon. Draw new, move, resize, add and remove corners, undo, keyboard. Read-only mode for showing results. Coordinates are fractions of the picture. | none | viewer |
| `ak-event-picker` | Choose one of the camera's events and, optionally, values of its keys (5.4) | `acapkit-event`, `acapkit-vapix` | operator |
| `ak-event-log` | Events as they happen, with filter | `acapkit-event` | operator |
| `ak-source` | Choose sensor, view area, stream profile, resolution, codec | `acapkit-vdo` | viewer |
| `ak-params` | A form from a schema: text, number, flag, choice, colour, time, line, area. Saves by itself. | `acapkit-param`, `acapkit-data` | admin |
| `ak-log` | Lines with time and level, follows the end, search; the app's own log or the camera's system log | `acapkit-vapix` | admin |
| `ak-files` | Browse, upload in pieces, rename, delete; app data or SD card | `acapkit-storage` | admin |
| `ak-ptz` | Hold to move, zoom, home, presets. Alone or over the picture of `ak-live` | none: the camera's own address | operator |
| `ak-status` | Device, firmware, app version, what is missing and why (from `api/info`) | `acapkit-http` | viewer |

Later, when a second app needs them: I/O ports, privacy masks, overlay text and image editor.

### 5.3 Live view

*Built, December 2026: `ui/components/live.js` with `live/rtsp.js`, `live/frames.js` and
`live/worker.js`. Paths 1 and 3 below are built and play on the dev camera; path 2 (Media Source
Extensions) is not built. Of the controls, picture in picture and sound are not built. The source
list takes the sizes and codecs the app gives it; reading them from the camera waits for
`acapkit-vdo` and `ak-source`.*

What exists: all four copies use RTSP over WebSocket with H.264 through Media Source Extensions,
by way of a third-party library. None has a fallback, and reconnect is written four times.

**Ways to show the picture**, best first. The component picks one, says which, and an app can force one.

1. A worker receives the stream, decodes with WebCodecs and draws to an offscreen canvas. Lowest
   delay, exact figures, nothing on the page's main thread. Needs a secure page (HTTPS).
2. Media Source Extensions with a `video` element. Works on plain HTTP. H.264 everywhere; H.265 and
   AV1 where the browser and the hardware can.
3. MJPEG. Works everywhere.

The codec menu offers only what both the camera and the browser can do. *To confirm in milestone 4
on real browsers: which codecs each path decodes, and that path 1 is unavailable on plain HTTP.*

**Built-in controls**, each switchable off: play and pause, statistics, source (sensor, view area,
profile), codec, resolution, full screen, picture in picture, snapshot, digital zoom, sound.

**Statistics**: path in use, codec, resolution, frames per second, bitrate, delay, decode time,
queue length, dropped frames, reconnects.

**For other code**:

- Methods: `play()`, `stop()`, `setSource({ channel, area, profile, codec, resolution })`,
  `fullscreen()`, `snapshot()`, `zoom()`.
- Events: `statechange`, `sourcechange`, `stats`, `frame`, `error`.
- Properties: `state`, `source`, `stats`, `size` (the picture's size and where it sits in the element).
- Slots: `controls` for an app's own buttons, `overlay` for a layer over the picture. `ak-draw`
  placed in `overlay` shares the picture's coordinates, also when the picture is letterboxed or zoomed.

**Behaviour**: reconnect with growing waits (1, 2, 5, 10, 30 s), stop when the tab is hidden,
seamless switch of source with two elements (NAVE's technique), clear states for no signal, not
allowed and codec not supported.

### 5.4 Event picker (first component)

NAVE has the only one: a Vue dialog with search and groups. The kit's version is the same idea as a
web component, plus the keys of an event.

- Closed, it is a field showing the chosen event. Open, it is a dialog: search by any word of the
  name, group or topic; events listed by group; arrow keys, Enter, Escape; focus stays inside.
- Opening reads the camera's events again, because an app started since the last read brings its
  own. Until the answer is there, the earlier list is shown.
- Events the camera marks as application data (8 of 54 on the dev camera, for example relays and
  outputs) are listed like every other event, without a special mark (owner's decision, December
  2026). The list still reports the flag as `application` for code that wants it.
- Ready-made kinds: `events.stateful(name, nice).declare()` gives an event that is on or off
  (`set(true)`), with the state key `active`; `events.stateless(name, nice).declare()` one that
  just happens (`fire()`). Source and data keys are added on the way to `declare()`.
- Sending an event (`acapkit-event`): the app gives the key and value set for each send, and the
  kit sends exactly that set. Whether a send carries all keys or only some depends on the event
  and is the app's choice per call (owner's decision, December 2026).
- Each event shows whether it has a state or only happens. An event has a state when one of its
  data keys is declared as the state: the camera marks it `isPropertyState="true"`. It is normally
  a boolean named `active`, sometimes a text or a number. Measured on the dev camera in December
  2026: all 35 events marked `aev:isProperty` have exactly one such key (29 boolean, 4 text, 1
  number, 1 relay state), and no other event has one.
- Optional second step: choose values for the event's keys (for example which input port).
- Insight: an info button beside the field, on each row of the list, and Shift+Enter. It shows
  everything the camera says about one event: the topic with its namespaces, whether it has a
  state, every key with its type (coloured by kind), whether the key is source or data, the
  possible values with the chosen ones marked, and the filter as JSON to copy. Later it also
  shows the event live as it happens, once `acapkit-event` can subscribe.
- Value: `{ topic, filter }`, where `filter` is ready for `acapkit-event`'s `subscribe`.
- Attributes: `value`, `src` (default `api/op/events`), `keys` (ask for key values),
  `only` (state, pulse), `placeholder`, `label`, `disabled`.
- Events: `change`, `open`, `close`, `loaded`, `error`.
- Methods: `open()`, `close()`, `reload()`, `inspect(topic)`.

Contract with the backend:

```
GET api/op/events
200 { "events": [ { "topic": "tns1:Device/tnsaxis:IO/VirtualInput",
                    "name": "Virtual input", "group": "Device", "state": true,
                    "keys": [ { "name": "port", "type": "int", "values": ["1","2"], "source": true },
                              { "name": "active", "type": "boolean", "values": [], "source": false } ],
                    "filter": { "tns1:topic0": "Device", "tnsaxis:topic1": "IO",
                                "tnsaxis:topic2": "VirtualInput", "port": null, "active": null } } ] }
```

The Rust side reads the list with the camera's `GetEventInstances` request, as microapp does in
script today, and adds what that code leaves out: which keys are source and which are data.

## 6. Rust crates

Based on the best existing copy of each. "Lift" means the code moves almost unchanged.

| Crate | Does | From | Work |
| --- | --- | --- | --- |
| `acapkit-dl` | Open a library and its symbols at run time; optional symbols | video_acap `dl.rs` | lift |
| `acapkit-glib` | The one GLib loop, errors, strings, jobs posted to the loop | interstream `glib.rs`, microapp `storage.rs` | lift |
| `acapkit-http` | Local server, routes with levels (section 7), answers, server-sent events, origin check, no-store | video_acap `http.rs` | lift, add routes |
| `acapkit-assets` | The built UI inside the binary | `build.rs`, `assets.rs` | lift |
| `acapkit-json` | Writer and a small reader | video_acap `json.rs`, microapp `kv.rs` | lift |
| `acapkit-sys` | Memory, disk space, signals and clean shutdown, log lines | `sys.rs`, interstream `main.rs` | lift, generalise shutdown |
| `acapkit-data` | Files in the app's data folder, written beside and renamed; settings with kinds, limits and defaults, kept in a file and served to `ak-params`. *Built.* | five copies | new, small |
| `acapkit-param` | Camera parameters of the app | microapp `param.rs` | lift |
| `acapkit-vapix` | Calls to the camera's own API from inside the app, with the service account from D-Bus | microapp `vapix.rs` | detach from the run state |
| `acapkit-event` | Declare, send, subscribe, list | microapp `event.rs`, interstream `events.rs` | join the two |
| `acapkit-vdo` | Channels, resolutions, streams; frames as a second level | `vdo.rs`, microapp `vdo.rs` | level 1 lift, level 2 detach |
| `acapkit-axo` | Overlays on the video | interstream `axo.rs` | lift, settings as a struct |
| `acapkit-cairo` | Surfaces and drawing for overlays | interstream, microapp | join the symbol lists |
| `acapkit-storage` | SD card and network share | microapp `storage.rs`, video_acap `card.rs` | redesign |
| `acapkit-param` | Camera parameters: get, set, add, remove, list, hear changes; as a form for `ak-params` | microapp `param.rs` (get and set only) | new, the whole library |
| `acapkit-license` | A license key of the app's vendor, checked on the device: Ed25519 signature, app, serial number, end of a demo; kept in the data folder, served to `ak-license`; licensing off for development builds. *Built*, not tried on a device | Composing of the owner's apps (Scene Telemetry, GenICam Bridge), OADM's offline PRO keys | new |
| `acapkit-datahub` | Device Data Hub: topics, definitions, instances, writers, subscribers, productions; a stand-in for a PC. *Built*, used on the dev camera with `examples/hub` | microapp `datahub.rs` (publish and subscribe only) | new, the whole library |

Decisions taken here (say so if one is wrong):

1. **Errors**: one type, `Error { code, message }`, where `message` is a sentence for the page.
2. **JSON**: the kit uses its own small writer and reader, no serde. An app may use serde itself.
3. **Stand-ins**: every crate's `open(dev)` returns a stand-in on a PC, so each example and the
   gallery run without a camera and show every state.
4. **Stopping**: a wait takes `&dyn Fn() -> bool` to ask whether to give up, never an app's state type.
5. **SDK**: bindings name the SDK version they were written from. Symbols newer than AXIS OS 12.0
   are optional, so an app decides its own minimum.
6. **Overlays**: one overlay per stream by stream id. `axo_match_camera` is not used.
7. **Architecture**: aarch64 and armv7hf are built (`"arch"` in `acap.json`, `build --arch`). Nothing may assume 64 bit.
8. **Logging**: one function that writes a line with a level; the system log shows it.

## 7. User levels and routes

The camera's proxy checks who the user is; the app never sees a password. NAVE already uses this
scheme and the kit follows it.

- A route is registered with the lowest level allowed: `viewer`, `operator` or `admin`.
- The app is reached through one proxy path per level, all pointing at the same local port:
  `ui`, `api/view`, `api/op`, `api/admin`, and `ws/op` style paths for sockets.
- The path a request came through is the level the camera has verified. A route refuses a request
  that came through a lower path.
- `manifest.json` is written from the route table by the build. Code and manifest cannot drift.
- `GET api/view/whoami` tells the UI the user's level. Components hide or disable what the user may
  not do. That is for usability; the server check is what protects.
- Every app has `GET api/view/info`: version, and what is missing with the reason.
- Conventions kept from the existing apps: errors are a status and `{"error": "<sentence>"}`,
  keys are camelCase, small values travel in the query, the resource is in the path, every request
  that changes something passes the origin check.

Confirmed on the dev camera in December 2026 with an administrator, an operator and a viewer
account (`node tools/acap.mjs testusers` makes the two test accounts, `levels` asks every level's
path as every account): each account reaches its own levels and gets 401 on a higher one. The proxy
hands the app `X-Remote-User` and `X-Remote-User-Group`, and also the browser's `Authorization`
header, which an app must never log or store. A page reads its own level from
`/axis-cgi/usergroup.cgi`.

*Still to confirm: that the local port cannot be reached around the proxy by a lower level.*

## 8. Agent-first documentation

One source, several outputs. The source is the description at the top of each element file and
the doc comments of each public Rust item and route.

| Output | For | Holds |
| --- | --- | --- |
| `docs/components.json` | agents | per tag: purpose, attributes, properties, methods, events, slots, parts, states, level, crate, routes, a minimal example |
| `docs/routes.json` | agents | per crate: every route, level, request and answer |
| `docs/llms.txt`, `docs/SKILL.md` | agents | how to build an app with the kit, start to finish |
| `CLAUDE.md`, `AGENTS.md` | agents working in this repo | layout, rules, recipes, things that already cost time |
| Gallery | people | every element and component, every state, live, with the code to copy |
| rustdoc | people | the crates |

The gallery is a static folder with no build framework. It runs from `node tools/acap.mjs gallery`
without a connection, and the same folder is published to GitHub Pages. Its pages are also the
fixtures of the browser check.

## 9. Tools, template, and camera facts

One command replaces the copied scripts: `node tools/acap.mjs <build|deploy|logs|new|gallery|check>`.
Each app has one `acap.json` with what differs between apps today: name, friendly name, port,
SDK version, Rust version, pages, extra build steps. The version of an app is written in one place.

Apps use the kit as a git submodule pinned to a tag. That gives the crates (path dependencies), the
UI (a folder) and the tools from one checkout, works without a registry, and travels into the build
container with the sources.

A new project is one command, `node tools/acap.mjs new <folder> --name <app>`, and then has what
the owner's projects have by hand today:

- the app with routes for three user levels, its page, and tests;
- `CLAUDE.md` and `AGENTS.md` that tell an agent to use the kit and where its docs are;
- `.github/workflows/build.yml`: tests, build image, cross-build and package on every push and pull
  request; on a tag `v<version>` a release that holds the package (the tag must be the version);
- `.github/workflows/pages.yml`: the app's website on GitHub Pages, written by `acap site` from the
  app itself (name, sentence, version, download of the latest release, how to install, and what
  each user level can do, read from the route table), with pictures from `site/`.

The kit has the same two workflows for itself: checks and the example app, and a website with the
gallery, the docs for agents, the reference and rustdoc.

Facts about the camera that the kit encodes once:

- No inline scripts.
- A proxy target must not have a sub-path; the camera forwards the full path.
- AXIS OS blocks a client for minutes after about five requests to the same address in 30 seconds.
  The fetch helper adds a changing query to repeated reads.
- An interrupted upload removes the app. Deploy waits for the camera's answer.
- `resources` is a top-level key of the manifest.
- Cargo's library path breaks the SDK environment, hence the linker wrapper in the build image.
- Only one build may use a camera at a time: `acap lock`.

## 10. Milestones

| | Delivers | Proof |
| --- | --- | --- |
| 0 | This spec, repository, agent instructions | read by the owner |
| 1 | Design stylesheet, first elements, gallery, `ak-event-picker` with fake data | browser check of every state |
| 2 | Base crates (dl, glib, http, assets, json, sys), tools, template, an example app with levels | runs on a camera as admin, operator, viewer. *Done, December 2026: `examples/events`, checked with all three accounts.* |
| 3 | `acapkit-vapix`, `acapkit-event`; the event picker against a real camera | picked event fires in the example app. *Done, December 2026 on the dev camera: the list is real (54 events), the example declares a stateful and a stateless event, sends them, and the picker's insight shows them live in a browser.* |
| 4 | `ak-live` with all three paths, `ak-source`, `acapkit-vdo` | measured delay and figures on a camera |
| 5 | `ak-draw`, `acapkit-axo`, `acapkit-cairo` | drawn shape appears in the stream |
| 6 | Remaining elements and components | gallery complete |
| 7 | Move interstream, then video_acap, then microapp onto the kit; NAVE takes the design | each app's own tests pass |

## 11. Open

1. **Licence.** microapp and video_acap are MIT, NAVE is AGPL-3.0-only. A kit that all of them use
   should be MIT or Apache-2.0. Recommendation: MIT.
2. **Public or private.** Decided in December 2026: public, at `github.com/Cacsjep/acapkit`, with
   the website on GitHub Pages (`cacsjep.github.io/acapkit`).
3. **Tag prefix** `ak-`. Earlier examples in conversation used `ax-`; `ak-` avoids suggesting an
   Axis product.
4. **Camera for testing**: which device and whether the kit may install example apps on it.
5. **interstream is not under version control.** It should be before milestone 7.

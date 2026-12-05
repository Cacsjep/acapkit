# Guide

From nothing to an app that runs on your camera. Each step says what to type and what it does.

## What you need

- **Node 20 or newer.** The kit's one tool, `tools/acap.mjs`, runs on it. It needs no packages.
- **Git.** A project holds the kit as a submodule.
- **Docker**, for building the package. The build runs in a container with the camera's SDK, so nothing else has to be installed for it. Looking at the gallery and writing pages needs no Docker.
- **Rust**, if you want to run the app's tests on your own machine. The build in the container does not need it.
- **A camera** with AXIS OS 12 or newer and a 64-bit ARM processor (aarch64), and an administrator account on it. In the camera's web interface, under Apps, "Allow unsigned apps" must be on.

## Look around first

```
git clone https://github.com/Cacsjep/acapkit
cd acapkit
node tools/acap.mjs gallery
```

This opens the gallery on `http://localhost:5180`: every element and component in every state, with made-up data, so no camera is needed. It is the same gallery as on this site under [UI](../gallery/).

## Make your app

```
node tools/acap.mjs new ../myapp --name myapp --friendly "My App" --about "What it does, in a sentence."
```

`--name` is the app's name on the camera: small letters, digits and `_`. The new folder is a Git repository with the kit inside it as a submodule, and it is a complete app:

| In the folder | What it is |
| --- | --- |
| `src/main.rs` | The app: its routes and what they answer. |
| `page/` | The pages: `index.html`, `app.js`, `app.css`. |
| `acap.json` | The app's name, vendor and the lowest AXIS OS. The manifest is written from this and from the routes. |
| `Cargo.toml`, `build.rs` | The Rust package. `build.rs` puts the pages into the binary. |
| `acapkit/` | The kit, as a submodule: crates, components and tools from one checkout. |
| `.github/workflows/` | Builds the package on every push, makes a release from a tag, publishes a website. |
| `AGENTS.md`, `CLAUDE.md` | Instructions for AI agents that work in the project. |

## The app: routes and user levels

An app is a list of routes. Each has the lowest user level that may call it:

```rust
let app = App::new("myapp", env!("CARGO_PKG_VERSION"), 2740)
    .pages(Level::Viewer, PAGES)
    .get(Level::Viewer, "state", "Says how things stand.", |_, _| document("{\"running\":true}"))
    .post(Level::Operator, "start", "Starts a recording.", |request, _| {
        // ...
        ok()
    });
app.run()
```

- A route at `Level::Viewer` is reached at `api/view/state`, at `Level::Operator` at `api/op/...`, at `Level::Admin` at `api/admin/...`.
- **The camera checks the user, not the app.** The build reads the route table and writes one proxy entry per level into the manifest. A viewer who asks `api/op/start` is turned away by the camera's web server before the request reaches your code.
- The sentence in the middle is the route's description. It ends up in the app's website and in what agents read.
- `error(status, "A sentence for the user")` answers a failure. The page shows that sentence.

Run the tests on your machine with `cargo test`. `app.handle(Request::new("GET", ...))` calls a route without a server, as the tests in the template do.

## The page

The page is plain HTML. It loads the design's stylesheet and the components, and that is all the setup there is:

```html
<link rel="stylesheet" href="kit/design/kit.css">
<script type="module" src="app.js"></script>

<div class="cap">Settings</div>
<ak-params src="../api/admin/settings"></ak-params>
<div class="cap">App</div>
<ak-status src="../api/view/info"></ak-status>
```

```js
import { get, send } from './kit/kit.js';

const state = await get('../api/view/state');
await send('POST', '../api/op/start');
```

- `get` and `send` never use a cached answer, and a failure is an `Error` whose message is a sentence for the user.
- **The camera forbids inline scripts, inline event attributes and inline styles.** Scripts go into files, styles into stylesheets. `node acapkit/tools/acap.mjs check` finds what would break.
- A component reads its data from the address in `src`. In the gallery those addresses are fakes; `setFake()` from `kit.js` lets your own page run with made-up answers too, so that you can build every state without a camera.

## Settings in a few lines

Say what the user can set, and the form builds itself:

```rust
fn fields() -> Vec<Field> {
    vec![
        Field::text("note", "Note").max(60),
        Field::number("fps", "Frames per second", 1.0, 30.0).default(15.0).unit("fps"),
        Field::flag("sound", "Record sound"),
        Field::choice("quality", "Quality", &[("low", "Low"), ("mid", "Balanced"), ("high", "High")]),
    ]
}
```

`Settings::open(fields(), &folder, "settings.json")` keeps them in the app's data folder, which stays when the app is updated. `acapkit_data::routes(app, Level::Viewer, Level::Admin, settings)` adds the two routes, and `<ak-params src="../api/admin/settings">` is the form. In the app, `settings.number("fps")` reads a value and `settings.on_change(..)` hears a change.

## Build and install

```
node acapkit/tools/acap.mjs build .
```

The first run builds the container image, which takes a while. After that it runs the tests, compiles for the camera, checks that the binary is linked against nothing a camera might not have, and writes the package to `build/*.eap`.

To install it, put the camera's address and an administrator account into a file `camera.env` in the project:

```
ip=<the camera's address>
username=<an administrator>
password=<its password>
```

**Never commit this file.** The template's `.gitignore` already leaves it out.

```
node acapkit/tools/acap.mjs deploy . --env camera.env      install and start
node acapkit/tools/acap.mjs logs . --env camera.env        the app's lines in the camera's log
node acapkit/tools/acap.mjs camcheck . --env camera.env    open the page on the camera in a headless browser
node acapkit/tools/acap.mjs levels . --env camera.env      which level reaches which path
```

The app's page is then in the camera's web interface under Apps, and at `https://<camera>/local/myapp/ui/`.

## Adding what your app needs

| You want | On the page | In the app |
| --- | --- | --- |
| Live video | `<ak-live>` | nothing: the browser gets the stream from the camera |
| Zones, lines and points drawn on the picture | `<ak-draw>` over `<ak-live>` | keep the shapes with `acapkit-data` |
| React to the camera's events, or let the user pick one | `<ak-event-picker>`, `<ak-event-log>` | `acapkit-event` |
| Call the camera's own API from the app | | `acapkit-vapix` |
| Camera parameters: the app's own, or any of the device | `<ak-params src="../api/admin/camera">` | `acapkit-param` (`Params`, `form`) |
| Files the user brings | `<ak-files>` | `acapkit-data` (`Files`) |
| The same on the SD card | `<ak-files src="../api/admin/card">` | `acapkit-storage`, `Files::following` |
| Text and shapes in the video | | `acapkit-axo` (`Layers`) |
| The app's log on a page | `<ak-log>` | nothing |
| What the device has and lacks | `<ak-status>` | `App::info(missing)` |

The [gallery](../gallery/) shows each tag with its attributes, methods and events, and the [crates](../crates/) page links each crate's API. The example app in the kit, `examples/events`, uses all of the above together.

## Releasing

The template brings two GitHub workflows:

- **build** runs on every push: tests, the build in the container, and the package as an artifact. Push a tag `v1.2.0` that equals the version in `Cargo.toml` and it also makes a release that holds the `.eap` file.
- **pages** publishes a small website for the app: what it is, how to install it, and what each user level can do, read from the app's own route table. Pictures you put into `site/` are shown on it.

## Working with an AI agent

The kit is written to be used by agents as well as by people.

- A project from the template has `AGENTS.md` and `CLAUDE.md`: how the project is laid out, how to add a route or a page, and what must never be done.
- [`docs/llms.txt`](../docs/llms.txt) is the short description of the whole kit, and [`docs/components.json`](../docs/components.json) holds the exact attributes, properties, methods, events and routes of every tag. Both are generated from the source, so they are never out of date.
- The [reference](../reference/) records what is known about the platform, each fact with its source. Its [pitfalls](../reference/pitfalls.html) page is the shortest way to avoid the known traps.

## Rules of the platform worth knowing

- **Nothing from outside.** A camera is often on a network without internet. The kit loads no fonts, scripts or pictures from elsewhere, and your app should not either.
- **No caching.** After an update the browser must not show old pages. The kit's server and `get()` see to it.
- **No inline scripts or styles.** The camera's content security policy forbids them.
- **Libraries are opened at run time.** The app starts on every device and says what is missing, instead of failing to load.
- **A request that changes something must come from the app's own page.** The kit's server refuses others.

More of this, with the reasons: [platform](../reference/platform.html) and [pitfalls](../reference/pitfalls.html) in the reference.

# Guide

From nothing to an app that runs on your camera. The kit is written for AI agents first: you say what the app should do, the agent builds it with the kit, and you check the result on the camera. Every step below says who does it.

## The short way: hand it to your agent

Open a terminal agent (Claude Code or another one that can run commands) in an empty folder and give it this one sentence, with your own words in the middle:

```copy
Write an app for my Axis camera (ACAP) that <does what, and who may do what>, with the instructions from https://cacsjep.github.io/acapkit/docs/llms.txt
```

That is the whole start. The file it names tells the agent everything else, in this order:

- It looks whether Git, Node and Docker are on your machine, and tells you what to install when one is missing.
- It asks you what it cannot know: the name of the app, who makes it, whether there is a camera to try it on, and whether the project should go to GitHub with a website of its own.
- It makes the project, builds the app, installs it on your camera and checks it there.
- With your yes it makes the GitHub repository, switches on the website and the weekly updates of what the project is built from.
- It tells you how the package gets signed, which only you can do.

The rest of this page is what the agent reads and does, written out so that you can follow it, and the few things only you can do.

## What only you do

- **Install the tools once.** Node 20 or newer, Git, and Docker for building the package. Rust only if the tests should also run on your own machine, the GitHub CLI (`gh`) only for GitHub. `node tools/acap.mjs doctor` looks for all of them and says what is missing and how it is installed; the agent runs it and passes that on.
- **Prepare the camera.** AXIS OS 12 on a 64-bit ARM device (aarch64) is what everything was tried on; 32-bit ARM devices (armv7hf) and AXIS OS 11.11 work too, with `"arch"` in `acap.json`. An administrator account, and under Apps "Allow unsigned apps" switched on. AXIS OS 13 has no such switch: it takes signed apps, or unsigned ones after you installed the [Developer Mode app](https://www.axis.com/support/developer-mode-acap) Axis makes for that one device. Nothing of the kit was tried on AXIS OS 13 yet. Some parts need more, such as AXIS OS 12.11 for the Device Data Hub: [compatibility](../reference/compatibility.html) lists it part by part.
- **Write `camera.env`** in the project, and never commit it. The agent passes the file to the tools and does not open it:

```
ip=<the camera's address>
username=<an administrator>
password=<its password>
```

- **Say what you want and look at what you get.** The page is in the camera's web interface under Apps, and at `https://<camera>/local/<appname>/ui/`.
- **Decide what goes out.** A repository on GitHub, a website, a release, a pull request to the kit: the agent prepares them and asks you.
- **Have the package signed.** Axis signs packages at [axis.com/support/acap-signing](https://www.axis.com/support/acap-signing), also when you are not an Axis partner; the agent cannot do it for you. See [Releasing](#releasing-you-decide-the-agent-does).

## What an agent reads, in this order

| File | What it holds |
| --- | --- |
| [`docs/llms.txt`](../docs/llms.txt) | The whole kit on one page: how to start a project, every tag with an example, the helpers, the crates, the rules. Generated from the source, so it is never out of date. |
| [`docs/components.json`](../docs/components.json) | The exact attributes, properties, methods, events and routes of every tag. |
| `CLAUDE.md` and `AGENTS.md` of the project | How this project is laid out, how to add a route, a setting, a page, and what must never be done. Written by `new`. |
| [`reference/pitfalls`](../reference/pitfalls.html) | Everything that already cost time: symptom, cause, fix. |
| [`reference/compatibility`](../reference/compatibility.html) | What each crate and component needs: the library on the device, the manifest entry, the lowest AXIS OS, and what was tried on a camera. |
| The rest of the [reference](../reference/) | The platform in depth, each fact with its source or its measurement. |

An agent that knows only these files can build a whole app. If it has to guess, something is missing in them: that is a defect of the kit, see the last part of this page.

## Step 1: look around (agent or you)

```
git clone https://github.com/Cacsjep/acapkit
cd acapkit
node tools/acap.mjs gallery
```

This opens the gallery on `http://localhost:5180`: every element and component in every state, with made-up data, so no camera is needed. It is the same gallery as on this site under [UI](../gallery/).

## Step 2: make the project (agent)

```
node tools/acap.mjs new ../myapp --name myapp --friendly "My App" --vendor "Example Ltd" --vendor-id 0a1b2c3d4e --about "What it does, in a sentence."
```

`--vendor` and `--vendor-id` say who makes the app: your name or company as the camera shows it, and an id of ten hexadecimal digits. Axis gives it out: to partners in the ACAP Service Portal, to everyone else together with the signing. Until you have one, any ten such digits work on AXIS OS 11 and 12; put the real one into `acap.json` before you have a package signed. The kit has no default for them, so no app goes out under someone else's name. Every app on a camera listens on a local port of its own: the tool works one out from the name and prints it, `--port <number>` sets it.

`--name` is the app's name on the camera: small letters, digits and `_`. The new folder is a Git repository with the kit inside it as the submodule `acapkit/`, and it is a complete app:

| In the folder | What it is |
| --- | --- |
| `src/main.rs` | The app: its routes and what they answer. |
| `page/` | The pages: `index.html`, `app.js`, `app.css`. |
| `acap.json` | The app's name, vendor and the lowest AXIS OS. The manifest is written from this and from the routes. |
| `Cargo.toml`, `build.rs` | The Rust package. `build.rs` puts the pages into the binary. |
| `acapkit/` | The kit, as a submodule: crates, components and tools from one checkout. |
| `.github/` | Workflows that build the package on every push, make a release from a tag and publish a website, and `dependabot.yml` for weekly updates. |
| `AGENTS.md`, `CLAUDE.md` | Instructions for agents that work in the project. |

## Step 3: routes and user levels (agent)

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
- **The camera checks the user, not the app.** The build reads the route table and writes one proxy entry per level into the manifest. A viewer who asks `api/op/start` is turned away by the camera's web server before the request reaches the code.
- **The manifest is never written by hand.** What a part needs from it is one call on the `App`: `.overlay()`, `.group("storage")`, `.dbus(..)`, `.param(..)`, `.data_hub()`. The build writes the entry.
- The sentence in the middle is the route's description. It ends up in the app's website and in what agents read.
- `error(status, "A sentence for the user")` answers a failure. The page shows that sentence.

`cargo test` runs the tests on your machine. `app.handle(Request::new("GET", ...))` calls a route without a server, as the tests in the template do.

## Step 4: the page (agent)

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
- **The camera forbids inline scripts and inline event attributes; the kit also keeps styles out of the markup.** `node acapkit/tools/acap.mjs check` finds what would break.
- A component reads its data from the address in `src`. `setFake()` from `kit.js` lets the page run with made-up answers, so every state (loading, empty, failed, not allowed) is built and looked at before a camera is involved.
- Every control comes from the kit, and a control lies in a strip with a pocket, never bare on a surface. The gallery's Design page shows how.

## Step 5: settings in a few lines (agent)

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

## Step 6: build, install, check (agent, with your camera.env)

```
node acapkit/tools/acap.mjs build .
```

The first run builds the container image, which takes a while. After that it runs the tests, compiles for the camera, checks that the binary is linked against nothing a camera might not have, and writes the package to `build/*.eap`.

```
node acapkit/tools/acap.mjs deploy . --env camera.env      install and start
node acapkit/tools/acap.mjs page .                         the page on this machine, answered by setFake(): every state before a camera is involved
node acapkit/tools/acap.mjs page . --backend http://127.0.0.1:<port>   the page on the app itself, started on this machine with cargo run -- --addr 127.0.0.1:<port>
node acapkit/tools/acap.mjs check .                        the pages: nothing inline, nothing from another host
node acapkit/tools/acap.mjs camcheck . --env camera.env    open the page on the camera in a headless browser (it only reads)
node acapkit/tools/acap.mjs logs . --env camera.env        the app's lines in the camera's log
node acapkit/tools/acap.mjs testusers . --env camera.env   once: an operator and a viewer test account on the camera
node acapkit/tools/acap.mjs levels . --env camera.env      then: which level reaches which path
node acapkit/tools/acap.mjs fetch . api/view/info --env camera.env   one path of the app, as the administrator
```

`camcheck` changes nothing on the camera; with `--write` it also sends a small file to a file list and removes it again. `testusers` makes two accounts on the camera, so the agent asks you first.

An agent does not stop at "it builds". It installs, asks the app's routes, opens the page with `camcheck` and reads the log, and it says plainly what it could not try.

## Adding what the app needs

| You want | On the page | In the app | Needs from the device |
| --- | --- | --- | --- |
| Live video | `<ak-live>` | nothing: the browser gets the stream from the camera | a viewer |
| Pan, tilt, zoom | `<ak-ptz>` in `<ak-live>` | nothing | a PTZ device, an operator |
| Zones, lines and points drawn on the picture | `<ak-draw>` over `<ak-live>` | keep the shapes with `acapkit-data` | |
| React to the camera's events, or let the user pick one | `<ak-event-picker>`, `<ak-event-log>` | `acapkit-event` | |
| Call the camera's own API from the app | | `acapkit-vapix` | `.dbus(acapkit_vapix::DBUS_METHOD)` |
| Camera parameters: the app's own, or any of the device | `<ak-params src="../api/admin/camera">` | `acapkit-param` (`Params`, `form`) | `.param(..)` for the app's own |
| Files the user brings | `<ak-files>` | `acapkit-data` (`Files`) | |
| The same on the SD card | `<ak-files src="../api/admin/card">` | `acapkit-storage`, `Files::following` | `.group("storage")` |
| A JPEG file from pixels | | `acapkit-jpeg` | |
| Text and shapes in the video | | `acapkit-axo` (`Layers`) | `.overlay()` |
| The camera's pictures as pixels inside the app | | `acapkit-vdo` (`Feed`, `Capture`) | |
| The app's own pixels over an area of every stream (a filter, a mask, a picture of its own) | | `acapkit-axo` (`Stage::write`) | `.overlay()` |
| The same drawn by a shader on the GPU | | `acapkit-gl` (`Stage`, `Gl`) | `.overlay()`, `.group("gpu")`, a GPU |
| Scene metadata, the device's state, or a channel between two apps | | `acapkit-datahub` (`Hub`, `Topic`, `Writer`, `Subscriber`) | AXIS OS 12.11, `.data_hub()` or `.data_hub_topic(..)` |
| Sell the app: a license key of yours per device, a demo with an end | `<ak-license>` | `acapkit-license` (`License`, `routes`) | `.dbus(acapkit_vapix::DBUS_METHOD)` |
| The app's log on a page | `<ak-log>` | nothing | an administrator |
| What the device has and lacks | `<ak-status>` | `App::info(missing)` | |

The [gallery](../gallery/) shows each tag with its attributes, methods and events, and the [crates](../crates/) page links each crate's API. Two example apps in the kit use these together: `examples/events` (video, events, settings, parameters, files, overlay) and `examples/hub` (the Device Data Hub).

## Releasing (you decide, the agent does)

The agent asks whether the project should go to GitHub, public or private, and whether it should have a website. With your yes it makes the repository with `gh`, switches on GitHub Pages and the alerts for dependencies, and pushes. A website for a private repository needs a paid GitHub plan. The template brings what runs there:

- **build** runs on every push: tests, the build in the container, and the package as an artifact. Push a tag `v1.2.0` that equals the version in `Cargo.toml` and it also makes a release that holds the `.eap` file.
- **pages** publishes a small website for the app: what it is, the download, how to install it, and what each user level can do, read from the app's own route table. Pictures you put into `site/` are shown on it.
- **dependabot** opens a pull request once a week for the GitHub Actions and for the kit, so the project does not grow old. **build** checks each of them before you merge.

### Signing

A package you build is not signed, and a camera with AXIS OS 12 takes it only with "Allow unsigned apps" switched on. Axis signs packages at [axis.com/support/acap-signing](https://www.axis.com/support/acap-signing). That is open to everyone, also to open source authors who are not Axis partners; the kit cannot do it for you.

1. Download the `.eap` file of the release.
2. Have it signed at [axis.com/support/acap-signing](https://www.axis.com/support/acap-signing). The signed file comes back with `signed_` in front of its name.
3. Add that file to the same release: on the release's page with "Edit", or `gh release upload v1.2.0 signed_<file>.eap`.

The website then offers the signed package and leaves out the step about unsigned apps. As long as a release holds no signed file it offers the unsigned one. The page reads the release when it is opened, so nothing has to be built again.

## Rules of the platform an agent must keep

- **Nothing from outside.** A camera is often on a network without internet. The kit loads no fonts, scripts or pictures from elsewhere, and the app must not either.
- **No caching.** After an update the browser must not show old pages. The kit's server and `get()` see to it.
- **No inline scripts.** The camera's content security policy forbids them.
- **Libraries are opened at run time.** The app starts on every device and says what is missing, instead of failing to load.
- **A request that changes something must come from the app's own page.** The kit's server refuses others.
- **Secrets stay out.** `camera.env` is never opened, printed or committed; no address, serial number or user name of a camera goes into a file.

More of this, with the reasons: [platform](../reference/platform.html) and [pitfalls](../reference/pitfalls.html) in the reference.

## When something does not work or is missing

The kit is meant to be complete enough that an agent never has to work around it. When it is not, the fix belongs in the kit, where the next project gets it too:

1. The agent says what failed, with the exact message, the device model and its AXIS OS.
2. It fixes or adds it in the kit (in a project that is the submodule `acapkit/`, on a branch), and runs the kit's checks: `node tools/acap.mjs check`, `docs`, `uicheck` and `cargo test --workspace`.
3. With your yes it opens a pull request at [github.com/Cacsjep/acapkit]({{repo}}). If it cannot fix it, it opens an issue with the same facts.
4. Until the pull request is merged the project's submodule may point to that branch.

This holds for a component that lacks a state, a crate that lacks a function, a tool that fails, and a sentence in the reference that turned out wrong on a device.

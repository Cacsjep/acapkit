# __FRIENDLY__

__ABOUT__

An app for Axis cameras, built with acapkit. The kit is the submodule `acapkit/`: design, web
components, Rust crates and the one tool. Do what the kit already does with the kit; do not
copy its code into this project, and do not change files under `acapkit/` for this app alone:
what the kit lacks goes to the kit as a pull request (see the end of this file).

## Read first

- `acapkit/CLAUDE.md`: the rules (offline, no caching, no inline scripts, density, motion, texts).
- `acapkit/docs/llms.txt` and `acapkit/docs/components.json`: every tag with its attributes,
  methods, events and routes. Generated, always current.
- `acapkit/reference/README.md`: what is known about the camera platform, with sources. Look
  there before trying something out on a camera.
- `acapkit/reference/compatibility.md`: what each crate and component needs from the device:
  the library, the manifest entry, the lowest AXIS OS, and what was tried. Read it before
  adding a crate, and raise `minOs` in `acap.json` when a part needs a newer AXIS OS.
- Keep `acapkit_sys::stop::listen()` and `stop::then(..)` in `main`: when the camera stops the
  app, parts of the kit give back what they hold (a storage) before the app's own clean-up.
- An app that keeps much in memory (a cache, an index) sizes it by the device:
  `acapkit_sys::device_memory()` gives the device's memory in all and what is still available,
  `acapkit_sys::memory_mb()` what the app itself holds. A camera that runs out of memory restarts.
- `acapkit/reference/versions.md`: what each AXIS OS from 11.11 to 13 has and lacks, which chip
  has which library, the rules of AXIS OS 13 (signed packages, the Developer Mode app, the
  vendor id) and what Axis offers that the kit has no crate for. Read it before telling the
  owner on which devices the app will run.

## Layout

```
acap.json        name, friendly name, vendor, lowest AXIS OS. The manifest is written from it
                 and from the routes. All its keys: `acapkit/docs/llms.txt`, "acap.json".
Cargo.toml       the version of the app lives here, and only here
src/main.rs      the routes, each with the lowest user level that may call it
page/            the pages: index.html, app.js, app.css. The kit's UI is beside them as kit/.
site/            pictures for the website
.github/         build.yml (package, release on a tag), pages.yml (website) and
                 dependabot.yml (a weekly pull request for the Actions and for the kit)
```

## Commands

```
node acapkit/tools/acap.mjs doctor                         what must be installed here, and what is missing
cargo test                                                 tests on this machine
cargo run -- --addr 127.0.0.1:__PORT__                         the app on this machine, without pages
node acapkit/tools/acap.mjs build .                        pages, tests, cross-build, package (build/*.eap)
                                                           for aarch64; "arch": ["aarch64", "armv7hf"] in acap.json makes a
                                                           package for 32-bit ARM devices too (--arch armv7hf: only once)
node acapkit/tools/acap.mjs deploy . --env camera.env      install and start on the camera
node acapkit/tools/acap.mjs page .                         the page on this machine at /local/__NAME__/ui/, without the app: answer it with setFake()
node acapkit/tools/acap.mjs page . --backend http://127.0.0.1:__PORT__   the same page on the app started with the line above: the real page on the real app, without a camera
node acapkit/tools/acap.mjs check .                        the pages: nothing inline, nothing from another host, no bare fetch
node acapkit/tools/acap.mjs camcheck . --env camera.env    the page on the camera in a headless browser; it only reads
                                                           (--write also sends a file to <ak-files> and removes it)
node acapkit/tools/acap.mjs testusers . --env camera.env   once: an operator and a viewer test account on the camera (ask the owner first)
node acapkit/tools/acap.mjs levels . --env camera.env      then: every level's address asked as every account
node acapkit/tools/acap.mjs fetch . api/view/info --env camera.env
node acapkit/tools/acap.mjs logs . --env camera.env
node acapkit/tools/acap.mjs site .                         the website into build/site (runs cargo on this machine)
```

The app listens on the local port __PORT__ (`App::new` in `src/main.rs`). Every app on one camera
needs a port of its own: change it there when another app has the same.

## How things are done here

- A route: `.get(Level::Operator, "events", "One sentence that says what it does.", handler)` in
  `src/main.rs`. It is reachable at `api/op/events` only. Never write proxy entries by hand: the
  build writes the manifest from the route table.
- Inside a handler, `|request, parts|`: a query value is `request.param("name")`, the body
  `request.body` (JSON with `acapkit_json::parse(..)`, then `.get("key")`, `.as_str()`,
  `.as_f64()`, `.as_bool()`), the verified user `request.user()`. Answer with `document(json)`,
  `ok()` or `error(422, "A sentence")`; a stream is `Answer::Stream` with `send_event`. State is
  shared as `Arc<..>`, a clone moved into the closure. `parts` are what matched `*` in the path.
  More: `acapkit/docs/llms.txt`, "Inside a route handler".
- One page for all users: give `<ak-params>` and `<ak-files>` the administrator's address. A
  user who is refused there gets the same address of a lower level and can change nothing, so
  add those routes with a lower read level (`Level::Viewer, Level::Admin`). In a view of your
  own use `getAllowed()` from `./kit/kit.js`, and an `<ak-empty>` when even that is refused.
- Events of the camera: `acapkit-event`. `acapkit_event::routes(app, Level::Operator, Source {
  vapix, events, stand_in })` gives the routes for `<ak-event-picker>` and `<ak-event-log>`;
  `Vapix::open("__NAME__")` lists, `Events::open(..)` watches (`subscribe`, then `next(wait)`)
  and sends (`stateful(..).declare()`, `set(true)`). More: llms.txt, "Events of the camera";
  a whole app: `acapkit/examples/events`.
- A setting: add a `Field` to `fields()` in `src/main.rs` (`Field::text`, `number`, `flag`,
  `choice`, with `.hint()`, `.group()`, `.default()`, and `.when("mode", &["night"])` for a field
  that belongs to one choice of another; it also goes when that other field is hidden). The form `<ak-params>` on the page shows it
  without a change to the page, the app checks every change, and the value is kept in
  `localdata/settings.json`. Read it with `settings.text("key")`, `.number(..)`, `.flag(..)`;
  `settings.on_change(..)` tells when the user changed something.
- Camera parameters (shown in the device's own settings page, part of its backup, readable by
  other systems through `param.cgi`): `acapkit-param`. `let params = Params::open("<appName>")?;`
  once. `params.get("Level")` is a parameter of the app, `params.get("root.Brand.ProdShortName")`
  any parameter of the device. Also `set`, `set_all`, `add`, `ensure`, `remove`, `list`,
  `on_change`. The library lets an app read only a few groups of the device and set none:
  `Params::open(..)?.through(vapix)` sends the others through the camera's `param.cgi`. Declare the app's parameters with `.param("Level", "10", &Type::choice(..).to_string())`
  on the `App`: the build writes them into the manifest. To show them as a form:
  `let (form, wrong) = acapkit_param::form(&params, vec![Field::text("Greeting", "Greeting"), ..])`,
  `acapkit_param::form_routes(app, Level::Viewer, Level::Admin, "camera", form)` and
  `<ak-params src="../api/admin/camera">`. A field's key is the parameter's name; a device
  parameter that is only shown gets `.read_only()`. Values are text in the camera: prefer the
  app's own settings file for anything that is not meant to be seen from outside.
- A secret (a password, a token): `Field::secret(key, label)`. It is never sent to a page.
- Another file the app keeps: `Folder::app()?.write("name.json", &text)` from `acapkit-data`. It
  writes beside and renames, so a power cut never leaves half a file.
- Files the user brings (clips, pictures): `Arc::new(Files::open(&folder, "files")?.limits(Limits {
  file, total, count, endings, .. }))` (bytes, bytes, a number, `vec!["mp4".into()]` or empty for
  any), the routes with `acapkit_data::file_routes(app, Level::Viewer, Level::Admin, files)`, and `<ak-files
  src="../api/admin/files">` on the page. `files.path(name)` is where a file lies;
  `files.on_change(..)` tells when the user changed something.
- Selling the app: a license key of yours per device, or a demo with an end, checked on the
  device without calling home: `acapkit-license`. Make a key pair once with
  `node acapkit/tools/acap.mjs license keygen vendor.pem` (never commit the file), then
  `Arc::new(License::new("__NAME__").key("v1", "<public key>").page("https://<your page>?serial={serial}")
  .serial_from(serial_from_vapix(vapix)).keep_in(Folder::app()?).open())`, the routes with
  `acapkit_license::routes(app, Level::Viewer, Level::Admin, license.clone())`, `.dbus(acapkit_vapix::DBUS_METHOD)`
  on the `App`, `<ak-license src="../api/admin/license">` on the page, and `license.allowed()`
  before the part that is sold. `"license": "off"` in `acap.json` builds without licensing for
  development; never for a release. Everything: `acapkit/reference/license.md`.
- A JPEG file from pixels, or pixels from one: `acapkit-jpeg` (the camera's libjpeg-turbo).
  `let mut jpeg = Jpeg::open()?;` once, then `jpeg.encode(&Picture::rgb(&pixels, width, height), 80)?`
  gives the file's bytes. `.pitch(bytes)` when a row is longer than its pixels, `.fine()` for
  text and thin lines (colour for every pixel), `Picture::gray(..)` for one byte a pixel, such
  as the luma plane of a camera picture. `jpeg.decode(&file, most_pixels)?` reads one. Axis
  does not list the library for apps: when `open` fails, go on without and put the reason
  into `info`. Cut and scale a camera picture with `Larod::convert` first, never in Rust.
- Files on the SD card: `acapkit-storage`. `let card = Storage::watch(SD_CARD);` once, then
  `card.folder()` whenever the folder is needed: it is the app's folder on the card, or a sentence
  that says why there is none ("No SD card"). Never keep the path. For the user's files there:
  `Files::following(move || card.folder().map(|f| f.join("clips")))` with `Limits { reserve: 32 * 1024 * 1024, .. }`,
  `file_routes_at(app, read, write, "card", files)` and `<ak-files src="../api/admin/card">`.
  Add `.group("storage")` to the `App`. `acapkit_storage::route(app, Level::Viewer, "card",
  card.clone())` adds a route that says how the card stands.
  An app with files open there (one it appends to): `card.hold_while_leaving(Duration::from_secs(10))`
  once; when the camera wants the card back (unmount, format) the state is `Leaving` while the card
  is still there: close the files, then `card.let_go()`.
- Drawing into the video: `acapkit-axo`. `Layers::open(1)` once, then
  `layers.add(Layer::at(0.02, 0.04).size(0.3, 0.08), |c, w, h| { ... })` with a closure that draws
  in pixels of its own size (`c.round_rect`, `c.fill`, `c.text_in`, colours with `c.hex("#rrggbbaa")`).
  Places and sizes are fractions of the picture, so a layer is at the same place in every stream.
  `handle.redraw()` after its content changed, `handle.place(x, y)` to move it, `handle.show(false)`
  to hide it. Add `.overlay()` to the `App`, and the crate to `Cargo.toml` like the others.
- The camera's pictures inside the app: `acapkit-vdo`. `let mut feed = Feed::new(Want::channel(1)
  .size(1280, 720).fps(30.0).pixels(Pixels::Nv12));` once, then in a loop `match
  feed.next(Duration::from_millis(100))`: `Next::Frame(frame)` has `frame.luma()` (and
  `chroma()`), a `Plane` with `data`, `width`, `height` and `pitch` (bytes from row to row, which
  can be more than the width); `Next::Nothing` is no new picture yet; `Next::Down` means the
  camera gives none right now (`feed.why()` says why) and the feed opens the stream again by
  itself, also after the video system was restarted. Drop a frame soon: the camera has only a
  few. `feed.close()` while nobody needs pictures. The app's own stream is listed among the
  camera's streams: `feed.capture()` has its `id`.
- The app's own pixels over the picture (a filter, a mask): `Stage` of `acapkit-axo`.
  `let mut stage = Stage::open(1)?;`, `stage.set_area(Area { x, y, width, height })` in fractions
  of the picture (`Area::FULL`), `stage.skip(&[capture.id])`, then per picture
  `stage.write(|pixels, width, height, pitch| { .. })`: the closure runs once per stream with
  that stream's overlay memory, rows `pitch` bytes apart, four bytes a pixel (blue, green, red,
  alpha; colours multiplied by alpha). Write every pixel, front to back, and never read it.
  `stage.viewers()` is empty while nobody watches (then take no pictures); `stage.silent()` is a
  sentence while the video system does not answer; `stage.clear()` takes the overlays out of
  the video, which is what to do when no new picture has come for a second. Add `.overlay()`.
  Work on pixels with NEON on the CPU where it can be done: on ARTPEC-8 the processor fills a
  full HD overlay in a few milliseconds, the GPU needs 17.
- A shader instead: `Stage` of `acapkit-gl` has the same and `stage.draw(|gl, w, h| { gl.paint(
  &program, &[&texture]); Ok(()) })`, with `stage.gl().program(fragment)`, `.texture(..)`,
  `.upload(..)`. Add `.overlay()` and `.group("gpu")`. Read the head of the crate first.
- The Device Data Hub (scene metadata such as object tracks, the device's processor and memory
  load, or a channel between two apps): `acapkit-datahub`. It needs AXIS OS 12.11: set
  `"minOs": "12.11"` in `acap.json`. Reading a topic of the device: `.data_hub()` on the `App`,
  then `let hub = Hub::connect("__NAME__")?; let reader = hub.subscriber("tracks")?;
  reader.on_data(|sample| ..); reader.subscribe(&Subscription::to("com.axis.scene.object_track.v1"))?;`.
  A listener runs on a thread of the library: copy the sample and return. A topic of the app's
  own: `.data_hub_topic("com.example.__NAME__.state.v1", &[])` on the `App` (the device allows
  exactly the topics the manifest names), `hub.ensure(&Topic::new(name, "What it holds"))?`,
  `let writer = hub.writer("state", name)?; writer.write(None, "{\"people\":3}", None)?`. Data
  is always a JSON object. On a PC use `Hub::stand_in(..)` when `connect` fails and put the
  reason into `info`. Topics of the device, definitions and errors:
  `acapkit/reference/datahub.md`; a whole app: `acapkit/examples/hub`.
- A model on the camera's deep learning processor (larod): `acapkit-larod`. `.dlpu()` on the
  `App`, then on a thread of its own `let larod = Larod::connect()?; let device =
  larod.first_of(&["axis-a8-dlpu-tflite", "a9-dlpu-tflite", "cpu-tflite"])?; let mut model =
  larod.load(&device, "name", include_bytes!("../model/model.tflite"))?;`, and for every picture
  `model.input(0).copy_from_slice(&bytes); model.run()?; let out = model.output(0);`. A
  picture of the camera (`acapkit-vdo`, NV12) becomes the model's input with
  `larod.convert("cpu-proc", Image::nv12(w, h).pitch(pitch), Image::rgb(320, 320))?`, used like a
  model, with `.crop(x, y, w, h)` for a part of the picture: never convert or scale in Rust. What the
  bytes mean (scale, zero point, the order of the outputs) belongs to the model; a model is
  made for a chip and may count wrongly on another without an error. These names are the
  ARTPEC-8 and ARTPEC-9 ones: an Ambarella chip (CV25, CV75) takes another model file (`.bin`)
  under another device name, and ARTPEC-6 runs no model at all. The first load of a model can
  take minutes. The processor is shared with the device's own analytics, so a run may wait. All of it: `acapkit/reference/larod.md`.
- A line for the log with a level: `acapkit_sys::log::info(..)`, `warn(..)`, `error(..)`. The
  camera keeps the level, and `<ak-log>` shows warnings and errors in colour and alone. A line of
  `eprintln!` is information.
- The app's log on a page: `<ak-log app="__NAME__">`. The app writes with `eprintln!`; only an
  administrator may read it.
- Live video: `<ak-live resolutions="camera" codecs="camera">` asks the camera which sizes and
  codecs it has. Shapes on the picture: `<ak-draw slot="overlay">` inside it, with `bar="below"`
  on the live view so the controls do not cover the drawing.
  A line may get bends: `line-points="8"` lets the user add points on a selected line.
  A look for the video alone (blurred, grey, darker) is CSS on its part:
  `ak-live::part(picture) { filter: blur(6px); }`; what lies in the overlay keeps its own look.
  A canvas the page draws itself (lines, a heat map) goes into `slot="surface"`, which is not
  zoomed with the picture: draw the part `size.view` names in screen pixels, again on `resize`.
  Another way to show the video itself (outlines only, another colouring) is a filter: a module
  of the page that draws every picture in the worker that decodes, `<ak-live filter="edges.js">`.
  The kit brings outlines on black: `filter="kit/components/live/filters/edges.js"`.
- A page: plain HTML, CSS and modules in `page/`. Paths are relative: `../api/view/...`.
- Every control comes from the kit. Read `acapkit/docs/llms.txt` first: it lists each tag with an
  example (`<ak-switch>`, `<ak-select>`, `<ak-field>`, `<ak-number>`, `<ak-slider>`, `<ak-seg>`,
  `<ak-tabs>`, `<ak-menu>`, `<ak-crop>`, `<ak-dialog>`, `<ak-empty>`, `<ak-banner>`, `<ak-event-picker>`,
  `<ak-ptz>` ...)
- Figures over time or over names: `<ak-chart time stacked zoom>` with `chart.data = { x, series }`
  (bars or lines, legend with totals, tooltip, zoom slider, `compare` for a second span, `png()`).
  Give it the camera's zone with `time-zone` when the figures are meant in the camera's time.
  and the helpers of `./kit/kit.js` (`get`, `send`, `watch`, `toast`, `confirmDialog`, `data-tip`,
  `data-confirm`). Exact attributes and events: `acapkit/docs/components.json`. Do not build a
  control by hand that the kit has; if one is missing, add it to the kit.
- The design is one idea: a control never floats on a surface, it lies in a piece cut out of it.
  For a pane that is a `.notch` (its name, its tabs, its main button). Inside a pane it is a
  strip with a pocket: a list is `.group` with `.row`s, each row starts with
  `<span class="grow">` (the label, or `.title` over `.sub`) and ends with the control. A kit
  control, a `.pill` or an `<ak-seg>` as the last child of a row gets its pocket by itself;
  a row grows with a long `.sub`, its pocket stays one line high at the row's top;
  several controls go in `<span class="pocket">`; a value that is only read is
  `<span class="val">`. A row that is pressed as a whole is `<button class="row">` with
  `<span class="cut start"><span class="go">icon</span></span>` and the same with `cut end`.
  A caption is `.cap`; with a round add button beside it, `.caprow` holding `.cap` and
  `button.round`. Never put a bare field, a card with a border, or a line between rows on a
  pane. A state is `<span class="badge on">Running</span>` (`on`, `warn`, `bad`): a neutral
  pill with an arc in that tone around its start. The arc can lie elsewhere for a badge that belongs to what lies there: `arc-end`, `arc-top`, `arc-bottom`. As the last child of a row it lies in a pocket. If the pockets are too faint for the place
  the app is used in, put `contrast="strong"` or `"high"` on `<html>`. The gallery's Design
  page shows all of it.
- A button is `<button class="pill">`. Every control gets a `label` for screen readers.
- A view that has nothing to show holds an `<ak-empty>`: nothing there, being read, failed, or
  not allowed. Something that deletes asks first: `data-confirm` or `confirmDialog()`.
- What the user did is confirmed with `toast()`. A failure says what went wrong in a sentence.
- Sizes come from the density tokens and animations from the motion tokens of the kit.
- A camera library is opened at run time with `acapkit-dl`, never linked. The build fails when
  the binary needs a library that not every camera has.
- An error is a sentence a user can read: `error(400, "The name is missing")`.

## When the kit does not work or lacks something

A component without a state you need, a crate without a function, a tool that fails, a sentence
in the docs or the reference that is wrong on your device:

1. Do not work around it in this project and do not copy kit code here.
2. Tell the owner what failed: the exact message, the device model and its AXIS OS.
3. Fix or add it in `acapkit/` on a branch. Run there `node tools/acap.mjs check`,
   `node tools/acap.mjs docs`, `node tools/acap.mjs uicheck` and `cargo test --workspace`.
4. Create a pull request at https://github.com/Cacsjep/acapkit with `gh pr create` (without
   write access `gh repo fork` first): what failed, what changed, how it was tried. A pull
   request is public: ask the owner first, and put no address, serial number, user name or
   password into it.
5. If you cannot fix it, open an issue there with the same facts.
6. Until it is merged, this project's submodule may point to that branch.

## GitHub, once per project

Ask the owner first: should the project go to GitHub, public or private, and should it have a
website (GitHub Pages; for a private repository that needs a paid GitHub plan)? Nothing is
pushed without a yes. `node acapkit/tools/acap.mjs doctor` says whether `gh` is there and
logged in. Then, with the first commit made:

```
gh repo create <name> --private --source . --remote origin         or --public; it does not push yet
gh api -X POST "repos/{owner}/{repo}/pages" -f build_type=workflow   the website, published by pages.yml
gh api -X PUT "repos/{owner}/{repo}/vulnerability-alerts"            alerts for dependencies with a known flaw
gh api -X PUT "repos/{owner}/{repo}/automated-security-fixes"        pull requests that fix them
git push -u origin main
```

`gh` fills in `{owner}/{repo}` itself. Leave the `pages` line out when the owner wants no
website, and tell the owner the address of the site (`gh api "repos/{owner}/{repo}/pages" --jq .html_url`).
`.github/dependabot.yml` is already there: a pull request a week for the GitHub Actions and for
the kit, each built and tested by `build.yml`.

## Releasing

1. Set the new version in `Cargo.toml`.
2. Commit, then `git tag v<version>` and push the branch and the tag.
3. `build.yml` builds the package and makes the release; `pages.yml` then republishes the website
   with the new download.
4. Signing. The package of the release is not signed, so a camera takes it only with "Allow
   unsigned apps" switched on. Only the owner can have it signed: Axis signs packages at
   https://www.axis.com/support/acap-signing, also for authors who are not Axis partners. Tell the owner after every release: download the `.eap` of the release, have it
   signed, and add the signed file to the same release (the release's page, "Edit", or
   `gh release upload v<version> signed_<file>.eap`). The signed file keeps its name with
   `signed_` in front. The website then offers the signed package and drops the step "Allow
   unsigned apps"; until then it offers the unsigned one. Nothing else has to be done.

## Never

- Never commit or print `camera.env`. Never put an address, a serial number or a user name of a
  camera into a file of this repository.
- A camera may be shared with other people and agents. Ask the owner once whether there is a
  lock to take before `deploy`, `camcheck`, `fetch`, `logs` and `levels`, and how; when there is
  one, take it before and give it back after, also after a failure.
- Change nothing on the camera beyond installing this app without asking: no device settings,
  no accounts (`testusers` makes two), no `camcheck --write`.
- No em dashes in texts. No dependency without a reason the owner agreed to.

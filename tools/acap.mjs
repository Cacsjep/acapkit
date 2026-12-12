#!/usr/bin/env node
// The kit's one command.
//   node tools/acap.mjs gallery [port]   serve the gallery (default port 5180)
//   node tools/acap.mjs docs             write docs/components.json and docs/llms.txt from the source
//   node tools/acap.mjs check            scan for outside addresses, inline scripts and em dashes
//   node tools/acap.mjs check <app>      the same for an app made with the kit: its page/ and sources
//   node tools/acap.mjs uicheck          drive the gallery in a headless browser
//   node tools/acap.mjs doctor           what must be installed on this machine, and what is missing
import { readFile, writeFile, readdir, mkdir } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { existsSync } from 'node:fs';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { root, serve } from './lib.mjs';

async function files(dir, out = [], base = root) {
  for (const e of await readdir(join(base, dir), { withFileTypes: true })) {
    // In a project the kit is a folder of its own and is checked where it lives.
    if (['node_modules', '.git', 'target', 'dist', 'build', 'out'].includes(e.name) || (base !== root && !dir && e.name === 'acapkit')) continue;
    const path = dir ? `${dir}/${e.name}` : e.name;
    if (e.isDirectory()) await files(path, out, base);
    else out.push(path);
  }
  return out;
}

// ---------- docs

/** What a crate needs from the device and the manifest, in a few words. The long form: reference/compatibility.md. */
const NEEDS_OF = {
  'acapkit-vapix': '`.dbus(acapkit_vapix::DBUS_METHOD)` on the App.',
  'acapkit-event': 'nothing to declare, send and subscribe; the list of the events of the camera for `<ak-event-picker>` goes through `acapkit-vapix` and needs its entry.',
  'acapkit-storage': '`.group("storage")` on the App.',
  'acapkit-axo': '`.overlay()` on the App.',
  'acapkit-gl': '`.overlay()` and `.group("gpu")` on the App.',
  'acapkit-param': '`.param(name, default, type)` on the App for parameters made at install; nothing to read and set.',
  'acapkit-larod': '`.dlpu()` on the App. `Larod::convert` turns a picture of the camera into a model\'s input (size, RGB, a crop). The names of the devices differ from chip to chip: reference/larod.md.',
  'acapkit-jpeg': 'nothing in the manifest. The library (libturbojpeg.so.0) is on the device but not among the libraries Axis lists for apps: where `Jpeg::open()` fails, go on without pictures and say so in `info`.',
  'acapkit-license': '`.dbus(acapkit_vapix::DBUS_METHOD)` on the App (the serial number). The vendor\'s public key in the app; `"license": "off"` in acap.json builds without licensing, for development only (reference/license.md).',
  'acapkit-datahub': 'AXIS OS 12.11 (`"minOs": "12.11"`), and `.data_hub()` or `.data_hub_topic(name, readers)` on the App.',
};

const NEEDS = ['tag', 'purpose', 'level', 'crate', 'routes', 'attributes', 'properties', 'methods', 'events', 'slots', 'parts', 'states', 'keyboard', 'example'];

/** Every component's description, checked for completeness. Throws with a list of what is missing. */
async function describeAll() {
  const { all } = await import(pathToFileURL(join(root, 'ui/kit.js')).href);
  const problems = [];
  const list = all.map((cls) => {
    const d = cls.describe;
    if (!d) { problems.push(`${cls.name}: no "static describe"`); return null; }
    for (const k of NEEDS) if (d[k] === undefined || d[k] === '') problems.push(`${d.tag || cls.name}: "${k}" is missing`);
    for (const a of cls.observedAttributes || []) if (!(d.attributes || []).some((x) => x.name === a)) problems.push(`${d.tag}: the attribute "${a}" is observed but not described`);
    for (const a of d.attributes || []) if (!(cls.observedAttributes || []).includes(a.name)) problems.push(`${d.tag}: the attribute "${a.name}" is described but not observed`);
    for (const group of ['attributes', 'properties', 'methods', 'events', 'parts']) for (const x of d[group] || []) if (!x.name || !x.description) problems.push(`${d.tag}: an entry of "${group}" has no name or description`);
    if (!/^ak-[a-z-]+$/.test(d.tag || '')) problems.push(`${cls.name}: the tag must start with "ak-"`);
    return d;
  });
  if (problems.length) throw new Error('The descriptions are incomplete:\n  ' + problems.join('\n  '));
  return list;
}

async function docs() {
  const list = await describeAll();
  await mkdir(join(root, 'docs'), { recursive: true });
  await writeFile(join(root, 'docs/components.json'), JSON.stringify({ kit: 'acapkit', components: list }, null, 2) + '\n');
  const lines = ['# acapkit', '', 'Web components and Rust crates for apps on Axis cameras (ACAPs).', 'Exact attributes, methods, events and routes of every tag: docs/components.json.', '', '## You were asked to write an app: do this, in this order', '', 'The person who asked may never have built software. Do every step yourself, ask where a step says ask, and say in plain words what you did. Never install a program, push, publish or change a camera without a yes.', '', '1. The tools. Run `git --version` and `node --version` (Node 20 or newer). When one is missing, stop and tell the user to install it: Git from https://git-scm.com/downloads, Node (the LTS version) from https://nodejs.org. Then get the kit, `git clone https://github.com/Cacsjep/acapkit`, and run `node acapkit/tools/acap.mjs doctor`. It looks for Node, Git, Docker (installed and running), a browser for the checks, Rust and the GitHub CLI, and says for each missing one what it is for and how it is installed on this machine. Pass those sentences on to the user and run it again afterwards. Docker is needed for the package; Rust and `gh` only for what `doctor` names beside them.', '2. Ask, all in one go, what you do not know yet: what the app should do and who may do what (viewer, operator, administrator); the name of the app; who makes it (`--vendor`, and `--vendor-id`: ten hexadecimal digits that Axis gives out, to partners in the ACAP Service Portal and to everyone else with the signing service; without one yet, any ten such digits, to be replaced in acap.json before the first signing); whether there is a camera to try it on, which model and which AXIS OS (11.11 and 12 take an unsigned package after a switch; AXIS OS 13 only with its Developer Mode app, reference/versions.md); and whether the project should go to GitHub (private or public), with a website for the app on GitHub Pages. Propose an answer with every question, so that a user who does not know can say yes.', '3. Make the project beside the kit with `node acapkit/tools/acap.mjs new` (the next part), and read its `CLAUDE.md`, then `acapkit/reference/pitfalls.md` and `acapkit/reference/compatibility.md`. From here on the kit is the submodule `acapkit/` inside the project.', '4. Build the app: the routes with their user levels, every state of the page with fake data first, `cargo test` when Rust is there, `node acapkit/tools/acap.mjs check .`, then `build .`.', '5. On the camera. Ask the user to write the file `camera.env` into the project (three lines: `ip=`, `username=`, `password=` of an administrator) and never open, print or commit it. Then `deploy . --env camera.env`, `camcheck . --env camera.env` and `logs . --env camera.env`. Without a camera say plainly that the app was not tried on one.', '6. GitHub, only with the user\'s yes: the project\'s `CLAUDE.md`, "GitHub, once per project", has the commands for the repository, the website, the alerts for dependencies and the first push. The project already brings `.github/dependabot.yml` (a weekly pull request for the GitHub Actions and for the kit), `build.yml` and `pages.yml`. Tell the user the address of the repository and of the website.', '7. A release: set the version in `Cargo.toml`, tag `v<version>`, push. `build.yml` makes the release with the package, `pages.yml` the website with the download.', '8. Signing, which only the user can do. Tell them: the package of a release is not signed, so a camera takes it only with "Allow unsigned apps" switched on. Axis signs packages at https://www.axis.com/support/acap-signing, also for authors who are not Axis partners (open source projects too); the signed file comes back with `signed_` in front of its name. Add it to the same release (on the release\'s page, or `gh release upload v<version> signed_<file>.eap`). The website then offers the signed package by itself and drops the step about unsigned apps; without a signed file it offers the unsigned one.', '9. End with a short account: what works and how it was tried, what was not tried, and what is left for the user (the signing, a yes that is still open).', '', '## Start a new project', '', 'Run `node tools/acap.mjs new <folder> --name <appname> --friendly "<Name>" --vendor "<who makes it>" --vendor-id <id> --about "<one sentence>"` in the kit.', '`--vendor` and `--vendor-id` are the author of the app, never the kit: ask the owner for them. `--port <number>` sets the local port (every app on a camera needs its own; without it one is worked out from the name), `--kit <git address>` another source of the kit.', 'It writes a project from template/: the app with routes for three user levels, its page, tests, CLAUDE.md for agents, and two GitHub workflows:', '`build.yml` packages the app on every push and makes a release on a tag v<version>; `pages.yml` publishes the app\'s website (download, install steps, what each user level can do) to GitHub Pages. The download is the package of the latest release, the signed one (`signed_<file>.eap`) when the release holds one. `.github/dependabot.yml` asks for a weekly pull request for the GitHub Actions and for the kit.', 'The kit comes in as the submodule acapkit/. Then: `node acapkit/tools/acap.mjs build .` and `deploy . --env camera.env`.', 'Do not set up a build, a manifest, a workflow, dependency updates or a website by hand: the kit has them.', '', '## Inside a route handler', '', 'A handler is `|request, parts| -> Answer`. `parts` are the pieces of the address that matched `*` in the route (`"clips/*"`).', '', '- A query value: `request.param("name")` gives `Option<String>`, already decoded.', '- The body: `request.body` (bytes). JSON: `acapkit_json::parse(&String::from_utf8_lossy(&request.body))` gives a `Value` with `.get("key")`, `.as_str()`, `.as_f64()`, `.as_bool()`, `.as_list()`.', '- The user the camera has verified: `request.user()` (the header `X-Remote-User`). The level is not checked here: the camera checks it by the address. Never log or pass on the headers as a whole.', '- Answers: `document(json_text)` (200), `ok()` (`{"ok":true}`), `error(422, "A sentence for the user")`. Build JSON with `acapkit_json::string(text)` for every text in it.', '- A stream of server-sent events: `Answer::Stream(Box::new(move |stream| { .. }))` with `acapkit_http::send_event(stream, Some("ready"), "{}")` and then `send_event(stream, None, &json)` per piece; stop when it returns an error (the page is gone). The page reads it with `watch()`.', '- A file of the disk as a download: `Answer::File(path)`.', '- An answer that is too large to build in memory, or whose length is not known at its start (an export of many rows): `acapkit_http::pieces("text/csv; charset=utf-8", move |out| { writeln!(out, "id,seconds")?; ..; Ok(()) })`. `out` is a `std::io::Write`; about every 16 KB go out as one piece and `out.flush()` sends at once. Return the error of a failed write: the reader is gone. It passes the camera\'s proxy as it is written (measured). For a download with a name: `Answer::Pieces(Response::new(200, kind, "").header("Content-Disposition", "attachment; filename=\\"rows.csv\\""), Box::new(|out| ..))`.', '- A header of the app\'s own, for a fact about an answer whose body is not JSON (a picture, packed numbers): `Answer::Full(Response::new(200, "application/octet-stream", bytes).header("X-<App>-Progress", "20/42"))`. The camera\'s proxy passes it on (measured); the page reads it with `response.headers.get(..)`. The headers the server writes itself (`Cache-Control`, `Content-Type`, `Content-Length` and the like) cannot be set.', '- The app answers 64 requests at once and tells one more that it is busy (503 with a sentence); `App::connections(n)` sets another number. A request the browser gave up is not seen by the app: the camera\'s proxy keeps its connection to the app open until the app answers (measured). So work that takes long must be bounded by the app itself, and a page that asks again tells the app which earlier request it no longer waits for.', '- A handler must be `Send + Sync`: share state as `Arc<..>` (with a `Mutex` inside when it changes) and move a clone into the closure.', '- Test a handler without a camera: `app.handle(Request::new("GET", "/local/<appName>/api/view/state?x=1", &[], b""))`.', '', '## Events of the camera', '', 'Crate `acapkit-event`. The routes for `<ak-event-picker>` and `<ak-event-log>`:', '`acapkit_event::routes(app, Level::Operator, Source { vapix, events, stand_in: Some(json) })`, where', '`vapix` is `Vapix::open("<appName>").ok().map(Arc::new)` (crate `acapkit-vapix`, lists the events of the device),', '`events` is `Events::open("<AppName>", "<Friendly name>").ok()` (the event system, for watching and sending) and', '`stand_in` is a `{"events":[..]}` text served on a PC. A part that could not be opened goes into `info` with its reason.', 'Watching in the app itself: `let sub = events.subscribe(&filter)?;` then `sub.next(Duration::from_secs(1))` in a thread of its own; the filter is `Event::filter()` or the value of the picker.', 'An event of the app: `let e = events.stateful("Running", "Running").data("active", "Active", false).declare()?;` then `e.set(true)`; a pulse is `events.stateless(..)` with `e.fire()`.', 'A whole app: `examples/events`.', '', '## acap.json', '', 'The only file the manifest is written from, together with the route table. Keys:', '', '- `name`: the app on the camera (small letters and digits; no `_`, the camera\'s parameter pages break on it). Its address is `/local/<name>/`, its user `acap-<name>`.', '- `friendlyName`: the name the camera shows.', '- `package`: the Cargo package to build. Leave it out when it is the same as `name`.', '- `vendor`, `vendorId`: who makes the app. The author gives them to `new` (`--vendor`, `--vendor-id`); the kit has no default. `vendorId` is ten hexadecimal digits from Axis.', '- `minOs`: the lowest AXIS OS the app is meant for. Devices from AXIS OS 12.10 on refuse to install it below that; older ones do not look. Raise it when a part needs more (reference/compatibility.md).', '- `runMode`: `respawn` (the default: started again when it stops), `once` or `never`.', '- `image`: another build container image. Leave it out.', '- `siteRoutes`: `false` leaves the list of routes and their user levels out of the website. Leave it out to show the list.', '- `resources`: manifest resources the kit has no `App` call for, merged as they are. Prefer an `App` call; add one to the kit when it is missing.', '- `license`: `"off"` builds the app with licensing off (`acapkit-license`): it runs without a key, the package is named `*_license_off_<arch>.eap`, and no release is built from a tag. For development only; leave it out for a release.', '- `dbusUnlisted`: beginnings of names of D-Bus methods (`["com.axis.VideoObjectDetection1."]`) that the app asks for with `App::dbus(..)` and that the manifest schema of the SDK does not list, such as those of a library Axis no longer offers to new apps. The build checks the manifest without them and packs it with them; the device decides whether it takes them. AXIS OS 13 refuses such a package at the install (code 54). Leave it out.', '- `dbusUnlistedPackage`: with `dbusUnlisted`, a word such as `"os12"`: the build then makes two packages, the usual one without those methods (checked against the schema, installs everywhere) and `<file>_os12.eap` with them, for the devices that take them. `deploy . --package os12 --env camera.env` installs that one. The app finds out at run time which one it is: the service answers -5 in the other. Leave it out.', '', 'The local port is the third value of `App::new(name, version, port)`. Every app on one camera needs a port of its own: `new` works one out from the name, `--port <number>` sets it.', '', '## Checking an app', '', '- `cargo test`: the route tests on this machine.', '- `node acapkit/tools/acap.mjs check .`: the pages hold nothing inline, load nothing from another host, use no bare fetch; no em dashes.', '- `build .` also stops when the binary needs a library that not every camera has: only libc, libm, libdl, libpthread, librt and libgcc_s may be linked. It runs cargo in a container; `site .` and `cargo test` run on this machine.', '- `camcheck . --env camera.env`: opens the page on the camera in a headless browser and reports what it shows. It only reads. With `--write` it also sends a small file to an `<ak-files>` and removes it again.', '- `testusers . --env camera.env` once (it makes an operator and a viewer account on the camera: ask the owner first), then `levels . --env camera.env`: every level of the app asked as every account.', '- `fetch . api/view/info --env camera.env` and `logs . --env camera.env`.', '', '## Users of a lower level', '', 'A page is one page for all users. Give `<ak-params>` and `<ak-files>` the address of the level that may change things (`../api/admin/settings`): a user who is refused there gets the same address of a lower level (`../api/op/..`, then `../api/view/..`) and sees the values without being able to change them. So add the routes with a lower read level: `acapkit_data::routes(app, Level::Viewer, Level::Admin, settings)`. For a view of your own: `getAllowed(path)` from `./kit/kit.js` does the same and says whether it had to go lower; show an `<ak-empty>` that says "not allowed" when even that is refused (the error has `status` 401 or 403).', '', '## Use in a page', '', '```html', '<link rel="stylesheet" href="kit/design/kit.css">', '<script type="module" src="app.js"></script>', '```', '', '## Rules an app must keep', '', '- Nothing is loaded from another host. No inline scripts: the camera forbids them.', '- Read from the backend with get() from "./kit/kit.js" (the build puts the ui/ of the kit beside the pages as kit/), never with a bare fetch.', '- Attributes configure a tag, properties and methods drive it, DOM events report.', '- Paths are relative to the page, which lies in ui/: "../api/op/..." for an operator, "../api/admin/..." for an administrator, "../api/view/..." for a viewer.', '', '## Components', ''];
  for (const d of list) {
    lines.push(`### <${d.tag}>`, '', d.purpose, '', `Level: ${d.level}. Crate: ${d.crate || 'none'}.`, '', '```html', d.example, '```', '');
    lines.push('Attributes: ' + d.attributes.map((a) => `${a.name} (${a.type})`).join(', ') + '.');
    lines.push('Properties: ' + d.properties.map((a) => a.name).join(', ') + '.');
    lines.push('Methods: ' + d.methods.map((a) => a.name).join(', ') + '.');
    lines.push('Events: ' + d.events.map((a) => a.name).join(', ') + '.');
    for (const r of d.routes) lines.push(`Route: ${r.method} ${r.path} answers ${r.answer}`);
    lines.push('');
  }
  lines.push('## Helpers', '', 'From `ui/kit.js`, besides the tags:', '',
    '- `get(path)`, `send(method, path, data)`: requests to the app. They throw an Error whose message is a sentence for the user.',
    '- `getText(path)`: a text instead of JSON, such as an answer of the camera itself. No changing query is added.',
    '- `getBytes(path)`: the bytes of something that is no text, such as a file the user brought, as a Uint8Array.',
    '- `watch(path, onEvent, onState)`: a stream of server-sent events that reconnects by itself. Returns a function that stops it.',
    '- `getAllowed(path)`: like `get`, and when this user is refused (401, 403) it reads the same address of a lower level. Answers `{ doc, path, lowered }`. `lower(path)` gives those addresses.',
    '- `setFake(fn)`: answers requests from fake data, for building a page without a camera.',
    '- `toast(text, { kind, action, stay })`: a short message at the bottom. `kind` is "ok", "warn" or "bad".',
    '- `confirmDialog(question, { title, ok, cancel, danger })`: asks with a dialog; resolves to true or false.',
    '- `data-tip="text"` on any element: a tooltip, under the pointer and with the keyboard focus. Above the element, or on the side `data-tip-side` names: `top`, `bottom`, `right`, `left` (it flips when there is no room).',
    '- `data-confirm="Really delete?"` on a button: it must be pressed twice; the first press shows the question on it.',
    '- `openPopup(panel, anchor, options)`: places a panel beside an element, above everything.',
    '- `icon(name)`: an icon as an SVG string.',
    '- Classes of the design stylesheet: `screen`, `pane`, `surface`, `notch` (tl, tr, bl, br, tc, bc), `pill` (primary, danger, icon, small, tiny), `group`, `row`, `cap`, `hint`, `badge` (on, warn, bad: a state as an arc in that tone around the start of a neutral pill; it lies in a pocket as the last thing in a row), `in`, `pop`, `stagger`.',
    '- `density="default|comfortable|compact"`, `contrast="default|strong|high"` (how far a strip stands off from its pocket in the dark theme) and `motion="off"` on any element apply to everything inside.', '');
  // The crates, from their own descriptions.
  lines.push('## Rust crates', '', 'Each is added to Cargo.toml as `acapkit-<name> = { path = "acapkit/crates/acapkit-<name>" }`. What a crate needs from the manifest is one call on the `App`; the build writes the entry.', '');
  for (const e of (await readdir(join(root, 'crates'), { withFileTypes: true })).filter((x) => x.isDirectory()).sort((a, b) => a.name.localeCompare(b.name))) {
    const about = /^description\s*=\s*"(.*)"\s*$/m.exec(await readFile(join(root, 'crates', e.name, 'Cargo.toml'), 'utf8'))?.[1] || '';
    lines.push(`- \`${e.name}\`: ${about}${NEEDS_OF[e.name] ? ' Needs: ' + NEEDS_OF[e.name] : ''}`);
  }
  lines.push('', '## What the device and the manifest must have', '',
    'Read reference/compatibility.md before adding a crate: per crate the library on the device, the manifest entry, the lowest AXIS OS and what was tried on a camera.',
    '- A package is made for one architecture: `aarch64` (ARTPEC-8, ARTPEC-9, Ambarella CV25 and CV75) or `armv7hf` (ARTPEC-6, ARTPEC-7, i.MX6). `"arch": ["aarch64", "armv7hf"]` in acap.json makes both; without it only aarch64. Ask the user which devices the app is for; `Architecture` in `/axis-cgi/basicdeviceinfo.cgi` says what a device is. `deploy` sends the package that fits the device.',
    '- The manifest has schema 2.2.0 and is written by the build from acap.json and the `App`. Never write it by hand.',
    '- `minOs` in acap.json is the lowest AXIS OS the app is meant for. Everything was tried on AXIS OS 12.11 (aarch64); the example app also on AXIS OS 11.11 (armv7hf), where all but overlays works. AXIS OS 13 has no "Allow unsigned apps": `deploy` fails there with an unsigned package unless the Developer Mode app for that device is installed (https://www.axis.com/support/developer-mode-acap) and "vendorId" is the one it was made for. Nothing of the kit was tried on AXIS OS 13.',
    '- A device checks `minOs` only from AXIS OS 12.10 on: an older one installs the package whatever it says (measured on 11.11). `build` stops when the binary asks for a newer C library than AXIS OS 11.11 has while `minOs` is below 12.11.',
    '- Read reference/versions.md before promising that an app runs on a device: what each AXIS OS from 11.11 to 13 has and lacks, which chip has which library, what Axis offers that the kit has no crate for, and what must be true for AXIS OS 13.',
    '- A library of the device is opened at run time. When it is missing the app still starts; put the reason into `App::info(missing)` and `<ak-status>` shows it.',
    '- The Device Data Hub (`acapkit-datahub`) needs AXIS OS 12.11: reference/datahub.md has the manifest, the topic definition, the topics of the device and every error.',
    '- Example apps: examples/events (video, events, settings, parameters, files, overlay) and examples/hub (Device Data Hub).', '');
  lines.push('## When something does not work or is missing', '',
    'This holds for a component, a crate, a tool, the template, and a sentence in these docs or in reference/ that turned out wrong.',
    '- Do not work around it inside the app, and do not copy kit code into the app. Fix or add it in the kit, so that the next project has it.',
    '- Say to the user what failed: the exact message, the device model and its AXIS OS.',
    '- In a project the kit is the submodule acapkit/. Make a branch there, change it, and run `node tools/acap.mjs check`, `node tools/acap.mjs docs`, `node tools/acap.mjs uicheck` and `cargo test --workspace`.',
    '- Then create a pull request at https://github.com/Cacsjep/acapkit (`gh pr create`; without write access `gh repo fork` first). Say in it what failed, what was changed and how it was tried. A pull request is public: ask the user before opening it, and put no address, serial number, user name or password into it.',
    '- If you cannot fix it, open an issue there with the same facts.',
    '- Until it is merged, the project may point its submodule to the branch.', '');
  await writeFile(join(root, 'docs/llms.txt'), lines.join('\n'));
  console.log(`docs: ${list.length} component(s) written to docs/components.json and docs/llms.txt`);
}

// ---------- check

/** Scans the kit, or with a folder an app made with it: its pages must load nothing from another host and hold nothing inline. */
async function check(folder) {
  const base = folder ? resolve(folder) : root;
  if (folder && !existsSync(join(base, 'acap.json'))) throw new Error(`${base} is not an app: it has no acap.json.`);
  const problems = [];
  const dash = String.fromCharCode(0x2014);
  for (const f of await files('', [], base)) {
    if (!/\.(js|mjs|css|html|md|json|rs|toml|txt)$/.test(f) || f.startsWith('docs/')) continue;
    const text = await readFile(join(base, f), 'utf8');
    text.split('\n').forEach((line, i) => {
      const at = `${f}:${i + 1}`;
      if (line.includes(dash)) problems.push(`${at}: an em dash`);
      if (f.startsWith('ui/') || f.startsWith('gallery/') || (folder && f.startsWith('page/'))) {
        for (const m of line.matchAll(/https?:\/\/[^\s'"`)<>]+/g)) if (!/^https?:\/\/(localhost|127\.0\.0\.1|x)([:/]|$)/.test(m[0]) && !/example\.com/.test(m[0]) && !m[0].startsWith('http://www.w3.org/')) problems.push(`${at}: an outside address, ${m[0]}`);
      }
      // A page of an app reads through the kit, which adds what the camera needs to every request.
      if (folder && f.startsWith('page/') && f.endsWith('.js') && /(^|[^.\w])fetch\s*\(/.test(line)) problems.push(`${at}: a bare fetch; use get() or send() from ./kit/kit.js`);
      if (f.endsWith('.html')) {
        if (/<script(?![^>]*\ssrc=)[^>]*>/i.test(line)) problems.push(`${at}: an inline script`);
        if (/\son[a-z]+\s*=/i.test(line)) problems.push(`${at}: an inline event attribute`);
        if (/\sstyle\s*=/i.test(line) || /<style[\s>]/i.test(line)) problems.push(`${at}: an inline style (the kit keeps styles in stylesheets)`);
      }
    });
  }
  if (problems.length) { console.error(problems.join('\n')); console.error(`check: ${problems.length} problem(s)`); process.exit(1); }
  console.log(folder ? `check: ${base} has no outside addresses, no inline scripts, no bare fetch, no em dashes` : 'check: no outside addresses, no inline scripts, no em dashes');
}

// ---------- main

const [cmd, arg] = process.argv.slice(2);
if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  try {
    if (cmd === 'gallery') {
      const port = Number(arg) || 5180;
      await serve(port);
      console.log(`The gallery is on http://localhost:${port}/gallery/  (Ctrl+C stops it)`);
    } else if (cmd === 'docs') await docs();
    else if (cmd === 'check') await check(arg);
    else if (cmd === 'doctor') await (await import('./doctor.mjs')).doctor();
    else if (cmd === 'uicheck') await (await import('./uicheck.mjs')).run(arg);
    else if (cmd === 'camcheck') await (await import('./camcheck.mjs')).run(arg, process.argv.slice(4));
    else if (cmd === 'new') await (await import('./site.mjs')).create(arg, process.argv.slice(4));
    else if (cmd === 'site') await (await import('./site.mjs')).site(arg);
    else if (cmd === 'pages') await (await import('./pages.mjs')).pages(process.argv.slice(3));
    else if (cmd === 'testusers') await (await import('./users.mjs')).testusers(arg, process.argv.slice(4));
    else if (cmd === 'levels') await (await import('./users.mjs')).levels(arg, process.argv.slice(4));
    else if (cmd === 'camask') await (await import('./users.mjs')).camask(arg, process.argv.slice(4));
    else if (cmd === 'page') await (await import('./app.mjs')).page(arg, process.argv.slice(4));
    else if (cmd === 'build') await (await import('./app.mjs')).build(arg, process.argv.slice(4));
    else if (cmd === 'deploy') await (await import('./app.mjs')).deploy(arg, process.argv.slice(4));
    else if (cmd === 'logs') await (await import('./app.mjs')).logs(arg, process.argv.slice(4));
    else if (cmd === 'fetch') await (await import('./app.mjs')).fetchPath(arg, process.argv[4], process.argv.slice(5));
    else if (cmd === 'license') await (await import('./license.mjs')).license(process.argv.slice(3));
    else { console.log('Use: node tools/acap.mjs doctor | gallery | docs | check | uicheck | pages | check <app> | page <app> [port] [--backend http://127.0.0.1:<port>] | new <folder> --name <app> --vendor <who> --vendor-id <id> | build <app> | deploy <app> | camcheck <app> | logs <app> | fetch <app> <path> | camask <app> </camera path> | site <app> | license keygen <file> | sign .. | read <key>'); process.exit(cmd ? 1 : 0); }
  } catch (e) {
    console.error(e.message || e);
    process.exit(1);
  }
}

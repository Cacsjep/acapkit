# acapkit

The website, with a guide, every element and component, the crates and the reference:
<https://cacsjep.github.io/acapkit/>

A new project: `node tools/acap.mjs new <folder> --name <app> --friendly "<Name>" --vendor "<who makes it>" --vendor-id <id>`. It comes with
the app, tests, instructions for agents, and GitHub workflows for the package, releases and a website.

With an AI agent it is one sentence: "Write an app for my Axis camera (ACAP) that ..., with the
instructions from https://cacsjep.github.io/acapkit/docs/llms.txt". That file tells the agent the
whole way: the tools on the machine (`node tools/acap.mjs doctor`), the questions to ask, the
project, the camera, GitHub with a website, and the signed download.

Everything a camera app (ACAP) is built from, in one place: the design, a library of web
components, the Rust crates behind them, the tools, and a template for a new app.

What is there (December 2026), each part checked in the gallery and, where it talks to a camera,
on a real one:

| For | On the page | In the app (Rust) |
| --- | --- | --- |
| Controls | `ak-switch`, `ak-check`, `ak-seg`, `ak-radio`, `ak-tabs`, `ak-field`, `ak-number`, `ak-slider`, `ak-select`, `ak-menu`, `ak-color`, `ak-date`, `ak-meter`, `ak-tiles`, `ak-table`, `ak-split`, `ak-dialog`, toasts, tooltips, `ak-icon`, `ak-spinner`, `ak-progress`, `ak-empty`, `ak-banner`, `ak-theme` | |
| Pages, routes, user levels | | `acapkit-http`, `acapkit-assets`, `acapkit-json`, `acapkit-sys` |
| Live video | `ak-live` (H.264 and H.265 decoded in a worker, MJPEG fallback), `ak-draw` (shapes on the picture) | |
| The camera's events | `ak-event-picker`, `ak-event-log` | `acapkit-event`, `acapkit-vapix` |
| Settings, in the app's own file or as camera parameters | `ak-params` | `acapkit-data` (`Settings`), `acapkit-param` |
| The user's files, in the app's folder or on the SD card | `ak-files` | `acapkit-data` (`Files`), `acapkit-storage` |
| Drawing into the video | | `acapkit-axo` (layers), `acapkit-cairo`, `acapkit-vdo` |
| Pan, tilt, zoom | `ak-ptz` | |
| Scene metadata, device state, a channel between apps (Device Data Hub, AXIS OS 12.11) | | `acapkit-datahub` |
| A model on the deep learning processor (larod) | | `acapkit-larod` |
| Pixels into a JPEG file and back (libjpeg-turbo) | | `acapkit-jpeg` |
| A license key of the app's vendor per device, a demo with an end, checked offline | `ak-license` | `acapkit-license` |
| About and log | `ak-status`, `ak-log` | |

`SPEC.md` says what is planned; `reference/` holds what is known about the
platform, with sources and measurements. `reference/compatibility.md` says what each part needs
from the device: the library, the manifest entry, the lowest AXIS OS.

```
node tools/acap.mjs gallery
```

opens the gallery on http://localhost:5180. It needs Node 20 or newer and nothing else, and it
works without an internet connection.

Use in a page:

```html
<link rel="stylesheet" href="acapkit/ui/design/kit.css">
<script type="module" src="acapkit/ui/kit.js"></script>

<ak-event-picker src="api/op/events"></ak-event-picker>
```

For AI agents: see `AGENTS.md`. The kit is written for agents first: `docs/llms.txt` is the
whole kit on one page. When something does not work or is missing, the fix goes to the kit as a
pull request; `CLAUDE.md` says how.

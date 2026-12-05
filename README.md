# acapkit

Gallery of every element and component, the crates' docs and the reference:
<https://cacsjep.github.io/acapkit/>

A new project: `node tools/acap.mjs new <folder> --name <app> --friendly "<Name>"`. It comes with
the app, tests, instructions for agents, and GitHub workflows for the package, releases and a website.

Everything a camera app (ACAP) is built from, in one place: the design, a library of web
components, the Rust crates behind them, the tools, and a template for a new app.

Status: early. The spec is written (`SPEC.md`), the design stylesheet and the first component,
the event picker, exist with fake data. The Rust crates follow in milestone 2.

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

For AI agents: see `AGENTS.md`.

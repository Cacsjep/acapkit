#!/usr/bin/env node
// The kit's one command.
//   node tools/acap.mjs gallery [port]   serve the gallery (default port 5180)
//   node tools/acap.mjs docs             write docs/components.json and docs/llms.txt from the source
//   node tools/acap.mjs check            scan for outside addresses, inline scripts and em dashes
//   node tools/acap.mjs uicheck          drive the gallery in a headless browser
import { readFile, writeFile, readdir, mkdir } from 'node:fs/promises';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { root, serve } from './lib.mjs';

async function files(dir, out = []) {
  for (const e of await readdir(join(root, dir), { withFileTypes: true })) {
    if (['node_modules', '.git', 'target', 'dist', 'build', 'out'].includes(e.name)) continue;
    const path = dir ? `${dir}/${e.name}` : e.name;
    if (e.isDirectory()) await files(path, out);
    else out.push(path);
  }
  return out;
}

// ---------- docs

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
  const lines = ['# acapkit', '', 'Web components and Rust crates for apps on Axis cameras (ACAPs).', 'Exact attributes, methods, events and routes of every tag: docs/components.json.', '', '## Start a new project', '', 'Run `node tools/acap.mjs new <folder> --name <appname> --friendly "<Name>" --about "<one sentence>"` in the kit.', 'It writes a project from template/: the app with routes for three user levels, its page, tests, CLAUDE.md for agents, and two GitHub workflows:', '`build.yml` packages the app on every push and makes a release on a tag v<version>; `pages.yml` publishes the app\'s website (download, install steps, what each user level can do) to GitHub Pages.', 'The kit comes in as the submodule acapkit/. Then: `node acapkit/tools/acap.mjs build .` and `deploy . --env camera.env`.', 'Do not set up a build, a manifest, a workflow or a website by hand: the kit has them.', '', '## Use in a page', '', '```html', '<link rel="stylesheet" href="acapkit/ui/design/kit.css">', '<script type="module" src="acapkit/ui/kit.js"></script>', '```', '', '## Rules an app must keep', '', '- Nothing is loaded from another host. No inline scripts: the camera forbids them.', '- Read from the backend with get() from acapkit/ui/kit.js, never with a bare fetch.', '- Attributes configure a tag, properties and methods drive it, DOM events report.', '- Paths are relative to the page: "api/op/..." for an operator, "api/admin/..." for an administrator, "api/view/..." for a viewer.', '', '## Components', ''];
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
    '- `watch(path, onEvent, onState)`: a stream of server-sent events that reconnects by itself. Returns a function that stops it.',
    '- `setFake(fn)`: answers requests from fake data, for building a page without a camera.',
    '- `toast(text, { kind, action, stay })`: a short message at the bottom. `kind` is "ok", "warn" or "bad".',
    '- `confirmDialog(question, { title, ok, cancel, danger })`: asks with a dialog; resolves to true or false.',
    '- `data-tip="text"` on any element: a tooltip, under the pointer and with the keyboard focus.',
    '- `data-confirm="Really delete?"` on a button: it must be pressed twice; the first press shows the question on it.',
    '- `openPopup(panel, anchor, options)`: places a panel beside an element, above everything.',
    '- `icon(name)`: an icon as an SVG string.',
    '- Classes of the design stylesheet: `screen`, `pane`, `surface`, `notch` (tl, tr, bl, br, tc, bc), `pill` (primary, danger, icon, small, tiny), `group`, `row`, `cap`, `hint`, `badge` (on, warn, bad), `in`, `pop`, `stagger`.',
    '- `density="default|comfortable|compact"` and `motion="off"` on any element apply to everything inside.', '');
  await writeFile(join(root, 'docs/llms.txt'), lines.join('\n'));
  console.log(`docs: ${list.length} component(s) written to docs/components.json and docs/llms.txt`);
}

// ---------- check

async function check() {
  const problems = [];
  const dash = String.fromCharCode(0x2014);
  for (const f of await files('')) {
    if (!/\.(js|mjs|css|html|md|json|rs|toml|txt)$/.test(f) || f.startsWith('docs/')) continue;
    const text = await readFile(join(root, f), 'utf8');
    text.split('\n').forEach((line, i) => {
      const at = `${f}:${i + 1}`;
      if (line.includes(dash)) problems.push(`${at}: an em dash`);
      if (f.startsWith('ui/') || f.startsWith('gallery/')) {
        for (const m of line.matchAll(/https?:\/\/[^\s'"`)<>]+/g)) if (!/^https?:\/\/(localhost|127\.0\.0\.1|x)([:/]|$)/.test(m[0]) && !/example\.com/.test(m[0]) && !m[0].startsWith('http://www.w3.org/')) problems.push(`${at}: an outside address, ${m[0]}`);
      }
      if (f.endsWith('.html')) {
        if (/<script(?![^>]*\ssrc=)[^>]*>/i.test(line)) problems.push(`${at}: an inline script`);
        if (/\son[a-z]+\s*=/i.test(line)) problems.push(`${at}: an inline event attribute`);
        if (/\sstyle\s*=/i.test(line) || /<style[\s>]/i.test(line)) problems.push(`${at}: an inline style (the kit keeps styles in stylesheets)`);
      }
    });
  }
  if (problems.length) { console.error(problems.join('\n')); console.error(`check: ${problems.length} problem(s)`); process.exit(1); }
  console.log('check: no outside addresses, no inline scripts, no em dashes');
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
    else if (cmd === 'check') await check();
    else if (cmd === 'uicheck') await (await import('./uicheck.mjs')).run(arg);
    else if (cmd === 'camcheck') await (await import('./camcheck.mjs')).run(arg, process.argv.slice(4));
    else if (cmd === 'new') await (await import('./site.mjs')).create(arg, process.argv.slice(4));
    else if (cmd === 'site') await (await import('./site.mjs')).site(arg);
    else if (cmd === 'pages') await (await import('./pages.mjs')).pages(process.argv.slice(3));
    else if (cmd === 'testusers') await (await import('./users.mjs')).testusers(arg, process.argv.slice(4));
    else if (cmd === 'levels') await (await import('./users.mjs')).levels(arg, process.argv.slice(4));
    else if (cmd === 'camask') await (await import('./users.mjs')).camask(arg, process.argv.slice(4));
    else if (cmd === 'build') await (await import('./app.mjs')).build(arg);
    else if (cmd === 'deploy') await (await import('./app.mjs')).deploy(arg, process.argv.slice(4));
    else if (cmd === 'logs') await (await import('./app.mjs')).logs(arg, process.argv.slice(4));
    else if (cmd === 'fetch') await (await import('./app.mjs')).fetchPath(arg, process.argv[4], process.argv.slice(5));
    else { console.log('Use: node tools/acap.mjs gallery | docs | check | uicheck | pages | new <folder> --name <app> | build <app> | deploy <app> | camcheck <app> | logs <app> | fetch <app> <path> | camask <app> </camera path> | site <app>'); process.exit(cmd ? 1 : 0); }
  } catch (e) {
    console.error(e.message || e);
    process.exit(1);
  }
}

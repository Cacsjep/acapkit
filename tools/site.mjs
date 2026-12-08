// What goes to GitHub Pages, and starting a new project.
//   node tools/acap.mjs new <folder> --name <appname> --friendly "<Name>" --vendor "<who makes it>" --vendor-id <id> [--port <number>] [--about "<sentence>"] [--kit <git address>]
//   node tools/acap.mjs site <app folder>     the app's website into <app>/build/site
import { execFileSync, spawnSync } from 'node:child_process';
import { cp, mkdir, readFile, readdir, rm, writeFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { root } from './lib.mjs';
import { offer } from './site/release.js';

const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);

// ---------- an app's website

export async function site(dirArg) {
  const dir = resolve(dirArg || '.');
  const c = JSON.parse(await readFile(join(dir, 'acap.json'), 'utf8'));
  const cargo = await readFile(join(dir, 'Cargo.toml'), 'utf8');
  const about = /^description\s*=\s*"(.*)"\s*$/m.exec(cargo)?.[1] || '';
  // The route table comes from the app itself, built for this machine: no camera and no container needed.
  const r = spawnSync('cargo', ['run', '-q', '-p', c.package, '--', '--describe'], { cwd: dir, encoding: 'utf8' });
  if (r.status !== 0) throw new Error(`The app could not describe itself:\n${r.stderr}`);
  const d = JSON.parse(r.stdout);
  const repo = process.env.GITHUB_REPOSITORY || '';
  // The download is the package of the latest release, the signed one when the release holds one.
  // The page asks again when it is opened (tools/site/site.js), so this is only its first state.
  let o = { version: '', url: `https://github.com/${repo}/releases/latest`, signed: false };
  if (repo) {
    try {
      const answer = await fetch(`https://api.github.com/repos/${repo}/releases/latest`, { headers: { Accept: 'application/vnd.github+json', 'User-Agent': 'acapkit', ...(process.env.GITHUB_TOKEN ? { Authorization: `Bearer ${process.env.GITHUB_TOKEN}` } : {}) } });
      if (answer.ok) o = offer(await answer.json(), repo);
    } catch { /* no network or no release yet: the link leads to the releases */ }
  }
  const out = join(dir, 'build/site');
  await rm(out, { recursive: true, force: true });
  await mkdir(out, { recursive: true });
  await cp(join(root, 'ui/design'), join(out, 'design'), { recursive: true });
  for (const f of ['site.css', 'site.js', 'release.js']) await cp(join(root, 'tools/site', f), join(out, f));
  // Pictures, and videos: a file "<what it shows>.video" holds the https address of a video that
  // lies elsewhere (a video is too large for the repository). Both in the order of their names.
  const shots = existsSync(join(dir, 'site')) ? (await readdir(join(dir, 'site'))).filter((f) => /\.(png|jpg|jpeg|webp|video)$/i.test(f)).sort() : [];
  const videos = new Map();
  for (const f of shots) {
    if (!/\.video$/i.test(f)) { await cp(join(dir, 'site', f), join(out, f)); continue; }
    const address = (await readFile(join(dir, 'site', f), 'utf8')).trim();
    if (!/^https:\/\/[^\s"<>]+$/.test(address)) throw new Error(`site/${f}: it must hold one https address of a video and nothing else`);
    videos.set(f, address);
  }
  const said = (f) => `${c.friendlyName}: ${f.replace(/\.[a-z]+$/i, '').replaceAll('-', ' ')}`;
  const word = { viewer: 'Viewer', operator: 'Operator', admin: 'Administrator' };
  // The list of routes with their user levels. An app whose users never call it leaves it out: "siteRoutes": false in acap.json.
  const levels = c.siteRoutes === false ? '' : `<section>
          <div class="cap">What each user level can do</div>
          <div class="group">
            ${d.routes.map((x) => `<div class="row"><span class="grow">${esc(x.about)}<span class="sub mono">${esc(x.method)} ${esc(x.path)}</span></span><span class="badge">${word[x.level] || esc(x.level)}</span></div>`).join('\n            ')}
          </div>
          <p class="hint">The camera checks the user. The app never sees a password.</p>
        </section>`;
  const html = `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>${esc(c.friendlyName)}</title>
  <meta name="description" content="${esc(about)}">
  <link rel="icon" href="data:,">
  <link rel="stylesheet" href="design/kit.css">
  <link rel="stylesheet" href="site.css">
  <script type="module" src="site.js"></script>
</head>
<body${repo ? ` data-repo="${esc(repo)}"` : ''}>
  <div class="screen">
    <div class="pane">
      <div class="surface"><div class="scroll pad"><main class="stagger">
        <header>
          <h1>${esc(c.friendlyName)}</h1>
          <p class="sec lead-text">${esc(about)}</p>
          <div class="wrap">
            ${repo ? `<a class="pill primary" id="download" href="${esc(o.url)}">Download version ${esc(o.version || d.version)}</a><a class="pill" href="https://github.com/${esc(repo)}">Source</a><span class="badge on" id="signed"${o.signed ? '' : ' hidden'}>Signed</span>` : `<span class="badge">Version ${esc(d.version)}</span>`}
            <span class="badge">AXIS OS ${esc(c.minOs)} and newer</span>${[].concat(c.arch || 'aarch64').map((a) => `<span class="badge">${esc(a)}</span>`).join('')}
          </div>
        </header>
        ${shots.map((f) => (videos.has(f) ? `<video class="shot" src="${esc(videos.get(f))}" controls autoplay muted loop playsinline preload="metadata" aria-label="${esc(said(f))}"></video>` : `<img class="shot" src="${esc(f)}" alt="${esc(said(f))}">`)).join('\n        ')}
        <section>
          <div class="cap">Install</div>
          <div class="group">
            <div class="row"><span class="grow">1. Download the .eap file${repo ? ' from the latest release' : ''}.</span></div>
            <div class="row"><span class="grow">2. In the camera's web page open Apps<span id="unsigned"${o.signed ? ' hidden' : ''}>, switch on "Allow unsigned apps"</span>, choose "Add app" and pick the file.</span></div>
            <div class="row"><span class="grow">3. Start the app and press "Open".</span></div>
          </div>
        </section>
        ${levels}
      </main></div></div>
      <div class="notch tl"><span class="pill lead">${esc(c.friendlyName)}</span></div>${repo ? `
      <div class="notch tr"><a class="pill small" href="https://github.com/${esc(repo)}">GitHub</a></div>` : ''}
    </div>
  </div>
</body>
</html>
`;
  await writeFile(join(out, 'index.html'), html);
  console.log(`site: ${join(dir, 'build/site')} (${d.routes.length} routes, ${shots.length - videos.size} pictures${videos.size ? `, ${videos.size} video${videos.size > 1 ? 's' : ''}` : ''}${repo ? `, the download is ${o.signed ? 'the signed package' : o.url.endsWith('.eap') ? 'the unsigned package' : 'the list of releases'}` : ''})`);
}

// ---------- a new project

const flag = (args, name, fallback) => { const i = args.indexOf('--' + name); return i >= 0 && args[i + 1] ? args[i + 1] : fallback; };

async function copyTemplate(from, to, words) {
  await mkdir(to, { recursive: true });
  for (const e of await readdir(from, { withFileTypes: true })) {
    const a = join(from, e.name);
    const b = join(to, e.name);
    if (e.isDirectory()) await copyTemplate(a, b, words);
    else {
      let text = await readFile(a, 'utf8');
      for (const [k, v] of Object.entries(words)) text = text.replaceAll(k, v);
      await writeFile(b, text);
    }
  }
}

export async function create(folderArg, args) {
  if (!folderArg) throw new Error('Use: node tools/acap.mjs new <folder> --name <appname> --friendly "<Name>" --vendor "<who makes it>" --vendor-id <id> [--port <number>] [--about "<sentence>"]');
  const folder = resolve(folderArg);
  if (existsSync(folder) && (await readdir(folder)).length) throw new Error(`${folder} is not empty.`);
  const name = flag(args, 'name', '');
  // No "_": the camera turns it into a dot in its own parameter pages (param.cgi then answers
  // "Error setting 'root.Foo.bar...'"), and its settings dialog shows only "Oops".
  if (!/^[a-z][a-z0-9]{1,25}$/.test(name)) throw new Error('--name is the app\'s name on the camera: lower-case letters and digits, starting with a letter, at most 26 signs. No "_" and no "-": the camera\'s own parameter pages break on them.');
  // Who makes the app is the author's to say: an app must not go out under someone else's name.
  const vendor = flag(args, 'vendor', '');
  const vendorId = flag(args, 'vendor-id', '');
  if (!vendor) throw new Error('--vendor is missing: who makes the app, as the camera shows it beside the app. A name or an address, such as --vendor "Example Ltd".');
  // Manifest schema 2 takes ten hexadecimal digits only (^[A-Fa-f0-9]{10}$), and the signing
  // service and the Developer Mode app of AXIS OS 13 compare it with the id Axis gave.
  if (!/^[A-Fa-f0-9]{10}$/.test(vendorId)) throw new Error('--vendor-id is missing or not an id: it is ten hexadecimal digits (0-9, a-f), such as 0a1b2c3d4e. Axis gives it out: to partners in the ACAP Service Portal, to everyone else with the signing service (https://www.axis.com/support/acap-signing). Until the user has one, any ten such digits build and install on AXIS OS 11 and 12; change "vendorId" in acap.json before the first package is signed.');
  // Every app on a camera listens on a local port of its own. Without --port it is worked out
  // from the name, so two apps rarely meet; say --port when they do.
  const port = flag(args, 'port', String(2800 + [...name].reduce((sum, ch) => (sum * 31 + ch.charCodeAt(0)) % 1000, 7)));
  if (!/^\d{4,5}$/.test(port) || Number(port) <= 1024 || Number(port) > 65535) throw new Error('--port is the local port of the app, a number above 1024.');
  const words = {
    __NAME__: name,
    __FRIENDLY__: flag(args, 'friendly', name),
    __ABOUT__: flag(args, 'about', 'An app for Axis cameras.').replaceAll('"', "'"),
    __PORT__: port,
    __VENDOR_ID__: vendorId,
    __VENDOR__: vendor.replaceAll('"', "'"),
    __YEAR__: String(new Date().getFullYear()),
  };
  await copyTemplate(join(root, 'template'), folder, words);
  const git = (a, opts = {}) => execFileSync('git', a, { cwd: folder, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], ...opts });
  git(['init', '-q', '-b', 'main']);
  // The kit comes in as a submodule: crates, UI and tools from one checkout, also in the build container and on GitHub.
  // Without --kit the address is where this copy of the kit came from.
  let kit = flag(args, 'kit', '');
  if (!kit) {
    try { const from = execFileSync('git', ['remote', 'get-url', 'origin'], { cwd: root, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim(); if (/^https:\/\/[^@]+$/.test(from)) kit = from; } catch { /* the kit has no origin */ }
  }
  if (kit) git(['submodule', 'add', '-q', kit, 'acapkit']);
  else git(['-c', 'protocol.file.allow=always', 'submodule', 'add', '-q', root.replaceAll('\\', '/'), 'acapkit']);
  console.log(`A new app "${name}" is in ${folder}. It listens on the local port ${port}; every app on a camera needs a port of its own.`);
  if (!kit) console.log('The kit was added from this folder. Before the first push, point it at the kit\'s repository:\n  git submodule set-url acapkit <address of acapkit>');
  console.log(`Next:\n  cd ${folderArg}\n  node acapkit/tools/acap.mjs build .\n  node acapkit/tools/acap.mjs deploy . --env <camera.env>`);
}

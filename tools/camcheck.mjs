// Opens an installed app's page on the camera in a headless browser, as the account of camera.env,
// and reports what the browser says: console errors (also what the camera's content security
// policy blocks), failed requests, and a picture. The password is given to the browser only when
// the camera asks for it; it is never printed.
// It only reads: nothing on the camera is changed. With --write it also tries what changes
// something and puts it back: a file is sent to every <ak-files> and removed again, and the
// demo routes and settings of the kit's example app are used.
//   node tools/acap.mjs camcheck <app folder> [--env <camera.env>] [--write]
import { spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { tmpdir } from 'node:os';
import { BROWSERS, root } from './lib.mjs';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export async function run(dirArg, args) {
  const dir = resolve(dirArg || '.');
  const app = JSON.parse(await readFile(join(dir, 'acap.json'), 'utf8'));
  const at = args.indexOf('--env');
  const envFile = at >= 0 ? resolve(args[at + 1]) : [join(dir, 'camera.env'), join(root, 'camera.env')].find(existsSync);
  if (!envFile || !existsSync(envFile)) throw new Error('camera.env is missing. Name it with --env.');
  const cam = {};
  for (const line of (await readFile(envFile, 'utf8')).split(/\r?\n/)) {
    const m = /^\s*([A-Za-z_]+)\s*[:=]\s*(.*)$/.exec(line);
    if (m) cam[m[1].toLowerCase()] = m[2].trim();
  }
  const write = args.includes('--write');
  console.log(write ? 'camcheck --write: files are sent and removed again, and the example\'s demo routes and settings are used' : 'camcheck: reading only, nothing on the camera is changed (--write also tries uploads and changes)');
  const exe = BROWSERS.find((p) => p && existsSync(p));
  if (!exe) throw new Error('No browser found. Set ACAPKIT_BROWSER.');
  // Nothing that names the camera is printed: not its address, not its serial number (which is
  // also in its host name). Everything this check prints goes through here.
  const hide = (text) => String(text).replaceAll(cam.ip, '<camera>').replace(/axis-[0-9a-f]{12}/gi, '<camera>').replace(/[0-9A-F]{12}/g, '<serial>');
  const print = console.log;
  console.log = (...parts) => print(...parts.map(hide));
  const debug = 9392;
  const profile = await mkdtemp(join(tmpdir(), 'acapkit-cam-'));
  const out = join(root, 'out/camcheck');
  await mkdir(out, { recursive: true });
  const browser = spawn(exe, ['--headless=new', ...(args.includes('--gpu') ? [] : ['--disable-gpu']), '--ignore-certificate-errors', '--no-first-run', '--no-default-browser-check', '--disable-extensions', '--disable-component-extensions-with-background-pages', '--disable-backgrounding-occluded-windows', '--disable-renderer-backgrounding', `--remote-debugging-port=${debug}`, `--user-data-dir=${profile}`, '--window-size=1100,900', 'about:blank'], { stdio: 'ignore' });
  let ws;
  for (let i = 0; i < 60 && !ws; i++) {
    await sleep(200);
    try { ws = new WebSocket((await (await fetch(`http://127.0.0.1:${debug}/json`)).json()).find((t) => t.type === 'page').webSocketDebuggerUrl); } catch { /* not up yet */ }
  }
  if (!ws) throw new Error('The browser did not start.');
  await new Promise((r) => ws.addEventListener('open', r));
  let id = 0;
  const waits = new Map();
  const said = [];
  const send = (method, params = {}) => new Promise((ok, fail) => { waits.set(++id, (d) => (d.error ? fail(new Error(method + ': ' + d.error.message)) : ok(d.result))); ws.send(JSON.stringify({ id, method, params })); });
  ws.addEventListener('message', (m) => {
    const d = JSON.parse(m.data);
    if (d.id && waits.has(d.id)) { waits.get(d.id)(d); waits.delete(d.id); }
    if (d.method === 'Fetch.authRequired') send('Fetch.continueWithAuth', { requestId: d.params.requestId, authChallengeResponse: { response: 'ProvideCredentials', username: cam.username, password: cam.password } }).catch(() => {});
    if (d.method === 'Fetch.requestPaused') send('Fetch.continueRequest', { requestId: d.params.requestId }).catch(() => {});
    if (d.method === 'Runtime.exceptionThrown') said.push('exception: ' + (d.params.exceptionDetails.exception?.description || d.params.exceptionDetails.text));
    if (d.method === 'Runtime.consoleAPICalled' && ['error', 'warning'].includes(d.params.type)) said.push(`console ${d.params.type}: ` + d.params.args.map((a) => a.value ?? a.description).join(' '));
    if (d.method === 'Log.entryAdded' && ['error', 'warning'].includes(d.params.entry.level)) said.push(`${d.params.entry.source} ${d.params.entry.level}: ${d.params.entry.text}${d.params.entry.url ? ' (' + d.params.entry.url + ')' : ''}`);
    if (d.method === 'Network.responseReceived' && d.params.response.status >= 400 && d.params.response.status !== 401) said.push(`${d.params.response.status} for ${d.params.response.url}`);
  });
  const ev = async (expression) => {
    const r = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) throw new Error('in page: ' + (r.exceptionDetails.exception?.description || r.exceptionDetails.text));
    return r.result.value;
  };
  const shot = async (name) => writeFile(join(out, name + '.png'), Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).data, 'base64'));
  let failure = null;
  try {
    await send('Runtime.enable'); await send('Log.enable'); await send('Network.enable'); await send('Page.enable');
    await send('Fetch.enable', { handleAuthRequests: true });
    // The page must count as visible: a hidden page gets no animation frames, and the live picture stops in a hidden tab.
    await send('Page.bringToFront');
    await send('Emulation.setFocusEmulationEnabled', { enabled: true });
    await send('Page.navigate', { url: `${args.includes('--http') ? 'http' : 'https'}://${cam.ip}/local/${app.name}/ui/?n=${Date.now().toString(36)}` });
    await sleep(5000);
    console.log('title: ' + (await ev('document.title')));
    console.log('page text:\n' + (await ev(`document.querySelector('main')?.innerText || document.body.innerText`)).split('\n').filter(Boolean).map((l) => '  ' + l).join('\n'));
    const picker = await ev(`(() => { const p = document.querySelector('ak-event-picker'); return p ? { defined: !!customElements.get('ak-event-picker'), styled: p.shadowRoot ? getComputedStyle(p.shadowRoot.querySelector('.field')).borderRadius : null } : null; })()`);
    console.log('picker: ' + JSON.stringify(picker));
    await shot(app.name + '-page');
    if (picker?.defined) {
      await ev(`document.querySelector('ak-event-picker').open()`);
      await sleep(2500);
      console.log('events listed in the dialog: ' + (await ev(`document.querySelector('ak-event-picker').shadowRoot.querySelectorAll('.opt').length`)));
      await shot(app.name + '-picker');
      await ev(`document.querySelector('ak-event-picker').close()`);
    }
    // The live picture: wait for it to play, then read its figures over a few seconds.
    if (await ev(`!!document.querySelector('ak-live')`)) {
      const live = `document.querySelector('ak-live')`;
      await send('Page.bringToFront');
      for (let i = 0; i < 40 && (await ev(`${live}.state`)) !== 'playing'; i++) await sleep(500);
      console.log('live: ' + (await ev(`${live}.state + ' ' + ${live}.error`)));
      await sleep(3500);
      console.log('live figures: ' + JSON.stringify(await ev(`${live}.stats`)));
      // Overlays the app draws: the colour in the middle of the picture before and after the demo
      // mark is switched on, and at the badge top left. The picture is the stream as the browser got it.
      if (write && await ev(`fetch('../api/view/overlays', { cache: 'no-store' }).then((r) => r.ok, () => false)`)) {
        const colour = (x, y) => ev(`${live}.snapshot().then((b) => createImageBitmap(b)).then((bmp) => { const c = document.createElement('canvas'); c.width = bmp.width; c.height = bmp.height; const g = c.getContext('2d'); g.drawImage(bmp, 0, 0); const d = g.getImageData(Math.round(bmp.width * ${x}), Math.round(bmp.height * ${y}), 1, 1).data; return 'rgb ' + d[0] + ' ' + d[1] + ' ' + d[2]; }, (e) => 'failed: ' + e.message)`);
        const said = () => ev(`fetch('../api/view/overlays', { cache: 'no-store' }).then((r) => r.text())`);
        console.log('overlays: ' + (await said()));
        console.log('middle without the mark: ' + (await colour(0.5, 0.5)) + ' / in the badge (left end): ' + (await colour(0.03, 0.0775)));
        await ev(`fetch('../api/op/demo/mark?on=true', { method: 'POST' }).then((r) => r.status)`);
        await sleep(2000);
        console.log('middle with the mark (magenta is 255 0 255): ' + (await colour(0.5, 0.5)) + ' / just outside it: ' + (await colour(0.5, 0.58)));
        console.log('overlays: ' + (await said()));
        await shot(app.name + '-overlay');
        await ev(`fetch('../api/op/demo/mark?on=false', { method: 'POST' }).then((r) => r.status)`);
        await sleep(1500);
        console.log('middle after hiding it: ' + (await colour(0.5, 0.5)));
      }
      console.log('live size: ' + JSON.stringify(await ev(`${live}.size`)));
      await ev(`${live}.shadowRoot.querySelector('[data-do=source]').click()`);
      await sleep(400);
      console.log('source list: ' + (await ev(`[...${live}.shadowRoot.querySelectorAll('.menu .opt')].map((o) => o.textContent.trim()).join(', ') || 'empty'`)));
      for (const type of ['keyDown', 'keyUp']) await send('Input.dispatchKeyEvent', { type, key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
      console.log('live snapshot: ' + (await ev(`${live}.snapshot().then((b) => b.type + ' ' + b.size + ' bytes', (e) => 'failed: ' + e.message)`)));
      await shot(app.name + '-live-picture');
      // A filter in the worker that decodes: the kit's outlines, which leave most of the picture black.
      if (await ev(`${live}.stats?.path === 'worker'`)) {
        const light = () => ev(`${live}.snapshot().then((b) => createImageBitmap(b)).then((bmp) => { const c = document.createElement('canvas'); c.width = 64; c.height = 36; const g = c.getContext('2d'); g.drawImage(bmp, 0, 0, 64, 36); const d = g.getImageData(0, 0, 64, 36).data; let sum = 0; for (let i = 0; i < d.length; i += 4) sum += d[i] * 0.299 + d[i + 1] * 0.587 + d[i + 2] * 0.114; return Math.round(sum / (d.length / 4)); })`);
        const before = await light();
        await ev(`${live}.setAttribute('filter', 'kit/components/live/filters/edges.js')`);
        for (let i = 0; i < 20 && !(await ev(`${live}.filtering || ${live}.filterError !== ''`)); i++) await sleep(250);
        await sleep(2500);
        console.log('live filter (outlines): ' + (await ev(`${live}.filtering ? 'draws' : 'left out: ' + ${live}.filterError`)) + ', mean light of the picture ' + before + ' before and ' + (await light()) + ' with it (0 is black, 255 white)');
        console.log('live figures with the filter: ' + JSON.stringify(await ev(`${live}.stats`)));
        await shot(app.name + '-live-filter');
        await ev(`${live}.removeAttribute('filter')`);
        await sleep(800);
        console.log('live filter taken away: mean light ' + (await light()));
      }
      if (process.argv.includes('--h265')) {
        await ev(`${live}.setSource({ codec: 'h265' })`);
        await sleep(6000);
        console.log('live h265: ' + (await ev(`${live}.state + ' ' + ${live}.error`)) + ' ' + JSON.stringify(await ev(`${live}.stats`)));
        await ev(`${live}.setSource({ codec: 'h264' })`);
      }
      if (process.argv.includes('--mjpeg')) {
        await ev(`${live}.setAttribute('path', 'mjpeg')`);
        await sleep(5000);
        console.log('live mjpeg: ' + (await ev(`${live}.state + ' ' + ${live}.error`)) + ' ' + JSON.stringify(await ev(`${live}.stats`)));
        await ev(`${live}.removeAttribute('path')`);
      }
      await ev(`${live}.stop()`);
    }
    // The example's own events: a real click on the switch, then the event watched live in the insight.
    if (write && await ev(`!!document.getElementById('switch')`)) {
      const at = await ev(`(() => { const b = document.getElementById('switch'); b.scrollIntoView({ block: 'center' }); const r = b.getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; })()`);
      for (const type of ['mousePressed', 'mouseReleased']) await send('Input.dispatchMouseEvent', { type, x: at.x, y: at.y, button: 'left', clickCount: 1 });
      await sleep(1500);
      console.log('the switch after a click: ' + (await ev(`document.getElementById('switch').textContent + ' / ' + (document.getElementById('said').textContent || 'no error')`)));
      await ev(`document.querySelector('ak-event-picker').inspect('tnsaxis:CameraApplicationPlatform/AkEvents/DemoSwitch')`);
      await sleep(3000);
      console.log('live in the insight: ' + (await ev(`(() => { const l = document.querySelector('ak-event-picker').shadowRoot.querySelector('.live'); return l ? l.dataset.state + ' | ' + l.innerText.split(String.fromCharCode(10)).join(' ') : 'no live section'; })()`)));
      await ev(`fetch('../api/op/demo/switch?on=false', { method: 'POST' }).then((r) => r.status)`);
      await sleep(1500);
      console.log('after switching off: ' + (await ev(`document.querySelector('ak-event-picker').shadowRoot.querySelector('.live').innerText.split(String.fromCharCode(10)).join(' ')`)));
      await shot(app.name + '-live');
      // The log beside the picker, and the status rows.
      await ev(`document.getElementById('log').value = { topic: 'tnsaxis:CameraApplicationPlatform/AkEvents/DemoSwitch', filter: {} }`);
      await sleep(1500);
      await ev(`fetch('../api/op/demo/switch?on=true', { method: 'POST' }).then((r) => r.status)`);
      await sleep(1500);
      console.log('event log: ' + (await ev(`document.getElementById('log').innerText.split(String.fromCharCode(10)).join(' | ')`)));
      await ev(`fetch('../api/op/demo/switch?on=false', { method: 'POST' }).then((r) => r.status)`);
      console.log('status rows: ' + (await ev(`[...document.querySelectorAll('ak-status .row')].map((r) => r.innerText.split(String.fromCharCode(10)).join(' = ')).join(' | ')`)).replace(/[0-9A-F]{12}/g, '<serial>'));
    }
    // The settings form: what is kept, a real click on a switch, and what is kept afterwards.
    if (await ev(`!!document.querySelector('ak-params')`)) {
      // The insight dialog may still be open from the step before: a press beside it would only close it.
      for (const type of ['keyDown', 'keyUp']) await send('Input.dispatchKeyEvent', { type, key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
      await sleep(600);
      // Where the first form of the page reads, at the level every user reaches: not every app keeps its settings at api/.../settings.
      const kept = () => ev(`fetch((document.querySelector('ak-params').getAttribute('src') || '../api/admin/settings').replace(/api.(admin|op)./, 'api/view/'), { cache: 'no-store' }).then((r) => r.json()).then((d) => JSON.stringify(d.values), (e) => 'failed: ' + e.message)`);
      console.log('settings kept before: ' + (await kept()));
      console.log('settings rows: ' + (await ev(`[...document.querySelectorAll('ak-params .row')].map((r) => r.dataset.key || r.innerText).join(', ')`)));
      const sw = await ev(`(() => { const b = document.querySelector('ak-params [data-key=loud] ak-switch'); if (!b) return null; b.scrollIntoView({ block: 'center' }); const r = b.getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; })()`);
      if (sw && write) {
        for (const type of ['mousePressed', 'mouseReleased']) await send('Input.dispatchMouseEvent', { type, x: sw.x, y: sw.y, button: 'left', clickCount: 1 });
        await sleep(1500);
        console.log('the row after a click: ' + (await ev(`(() => { const r = document.querySelector('ak-params [data-key=loud]'); return (r.dataset.state || 'no state') + ' / ' + r.querySelector('.sub').textContent; })()`)));
        console.log('settings kept after: ' + (await kept()));
        console.log('the number field: ' + (await ev(`(() => { const n = document.querySelector('ak-params ak-number'); const i = n.querySelector('input'); return 'disabled ' + i.disabled + ', opacity ' + getComputedStyle(n).opacity + '/' + getComputedStyle(i).opacity + ', colour ' + getComputedStyle(i).color; })()`)));
        await shot(app.name + '-settings');
      }
    }
    // The user's files: 5 MB sent in pieces through the proxy, fetched again and compared, renamed, removed.
    if (await ev(`!!document.querySelector('ak-files')`)) {
      const F = `document.querySelector('ak-files')`;
      await ev(`${F}.scrollIntoView({ block: 'center' })`);
      console.log('files before: ' + (await ev(`${F}.files.map((f) => f.name + ' ' + f.size).join(', ') || 'none'`)) + ' / limits ' + (await ev(`JSON.stringify(${F}.limits)`)));
      if (write) {
        // The addresses are the component's own, so that what is sent is also what is removed.
        const base = (await ev(`${F}.getAttribute('src') || '../api/admin/files'`)).split('?')[0];
        const t0 = Date.now();
        await ev(`(() => { const b = new Uint8Array(5 * 1024 * 1024 + 123); for (let i = 0; i < b.length; i++) b[i] = (i * 31 + (i >> 8)) & 255; window.__sent = b; window.__ferr = []; ${F}.addEventListener('error', (e) => window.__ferr.push(e.detail)); ${F}.upload([new File([b], 'check clip.bin')]); })()`);
        for (let i = 0; i < 120 && !(await ev(`${F}.files.some((f) => f.name === 'check clip.bin') || window.__ferr.length > 0`)); i++) await sleep(500);
        console.log('upload: ' + (await ev(`window.__ferr.join(' | ') || (${F}.files.find((f) => f.name === 'check clip.bin')?.size + ' bytes listed')`)) + ' after ' + ((Date.now() - t0) / 1000).toFixed(1) + ' s');
        await shot(app.name + '-files');
        console.log('download: ' + (await ev(`fetch(${JSON.stringify(base)} + '/check%20clip.bin', { cache: 'no-store' }).then(async (r) => { const b = new Uint8Array(await r.arrayBuffer()); let same = b.length === window.__sent.length; for (let i = 0; same && i < b.length; i++) same = b[i] === window.__sent[i]; return r.status + ' ' + r.headers.get('content-type') + ' / ' + r.headers.get('content-disposition') + ' / ' + b.length + ' bytes, ' + (same ? 'the same as sent' : 'DIFFERENT'); }, (e) => 'failed: ' + e.message)`)));
        console.log('too large: ' + (await ev(`(() => { ${F}.upload([new File([new Uint8Array(9 * 1024 * 1024)], 'huge.bin')]); return ${F}.querySelector('.row[data-id] .ak-bad')?.textContent || 'not refused'; })()`)));
        console.log('rename: ' + (await ev(`fetch(${JSON.stringify(base)} + '/check%20clip.bin?to=renamed.bin', { method: 'POST' }).then((r) => r.status)`)) + ', remove: ' + (await ev(`fetch(${JSON.stringify(base)} + '/renamed.bin', { method: 'DELETE' }).then((r) => r.status)`)));
        // A file that was not refused as too large must not stay behind.
        await ev(`${F}.reload()`);
        await sleep(800);
        if (await ev(`${F}.files.some((f) => f.name === 'huge.bin')`)) console.log('huge.bin was taken (the app allows 9 MB); removed: ' + (await ev(`fetch(${JSON.stringify(base)} + '/huge.bin', { method: 'DELETE' }).then((r) => r.status)`)));
      }
      await ev(`${F}.reload()`);
      await sleep(1000);
      console.log('files after: ' + (await ev(`${F}.files.map((f) => f.name + ' ' + f.size).join(', ') || 'none'`)));
    }
    // Camera parameters as a form: read, changed by the form, and changed behind its back through the camera's own address.
    if (await ev(`!!document.getElementById('camparams')`)) {
      const P = `document.getElementById('camparams')`;
      for (let i = 0; i < 40 && !(await ev(`${P}.querySelectorAll('.row[data-key]').length`)); i++) await sleep(250);
      console.log('camera parameters: ' + (await ev(`[...${P}.querySelectorAll('.row[data-key]')].map((r) => r.dataset.key + ' = ' + (r.querySelector('.val')?.textContent ?? r.lastElementChild.value ?? r.lastElementChild.checked)).join(' | ') || ${P}.textContent`)));
      console.log('kept by the camera: ' + (await ev(`fetch('../api/view/params', { cache: 'no-store' }).then((r) => r.text())`)));
      const own = (await ev(`fetch('/axis-cgi/param.cgi?action=list&group=root.Akevents', { cache: 'no-store' }).then((r) => r.text())`)).trim().split('\n').join(' | ');
      console.log('param.cgi says: ' + own);
      if (write && await ev(`!!${P}.querySelector('.row[data-key=Greeting] ak-field')`)) {
        const word = 'hello ' + (Date.now() % 1000);
        await ev(`(() => { const f = ${P}.querySelector('.row[data-key=Greeting] ak-field'); f.value = ${JSON.stringify(word)}; f.dispatchEvent(new CustomEvent('change', { detail: ${JSON.stringify(word)}, bubbles: true })); })()`);
        await sleep(1500);
        console.log('after the form set "' + word + '": row ' + (await ev(`${P}.querySelector('.row[data-key=Greeting]').dataset.state + ' / ' + ${P}.querySelector('.row[data-key=Greeting] .sub').textContent`)) + ', param.cgi ' + (await ev(`fetch('/axis-cgi/param.cgi?action=list&group=root.Akevents.Greeting', { cache: 'no-store' }).then((r) => r.text())`)).trim());
        const to = (await ev(`fetch('../api/admin/camera', { cache: 'no-store' }).then((r) => r.json()).then((d) => d.values.Level)`)) === '30' ? '1' : '30';
        console.log('param.cgi sets Level to ' + to + ': ' + (await ev(`fetch('/axis-cgi/param.cgi?action=update&root.Akevents.Level=${to}', { cache: 'no-store' }).then((r) => r.text())`)).trim());
        await sleep(1500);
        console.log('the app heard it: Level is ' + (await ev(`fetch('../api/admin/camera', { cache: 'no-store' }).then((r) => r.json()).then((d) => d.values.Level)`)));
      }
    }
    // Pan, tilt, zoom over the picture: what this camera offers. A fixed camera says "PTZ disabled", which is the state "none".
    if (await ev(`!!document.getElementById('ptz')`)) {
      for (let i = 0; i < 40 && (await ev(`document.getElementById('ptz').state`)) === 'reading'; i++) await sleep(250);
      console.log('ptz: ' + (await ev(`(() => { const p = document.getElementById('ptz'); return p.state + ' ' + JSON.stringify(p.info) + ', drawn ' + p.offsetWidth + ' px wide'; })()`)));
    }
    // A folder on the SD card: how the card stands, and when it is ready a file there and back.
    if (await ev(`!!document.querySelector('ak-files#card')`)) {
      const C = `document.querySelector('ak-files#card')`;
      await ev(`${C}.scrollIntoView({ block: 'center' })`);
      let card = '';
      for (let i = 0; i < 20; i++) { card = await ev(`fetch('../api/view/card', { cache: 'no-store' }).then((r) => r.text(), (e) => 'failed: ' + e.message)`); if (!/"(looking|preparing)"/.test(card)) break; await sleep(500); }
      console.log('card: ' + card);
      await ev(`${C}.reload()`);
      await sleep(1500);
      console.log('card on the page: ' + (await ev(`(${C}.querySelector('[role=alert]') || ${C}.querySelector('.ak-fhead'))?.textContent`)));
      if (write && /"ready"/.test(card)) {
        const t0 = Date.now();
        await ev(`(() => { const b = new Uint8Array(6 * 1024 * 1024 + 7); for (let i = 0; i < b.length; i++) b[i] = (i * 17 + (i >> 9)) & 255; window.__csent = b; window.__cerr = []; ${C}.addEventListener('error', (e) => window.__cerr.push(e.detail)); ${C}.upload([new File([b], 'card check.bin')]); })()`);
        for (let i = 0; i < 120 && !(await ev(`${C}.files.some((f) => f.name === 'card check.bin') || window.__cerr.length > 0`)); i++) await sleep(500);
        console.log('card upload: ' + (await ev(`window.__cerr.join(' | ') || (${C}.files.find((f) => f.name === 'card check.bin')?.size + ' bytes listed')`)) + ' after ' + ((Date.now() - t0) / 1000).toFixed(1) + ' s, free ' + (await ev(`${C}.free`)));
        console.log('card download: ' + (await ev(`fetch('../api/admin/card/card%20check.bin', { cache: 'no-store' }).then(async (r) => { const b = new Uint8Array(await r.arrayBuffer()); let same = b.length === window.__csent.length; for (let i = 0; same && i < b.length; i++) same = b[i] === window.__csent[i]; return r.status + ' ' + b.length + ' bytes, ' + (same ? 'the same' : 'DIFFERENT'); }, (e) => 'failed: ' + e.message)`)));
        console.log('card remove: ' + (await ev(`fetch('../api/admin/card/card%20check.bin', { method: 'DELETE' }).then((r) => r.status)`)));
      }
      await shot(app.name + '-card');
    }
    // The app's log, read by the page several times in a row: does the camera go on answering?
    if (await ev(`!!document.querySelector('ak-log')`)) {
      await ev(`(() => { const g = document.querySelector('ak-log'); g.scrollIntoView({ block: 'center' }); window.__logs = []; g.addEventListener('loaded', () => window.__logs.push('read')); g.addEventListener('error', (e) => window.__logs.push('failed: ' + e.detail)); g.setAttribute('every', '6'); })()`);
      await sleep(40000);
      console.log('log readings in 40 s: ' + (await ev(`window.__logs.join(', ')`)));
      console.log('log: ' + (await ev(`(() => { const g = document.querySelector('ak-log'); const l = g.lines; return g.querySelector('.badge').textContent + ' / last: ' + (l.length ? l[l.length - 1].level + ' ' + l[l.length - 1].text : 'none'); })()`)));
      await shot(app.name + '-log');
    }
  } catch (e) {
    failure = e;
  }
  browser.kill();
  await sleep(300);
  await rm(profile, { recursive: true, force: true }).catch(() => {});
  console.log(said.length ? 'the browser said:\n' + [...new Set(said)].map((s) => '  ' + hide(s)).join('\n') : 'the browser reported no errors or warnings');
  if (failure) throw new Error(hide(failure.message));
}

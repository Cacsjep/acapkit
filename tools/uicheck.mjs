// Drives the gallery in a headless browser, with real mouse and key events, and checks every
// state of every component. Pictures go to out/uicheck/.
import { spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import { mkdir, writeFile, mkdtemp, rm } from 'node:fs/promises';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { root, serve } from './lib.mjs';

const BROWSERS = [process.env.ACAPKIT_BROWSER, 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', 'C:/Program Files/Microsoft/Edge/Application/msedge.exe', 'C:/Program Files/Google/Chrome/Application/chrome.exe', '/usr/bin/chromium', '/usr/bin/google-chrome', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'];
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export async function run() {
  const exe = BROWSERS.find((p) => p && existsSync(p));
  if (!exe) throw new Error('No browser found. Set ACAPKIT_BROWSER to the path of Edge or Chrome.');
  const port = 5181, debug = 9391;
  const server = await serve(port);
  const profile = await mkdtemp(join(tmpdir(), 'acapkit-'));
  const out = join(root, 'out/uicheck');
  await mkdir(out, { recursive: true });
  const browser = spawn(exe, ['--headless=new', '--disable-gpu', ...(process.env.CI ? ['--no-sandbox'] : []), `--remote-debugging-port=${debug}`, `--user-data-dir=${profile}`, '--window-size=1100,900', 'about:blank'], { stdio: 'ignore' });

  let ws;
  for (let i = 0; i < 60 && !ws; i++) {
    await sleep(200);
    try {
      const tabs = await (await fetch(`http://127.0.0.1:${debug}/json`)).json();
      ws = new WebSocket(tabs.find((t) => t.type === 'page').webSocketDebuggerUrl);
    } catch { /* not up yet */ }
  }
  if (!ws) throw new Error('The browser did not start.');
  await new Promise((r) => ws.addEventListener('open', r));
  let id = 0;
  const waits = new Map();
  const trouble = [];
  const outside = [];
  ws.addEventListener('message', (m) => {
    const d = JSON.parse(m.data);
    if (d.id && waits.has(d.id)) { waits.get(d.id)(d); waits.delete(d.id); }
    if (d.method === 'Runtime.exceptionThrown') trouble.push(d.params.exceptionDetails.exception?.description || d.params.exceptionDetails.text);
    if (d.method === 'Runtime.consoleAPICalled' && d.params.type === 'error') trouble.push(d.params.args.map((a) => a.value ?? a.description).join(' '));
    if (d.method === 'Log.entryAdded' && d.params.entry.level === 'error') trouble.push(d.params.entry.text);
    if (d.method === 'Network.responseReceived' && d.params.response.status >= 400) trouble.push(`${d.params.response.status} for ${d.params.response.url}`);
    if (d.method === 'Network.requestWillBeSent' && !/^(http:\/\/127\.0\.0\.1:|about:|data:|blob:|chrome-extension:|edge:|chrome:)/.test(d.params.request.url)) outside.push(d.params.request.url);
  });
  const send = (method, params = {}) => new Promise((ok, fail) => { waits.set(++id, (d) => (d.error ? fail(new Error(method + ': ' + d.error.message)) : ok(d.result))); ws.send(JSON.stringify({ id, method, params })); });
  const ev = async (expression) => {
    const r = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) throw new Error('in page: ' + (r.exceptionDetails.exception?.description || r.exceptionDetails.text) + '\n' + expression);
    return r.result.value;
  };
  const until = async (expression, what, ms = 6000) => {
    for (const end = Date.now() + ms; Date.now() < end; await sleep(50)) if (await ev(`!!(${expression})`)) return;
    throw new Error('timed out waiting for: ' + what);
  };
  // The middle of an element, scrolled into view. `el` is an expression.
  const point = async (el) => {
    const p = await ev(`(() => { const e = ${el}; if (!e) return null; e.scrollIntoView({ block: 'center' }); const r = e.getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; })()`);
    if (!p) throw new Error('element not found: ' + el);
    return p;
  };
  const click = async (el) => {
    const p = await point(el);
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...p });
    await send('Input.dispatchMouseEvent', { type: 'mousePressed', ...p, button: 'left', clickCount: 1 });
    await send('Input.dispatchMouseEvent', { type: 'mouseReleased', ...p, button: 'left', clickCount: 1 });
  };
  const CODES = { ArrowDown: 40, ArrowUp: 38, Enter: 13, Escape: 27, Tab: 9, ' ': 32 };
  const key = async (k) => {
    const base = { key: k, code: k === ' ' ? 'Space' : k, windowsVirtualKeyCode: CODES[k], ...(k === 'Enter' ? { text: '\r' } : k === ' ' ? { text: ' ' } : {}) };
    await send('Input.dispatchKeyEvent', { type: 'keyDown', ...base });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', ...base });
  };
  const type = (text) => send('Input.insertText', { text });
  // A picture is taken once the animations have ended.
  const shot = async (name) => sleep(400).then(async () => writeFile(join(out, name + '.png'), Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).data, 'base64')));

  let passed = 0;
  const failed = [];
  const check = (ok, what) => { if (ok) { passed++; console.log('  ok   ' + what); } else { failed.push(what); console.log('  FAIL ' + what); } };

  let stopped = null;
  try {
    await send('Runtime.enable'); await send('Log.enable'); await send('Network.enable'); await send('Page.enable');
    await send('Page.navigate', { url: `http://127.0.0.1:${port}/gallery/#ak-event-picker` });
    await until(`document.querySelectorAll('ak-event-picker').length >= 11`, 'the gallery page of the event picker');

    console.log('Design');
    await ev(`location.hash = '#design'`);
    await until(`document.querySelector('.swatches')`, 'the design page');
    check(await ev(`getComputedStyle(document.querySelector('.pill.primary')).backgroundColor === 'rgb(255, 204, 51)'`), 'the primary pill has the accent colour');
    check(await ev(`document.querySelectorAll('.frame .notch').length === 6`), 'six notch positions are shown');
    check(await ev(`['default', 'comfortable', 'compact'].map((d) => document.querySelector('[data-density=' + d + '] .pill.primary').offsetHeight + '/' + document.querySelector('[data-density=' + d + '] .row').offsetHeight).join() === '44/48,40/42,32/34'`), 'the three densities give three heights of controls and rows');
    check(await ev(`getComputedStyle(document.querySelector('#motion .row')).animationName === 'ak-in' && getComputedStyle(document.documentElement).getPropertyValue('--t2').trim() === '200ms'`), 'things that appear are animated with the motion tokens');
    check(await ev(`(() => { const b = document.createElement('div'); b.setAttribute('motion', 'off'); document.body.append(b); const t = getComputedStyle(b).getPropertyValue('--t2').trim(); b.remove(); return t === '0.01ms'; })()`), 'motion="off" takes the motion away');
    await shot('design-dark');
    // A first visit follows the system's setting, and that differs between machines: start from dark.
    await ev(`document.documentElement.removeAttribute('data-theme')`);
    await click(`document.getElementById('theme')`);
    check(await ev(`document.documentElement.dataset.theme === 'light' && getComputedStyle(document.body).backgroundColor === 'rgb(233, 233, 238)'`), 'the light theme switches on');
    await sleep(400); // the colours fade over
    await shot('design-light');
    await click(`document.getElementById('theme')`);

    console.log('Event picker');
    await ev(`location.hash = '#ak-event-picker'`);
    await until(`document.querySelectorAll('ak-event-picker').length >= 11`, 'the event picker page');
    const P = (i) => `document.querySelectorAll('ak-event-picker')[${i}]`;
    const S = (i, sel) => `${P(i)}.shadowRoot.querySelector(${JSON.stringify(sel)})`;
    const open = (i) => `${S(i, 'dialog')}.open`;
    const count = (i) => `${P(i)}.shadowRoot.querySelectorAll('.opt').length`;

    check(await ev(`${S(0, '.label')}.textContent === 'Pick an event' && ${S(0, '.field')}.getAttribute('aria-haspopup') === 'dialog'`), 'nothing chosen: the field says so and announces a dialog');
    await click(S(0, '.field'));
    await until(open(0), 'the dialog');
    await until(`${count(0)} === 24`, 'the list of events');
    check(await ev(`${S(0, '.count')}.textContent === '24 of 24' && ${P(0)}.shadowRoot.activeElement === ${S(0, 'input')}`), 'opening reads the list and puts the cursor in the search');
    check(await ev(`${P(0)}.shadowRoot.querySelectorAll('.gname').length === 9`), 'the events are listed by group');
    await shot('picker-open');
    await type('storage al');
    await until(`${count(0)} === 1`, 'the search result');
    check(await ev(`${S(0, '.count')}.textContent === '1 of 24'`), 'the search narrows the list by any word');
    await type('zz');
    await until(`${S(0, '.quiet')}`, 'the empty result');
    check(await ev(`${S(0, '.quiet')}.textContent.includes('No event matches')`), 'a search without result says so');
    await ev(`(() => { const i = ${S(0, 'input')}; i.select(); })()`);
    await type('storage');
    await until(`${count(0)} === 3`, 'the three events with "storage" in name, group or topic');
    await key('ArrowDown');
    await key('ArrowDown');
    check(await ev(`${S(0, '.opt.active b')}.textContent === 'Storage alert' && ${S(0, 'input')}.getAttribute('aria-activedescendant') === ${S(0, '.opt.active')}.id`), 'the arrow keys move the marked event');
    await key('Enter');
    await until(`!${open(0)}`, 'the dialog to close');
    check(await ev(`${S(0, '.label')}.textContent === 'Storage alert' && ${P(0)}.value.topic === 'tnsaxis:Storage/Alert' && ${P(0)}.value.filter.disk_id === null`), 'Enter chooses: the field shows the name and the value holds topic and filter');
    check(await ev(`${P(0)}.closest('.stage').querySelector('output').textContent.includes('"topic":"tnsaxis:Storage/Alert"')`), 'the change event carries the value');
    check(await ev(`document.activeElement === ${P(0)} && ${P(0)}.shadowRoot.activeElement === ${S(0, '.field')}`), 'focus returns to the field');
    await key('Enter');
    await until(open(0), 'the dialog, opened with the keyboard');
    check(await ev(`${S(0, '.opt.active b')}.textContent === 'Storage alert' && ${S(0, '.opt.active')}.getAttribute('aria-selected') === 'true'`), 'reopened, the chosen event is marked');
    await key('Escape');
    await until(`!${open(0)}`, 'Escape to close');
    check(await ev(`${P(0)}.value.topic === 'tnsaxis:Storage/Alert'`), 'Escape closes without changing the choice');

    await until(`${S(1, '.label')}.textContent === 'Day or night'`, 'the name of a preset value');
    check(true, 'a value set in the markup shows the event\'s name once the list is read');

    await click(S(2, '.field'));
    await until(`${count(2)} === 24`, 'the list in the picker with keys');
    check(await ev(`${S(2, '.title')}.textContent === 'Trigger'`), 'the label attribute is the title of the dialog');
    await type('virtual input');
    await until(`${count(2)} === 1`, 'the virtual input');
    await key('Enter');
    await until(`!${S(2, '.keys')}.hidden`, 'the step for key values');
    check(await ev(`${P(2)}.shadowRoot.querySelectorAll('.krow').length === 2 && ${S(2, '.title')}.textContent === 'Virtual input' && ${open(2)}`), 'with "keys", choosing an event asks for its key values');
    await shot('picker-keys');
    await key('Escape');
    check(await ev(`${open(2)} && ${S(2, '.keys')}.hidden && !${S(2, '.list')}.hidden`), 'Escape in the second step goes back to the list');
    await key('Enter');
    await until(`!${S(2, '.keys')}.hidden`, 'the step again');
    await ev(`(() => { const s = ${P(2)}.shadowRoot.querySelectorAll('.krow select'); s[0].value = '3'; s[1].value = '1'; })()`);
    await click(S(2, '[data-do="use"]'));
    await until(`!${open(2)}`, 'the dialog to close after the values');
    check(await ev(`${P(2)}.value.filter.port === 3 && ${P(2)}.value.filter.active === true && ${P(2)}.value.filter['tnsaxis:topic2'] === 'VirtualInput'`), 'the filter holds the chosen values with their types');
    check(await ev(`${S(2, '.with')}.textContent === 'port 3, active yes' && !${S(2, '.with')}.hidden`), 'the field shows the chosen values in words');

    console.log('Insight');
    check(await ev(`!${S(3, '.info')}.hidden && ${S(0, '.info')}.getAttribute('aria-label') === 'About the event Storage alert' && ${S(4, '.info')}.hidden`), 'the info button appears once an event is chosen');
    await until(`${S(3, '.label')}.textContent === 'Storage alert'`, 'the preset choice');
    await click(S(3, '.info'));
    await until(`${open(3)} && !${S(3, '.about')}.hidden`, 'the insight');
    check(await ev(`${S(3, '.title')}.textContent === 'Storage alert' && ${S(3, '.topic')}.textContent === 'tnsaxis:Storage/Alert' && ${P(3)}.shadowRoot.querySelectorAll('.topic .ns').length === 1`), 'the insight shows the topic with its namespace marked');
    check(await ev(`${P(3)}.shadowRoot.querySelectorAll('.kline').length === 3 && ${S(3, '.ty.flag')}.textContent === 'boolean' && ${S(3, '.ty.num')}.textContent === 'int' && ${S(3, '.ty.text')}.textContent === 'string'`), 'every key is listed with its type, coloured by kind');
    check(await ev(`[...${P(3)}.shadowRoot.querySelectorAll('.chip.on')].map((c) => c.textContent).join() === 'SD_DISK,true' && ${P(3)}.shadowRoot.querySelectorAll('.kline .tag')[0].textContent === 'source'`), 'possible values are shown, the chosen ones marked, and source is told from data');
    check(await ev(`JSON.parse(${S(3, '.json')}.textContent).disk_id === 'SD_DISK' && ${S(3, '.json .b')}.textContent === 'true' && ${S(3, '.json .z')}.textContent === 'null'`), 'the filter is shown as valid JSON with a colour per kind of value');
    await shot('picker-insight');
    await click(S(3, '.copy'));
    await until(`${S(3, '.copy span')}.textContent !== 'Copy'`, 'the answer of the copy button');
    check(true, 'the copy button answers (copied, or selected where the browser has no clipboard)');
    await key('Escape');
    await until(`!${open(3)}`, 'Escape to close the insight');
    await click(S(3, '.field'));
    await until(`${count(3)} === 24`, 'the list');
    await type('day');
    await until(`${count(3)} === 1`, 'one event');
    await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, modifiers: 8 });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, modifiers: 8 });
    await until(`!${S(3, '.about')}.hidden && ${S(3, '.title')}.textContent === 'Day or night'`, 'the insight from the list');
    await until(`${P(3)}.shadowRoot.querySelectorAll('.live .lv').length === 2 && ${S(3, '.live')}.dataset.state === 'open'`, 'the event live');
    check(await ev(`${S(3, '.live .lstat')}.textContent.includes('Last at') && ${S(3, '.live .lv.state b')}.textContent === 'true' && ${S(3, '.kline .st')}.textContent === 'state'`), 'the insight shows the event live, with its state key marked');
    await until(`${S(3, '.live .lstat b')}.textContent === '2 so far' && ${S(3, '.live .lv.state b')}.textContent === 'false'`, 'the second occurrence');
    check(true, 'each occurrence updates the values and the count');
    check(await ev(`${P(3)}.value.topic === 'tnsaxis:Storage/Alert' && ${S(3, '.round')}.getAttribute('aria-label') === 'Back to the events'`), 'Shift+Enter shows the insight of the marked event without choosing it');
    await key('Escape');
    check(await ev(`${open(3)} && ${S(3, '.about')}.hidden && !${S(3, '.list')}.hidden && ${count(3)} === 1`), 'Escape goes back to the list, with the search kept');
    await click(S(3, '.opt .more'));
    await until(`!${S(3, '.about')}.hidden`, 'the insight from a row button');
    await click(S(3, '.round'));
    check(await ev(`${open(3)} && !${S(3, '.list')}.hidden`), 'the info button of a row opens the insight, and Back returns to the list');
    await key('Escape');
    await until(`!${open(3)}`, 'the dialog to close');

    await click(S(4, '.field'));
    await until(`${count(4)} === 20`, 'the events with a state');
    check(await ev(`${S(4, '.count')}.textContent === '20 of 24' && !${S(4, '.tag')}`), '"only=state" leaves out the events that just happen');
    await click(S(4, '.round'));
    await until(`!${open(4)}`, 'the close button');

    await click(S(5, '.field'));
    await until(open(5), 'the slow picker');
    check(await ev(`${S(5, '.count')}.textContent.includes('Reading the camera') && ${S(5, '.quiet .spin')}`), 'while reading, the dialog says so and turns a spinner');
    await shot('picker-reading');
    await key('Escape');

    await click(S(6, '.field'));
    await until(`${S(6, '.quiet')}?.textContent.includes('offers no events')`, 'the empty camera');
    check(true, 'a camera without events says so');
    await key('Escape');

    await click(S(7, '.field'));
    await until(`!${S(7, '.error')}.hidden`, 'the error');
    check(await ev(`${S(7, '.error')}.textContent.includes('The camera did not answer') && ${S(7, '.error')}.getAttribute('role') === 'alert' && ${P(7)}.closest('.stage').querySelector('output').textContent.startsWith('error:')`), 'a failed read shows a sentence, as an alert, and fires "error"');
    await shot('picker-error');
    await key('Escape');

    await click(S(8, '.field'));
    await until(`!${S(8, '.error')}.hidden`, 'the first, failed read');
    await click(S(8, '[data-do="retry"]'));
    await until(`${count(8)} === 24 && ${S(8, '.error')}.hidden`, 'the list after trying again');
    check(true, '"Try again" reads the list again');
    await key('Escape');

    await click(S(9, '.field'));
    await until(`!${S(9, '.error')}.hidden`, 'the refusal');
    check(await ev(`${S(9, '.error')}.textContent.includes('not allowed')`), 'a user without the right is told so');
    await key('Escape');

    await click(S(10, '.field'));
    await sleep(200);
    check(await ev(`!${open(10)} && ${S(10, '.field')}.disabled`), 'a disabled picker does not open');
    check(await ev(`${S(11, '.field')}.offsetHeight === 28 && ${S(0, '.field')}.offsetHeight === 36`), 'density="compact" on a component makes its field smaller');
    check(await ev(`getComputedStyle(${S(0, 'dialog')}).transitionDuration.includes('0.2s')`), 'the dialog opens and closes with an animation');

    await ev(`${P(0)}.open()`);
    await until(open(0), 'open() from other code');
    await click(`({ scrollIntoView() {}, getBoundingClientRect: () => ({ x: 4, y: 4, width: 2, height: 2 }) })`);
    await until(`!${open(0)}`, 'a click beside the dialog');
    check(true, 'open() works from other code, and a click beside the dialog closes it');

    check(trouble.length === 0, 'no errors in the console' + (trouble.length ? ': ' + trouble.join(' | ') : ''));
    check(outside.length === 0, 'nothing was loaded from another host' + (outside.length ? ': ' + outside.join(', ') : ''));
  } catch (e) {
    stopped = e;
  }
  browser.kill();
  server.close();
  await sleep(300);
  await rm(profile, { recursive: true, force: true }).catch(() => {});
  if (stopped) console.log('STOPPED: ' + stopped.message);
  console.log(`${passed} checks passed, ${failed.length} problems${stopped ? ', run stopped early' : ''}`);
  for (const f of failed) console.log(' - FAILED: ' + f);
  if (stopped || failed.length) process.exit(1);
}

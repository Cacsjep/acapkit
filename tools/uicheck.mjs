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
  const browser = spawn(exe, ['--headless=new', '--disable-gpu', ...(process.env.CI ? ['--no-sandbox'] : []), `--remote-debugging-port=${debug}`, `--user-data-dir=${profile}`, '--window-size=1100,900', '--no-first-run', '--no-default-browser-check', '--disable-extensions', '--disable-component-extensions-with-background-pages', '--disable-backgrounding-occluded-windows', '--disable-renderer-backgrounding', '--disable-background-timer-throttling', 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
  let complaints = '';
  browser.stderr.on('data', (d) => { complaints = (complaints + d).slice(-3000); });

  let ws;
  let lastTry = '';
  for (let i = 0; i < 200 && !ws; i++) { // a busy machine may need half a minute
    await sleep(200);
    try {
      const tabs = await (await fetch(`http://127.0.0.1:${debug}/json`)).json();
      ws = new WebSocket(tabs.find((t) => t.type === 'page').webSocketDebuggerUrl);
    } catch (e) { lastTry = String(e.message || e); }
  }
  if (!ws) { browser.kill(); server.close(); throw new Error(`The browser did not start (${lastTry}). It said:
${complaints}`); }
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
  // `look` is an expression whose value is added to the message when the wait runs out.
  const until = async (expression, what, ms = 6000, look = '') => {
    for (const end = Date.now() + ms; Date.now() < end; await sleep(50)) if (await ev(`!!(${expression})`)) return;
    throw new Error('timed out waiting for: ' + what + (look ? ' ' + JSON.stringify(await ev(look).catch((e) => String(e))) : ''));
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
  const CODES = { ArrowDown: 40, ArrowUp: 38, ArrowLeft: 37, ArrowRight: 39, Home: 36, End: 35, Enter: 13, Escape: 27, Tab: 9, ' ': 32 };
  const key = async (k) => {
    const base = { key: k, code: k === ' ' ? 'Space' : k, windowsVirtualKeyCode: CODES[k], ...(k === 'Enter' ? { text: '\r' } : k === ' ' ? { text: ' ' } : {}) };
    await send('Input.dispatchKeyEvent', { type: 'keyDown', ...base });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', ...base });
  };
  const type = (text) => send('Input.insertText', { text });
  // A picture is taken once the animations have ended. Those without an end (a spinner) are
  // held for the moment: with one running, the headless browser needs most of a minute per picture.
  const shot = async (name) => {
    await sleep(400);
    await send('Page.bringToFront'); // another tab of the browser may have come to the front
    await ev(`(() => { if (!window.akHold) { window.akHold = new CSSStyleSheet(); window.akHold.replaceSync('*, *::before, *::after { animation-play-state: paused !important; }'); } document.adoptedStyleSheets = [...document.adoptedStyleSheets, window.akHold]; })()`);
    const data = (await send('Page.captureScreenshot', { format: 'png' })).data;
    await ev(`document.adoptedStyleSheets = document.adoptedStyleSheets.filter((x) => x !== window.akHold)`);
    await writeFile(join(out, name + '.png'), Buffer.from(data, 'base64'));
  };

  let passed = 0;
  const failed = [];
  const check = (ok, what) => { if (ok) { passed++; console.log('  ok   ' + what); } else { failed.push(what); console.log('  FAIL ' + what); } };

  let stopped = null;
  try {
    await send('Runtime.enable'); await send('Log.enable'); await send('Network.enable'); await send('Page.enable');
    // The page must count as visible: a hidden page gets no animation frames, and some events wait for one.
    await send('Page.bringToFront');
    await send('Emulation.setFocusEmulationEnabled', { enabled: true });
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
    // A state is a tone: no dot, and at the end of a strip the badge is a pocket in that tone.
    check(await ev(`(() => { const [plain, on, warn, bad] = [...document.querySelectorAll('#badges .badge')]; const bg = (e) => getComputedStyle(e).backgroundColor; const ink = (e) => getComputedStyle(e).color; return getComputedStyle(on, '::before').content === 'none' && new Set([bg(plain), bg(on), bg(warn), bg(bad)]).size === 4 && new Set([ink(on), ink(warn), ink(bad)]).size === 3 && ink(on) !== ink(plain) && plain.offsetHeight === 28; })()`), 'a badge says its state with a tone: fill and words in the colour, no dot');
    check(await ev(`(() => { const rows = [...document.querySelectorAll('#badgerows .row')]; const panel = getComputedStyle(rows[0].closest('.surface')).backgroundColor; return rows.every((r) => { const b = r.lastElementChild; const box = b.getBoundingClientRect(); const of = r.getBoundingClientRect(); const cs = getComputedStyle(b); return Math.round(box.right) === Math.round(of.right) && Math.round(box.height) === Math.round(of.height) && cs.borderTopLeftRadius === '24px' && cs.borderTopRightRadius === '0px'; }) && getComputedStyle(rows[3].lastElementChild).backgroundColor === panel && getComputedStyle(rows[0].lastElementChild).backgroundColor !== panel; })()`), 'at the end of a strip a badge is a pocket of its own: full height, rounded where it meets the strip, plain without a tone');
    // The colours below are those of the dark theme; a first visit may have followed the system into the light one.
    await ev(`document.documentElement.removeAttribute('data-theme')`);
    await sleep(500);
    check(await ev(`(() => { const of = (c, sel) => getComputedStyle(document.querySelector('[data-contrast=' + c + '] ' + sel)).backgroundColor; const panel = getComputedStyle(document.querySelector('[data-contrast=default]').closest('.surface')).backgroundColor; return ['default', 'strong', 'high'].map((c) => of(c, '.row')).join('|') === 'rgb(12, 12, 12)|rgb(22, 22, 24)|rgb(30, 30, 33)' && ['default', 'strong', 'high'].every((c) => of(c, '.row > ak-select') === panel && of(c, '.cut.end') === panel) && of('high', '.go') === 'rgb(45, 45, 50)'; })()`), 'contrast="strong" and "high" lift the strips and the faces; the pocket keeps the colour of the surface');
    await ev(`document.getElementById('badges').scrollIntoView({ block: 'start' })`);
    await shot('design-badges');
    await ev(`document.querySelector('[data-contrast]').scrollIntoView({ block: 'center' })`);
    await shot('design-contrast');
    await ev(`document.querySelector('.scroll').scrollTop = 0`);
    await shot('design-dark');
    // The concept: a control at the end of a strip lies in a pocket that is cut into the strip.
    await ev(`document.querySelector('.caprow').scrollIntoView({ block: 'start' })`);
    await until(`document.querySelector('.caprow + .group ak-select .ak-fb')`, 'the form on the design page');
    check(await ev(`(() => { const row = document.querySelector('.caprow + .group .row:has(> ak-select)'); const el = row.querySelector('ak-select'); const cs = getComputedStyle(el); const panel = getComputedStyle(row.closest('.surface')).backgroundColor; return cs.backgroundColor === panel && cs.borderTopLeftRadius === '24px' && cs.borderTopRightRadius === '0px' && Math.round(el.getBoundingClientRect().right) === Math.round(row.getBoundingClientRect().right) && el.offsetHeight === row.offsetHeight && el.querySelector('.ak-fb').offsetHeight === 38; })()`), 'a control at the end of a strip lies in a pocket: the pane colour, cut into the end, the field 5 px inside');
    check(await ev(`[...document.querySelectorAll('.caprow + .group .row')].every((r) => { const last = r.lastElementChild; if (last.classList.contains('val')) return true; return Math.round(r.getBoundingClientRect().right) - Math.round(last.getBoundingClientRect().right) <= 5; })`), 'every kind of control takes the pocket by itself: field, select, choice, number, colour, switch, button');
    check(await ev(`(() => { const r = document.querySelector('.caprow .round'); const g = document.querySelector('button.row .cut.end .go'); const st = document.querySelector('button.row .cut.start'); return r.offsetWidth === 38 && r.offsetHeight === 38 && g.offsetWidth === 38 && getComputedStyle(st).borderTopRightRadius === '24px' && Math.round(st.getBoundingClientRect().left) === Math.round(st.parentElement.getBoundingClientRect().left); })()`), 'discs: a round button beside a caption, and a cut with a disc at each end of a strip that is pressed');
    check(await ev(`(() => { const t = document.querySelector('.cap + ak-table'); const rows = [...t.querySelectorAll('tbody tr')]; return rows.length === 2 && rows.every((r) => r.querySelector('td:first-child .cut.start .go svg') && r.querySelector('td:last-child .cut.end .go svg') && r.tabIndex === 0) && getComputedStyle(rows[0].cells[1]).fontWeight === '600'; })()`), 'a table is strips too: a disc at the start says what the rows are, one at the end that a row opens');
    await shot('design-rows');
    await ev(`document.querySelector('.scroll').scrollTop = 0`);
    // A first visit follows the system's setting, and that differs between machines: start from dark.
    await ev(`document.documentElement.removeAttribute('data-theme')`);
    await click(`document.getElementById('theme')`);
    check(await ev(`document.documentElement.dataset.theme === 'light' && getComputedStyle(document.body).backgroundColor === 'rgb(233, 233, 238)'`), 'the light theme switches on');
    await sleep(400); // the colours fade over
    await shot('design-light');
    await ev(`document.querySelector('.caprow').scrollIntoView({ block: 'start' })`);
    await shot('design-rows-light');
    check(await ev(`['default', 'strong', 'high'].every((c) => getComputedStyle(document.querySelector('[data-contrast=' + c + '] .row')).backgroundColor === 'rgb(255, 255, 255)')`), 'in the light theme the contrast attribute changes nothing');
    await ev(`document.getElementById('badges').scrollIntoView({ block: 'start' })`);
    await shot('design-badges-light');
    await ev(`document.querySelector('.scroll').scrollTop = 0`);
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

    console.log('Elements');
    await ev(`location.hash = '#elements'`);
    await until(`document.querySelectorAll('.element').length === 25 && document.querySelector('ak-seg.ak-ready')`, 'the elements page');
    const Q = (sel) => `document.querySelector(${JSON.stringify(sel)})`;
    const A = (sel) => `[...document.querySelectorAll(${JSON.stringify(sel)})]`;
    const E = (tag) => `#el-${tag}`;
    const said = (tag, n = 0) => (tag === 'ak-live' ? `[...document.querySelectorAll('.stage > output')][${n}].textContent` : `${A(`${E(tag)} .stage > output`)}[${n}].textContent`);

    await click(Q(`${E('ak-switch')} ak-switch`));
    check(await ev(`${Q(`${E('ak-switch')} ak-switch`)}.checked && ${Q(`${E('ak-switch')} ak-switch`)}.getAttribute('aria-checked') === 'true' && ${said('ak-switch')} === 'change: true'`), 'a press turns a switch on, and it says so');
    await ev(`${Q(`${E('ak-switch')} ak-switch`)}.focus()`);
    await key(' ');
    check(await ev(`!${Q(`${E('ak-switch')} ak-switch`)}.checked && ${said('ak-switch')} === 'change: false'`), 'Space turns it off again');
    await click(Q(`${E('ak-switch')} ak-switch[disabled]`));
    check(await ev(`${Q(`${E('ak-switch')} ak-switch[disabled]`)}.checked && ${Q(`${E('ak-switch')} ak-switch[disabled]`)}.tabIndex === -1`), 'a disabled switch does not change and takes no focus');
    await click(Q(`${E('ak-check')} ak-check`));
    check(await ev(`${Q(`${E('ak-check')} ak-check`)}.getAttribute('aria-checked') === 'true' && ${Q(`${E('ak-check')} ak-check`)}.getAttribute('role') === 'checkbox'`), 'a checkbox is checked by a press');

    const seg = `${E('ak-seg')} ak-seg`;
    const thumb = `${Q(seg + ' .ak-thumb')}.style.transform`;
    const before = await ev(thumb);
    await click(`${A(seg + ' button')}[1]`);
    check(await ev(`${Q(seg)}.value === 'h265' && ${said('ak-seg')} === 'change: "h265"' && ${thumb} !== ${JSON.stringify(before)}`), 'a segmented control takes a press, and its thumb moves');
    await key('ArrowRight');
    check(await ev(`${Q(seg)}.value === 'jpeg' && document.activeElement.textContent === 'MJPEG'`), 'the arrow key goes on, past the disabled option');
    await key('Home');
    check(await ev(`${Q(seg)}.value === 'h264' && [...${Q(seg)}.querySelectorAll('button')].filter((b) => b.tabIndex === 0).length === 1`), 'Home goes to the first; one option holds the focus of Tab');
    check(await ev(`${A(`${E('ak-seg')} ak-seg`)}[0].offsetHeight === 36 && ${Q(`${E('ak-seg')} ak-seg[density=compact]`)}.offsetHeight === 28`), 'a segmented control follows the density');

    const radio = `${E('ak-radio')} ak-radio`;
    await click(`${A(radio + ' button')}[0]`);
    await key('ArrowDown');
    await key('ArrowDown');
    check(await ev(`${Q(radio)}.value === 'never' && ${Q(radio)}.getAttribute('role') === 'radiogroup'`), 'a radio group moves with the arrow keys, past the disabled one');

    const tabs = `${E('ak-tabs')} ak-tabs`;
    await click(`${A(tabs + ' [role=tab]')}[1]`);
    check(await ev(`${Q(tabs)}.value === 'rules' && ${A(tabs + ' > section')}.map((x) => x.hidden).join() === 'true,false,true' && ${Q(tabs + ' [role=tab][aria-selected=true]')}.getAttribute('aria-controls') === ${A(tabs + ' > section')}[1].id`), 'tabs show the chosen section and name it');

    const field = (n) => `${A(`${E('ak-field')} ak-field`)}[${n}]`;
    await click(`${field(0)}.querySelector('input')`);
    await type('Back door');
    await key('Tab');
    check(await ev(`${field(0)}.value === 'Back door' && ${said('ak-field')} === 'change: "Back door"'`), 'a text field reports the text when it is left');
    await click(`${field(2)}.querySelector('[data-do=show]')`);
    check(await ev(`${field(2)}.querySelector('input').type === 'text' && ${field(2)}.querySelector('[data-do=show]').getAttribute('aria-pressed') === 'true'`), 'a password can be shown');
    await click(`${field(3)}.querySelector('[data-do=clear]')`);
    check(await ev(`${field(3)}.value === '' && ${field(3)}.querySelector('[data-do=clear]').hidden && document.activeElement === ${field(3)}.querySelector('input')`), 'a search is cleared by its button, and the cursor stays in it');
    check(await ev(`${field(4)}.querySelector('input').getAttribute('aria-invalid') === 'true' && ${field(4)}.querySelector('.ak-fh').getAttribute('role') === 'alert' && ${field(5)}.querySelector('input').readOnly && ${field(6)}.querySelector('input').disabled && !!${field(7)}.querySelector('textarea')`), 'a field shows an error, read only, disabled and several lines');

    const num = (n) => `${A(`${E('ak-number')} ak-number`)}[${n}]`;
    await click(`${num(0)}.querySelector('[data-step="1"]')`);
    check(await ev(`${num(0)}.value === 26 && ${said('ak-number')} === 'change: 26'`), 'the plus button steps a number once');
    await click(`${num(0)}.querySelector('input')`);
    await key('ArrowUp');
    await key('End');
    check(await ev(`${num(0)}.value === 60 && ${num(0)}.querySelector('[data-step="1"]').disabled && ${num(0)}.querySelector('input').getAttribute('aria-valuetext') === '60 fps'`), 'arrow keys step, End goes to the largest, and the plus button is then off');
    await ev(`${num(0)}.querySelector('input').select()`);
    await type('abc');
    await key('Tab');
    check(await ev(`${num(0)}.value === 60 && ${num(0)}.querySelector('input').value === '60'`), 'something typed that is no number is put back');
    await click(`${num(1)}.querySelector('[data-step="-1"]')`);
    check(await ev(`${num(1)}.value === 1.25 && ${num(1)}.querySelector('input').value === '1.25'`), 'a step with digits after the point keeps them');
    await click(`${num(2)}.querySelector('[data-step="1"]')`);
    check(await ev(`${num(2)}.value === 0`), 'the first step from nothing gives the smallest number');

    const slider = `${E('ak-slider')} ak-slider`;
    await ev(`${Q(slider + ' input')}.focus()`);
    await key('ArrowRight');
    check(await ev(`${Q(slider)}.value === 61 && ${Q(slider + ' output')}.textContent === '61 %' && ${Q(slider + ' input')}.style.getPropertyValue('--p') === '61%' && ${said('ak-slider')} === 'change: 61'`), 'a slider steps with the arrow key and shows the number');

    const select = `${E('ak-select')} ak-select`;
    const list = `${Q(select + ' .ak-list')}`;
    await click(Q(select + ' button'));
    await until(`${list}.matches(':popover-open')`, 'the list of a select');
    check(await ev(`${list}.querySelectorAll('[role=option]').length === 4 && ${list}.querySelector('[aria-selected=true]').textContent === '1920 x 1080' && ${Q(select + ' button')}.getAttribute('aria-activedescendant') === ${list}.querySelector('.on').id && Math.abs(${list}.getBoundingClientRect().top - ${Q(select + ' button')}.getBoundingClientRect().bottom - 6) < 2`), 'a select opens its list below, with the chosen option active');
    await key('ArrowDown');
    await key('Enter');
    check(await ev(`!${list}.matches(':popover-open') && ${Q(select)}.value === '720' && ${Q(select + ' .ak-sv')}.textContent === '1280 x 720' && ${said('ak-select')} === 'change: "720"'`), 'arrow and Enter choose the next option and close the list');
    await key('ArrowDown');
    await until(`${list}.matches(':popover-open')`, 'the list again');
    await key('Escape');
    check(await ev(`!${list}.matches(':popover-open') && ${Q(select)}.value === '720' && document.activeElement === ${Q(select + ' button')}`), 'Escape closes the list without choosing; the focus stays');
    await click(Q(select + ' button'));
    await until(`${list}.matches(':popover-open')`, 'the list a third time');
    await click(`${list}.querySelector('[data-at="0"]')`);
    check(await ev(`${Q(select)}.value === '2160' && !${list}.matches(':popover-open')`), 'a press on an option chooses it');
    await click(Q(select + ' button'));
    await until(`${list}.matches(':popover-open')`, 'the list a fourth time');
    await click(`${list}.querySelector('[aria-disabled=true]')`);
    check(await ev(`${Q(select)}.value === '2160' && ${list}.matches(':popover-open')`), 'a disabled option cannot be chosen');
    await click(Q(`${E('ak-select')} h2`));
    check(await ev(`!${list}.matches(':popover-open')`), 'a press elsewhere closes the list');
    const second = `${A(select)}[1]`;
    await ev(`${second}.focus()`);
    await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'm', code: 'KeyM', windowsVirtualKeyCode: 77 });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'm', code: 'KeyM', windowsVirtualKeyCode: 77 });
    check(await ev(`${second}.value === 'Mobile'`), 'typing a letter on a closed select chooses the option that starts with it');
    check(await ev(`${Q(`${E('ak-select')} [density=compact] ak-select .ak-fb`)}.offsetHeight === 24 && ${A(select)}[0].querySelector('.ak-fb').offsetHeight === 44 && getComputedStyle(${Q(`${E('ak-select')} .row .ak-fl`)}).display === 'none'`), 'a select follows the density: in a compact row it is 10 less than the row; in a row its caption is not shown');

    const menu = `${E('ak-menu')} ak-menu`;
    await click(Q(menu + ' button'));
    await until(`${Q(menu + ' .ak-list')}.matches(':popover-open')`, 'the menu');
    await shot('elements-menu');
    await click(`${Q(menu + ' .ak-list')}.querySelector('[data-at="1"]')`);
    check(await ev(`${said('ak-menu')} === 'select: rename' && !${Q(menu + ' .ak-list')}.matches(':popover-open')`), 'a menu reports the chosen entry and closes');
    await ev(`${Q(menu + ' button')}.focus()`);
    await key('ArrowDown');
    await key('End');
    await key('Enter');
    check(await ev(`${said('ak-menu')} === 'select: delete'`), 'a menu works with the keyboard');

    const dlg = `${Q('#rename')}`;
    await click(Q('[data-open=rename]'));
    await until(`${dlg}.isOpen`, 'the dialog');
    check(await ev(`${dlg}.querySelector('dialog').matches(':modal') && ${dlg}.querySelector('dialog').contains(document.activeElement) && ${dlg}.querySelector('h2').textContent === 'Rename the camera'`), 'a dialog opens over the page with the focus inside');
    await shot('elements-dialog');
    await key('Escape');
    await until(`!${dlg}.isOpen`, 'Escape closing the dialog');
    await until(`${said('ak-dialog')} === 'close: ""'`, 'the close event');
    check(await ev(`document.activeElement === ${Q('[data-open=rename]')} && ${said('ak-dialog')} === 'close: ""'`), 'Escape closes it, and the focus returns to the button');
    await click(Q('[data-open=rename]'));
    await until(`${dlg}.isOpen`, 'the dialog again');
    await click(`${dlg}.querySelector('[data-close=save]')`);
    await until(`!${dlg}.isOpen && ${said('ak-dialog')} === 'close: "save"'`, 'the save button closing the dialog');
    check(true, 'a button of the dialog closes it with its result');
    await click(Q('[data-ask]'));
    await until(`document.querySelector('body > ak-dialog')?.isOpen`, 'the question');
    await click(`document.querySelector('body > ak-dialog [data-close=ok]')`);
    await until(`${said('ak-dialog', 1)} === 'answer: true'`, 'the answer to the question');
    check(true, 'confirmDialog() asks and gives the answer');
    const twice = Q('[data-confirm]');
    await click(twice);
    check(await ev(`${twice}.textContent === 'Really delete?' && ${twice}.classList.contains('ak-armed') && ${said('ak-dialog', 1)} === 'answer: true'`), 'a button with data-confirm asks on the first press and does nothing yet');
    await click(twice);
    check(await ev(`${twice}.textContent === 'Delete the recording' && ${said('ak-dialog', 1)} === 'Deleted'`), 'the second press counts');
    await until(`document.querySelector('.ak-toasts:popover-open .ak-toast.ok')`, 'the toast');
    check(await ev(`document.querySelector('.ak-toast.ok').getAttribute('role') === 'status' && document.querySelector('.ak-toast.ok span').textContent === 'Deleted'`), 'a toast appears and is announced');
    await click(Q('[data-toast=undo]'));
    await until(`document.querySelector('.ak-toast [data-do=act]')`, 'the toast with undo');
    await shot('elements-toast');
    await click(`document.querySelector('.ak-toast [data-do=act]')`);
    await until(`[...document.querySelectorAll('.ak-toast span')].some((x) => x.textContent === 'Rule is back')`, 'the action of a toast');
    check(true, 'the button of a toast runs its action');
    const tipped = Q('[data-tip="Read the list again"]');
    const at = await point(tipped);
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: at.x, y: at.y });
    await until(`document.querySelector('.ak-tip:popover-open')?.textContent === 'Read the list again'`, 'the tooltip');
    check(await ev(`${tipped}.getAttribute('aria-describedby') === document.querySelector('.ak-tip').id && document.querySelector('.ak-tip').getBoundingClientRect().bottom <= ${tipped}.getBoundingClientRect().top`), 'a tooltip appears above its element and describes it');
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 5, y: 300 });
    await until(`!document.querySelector('.ak-tip:popover-open')`, 'the tooltip leaving');
    await ev(`${tipped}.focus()`);
    await key('Tab');
    await until(`document.querySelector('.ak-tip:popover-open')?.textContent === 'Settings of this view'`, 'the tooltip with the keyboard');
    check(true, 'a tooltip also appears with the keyboard focus');
    await key('Escape');

    check(await ev(`${A(`${E('ak-icon')} ak-icon svg path`)}.every((x) => x.getAttribute('d').length > 10) && ${A(`${E('ak-icon')} ak-icon`)}.length > 20`), 'every icon has a picture');
    check(await ev(`${Q(`${E('ak-progress')} ak-progress`)}.getAttribute('aria-valuenow') === '40' && ${Q(`${E('ak-progress')} ak-progress i`)}.style.width === '40%' && !${A(`${E('ak-progress')} ak-progress`)}[2].hasAttribute('aria-valuenow') && ${Q(`${E('ak-spinner')} ak-spinner`)}.getAttribute('role') === 'status'`), 'progress and spinner say their state to screen readers');
    check(await ev(`${Q(`${E('ak-empty')} ak-empty[kind=error]`)}.getAttribute('role') === 'alert' && !!${Q(`${E('ak-empty')} ak-empty[kind=error] .ak-ea button`)} && !!${Q(`${E('ak-empty')} ak-empty[kind=loading] .spin`)}`), 'an empty view shows nothing there, failed and being read');
    await click(Q(`${E('ak-banner')} ak-banner[closable] button[aria-label=Close]`));
    check(await ev(`${Q(`${E('ak-banner')} ak-banner[closable]`)}.hidden && ${Q(`${E('ak-banner')} ak-banner[kind=bad]`)}.getAttribute('role') === 'alert'`), 'a banner can be closed; a bad one is an alert');

    const st = (n) => `${A(`${E('ak-status')} ak-status`)}[${n}]`;
    await until(`${st(0)}.querySelectorAll('.row').length === 5 && ${st(1)}.querySelectorAll('.badge.warn').length === 2 && !!${st(2)}.querySelector('[role=alert] button')`, 'the status rows');
    check(await ev(`${st(0)}.innerText.includes('AXIS Q1656') && ${st(0)}.innerText.includes('12.6.85') && ${st(0)}.innerText.includes('1.4.0') && !!${st(0)}.querySelector('.badge.on') && ${st(1)}.innerText.includes('libaxoverlay.so.1 could not be opened')`), 'the status shows device, version and what is missing with the reason; failing is designed');
    check(await ev(`(() => { const x = ${st(3)}; x.reload(); return x.getAttribute('aria-busy') === 'true'; })()`), 'while it reads, the status says so');
    const log = (n) => `${A(`${E('ak-event-log')} ak-event-log`)}[${n}]`;
    await until(`${log(0)}.querySelectorAll('.ak-le').length >= 2`, 'two occurrences in the log');
    check(await ev(`${log(0)}.querySelector('.badge').textContent.startsWith('Watching, ') && ${log(0)}.querySelector('.ak-le .ak-lv b.flag') && ${log(0)}.querySelector('.ak-lr').getAttribute('role') === 'log'`), 'the event log shows each occurrence with time and values');
    await click(`${log(0)}.querySelector('[data-do=pause]')`);
    const held = await ev(`${log(0)}.querySelectorAll('.ak-le').length`);
    await sleep(1800);
    check(await ev(`${log(0)}.querySelectorAll('.ak-le').length === ${held} && ${log(0)}.querySelector('.badge').textContent === 'Paused'`), 'Pause holds the log');
    await click(`${log(0)}.querySelector('[data-do=clear]')`);
    check(await ev(`${log(0)}.querySelectorAll('.ak-le').length === 0 && ${log(1)}.querySelector('.badge').textContent === 'No event chosen' && ${log(2)}.querySelector('.badge').textContent === 'The camera did not answer'`), 'Clear empties it; no event and a failure are designed states');
    await ev(`${Q(E('ak-status'))}.scrollIntoView()`);
    await shot('elements-status-log');
    await click(Q(`${E('ak-theme')} ak-theme button`));
    check(await ev(`document.documentElement.dataset.theme === 'light' && ${Q(`${E('ak-theme')} ak-theme`)}.value === 'light' && localStorage.getItem('acapkit.theme') === 'light'`), 'the theme button changes the theme and remembers it');
    await ev(`document.querySelector('.scroll').scrollTop = 0`);
    await ev(`${Q(E('ak-seg'))}.scrollIntoView()`);
    await shot('elements-light');
    await click(Q(`${E('ak-theme')} ak-theme button`));
    await ev(`${Q(E('ak-seg'))}.scrollIntoView()`);
    await shot('elements-choice');
    await ev(`${Q(E('ak-field'))}.scrollIntoView()`);
    await shot('elements-field');
    await ev(`${Q(E('ak-select'))}.scrollIntoView()`);
    await shot('elements-select');
    await ev(`${Q(E('ak-spinner'))}.scrollIntoView()`);
    await shot('elements-status');

    console.log('Live view');
    await ev(`location.hash = '#ak-live'`);
    await until(`document.querySelectorAll('ak-live').length === 8`, 'the live page');
    const L = (i) => `document.querySelectorAll('ak-live')[${i}]`;
    const LS = (i, sel) => `${L(i)}.shadowRoot.querySelector(${JSON.stringify(sel)})`;
    await until(`${L(0)}.state === 'playing' && ${L(0)}.size.width === 1280`, 'the test picture');
    check(await ev(`${LS(0, 'canvas')} && ${LS(0, '.state')}.hidden && ${LS(0, '.live')}.textContent === 'Live' && Math.abs(${L(0)}.size.w / ${L(0)}.size.h - 16 / 9) < 0.01`), 'the picture plays in a worker, drawn on a canvas in its own shape');
    await until(`${L(0)}.stats && ${L(0)}.stats.fps > 15`, 'the figures of a second');
    await click(LS(0, '[data-do=stats]'));
    check(await ev(`!${LS(0, '.stats')}.hidden && ${LS(0, '.stats')}.textContent.includes('1280 x 720') && ${LS(0, '[data-do=stats]')}.getAttribute('aria-pressed') === 'true'`), 'the figures show path, codec, resolution and rate');
    await click(LS(0, '[data-do=source]'));
    await until(`${LS(0, '.menu')}.matches(':popover-open')`, 'the source list');
    check(await ev(`${L(0)}.shadowRoot.querySelectorAll('.menu .opt').length === 5 && ${LS(0, '.menu [aria-checked=true]')}.textContent === '1280 x 720'`), 'the source list offers the sizes and codecs, with the current one marked');
    await shot('live-menu');
    await click(`${L(0)}.shadowRoot.querySelectorAll('.menu .opt')[2]`);
    await until(`${L(0)}.size.width === 640 && ${L(0)}.state === 'playing'`, 'the smaller picture');
    check(await ev(`${L(0)}.getAttribute('resolution') === '640x360' && !${LS(0, '.menu')}.matches(':popover-open')`), 'choosing a size changes the stream');
    await ev(`${L(0)}.zoom(2, 0.25, 0.25)`);
    await sleep(300);
    check(await ev(`(() => { const s = ${L(0)}.size; const f = ${LS(0, '.frame')}.getBoundingClientRect(); return s.zoom === 2 && Math.abs(s.w - 2 * f.width) < 2 && s.x <= 0 && !${LS(0, '[data-do=zoom]')}.hidden; })()`), 'zoom(2) doubles the picture inside the frame and offers a way back');
    await click(LS(0, '[data-do=zoom]'));
    check(await ev(`${L(0)}.size.zoom === 1 && ${LS(0, '[data-do=zoom]')}.hidden`), 'the button shows the whole picture again');
    await ev(`${LS(0, '.frame')}.focus()`);
    await key(' ');
    check(await ev(`${L(0)}.state === 'stopped' && ${LS(0, '[data-do=play]')}.getAttribute('aria-label') === 'Play' && ${LS(0, '.live')}.textContent === 'Stopped'`), 'Space stops it; the last picture stays');
    await click(LS(0, '[data-do=play]'));
    await until(`${L(0)}.state === 'playing'`, 'playing again', 6000, `(() => { const l = ${L(0)}; const b = l.shadowRoot.querySelector('[data-do=play]'); const r = b.getBoundingClientRect(); const top = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2); return [l.state, l.error, document.hidden, b.getAttribute('aria-label'), top && top.localName + '.' + top.className, r.x, r.y, innerHeight]; })()`);
    check(await ev(`${L(0)}.snapshot().then((b) => b.type === 'image/jpeg' && b.size > 2000)`), 'snapshot() gives the picture as a JPEG');
    await shot('live-playing');
    await until(`${L(1)}.state === 'playing'`, 'the second test picture');
    check(await ev(`(() => { const l = ${L(1)}; const m = l.querySelector('.mark').getBoundingClientRect(); const f = l.shadowRoot.querySelector('.frame').getBoundingClientRect(); const s = l.size; return Math.abs(m.left - (f.left + s.x + 0.3 * s.w)) < 1.5 && Math.abs(m.width - 0.22 * s.w) < 1.5 && ${LS(1, '[data-do=source]')}.hidden && ${LS(1, '[data-do=snapshot]')}.hidden && !!l.querySelector('#own').offsetParent; })()`), 'the overlay lies on the picture, hidden controls are gone, and an own button sits in the bar');
    await ev(`${L(1)}.zoom(3, 0.5, 0.5)`);
    await sleep(300);
    check(await ev(`(() => { const l = ${L(1)}; const m = l.querySelector('.mark').getBoundingClientRect(); const f = l.shadowRoot.querySelector('.frame').getBoundingClientRect(); const s = l.size; return Math.abs(m.left - (f.left + s.x + 0.3 * s.w)) < 2 && Math.abs(m.width - 0.22 * s.w) < 2; })()`), 'the overlay follows the zoom');
    await ev(`${L(1)}.zoom(1)`);
    check(await ev(`${L(2)}.state === 'connecting' && ${LS(2, '.state strong')}.textContent === 'Connecting'`), 'connecting is a designed state');
    await until(`${L(3)}.state === 'waiting'`, 'the lost stream');
    check(await ev(`${LS(3, '.state span')}.textContent.includes('Trying again in') && ${said('ak-live', 3)}.includes('Trying again')`), 'a lost stream says so and tries again');
    check(await ev(`${L(4)}.state === 'denied' && ${LS(4, '.state')}.getAttribute('role') === 'alert' && ${L(5)}.state === 'unsupported' && !!${LS(5, '[data-do=retry]')}`), 'not allowed and not supported are designed states');
    check(await ev(`${L(6)}.state === 'stopped' && ${LS(6, '.bar')}.hidden`), 'paused does not start, and the bar can be left out');
    await click(Q('[data-live=bare]'));
    await until(`${L(6)}.state === 'playing'`, 'play() from other code');
    check(true, 'play() starts it from other code');
    await shot('live-states');

    // Sizes and codecs read from the camera (here: from the stand-in answer).
    check(await ev(`import('../ui/components/live/props.js').then((m) => { const p = m.imageProps('root.Properties.Image.Format=jpeg,h264\\r\\nroot.Properties.Image.Resolution=640x360,1920x1080,640x360\\nroot.Properties.Image.I1.H264.Resolution=800x600,1280x720', 1); const q = m.imageProps('root.Properties.Image.Format=jpeg,h264\\nroot.Properties.Image.Resolution=640x360\\nroot.Properties.Image.I1.H264.Resolution=800x600,1280x720', 2); return p.codecs.join() === 'h264' && p.sizes.h264.join() === '1920x1080,640x360' && q.sizes.h264.join() === '1280x720,800x600' && q.sizes.jpeg.join() === '640x360' && m.imageProps('', 1).sizes.h264.length === 0; })`), 'the camera\'s answer is read per channel: codecs, sizes largest first, without doubles');
    await until(`${L(7)}.state === 'playing'`, 'the picture with lists from the camera');
    await click(LS(7, '[data-do=source]'));
    await until(`${LS(7, '.menu')}.matches(':popover-open')`, 'the source list from the camera');
    check(await ev(`(() => { const o = [...${L(7)}.shadowRoot.querySelectorAll('.menu .opt')].map((x) => x.textContent.trim()); return o.join() === '1920 x 1080,1280 x 720,640 x 360,320 x 180,H.264,H.265'; })()`), 'with "camera" the source list holds what the camera has');
    await click(`${L(7)}.shadowRoot.querySelectorAll('.menu .opt')[5]`);
    await until(`${L(7)}.source.codec === 'h265' && ${L(7)}.state === 'playing'`, 'the other codec');
    await click(LS(7, '[data-do=source]'));
    await until(`${LS(7, '.menu')}.matches(':popover-open')`, 'the source list again');
    check(await ev(`${L(7)}.shadowRoot.querySelectorAll('.menu [data-set=resolution]').length === 2`), 'the sizes follow the codec that plays');
    await key('Escape');

    console.log('Draw');
    await ev(`location.hash = '#ak-draw'`);
    await until(`document.querySelectorAll('ak-draw').length === 3 && document.querySelector('ak-live').state === 'playing' && document.getElementById('shown').value.length === 4`, 'the draw page');
    const D = `document.getElementById('draw')`;
    // A place on the picture, given as fractions of it.
    const onPic = async (x, y) => ev(`(() => { const d = ${D}; d.scrollIntoView({ block: 'center' }); const r = d.getBoundingClientRect(); return { x: r.left + r.width * ${x}, y: r.top + r.height * ${y} }; })()`);
    const press = async (x, y) => { const p = await onPic(x, y); await send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...p }); await send('Input.dispatchMouseEvent', { type: 'mousePressed', ...p, button: 'left', clickCount: 1 }); await send('Input.dispatchMouseEvent', { type: 'mouseReleased', ...p, button: 'left', clickCount: 1 }); };
    const drag = async (x1, y1, x2, y2) => {
      const a = await onPic(x1, y1); const b = await onPic(x2, y2);
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...a });
      await send('Input.dispatchMouseEvent', { type: 'mousePressed', ...a, button: 'left', clickCount: 1 });
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: (a.x + b.x) / 2, y: (a.y + b.y) / 2, button: 'left', buttons: 1 });
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...b, button: 'left', buttons: 1 });
      await send('Input.dispatchMouseEvent', { type: 'mouseReleased', ...b, button: 'left', clickCount: 1 });
    };
    const near = (a, b) => `Math.abs(${a} - ${b}) < 0.012`;
    check(await ev(`(() => { const l = document.querySelector('ak-live'); const f = l.shadowRoot.querySelector('.frame').getBoundingClientRect(); const b = l.shadowRoot.querySelector('.bar').getBoundingClientRect(); return b.top >= f.bottom && getComputedStyle(l.shadowRoot.querySelector('.bar')).opacity === '1'; })()`), 'with bar="below" the controls are under the picture and stay');
    check(await ev(`(() => { const l = document.querySelector('ak-live'); const d = ${D}.getBoundingClientRect(); const f = l.shadowRoot.querySelector('.frame').getBoundingClientRect(); return Math.abs(d.width - l.size.w) < 1 && Math.abs(d.left - f.left - l.size.x) < 1; })()`), 'in the overlay slot the drawing area is the picture');
    await drag(0.2, 0.2, 0.5, 0.6);
    check(await ev(`(() => { const v = ${D}.value; return v.length === 1 && v[0].type === 'rect' && ${near('v[0].x', 0.2)} && ${near('v[0].y', 0.2)} && ${near('v[0].w', 0.3)} && ${near('v[0].h', 0.4)} && ${D}.selected === v[0].id; })()`), 'dragging draws a rectangle, in fractions of the picture, and selects it');
    check(await ev(`${D}.shadowRoot.querySelectorAll('.h').length === 4 && ${D}.shadowRoot.querySelector('g[data-id]').getAttribute('aria-label') === 'Rectangle 1, selected'`), 'the selected shape shows its corners and has a name');
    await drag(0.5, 0.6, 0.7, 0.8);
    check(await ev(`(() => { const v = ${D}.value[0]; return ${near('v.x', 0.2)} && ${near('v.w', 0.5)} && ${near('v.h', 0.6)}; })()`), 'dragging a corner reshapes it; the opposite corner stays');
    await drag(0.4, 0.5, 0.5, 0.45);
    check(await ev(`(() => { const v = ${D}.value[0]; return ${near('v.x', 0.3)} && ${near('v.y', 0.15)} && ${near('v.w', 0.5)}; })()`), 'dragging the shape moves it');
    await ev(`${D}.shadowRoot.querySelector('g[data-id]').focus()`);
    await key('ArrowRight');
    await key('ArrowDown');
    check(await ev(`(() => { const v = ${D}.value[0]; return ${near('v.x', 0.31)} && ${near('v.y', 0.16)} && ${D}.shadowRoot.activeElement?.dataset.key === 'g:' + v.id; })()`), 'the arrow keys move it, and the focus stays on it');
    await click(Q('[data-draw=undo]'));
    await click(Q('[data-draw=undo]'));
    check(await ev(`(() => { const v = ${D}.value[0]; return ${near('v.x', 0.3)} && ${near('v.y', 0.15)} && ${D}.canRedo; })()`), 'Undo takes steps back');
    await click(`${A('#drawtool button')}[4]`);
    await press(0.1, 0.7);
    await press(0.3, 0.75);
    await press(0.25, 0.95);
    check(await ev(`!!${D}.shadowRoot.querySelector('.draft') && ${D}.value.length === 1`), 'a polygon is drawn press by press and is not a shape until it is ended');
    await ev(`${D}.shadowRoot.querySelector('svg').focus()`);
    await key('Enter');
    check(await ev(`(() => { const v = ${D}.value; return v.length === 2 && v[1].type === 'polygon' && v[1].points.length === 3 && ${near('v[1].points[2][1]', 0.95)}; })()`), 'Enter ends the polygon');
    await ev(`${D}.shadowRoot.querySelector('.h.mid').dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0, pointerId: 1, clientX: ${D}.getBoundingClientRect().left + 10, clientY: ${D}.getBoundingClientRect().top + 10 })); ${D}.shadowRoot.querySelector('svg').dispatchEvent(new PointerEvent('pointerup', { bubbles: true, pointerId: 1 }))`);
    check(await ev(`${D}.value[1].points.length === 4`), 'a press on the middle of an edge adds a corner');
    await ev(`${D}.shadowRoot.querySelector('.h:not(.mid)').focus()`);
    await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Delete', code: 'Delete', windowsVirtualKeyCode: 46 });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Delete', code: 'Delete', windowsVirtualKeyCode: 46 });
    check(await ev(`${D}.value[1].points.length === 3`), 'Delete on a corner removes the corner');
    await click(`${A('#drawtool button')}[2]`);
    await drag(0.05, 0.05, 0.25, 0.1); // on a free place: a press on a shape would move that shape
    check(await ev(`(() => { const v = ${D}.value[2]; return v.type === 'line' && v.dir === 1 && ${D}.shadowRoot.querySelectorAll('.arrow').length === 1; })()`), 'a line gets a direction arrow');
    await ev(`${D}.shadowRoot.querySelector('g[data-id="' + ${D}.value[2].id + '"]').focus()`);
    await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'd', code: 'KeyD', windowsVirtualKeyCode: 68 });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'd', code: 'KeyD', windowsVirtualKeyCode: 68 });
    check(await ev(`${D}.value[2].dir === -1`), 'D turns the direction around');
    await shot('draw');
    await ev(`${D}.shadowRoot.querySelector('g[data-id="' + ${D}.value[2].id + '"]').focus()`);
    await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Delete', code: 'Delete', windowsVirtualKeyCode: 46 });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Delete', code: 'Delete', windowsVirtualKeyCode: 46 });
    check(await ev(`${D}.value.length === 2 && ${D}.selected === null`), 'Delete on a shape removes it');
    check(await ev(`(() => { const d = document.getElementById('shown'); return d.shadowRoot.querySelectorAll('g[data-id]').length === 4 && d.shadowRoot.querySelectorAll('.h').length === 0 && !d.shadowRoot.querySelector('[tabindex]:not(svg)') && d.shadowRoot.querySelectorAll('text').length === 3 && getComputedStyle(d).pointerEvents === 'none'; })()`), 'read only shows shapes with labels and lets presses through');
    await ev(`(() => { const d = document.getElementById('squares'); d.value = []; })()`);
    const SQ = `document.getElementById('squares')`;
    const sq = async (x, y) => ev(`(() => { const d = ${SQ}; d.scrollIntoView({ block: 'center' }); const r = d.getBoundingClientRect(); return { x: r.left + r.width * ${x}, y: r.top + r.height * ${y} }; })()`);
    for (const [x1, y1, x2, y2] of [[0.1, 0.1, 0.5, 0.9], [0.55, 0.1, 0.7, 0.3], [0.75, 0.6, 0.9, 0.9]]) {
      const a = await sq(x1, y1); const b = await sq(x2, y2);
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...a });
      await send('Input.dispatchMouseEvent', { type: 'mousePressed', ...a, button: 'left', clickCount: 1 });
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...b, button: 'left', buttons: 1 });
      await send('Input.dispatchMouseEvent', { type: 'mouseReleased', ...b, button: 'left', clickCount: 1 });
    }
    check(await ev(`(() => { const d = ${SQ}; const r = d.getBoundingClientRect(); const v = d.value; return v.length === 2 && v.every((s) => Math.abs(s.w * r.width - s.h * r.height) < 1.5); })()`), 'aspect keeps rectangles square in pixels, and max stops at two');

    console.log('Params');
    await ev(`location.hash = '#ak-params'`);
    const PA = (n) => `document.querySelectorAll('ak-params')[${n}]`;
    await until(`document.querySelectorAll('ak-params').length === 7 && ${PA(0)}.querySelectorAll('.row').length === 6 && !!${PA(4)}.querySelector('[role=alert] button')`, 'the settings page');
    check(await ev(`(() => { const p = ${PA(0)}; const caps = [...p.querySelectorAll('.cap')].map((c) => c.textContent); return caps.join() === 'Video,More' && p.querySelectorAll('.group').length === 3 && p.querySelector('[data-key=name] ak-field').value === 'Front door' && p.querySelector('[data-key=fps] ak-number').value === 25 && p.querySelector('[data-key=mode] ak-select').value === 'always' && !p.querySelector('[data-key=sound] ak-switch').checked && !!p.querySelector('[data-key=note] textarea'); })()`), 'the form is built from the fields: groups, kinds and values');
    check(await ev(`(() => { const p = ${PA(0)}; return p.querySelector('[data-key=name] input').maxLength === 40 && p.querySelector('[data-key=fps] ak-number').getAttribute('max') === '30' && p.querySelector('[data-key=name] .sub').textContent === 'Shown in the picture'; })()`), 'limits and hints come from the fields');
    await ev(`window.__pc = []; ${PA(0)}.addEventListener('change', (e) => window.__pc.push(e.detail))`);
    await click(`${PA(0)}.querySelector('[data-key=sound] ak-switch')`);
    check(await ev(`${PA(0)}.querySelector('[data-key=sound]').dataset.state === 'saving' && window.__pc.length === 0`), 'a change is being saved, and is not reported before it is kept');
    await until(`${PA(0)}.querySelector('[data-key=sound]').dataset.state === 'saved'`, 'saved');
    check(await ev(`window.__pc.length === 1 && window.__pc[0].key === 'sound' && window.__pc[0].value === true && ${PA(0)}.values.sound === true && !!${PA(0)}.querySelector('[data-key=sound] .ak-pmark svg')`), 'once kept it shows a mark and fires one "change" with key, value and all values');
    await click(`${PA(0)}.querySelector('[data-key=name] input')`);
    await ev(`${PA(0)}.querySelector('[data-key=name] input').select()`);
    await type('Back gate');
    await key('Enter');
    await until(`window.__pc.length === 2`, 'the name saved');
    check(await ev(`window.__pc[1].key === 'name' && window.__pc[1].value === 'Back gate'`), 'a typed text is saved with Enter');
    await ev(`(() => { const n = ${PA(0)}.querySelector('[data-key=gain] ak-number'); n.querySelector('input').focus(); n.querySelector('input').select(); })()`);
    await type('1.5');
    await key('Enter');
    await until(`window.__pc.length === 3`, 'the gain saved');
    check(await ev(`window.__pc[2].value === 1.5 && ${PA(0)}.querySelector('[data-key=gain] ak-number').value === 1.5`), 'a number is saved as a number');
    await until(`!${PA(0)}.querySelector('[data-key=sound]').dataset.state`, 'the mark going away', 4000);
    await shot('params');
    await ev(`window.__pe = []; ${PA(2)}.addEventListener('error', (e) => window.__pe.push(e.detail)); ${PA(2)}.scrollIntoView({ block: 'center' })`);
    await click(`${PA(2)}.querySelector('[data-key=sound] ak-switch')`);
    await until(`${PA(2)}.querySelector('[data-key=sound]').dataset.state === 'refused'`, 'refused');
    check(await ev(`(() => { const r = ${PA(2)}.querySelector('[data-key=sound]'); const s = r.querySelector('.sub'); return s.textContent.includes('No space left on device') && s.getAttribute('role') === 'alert' && window.__pe.length === 1 && ${PA(2)}.values.sound === false; })()`), 'a change that cannot be kept says why, as an alert, and the kept values stay');
    check(await ev(`[...${PA(3)}.querySelectorAll('ak-field, ak-number, ak-select, ak-switch')].every((c) => c.hasAttribute('disabled'))`), 'read only disables every control');
    check(await ev(`${PA(4)}.innerText.includes('The camera did not answer') && (() => { const x = ${PA(5)}; x.reload(); return x.getAttribute('aria-busy') === 'true'; })() && ${PA(6)}.innerText.includes('no settings')`), 'failed, reading and empty are designed');
    // Camera parameters: read-only values are text on the strip, a secret is never shown.
    await until(`${PA(1)}.querySelectorAll('.row[data-key]').length === 7`, 'the camera parameters');
    check(await ev(`(() => { const p = ${PA(1)}; const model = p.querySelector('[data-key="root.Brand.ProdShortName"]'); const upnp = p.querySelector('[data-key="root.Network.UPnP.Enabled"]'); return model.lastElementChild.matches('span.val') && model.lastElementChild.textContent === 'AXIS Q1656' && upnp.lastElementChild.textContent === 'Yes' && !model.querySelector('ak-field') && p.querySelector('[data-key=Level] ak-select').value === '10'; })()`), 'a parameter that is only read is plain text on the strip, the others are controls');
    check(await ev(`(() => { const f = ${PA(1)}.querySelector('[data-key=Token] ak-field'); return f.getAttribute('type') === 'password' && f.value === '' && f.getAttribute('placeholder') === 'Not set'; })()`), 'a secret starts as an empty password field that says nothing is kept');
    await click(`${PA(1)}.querySelector('[data-key=Token] input')`);
    await type('s3cret');
    await key('Enter');
    await until(`${PA(1)}.querySelector('[data-key=Token]').dataset.state === 'saved'`, 'the secret to be kept');
    check(await ev(`(() => { const f = ${PA(1)}.querySelector('[data-key=Token] ak-field'); return f.value === '' && f.getAttribute('placeholder').startsWith('Kept') && ${PA(1)}.values.Token === ''; })()`), 'a kept secret is not sent back: the field empties and says one is kept');


    console.log('Log');
    await ev(`location.hash = '#ak-log'`);
    const G = (n) => `document.querySelectorAll('ak-log')[${n}]`;
    await until(`document.querySelectorAll('ak-log').length === 4 && ${G(0)}.lines.length >= 8 && !!${G(2)}.querySelector('[role=alert]') && !!${G(3)}.querySelector('[role=alert]')`, 'the log page');
    check(await ev(`(() => { const g = ${G(0)}; const l = g.lines; return l[6].kind === 'bad' && l[6].text.includes('caused by: No such file') && l[4].kind === 'warn' && l[0].pid === '4711' && g.querySelectorAll('.ak-lday').length === 2 && g.querySelectorAll('.ak-ll.bad b')[0].textContent === 'ERR'; })()`), 'the lines are read with time, level and text; a line of two belongs together; days are set apart');
    check(await ev(`!${G(0)}.innerText.includes('b8a44f') && !JSON.stringify(${G(0)}.lines).includes('b8a44f')`), 'the camera\'s host name, which holds the serial number, is not shown or given out');
    await click(`${G(0)}.querySelectorAll('ak-seg button')[2]`);
    check(await ev(`${G(0)}.querySelectorAll('.ak-ll').length === 1 && ${G(0)}.querySelector('.badge').textContent.startsWith('1 of ')`), 'Errors shows the errors only and says how many of how many');
    await click(`${G(0)}.querySelectorAll('ak-seg button')[0]`);
    await click(`${G(0)}.querySelector('ak-field input')`);
    await type('stream');
    check(await ev(`${G(0)}.querySelectorAll('.ak-ll').length === 2`), 'the search narrows the lines while typing');
    await ev(`(() => { const i = ${G(0)}.querySelector('ak-field input'); i.value = ''; i.dispatchEvent(new Event('input', { bubbles: true })); })()`);
    const linesBefore = await ev(`${G(0)}.lines.length`);
    await until(`${G(0)}.lines.length > ${linesBefore}`, 'the next reading', 9000);
    check(true, 'it reads again by itself');
    await click(`${G(0)}.querySelector('[data-do=pause]')`);
    check(await ev(`${G(0)}.hasAttribute('paused') && ${G(0)}.querySelector('[data-do=pause]').textContent === 'Resume'`), 'Pause stops the readings');
    await shot('log');
    check(await ev(`${G(1)}.querySelector('.ak-lr').dataset.empty === 'The app wrote nothing yet' && ${G(2)}.innerText.includes('Only an administrator may read the log') && ${G(3)}.innerText.includes('The camera did not answer') && !!${G(3)}.querySelector('[data-do=again]')`), 'empty, not allowed and no answer are designed');

    console.log('Files');
    await ev(`location.hash = '#ak-files'`);
    const F = (n) => `document.querySelectorAll('ak-files')[${n}]`;
    await until(`document.querySelectorAll('ak-files').length === 9 && ${F(0)}.files.length === 3 && !!${F(5)}.querySelector('[role=alert]')`, 'the files page');
    check(await ev(`(() => { const f = ${F(0)}; const rows = [...f.querySelectorAll('.row[data-name]')]; return rows.length === 3 && rows[0].dataset.name === 'Entrance (night).mp4' && rows[0].innerText.includes('48.2 MB') && rows[1].innerText.includes('18.0 kB') && f.querySelector('.ak-fhead').innerText.includes('3 files') && f.querySelector('.ak-fhead').innerText.includes('of 256 MB') && rows[0].querySelector('a[download]').getAttribute('href') === 'fake/files/Entrance%20(night).mp4'; })()`), 'files are listed by name with size and time, what they take, and a download link');
    await ev(`window.__fc = []; ${F(0)}.addEventListener('change', (e) => window.__fc.push(e.detail.map((f) => f.name).join('|')))`);
    await ev(`${F(0)}.upload([new File([new Uint8Array(5 * 1024 * 1024)], 'new clip.mp4')])`);
    await until(`!!${F(0)}.querySelector('.row[data-id] ak-progress') && Number(${F(0)}.querySelector('.row[data-id] ak-progress').getAttribute('value')) > 0`, 'the first piece');
    check(await ev(`(() => { const r = ${F(0)}.querySelector('.row[data-id]'); return r.innerText.includes('new clip.mp4') && r.innerText.includes('of 5.0 MB') && !!r.querySelector('[data-do=stop]') && ${F(0)}.files.length === 3; })()`), 'a file is sent in pieces with progress, and is not listed before it is whole');
    await until(`${F(0)}.files.length === 4 && !${F(0)}.querySelector('.row[data-id]')`, 'the upload done');
    check(await ev(`window.__fc.length === 1 && window.__fc[0].includes('new clip.mp4') && ${F(0)}.querySelector('.ak-fhead').innerText.includes('4 files')`), 'once whole it is listed and "change" fires once');
    await ev(`${F(0)}.upload([new File([new Uint8Array(40 * 1024 * 1024)], 'long.mp4')])`);
    await until(`!!${F(0)}.querySelector('.row[data-id] [data-do=stop]')`, 'the long upload');
    await click(`${F(0)}.querySelector('.row[data-id] [data-do=stop]')`);
    await until(`!${F(0)}.querySelector('.row[data-id]')`, 'the upload stopped');
    check(await ev(`${F(0)}.files.length === 4`), 'Cancel stops an upload and nothing is listed');
    await click(`${F(0)}.querySelector('.row[data-name="logo.png"] [data-do=rename]')`);
    check(await ev(`(() => { const i = ${F(0)}.querySelector('ak-field input'); return document.activeElement === i && i.value === 'logo.png' && i.selectionStart === 0 && i.selectionEnd === 4; })()`), 'Rename puts the name into a field, with the part before the ending marked');
    await type('brand');
    await key('Enter');
    await until(`window.__fc.length === 2`, 'the rename done');
    check(await ev(`${F(0)}.files.some((f) => f.name === 'brand.png') && !${F(0)}.files.some((f) => f.name === 'logo.png') && !${F(0)}.querySelector('ak-field')`), 'Enter keeps the new name');
    await click(`${F(0)}.querySelector('.row[data-name="brand.png"] [data-do=rename]')`);
    await ev(`${F(0)}.querySelector('ak-field input').select()`);
    await type('welcome.mp4');
    await key('Enter');
    await until(`!!${F(0)}.querySelector('.row[data-name="brand.png"] .sub.ak-bad')`, 'the refused name');
    check(await ev(`${F(0)}.querySelector('.row[data-name="brand.png"] .sub').textContent === 'There is a file "welcome.mp4" already' && window.__fc.length === 2`), 'a name that is taken is refused with the app\'s sentence');
    await click(`${F(0)}.querySelector('.row[data-name="brand.png"] [data-do=rename]')`);
    await key('Escape');
    check(await ev(`!${F(0)}.querySelector('ak-field') && ${F(0)}.files.some((f) => f.name === 'brand.png')`), 'Escape gives up renaming');
    await click(`${F(0)}.querySelector('.row[data-name="brand.png"] [data-do=remove]')`);
    check(await ev(`${F(0)}.files.length === 4 && ${F(0)}.querySelector('.row[data-name="brand.png"] [data-do=remove]').textContent === 'Remove?'`), 'Remove asks first');
    await click(`${F(0)}.querySelector('.row[data-name="brand.png"] [data-do=remove]')`);
    await until(`${F(0)}.files.length === 3`, 'the removal');
    check(await ev(`window.__fc.length === 3 && !${F(0)}.querySelector('.row[data-name="brand.png"]')`), 'the second press removes the file');
    await ev(`(() => { const f = ${F(1)}; f.scrollIntoView({ block: 'center' }); const dt = new DataTransfer(); dt.items.add(new File(['hello'], 'dropped.txt')); f.dispatchEvent(new DragEvent('dragenter', { bubbles: true, cancelable: true, dataTransfer: dt })); window.__drop = f.hasAttribute('data-drop'); f.dispatchEvent(new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer: dt })); })()`);
    await until(`${F(1)}.files.length === 1`, 'the dropped file');
    check(await ev(`window.__drop && !${F(1)}.hasAttribute('data-drop') && ${F(1)}.files[0].name === 'dropped.txt' && ${F(1)}.files[0].size === 5`), 'files dropped on the list are sent; the list shows that it takes them');
    await ev(`${F(2)}.upload([new File(['x'], 'notes.txt'), new File([new Uint8Array(2 * 1024 * 1024)], 'big.png'), new File(['x'], 'ok.PNG')])`);
    await until(`${F(2)}.files.length === 1`, 'the one picture that fits');
    check(await ev(`(() => { const bad = [...${F(2)}.querySelectorAll('.row[data-id] .ak-bad')].map((x) => x.textContent); return bad.length === 2 && bad[0] === 'Only files ending in png, jpg are taken' && bad[1].startsWith('A file may be 1.0 MB at most') && ${F(2)}.files[0].name === 'ok.PNG' && ${F(2)}.querySelector('input[type=file]').accept === '.png,.jpg'; })()`), 'what the limits do not allow is refused before sending, each with its reason');
    await click(`${F(2)}.querySelector('.row[data-id] [data-do=dismiss]')`);
    check(await ev(`${F(2)}.querySelectorAll('.row[data-id]').length === 1`), 'a refused file can be dismissed');
    await ev(`${F(3)}.upload([new File(['x'], 'one.txt')])`);
    await until(`!!${F(3)}.querySelector('.row[data-id] .ak-bad')`, 'the refusal of the app');
    check(await ev(`${F(3)}.querySelector('.row[data-id] .ak-bad').textContent === 'The files may take 256 MB together at most'`), 'a refusal by the app shows its sentence');
    check(await ev(`(() => { const f = ${F(4)}; return !f.querySelector('[data-do=add], [data-do=rename], [data-do=remove], input') && f.querySelectorAll('a[download]').length >= 3; })()`), 'read only lists and lets download only');
    check(await ev(`${F(5)}.innerText.includes('The camera did not answer') && !!${F(5)}.querySelector('[data-do=again]') && (() => { const x = ${F(6)}; x.reload(); return x.getAttribute('aria-busy') === 'true'; })()`), 'failed and reading are designed');
    await ev(`${F(0)}.scrollIntoView({ block: 'center' })`);
    await shot('files');

    console.log('Colour, date, meter, tiles, table, split');
    await ev(`location.hash = '#elements/ak-color'`);
    await until(`document.querySelectorAll('#el-ak-color ak-color button.ak-sel').length === 6 && document.querySelectorAll('#el-ak-split .ak-bar').length === 3`, 'the new elements');
    {
      const C = (n) => `document.querySelectorAll('#el-ak-color ak-color')[${n}]`;
      const out = (el) => `${el}.closest('.stage').querySelector(':scope > output').textContent`;
      await click(`${C(0)}.querySelector('button')`);
      await until(`${C(0)}.isOpen && document.activeElement?.classList.contains('ak-sq')`, 'the colour panel');
      check(true, 'a colour opens its panel and the focus goes to the square');
      await key('ArrowLeft');
      check(await ev(`${C(0)}.value !== '#ffcc00' && /^#ffc[c-f]0[0-9a-f]$/.test(${C(0)}.value) && ${out(C(0))} === 'change: ' + JSON.stringify(${C(0)}.value)`), 'an arrow key in the square changes the saturation and tells the page: ' + (await ev(`${C(0)}.value`)));
      await click(`${C(0)}.querySelector('.ak-sq')`);
      check(await ev(`(() => { const v = ${C(0)}.value; const [r, b] = [parseInt(v.slice(1, 3), 16), parseInt(v.slice(5, 7), 16)]; return Math.abs(r - 128) < 10 && Math.abs(b - 64) < 8 && ${C(0)}.querySelector('.ak-hex').value === v; })()`), 'a press in the middle of the square gives half saturation and brightness, and the hex field follows: ' + (await ev(`${C(0)}.value`)));
      await key('Escape');
      check(await ev(`!${C(0)}.isOpen && getComputedStyle(${C(0)}.querySelector('.ak-panel')).display === 'none' && document.activeElement === ${C(0)}.querySelector('button') && ${C(0)}.querySelector('.ak-sv').textContent === ${C(0)}.value`), 'Escape closes it, the focus is back on the button, and the button shows the colour');
      await click(`${C(1)}.querySelector('button')`);
      await until(`${C(1)}.isOpen`, 'the second colour panel');
      await click(`${C(1)}.querySelector('[data-c="#30a46c"]')`);
      check(await ev(`${C(1)}.value === '#30a46c' && ${out(C(1))} === 'change: "#30a46c"'`), 'a swatch sets its colour with one press');
      await click(`${C(1)}.querySelector('.ak-hex')`);
      await ev(`${C(1)}.querySelector('.ak-hex').select()`);
      await type('#12ab');
      const half = await ev(`${C(1)}.value === '#30a46c' && ${C(1)}.querySelector('.ak-hex').hasAttribute('aria-invalid')`);
      await type('ef');
      check(half && await ev(`${C(1)}.value === '#12abef' && !${C(1)}.querySelector('.ak-hex').hasAttribute('aria-invalid')`), 'a hex value is taken once it is whole; half of one is marked and changes nothing');
      await key('Enter');
      check(await ev(`!${C(1)}.isOpen && ${C(2)}.value === null && ${C(2)}.querySelector('.ak-sv').textContent === 'No colour' && ${C(3)}.value === '#0091ff80'`), 'Enter in the hex field closes; no colour and a colour with opacity are shown as such');
      await click(`${C(3)}.querySelector('button')`);
      await until(`${C(3)}.isOpen && !!${C(3)}.querySelector('.ak-alpha')`, 'the panel with opacity');
      check(await ev(`${C(3)}.querySelector('.ak-alpha').value === '50' && ${C(5)}.querySelector('button').disabled`), 'with alpha there is a slider for the opacity; a disabled one cannot be opened');
      await shot('color-open');
      await key('Escape');

      const D = (n) => `document.querySelectorAll('#el-ak-date ak-date')[${n}]`;
      await click(`${D(0)}.querySelector('button')`);
      await until(`${D(0)}.isOpen && document.activeElement?.dataset.day === '2026-12-05'`, 'the month');
      check(await ev(`${D(0)}.querySelector('.ak-chead span').textContent === 'December 2026' && ${D(0)}.querySelectorAll('.ak-day').length === 42 && ${D(0)}.querySelector('.ak-cgrid abbr').textContent === 'Mo'`), 'a date opens on the month of its day, six weeks from Monday, with the focus on the day');
      await key('ArrowRight');
      await key('ArrowDown');
      check(await ev(`document.activeElement?.dataset.day === '2026-12-13'`), 'the arrow keys move by a day and by a week');
      await key('PageDown');
      check(await ev(`document.activeElement?.dataset.day === '2027-01-13' && ${D(0)}.querySelector('.ak-chead span').textContent === 'January 2027'`), 'Page down goes to the next month, over the end of the year');
      await key('Enter');
      check(await ev(`!${D(0)}.isOpen && getComputedStyle(${D(0)}.querySelector('.ak-panel')).display === 'none' && ${D(0)}.value === '2027-01-13' && ${D(0)}.querySelector('.ak-sv').textContent === '13 Jan 2027' && ${out(D(0))} === 'change: "2027-01-13"' && ${D(0)}.date.getDate() === 13`), 'Enter chooses the day, closes, and tells the page');
      await click(`${D(1)}.querySelector('button')`);
      await until(`${D(1)}.isOpen`, 'the empty date', 6000, `JSON.stringify([${D(1)}.outerHTML.slice(0, 300), document.activeElement?.outerHTML.slice(0, 120), ${D(0)}.isOpen])`);
      const shown = await ev(`${D(1)}.querySelector('.ak-sv').textContent`);
      await click(`${D(1)}.querySelector('[data-do=now]')`);
      const today = await ev(`(() => { const d = new Date(); return d.getFullYear() + '-' + String(d.getMonth() + 1).padStart(2, '0') + '-' + String(d.getDate()).padStart(2, '0'); })()`);
      const took = await ev(`${D(1)}.value`);
      await click(`${D(1)}.querySelector('button')`);
      await until(`${D(1)}.isOpen`, 'the date again');
      await click(`${D(1)}.querySelector('[data-do=clear]')`);
      check(shown === 'Open end' && took === today && await ev(`${D(1)}.value === null && ${out(D(1))} === 'change: null'`), '"Today" takes today and "Clear" takes the value away; the placeholder says so');
      await click(`${D(2)}.querySelector('button')`);
      await until(`${D(2)}.isOpen && document.activeElement?.getAttribute('aria-label') === 'Hours'`, 'the time');
      await key('ArrowUp');
      await key('Tab');
      await key('ArrowDown');
      check(await ev(`${D(2)}.value === '07:29' && !${D(2)}.querySelector('.ak-cal')`), 'a time has hours and minutes that count with the arrow keys, and no month: ' + (await ev(`${D(2)}.value`)));
      await key('Enter');
      await click(`${D(3)}.querySelector('button')`);
      await until(`${D(3)}.isOpen`, 'day and time');
      await click(`${D(3)}.querySelector('[data-day="2026-12-31"]')`);
      check(await ev(`${D(3)}.isOpen && ${D(3)}.value === '2026-12-31T18:00' && ${D(3)}.querySelector('.ak-sv').textContent === '31 Dec 2026, 18:00'`), 'with day and time a day keeps the time, and the panel stays open for it');
      await shot('date-open');
      await click(`${D(3)}.querySelector('[data-do=done]')`);
      await click(`${D(4)}.querySelector('button')`);
      await until(`${D(4)}.isOpen`, 'the limited date');
      check(await ev(`${D(4)}.querySelector('[data-day="2026-12-02"]').disabled && !${D(4)}.querySelector('[data-day="2026-12-03"]').disabled && ${D(4)}.querySelector('[data-day="2026-12-21"]').disabled && ${D(4)}.querySelector('.ak-cgrid abbr').textContent === 'Su' && !${D(4)}.querySelector('[data-do=clear]')`), 'days before the first and after the last cannot be chosen; the week can start on Sunday; a required one has no Clear');
      await click(`document.querySelector('#el-ak-date h2')`);
      check(await ev(`!${D(4)}.isOpen && ${D(4)}.value === '2026-12-10'`), 'a press elsewhere closes the panel and changes nothing');

      const M = `[...document.querySelectorAll('#el-ak-meter ak-meter')]`;
      check(await ev(`JSON.stringify(${M}.map((m) => m.level)) === '["","ok","warn","bad","ok","bad","ok"]' && ${M}[3].querySelector('[role=meter]').getAttribute('aria-valuetext') === '84 \u00b0C' && ${M}[1].querySelector('i').style.width === '35%'`), 'a meter is coloured by its two limits, the other way round with good="high": ' + (await ev(`JSON.stringify(${M}.map((m) => m.level))`)));
      check(await ev(`${M}[6].querySelector('output').hidden && getComputedStyle(${M}[3].querySelector('i')).backgroundColor !== getComputedStyle(${M}[1].querySelector('i')).backgroundColor`), 'the figure can be left out; bad and ok have different colours');

      const T = (n) => `document.querySelectorAll('#el-ak-tiles ak-tiles')[${n}]`;
      check(await ev(`${T(0)}.querySelectorAll('.ak-tile').length === 4 && ${T(0)}.items[1].sub === 'H.264, 1920 x 1080' && ${T(0)}.set('Clients', { value: 5, kind: 'warn' }) && ${T(0)}.querySelectorAll('.ak-tile')[2].querySelector('b').textContent === '5' && ${T(0)}.querySelectorAll('.ak-tile')[2].dataset.kind === 'warn' && !${T(0)}.set('None', 1)`), 'tiles are read from a list, and set() changes one figure');

      const B = (n) => `document.querySelectorAll('#el-ak-table ak-table')[${n}]`;
      const names = (n) => `[...${B(n)}.querySelectorAll('tbody tr')].map((r) => r.cells[0].textContent).join('|')`;
      check(await ev(`${names(0)} === 'entrance 2.mp4|entrance 10.mp4|Yard.mp4' && ${B(0)}.querySelector('th').getAttribute('aria-sort') === 'ascending'`), 'a table is read from a written one and sorted by name, numbers in names counted: ' + (await ev(names(0))));
      await click(`${B(0)}.querySelector('[data-sort=size]')`);
      const up = await ev(names(0));
      await click(`${B(0)}.querySelector('[data-sort=size]')`);
      check(up === 'Yard.mp4|entrance 10.mp4|entrance 2.mp4' && await ev(`${names(0)} === 'entrance 2.mp4|entrance 10.mp4|Yard.mp4' && ${B(0)}.getAttribute('sort') === '-size' && ${B(0)}.querySelectorAll('th')[2].getAttribute('aria-sort') === 'descending' && document.activeElement === ${B(0)}.querySelector('[data-sort=size]')`), 'a press on a head sorts by what the cells are worth, again turns the order, and the focus stays on the head');
      await ev(`window.__row = null; ${B(1)}.addEventListener('rowclick', (e) => { window.__row = e.detail; })`);
      await click(`${B(1)}.querySelectorAll('tbody tr')[1].cells[0]`);
      const byMouse = await ev(`window.__row?.name`);
      await ev(`${B(1)}.querySelectorAll('tbody tr')[0].focus()`);
      await key('Enter');
      check(byMouse === 'Car park' && await ev(`window.__row?.name === 'Front door' && ${B(2)}.querySelector('.ak-tnone').textContent === 'No recordings yet'`), 'a row can be chosen with the mouse and with Enter; a table without rows says so');
      check(await ev(`(() => { const t = ${B(2)}; t.columns = [{ key: 'name', label: 'Name', sort: true }, { key: 'size', label: 'Size', align: 'end', format: (v) => v + ' B' }, { key: 'go', label: '', render: (r) => Object.assign(document.createElement('button'), { className: 'pill tiny', textContent: 'Open ' + r.name }) }]; t.rows = [{ name: 'b', size: 2 }, { name: 'a', size: 10 }]; t.setAttribute('sort', '-size'); const r = t.querySelector('tbody tr'); return r.cells[0].textContent === 'a' && r.cells[1].textContent === '10 B' && r.cells[2].querySelector('button').textContent === 'Open a'; })()`), 'columns and rows can be set from data, with a text or a node of its own per cell');

      const S = (n) => `document.querySelectorAll('#el-ak-split ak-split')[${n}]`;
      const bar = (n) => `${S(n)}.querySelector('.ak-bar')`;
      check(await ev(`${S(0)}.children.length === 3 && ${bar(0)}.getAttribute('role') === 'separator' && ${bar(0)}.getAttribute('aria-valuenow') === '35' && Math.abs(${S(0)}.firstElementChild.getBoundingClientRect().width / ${S(0)}.getBoundingClientRect().width - 0.35) < 0.02`), 'a split puts a bar between its two panes, and the first has its share');
      const from = await point(bar(0));
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...from });
      await send('Input.dispatchMouseEvent', { type: 'mousePressed', ...from, button: 'left', clickCount: 1 });
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: from.x + 60, y: from.y, button: 'left', buttons: 1 });
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: from.x + 120, y: from.y, button: 'left', buttons: 1 });
      await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: from.x + 120, y: from.y, button: 'left', clickCount: 1 });
      const dragged = await ev(`${S(0)}.value`);
      check(dragged > 40 && dragged <= 70 && await ev(`${out(S(0))} === 'change: ' + ${S(0)}.value && !${S(0)}.hasAttribute('data-drag')`), 'dragging the bar moves it and tells the page when it is let go: ' + dragged);
      await key('End');
      const end = await ev(`${S(0)}.value`);
      await key('Home');
      const home = await ev(`${S(0)}.value`);
      await key('ArrowRight');
      const stepped = await ev(`${S(0)}.value`);
      await key('Enter');
      check(end === 70 && home === 20 && stepped === 22 && await ev(`${S(0)}.value === 35 && document.activeElement === ${bar(0)}`), 'with the keys: End and Home go to the limits, an arrow steps, Enter puts it back');
      await ev(`${bar(1)}.focus()`);
      await key('ArrowDown');
      await ev(`${bar(2)}.focus()`);
      await key('ArrowRight');
      check(await ev(`${S(1)}.value === 62 && ${bar(1)}.getAttribute('aria-orientation') === 'horizontal' && Math.abs(${S(1)}.firstElementChild.getBoundingClientRect().height / ${S(1)}.getBoundingClientRect().height - 0.62) < 0.03 && ${S(2)}.value === 50 && ${bar(2)}.tabIndex === -1`), 'one above the other it moves up and down; a disabled one does not move');
      await ev(`document.getElementById('el-ak-meter').scrollIntoView()`);
      await shot('meter-tiles-table');
    }

    console.log('Files on a storage');
    await ev(`location.hash = '#ak-files'`);
    await until(`document.querySelectorAll('ak-files').length === 9 && document.querySelectorAll('ak-files')[7].files.length === 3 && !!document.querySelectorAll('ak-files')[8].querySelector('[role=alert]')`, 'the files on a card');
    check(await ev(`(() => { const f = document.querySelectorAll('ak-files')[7]; return f.free === 3481 * 1024 * 1024 && /3\.4 GB free/.test(f.querySelector('.ak-fhead .sub').textContent); })()`), 'a folder on the card says how much is free: ' + (await ev(`document.querySelectorAll('ak-files')[7].querySelector('.ak-fhead .sub').textContent`)));
    check(await ev(`(() => { const f = document.querySelectorAll('ak-files')[7]; f.upload([new File([new Uint8Array(8)], 'big.bin')]); Object.defineProperty(File.prototype, '__x', { value: 1, configurable: true }); const big = { name: 'huge.mp4', size: 3600 * 1024 * 1024 }; f.upload([big]); return [...f.querySelectorAll('.row[data-id] .ak-bad')].some((x) => /are free/.test(x.textContent)); })()`), 'a file larger than the free room is refused before it is sent');
    check(await ev(`(() => { const a = document.querySelectorAll('ak-files')[8].querySelector('[role=alert]'); return /No SD card/.test(a.textContent) && /again every few seconds/.test(a.textContent); })()`), 'without a card the app\'s sentence is shown, and that it is looked for again');

    console.log('Pan, tilt, zoom');
    await ev(`location.hash = '#ak-ptz'`);
    {
      const P = (i) => `document.querySelectorAll('ak-ptz')[${i}]`;
      const asked = (of) => ev(`import('/ui/fake/ptz.js').then((m) => m.fakePtzAsked.filter((x) => x.startsWith('${of}?') && !x.includes('info=1') && !x.includes('query=')).map((x) => x.split('?')[1]))`);
      const forget = () => ev(`import('/ui/fake/ptz.js').then((m) => { m.fakePtzAsked.length = 0; })`);
      await until(`document.querySelectorAll('ak-ptz').length === 9 && ${P(0)}.state === 'ready' && ${P(5)}.state === 'ready' && ${P(6)}.state === 'none' && ${P(7)}.state === 'error' && ${P(8)}.state === 'ready'`, 'the PTZ examples', 6000, `[...document.querySelectorAll('ak-ptz')].map((x) => x.state)`);
      check(await ev(`${P(0)}.querySelectorAll('[data-dir]').length === 4 && !!${P(0)}.querySelector('[data-do=home]') && ${P(0)}.querySelectorAll('.ak-pside > button').length === 2 && ${P(0)}.querySelector('ak-menu').options.length === 4 && ${P(0)}.getAttribute('role') === 'group' && JSON.stringify(${P(0)}.info) === '{"move":true,"zoom":true,"home":true,"presets":["Home","Gate","Car park","Loading bay"]}'`), 'it shows what the camera offers: a pad, home, zoom and four presets');
      check(await ev(`!${P(2)}.querySelector('.ak-pad') && ${P(2)}.querySelectorAll('button').length === 2 && !!${P(3)}.querySelector('.ak-pad') && !${P(3)}.querySelector('ak-menu')`), 'a camera with zoom only gets no pad, one without presets no preset button');
      check(await ev(`${P(6)}.offsetWidth === 0 && ${P(7)}.offsetWidth === 0 && ${P(6)}.children.length === 0 && ${P(6)}.info === null`), 'no PTZ and no answer draw nothing: a state, not an error');
      check(await ev(`${P(0)}.querySelector('[data-dir]').offsetWidth === 32 && ${P(4)}.querySelector('[data-dir]').offsetWidth === 24 && [...${P(5)}.querySelectorAll('button')].every((b) => b.disabled)`), 'it follows the density and can be disabled');
      // Hold: one move on press, one stop on release, never a stream.
      await forget();
      const up = await point(`${P(0)}.querySelector('[data-dir=up]')`);
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...up });
      await send('Input.dispatchMouseEvent', { type: 'mousePressed', ...up, button: 'left', clickCount: 1 });
      await sleep(700);
      check(JSON.stringify(await asked('fake/ptz')) === '["camera=1&continuouspantiltmove=0,50&timeout=15"]' && await ev(`${P(0)}.moving && ${P(0)}.querySelector('[data-dir=up]').getAttribute('aria-pressed') === 'true'`), 'a held arrow is one move with a timeout, however long it is held');
      await send('Input.dispatchMouseEvent', { type: 'mouseReleased', ...up, button: 'left', clickCount: 1 });
      await sleep(350);
      check(JSON.stringify(await asked('fake/ptz')) === '["camera=1&continuouspantiltmove=0,50&timeout=15","camera=1&continuouspantiltmove=0,0"]' && await ev(`!${P(0)}.moving`), 'letting go is one stop');
      await shot('ptz');
      await forget();
      const right = await point(`${P(0)}.querySelector('[data-dir=right]')`);
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...right });
      await send('Input.dispatchMouseEvent', { type: 'mousePressed', ...right, button: 'left', clickCount: 1 });
      await sleep(200);
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: right.x + 200, y: right.y - 60, buttons: 1 });
      await sleep(350);
      check(JSON.stringify(await asked('fake/ptz')) === '["camera=1&continuouspantiltmove=50,0&timeout=15","camera=1&continuouspantiltmove=0,0"]', 'leaving the arrow while holding stops too');
      await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: right.x + 200, y: right.y - 60, button: 'left', clickCount: 1 });
      // Keys, with the focus inside.
      await forget();
      await ev(`${P(0)}.querySelector('[data-do=home]').focus()`);
      const hold = { key: 'ArrowLeft', code: 'ArrowLeft', windowsVirtualKeyCode: 37 };
      await send('Input.dispatchKeyEvent', { type: 'keyDown', ...hold });
      await send('Input.dispatchKeyEvent', { type: 'keyDown', ...hold, autoRepeat: true });
      await send('Input.dispatchKeyEvent', { type: 'keyDown', ...hold, autoRepeat: true });
      await sleep(250);
      await send('Input.dispatchKeyEvent', { type: 'keyUp', ...hold });
      await send('Input.dispatchKeyEvent', { type: 'keyDown', key: '+', code: 'NumpadAdd', windowsVirtualKeyCode: 107 });
      await send('Input.dispatchKeyEvent', { type: 'keyUp', key: '+', code: 'NumpadAdd', windowsVirtualKeyCode: 107 });
      await key('Home');
      await sleep(600);
      check(JSON.stringify(await asked('fake/ptz')) === '["camera=1&continuouspantiltmove=-50,0&timeout=15","camera=1&continuouspantiltmove=0,0","camera=1&rzoom=1000","camera=1&move=home"]', 'keys: a held arrow moves once and stops on release, + zooms, Home goes home: ' + JSON.stringify(await asked('fake/ptz')));
      // A preset from the menu.
      await forget();
      await click(`${P(0)}.querySelector('ak-menu button')`);
      await until(`${P(0)}.querySelector('ak-menu [role=menuitem]')`, 'the presets');
      await click(`[...${P(0)}.querySelectorAll('ak-menu [role=menuitem]')].find((o) => o.textContent.trim() === 'Car park')`);
      await sleep(350);
      check(JSON.stringify(await asked('fake/ptz')) === '["camera=1&gotoserverpresetname=Car%20park"]' && await ev(`${P(0)}.closest('.stage').querySelector('output').textContent === 'command: {"action":"preset","preset":"Car park"}'`), 'a preset is gone to by its name, and the command is reported');
      await click(`${P(8)}.querySelector('[data-do=in]')`);
      await until(`${P(8)}.closest('.stage').querySelector('output').textContent.startsWith('error')`, 'the refusal');
      check(await ev(`${P(8)}.closest('.stage').querySelector('output').textContent === 'error: The camera is controlled by somebody else'`), 'a command the camera refuses is reported with the camera\'s sentence');
      check(await ev(`(() => { const p = ${P(1)}; const r = p.getBoundingClientRect(); const b = p.parentElement.getBoundingClientRect(); return getComputedStyle(p).position === 'absolute' && Math.round(r.left - b.left) === 10 && Math.round(b.bottom - r.bottom) === 10; })()`), 'with over it lies at the bottom left of the picture');
      // A change of channel stops the old one and asks again.
      await forget();
      await ev(`${P(3)}.move(30, -20).then(() => { ${P(3)}.channel = 2; })`);
      await until(`${P(3)}.state === 'ready' && !${P(3)}.moving`, 'the other channel');
      await sleep(300);
      check(JSON.stringify(await asked('fake/ptz-plain')) === '["camera=1&continuouspantiltmove=30,-20&timeout=15","camera=1&continuouspantiltmove=0,0"]', 'another channel stops the move on the old one first');
    }

    console.log('Gallery');
    await ev(`location.hash = '#design'`);
    await until(`document.querySelectorAll('#side a').length > 20 && document.querySelector('#side [aria-current]')?.textContent === 'Design'`, 'the list at the left');
    await click(`[...document.querySelectorAll('#side a')].find((a) => a.textContent === 'ak-select')`);
    await until(`location.hash === '#elements/ak-select' && document.querySelector('#side [aria-current]')?.textContent === 'ak-select' && Math.abs(document.getElementById('el-ak-select').getBoundingClientRect().top - document.querySelector('.scroll').getBoundingClientRect().top) < 120`, 'the jump to an element');
    check(true, 'the list at the left jumps to an element and marks it');
    // The list follows the screen: scrolled with the wheel, the element at the top is the marked one.
    await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: 640, y: 400, deltaX: 0, deltaY: 1 });
    await ev(`document.getElementById('el-ak-slider').scrollIntoView({ block: 'start' })`);
    await until(`document.querySelector('#side [aria-current]')?.textContent === 'ak-slider' && location.hash === '#elements/ak-select'`, 'the list to follow the screen');
    await ev(`document.querySelector('.scroll').scrollTop = 0`);
    await until(`document.querySelector('#side [aria-current]')?.textContent === 'All elements'`, 'the list to go back to the top');
    check(true, 'the list at the left follows the screen while the page is scrolled');
    await ev(`[...document.querySelectorAll('#side a')].find((a) => a.textContent === 'ak-files').scrollIntoView({ block: 'center' })`);
    await sleep(200);
    await click(`[...document.querySelectorAll('#side a')].find((a) => a.textContent === 'ak-files')`);
    await until(`location.hash === '#ak-files' && !!document.querySelector('ak-files [data-do=add]')`, 'the jump to a component');
    check(await ev(`document.querySelector('#side [aria-current]').textContent === 'ak-files'`), 'and to a component');
    check(await ev(`(() => { const b = document.querySelector('ak-files [data-do=add]'); const r = b.getBoundingClientRect(); const t = document.createRange(); t.selectNodeContents(b); const x = t.getBoundingClientRect(); return r.right - x.right >= 10 && x.left - r.left >= 10; })()`), 'a button in a row keeps its padding on both sides');
    await ev(`location.hash = '#elements/ak-switch'`);
    await until(`!!document.querySelector('#el-ak-switch ak-switch .ak-mark')`, 'the switches');
    check(await ev(`(() => { const r = document.querySelector('#el-ak-switch ak-switch .ak-mark').getBoundingClientRect(); return r.height === 20 && r.width === 36; })()`), 'a switch is 36 by 20 at the default density');
    await shot('gallery-side');

    console.log('The website');
    await (await import('./pages.mjs')).pages(['--no-rust']);
    const site = `http://127.0.0.1:${port}/out/pages/`;
    await send('Page.navigate', { url: site + 'index.html' });
    await until(`document.readyState === 'complete' && !!document.querySelector('.hero h1') && !!customElements.get('ak-switch') && !!document.querySelector('ak-tiles .ak-tile')`, 'the front page');
    check(await ev(`document.querySelectorAll('.sitenav a').length === 5 && [...document.querySelectorAll('.notch.tr a')].some((a) => a.href.startsWith('https://github.com/')) && document.querySelectorAll('.hero a.pill').length === 4 && document.querySelectorAll('.card').length === 10`), 'the front page says what the kit is, with ways to the guide, the UI, Rust and GitHub');
    const dead = await ev(`Promise.all([...new Set([...document.querySelectorAll('a[href]')].map((a) => a.href).filter((h) => h.startsWith(location.origin)).map((h) => h.split('#')[0]))].map((h) => fetch(h.endsWith('/') ? h + 'index.html' : h).then((r) => (r.ok ? '' : h), () => h))).then((l) => l.filter(Boolean).join(', '))`);
    check(dead === '', 'every link of the front page leads somewhere' + (dead ? ': not ' + dead : ''));
    await click(`document.querySelector('.try ak-switch')`);
    check(await ev(`!document.querySelector('.try ak-switch').checked && document.querySelector('.try ak-color').value === '#ffcc00'`), 'the elements on the front page are the real ones and work');
    await shot('site-home');
    await send('Page.navigate', { url: site + 'guide/index.html' });
    await until(`document.readyState === 'complete' && document.querySelectorAll('#side a').length >= 10 && !!document.querySelector('#side [aria-current]')`, 'the guide');
    const gdead = await ev(`Promise.all([...new Set([...document.querySelectorAll('main a[href]')].map((a) => a.href).filter((h) => h.startsWith(location.origin)).map((h) => h.split('#')[0]))].map((h) => fetch(h.endsWith('/') ? h + 'index.html' : h).then((r) => (r.ok ? '' : h), () => h))).then((l) => l.filter(Boolean).join(', '))`);
    check(gdead === '' && await ev(`document.querySelectorAll('main pre').length >= 6 && document.querySelectorAll('main table').length === 3 && [...document.querySelectorAll('main h2')].some((h) => h.textContent.includes('hand it to your agent')) && [...document.querySelectorAll('main h2')].some((h) => h.textContent.includes('does not work or is missing')) && document.querySelector('.sitenav [aria-current]').textContent === 'Guide' && [...document.querySelectorAll('#side a')].every((a) => !!document.getElementById(a.getAttribute('href').slice(1)))`), 'the guide starts with the agent, has its parts at the left, code and tables, says what to do when the kit lacks something, and has no dead link' + (gdead ? ': ' + gdead : ''));
    await shot('site-guide');
    await send('Page.navigate', { url: site + 'crates/index.html' });
    await until(`document.readyState === 'complete' && document.querySelectorAll('.crates .row').length >= 13`, 'the crates');
    check(await ev(`document.querySelectorAll('.crates').length === 4 && !document.body.textContent.includes('{{')`), 'the Rust page lists every crate in four groups');
    await shot('site-rust');
    await send('Page.navigate', { url: site + 'reference/pitfalls.html' });
    await until(`document.readyState === 'complete' && document.querySelectorAll('#side a').length === 15`, 'the reference');
    const rdead = await ev(`Promise.all([...new Set([...document.querySelectorAll('a[href]')].map((a) => a.getAttribute('href')).filter((h) => !h.includes(':') && !h.startsWith('#') && !h.startsWith('.')).map((h) => h.split('#')[0]))].map((h) => fetch(h).then((r) => (r.ok ? '' : h), () => h))).then((l) => l.filter(Boolean).join(', '))`);
    check(rdead === '' && await ev(`document.querySelector('#side [aria-current]').textContent.length > 3 && !!document.querySelector('main h1') && document.querySelectorAll('main table, main li').length > 5`), 'a reference page is drawn from its text, with the other pages at the left' + (rdead ? ': dead ' + rdead : ''));
    await shot('site-reference');
    await send('Page.navigate', { url: site + 'gallery/index.html#elements/ak-switch' });
    await until(`document.readyState === 'complete' && document.querySelectorAll('.sitenav a').length === 5 && !!document.querySelector('#el-ak-switch ak-switch .ak-mark') && document.querySelectorAll('#side a').length > 20`, 'the gallery inside the site');
    check(await ev(`document.querySelector('.sitenav [aria-current]').textContent === 'UI' && !!document.getElementById('theme') && getComputedStyle(document.querySelector('#el-ak-switch h2')).fontSize === '17px'`), 'the gallery has the site\'s navigation and keeps its own look');
    await shot('site-gallery');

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

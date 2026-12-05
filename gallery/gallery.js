// The gallery: the design, and one page per component with every state and its description.
// The description tables come from each component's own `describe`, the same source as the docs.
import { all, setFake, icon } from '../ui/kit.js';
import { esc } from '../ui/core/dom.js';
import { fakeEvents } from '../ui/fake/events.js';

setFake(fakeEvents);

// The states shown per tag. `html` is what an app would write; it is shown as code and run as is.
const demos = {
  'ak-event-picker': [
    { title: 'Nothing chosen', note: 'Open it: search, arrow keys, Enter, Escape.', html: '<ak-event-picker src="fake/events"></ak-event-picker>' },
    { title: 'Chosen', note: 'The name is read from the camera; until then the end of the topic is shown.', html: '<ak-event-picker src="fake/events" value="tns1:VideoSource/tnsaxis:DayNightVision"></ak-event-picker>' },
    { title: 'With key values', note: 'After the event, the user chooses values of its keys.', html: '<ak-event-picker src="fake/events" keys label="Trigger"></ak-event-picker>' },
    { title: 'Chosen with values, with insight', note: 'The info button shows everything the camera says about the event. In the list: the info button of a row, or Shift+Enter.', html: '<ak-event-picker id="insight" src="fake/events" keys></ak-event-picker>' },
    { title: 'Only events with a state', note: 'For a rule that holds something while the event is on.', html: '<ak-event-picker src="fake/events" only="state"></ak-event-picker>' },
    { title: 'Reading takes long', note: 'Three seconds here.', html: '<ak-event-picker src="fake/events-slow"></ak-event-picker>' },
    { title: 'No events', html: '<ak-event-picker src="fake/events-empty"></ak-event-picker>' },
    { title: 'The camera does not answer', note: 'With a way to try again.', html: '<ak-event-picker src="fake/events-error"></ak-event-picker>' },
    { title: 'Fails once, then works', note: 'Press “Try again” in the dialog.', html: '<ak-event-picker src="fake/events-flaky"></ak-event-picker>' },
    { title: 'Not allowed', note: 'A viewer opens a picker that needs an operator.', html: '<ak-event-picker src="fake/events-denied"></ak-event-picker>' },
    { title: 'Disabled', html: '<ak-event-picker src="fake/events" disabled></ak-event-picker>' },
    { title: 'Compact', note: 'density="compact" on the picker, or on anything around it.', html: '<ak-event-picker src="fake/events" keys density="compact"></ak-event-picker>' },
  ],
};

const TOKENS = ['--bg', '--panel', '--group', '--surface', '--surface-hover', '--field', '--sep', '--text', '--sec', '--accent', '--fill', '--danger', '--orange', '--red', '--green', '--blue'];

function designPage() {
  return `
    <h1>The design</h1>
    <p class="lead-text">A page in the background colour, rounded surfaces on it, and notches: pieces of the page colour cut into a surface's edge that hold pills. This page is built from the same stylesheet.</p>
    <h2>Colours</h2>
    <div class="swatches">${TOKENS.map((t) => `<div class="swatch"><i data-token="${t}"></i><span>${t}</span></div>`).join('')}</div>
    <h2>Pills</h2>
    <div class="wrap">
      <button class="pill">Default</button><button class="pill primary">Primary</button><button class="pill danger">Danger</button>
      <button class="pill" aria-pressed="true">Pressed</button><button class="pill" disabled>Disabled</button>
      <button class="pill icon" aria-label="Search">${icon('search')}</button>
      <button class="pill small">Small</button><button class="pill small icon" aria-label="Refresh">${icon('refresh')}</button>
      <button class="pill tiny">Tiny</button><button class="pill tiny icon" aria-label="Close">${icon('close')}</button>
    </div>
    <h2>Notches</h2>
    <p class="lead-text">A notch takes a corner or the middle of an edge of a pane: <code>tl</code>, <code>tr</code>, <code>bl</code>, <code>br</code>, <code>tc</code>, <code>bc</code>.</p>
    <div class="demo"><div class="stage onpage"><div class="pane frame">
      <div class="surface"></div>
      <div class="notch tl"><span class="pill small">tl</span></div><div class="notch tr"><span class="pill small">tr</span></div>
      <div class="notch bl"><span class="pill small">bl</span></div><div class="notch br"><span class="pill small">br</span></div>
      <div class="notch tc"><span class="pill small">tc</span></div><div class="notch bc"><span class="pill small">bc</span></div>
    </div></div></div>
    <h2>Groups and rows</h2>
    <div class="cap">Stream</div>
    <div class="group">
      <div class="row"><span class="grow"><span class="title">Resolution</span><span class="sub">Of the picture the app reads</span></span><span class="val">1920 x 1080</span></div>
      <div class="row"><span class="grow">Frames per second</span><span class="val">25</span></div>
      <div class="row"><span class="grow">State</span><span class="badge on">Running</span></div>
    </div>
    <p class="hint">A hint under a group says what the rows cannot.</p>
    <h2>Density</h2>
    <p class="lead-text">Three densities, as an attribute on any element: <code>density="default"</code>, <code>"comfortable"</code>, <code>"compact"</code>. Everything inside follows, also inside components. Use compact where much must fit, default where fingers press.</p>
    <div class="densities">${['default', 'comfortable', 'compact'].map((d) => `
      <div density="${d}" data-density="${d}">
        <div class="cap">${d}</div>
        <div class="group">
          <div class="row"><span class="grow">Codec</span><span class="val">H.264</span></div>
          <div class="row"><span class="grow">State</span><span class="badge on">Running</span></div>
          <div class="row"><span class="grow">Action</span><button class="pill small">Restart</button></div>
        </div>
        <div class="wrap"><button class="pill primary">Save</button><button class="pill icon" aria-label="Refresh">${icon('refresh')}</button></div>
      </div>`).join('')}
    </div>
    <h2>Motion</h2>
    <p class="lead-text">An animation says where something comes from or where it went. Three durations (<code>--t1</code> 120 ms for a press, <code>--t2</code> 200 ms for something that appears, <code>--t3</code> 320 ms for a whole view) and three curves (<code>--ease</code>, <code>--ease-out</code>, <code>--ease-spring</code>). A user who asked the system for less motion gets none; <code>motion="off"</code> on an element does the same.</p>
    <div class="wrap"><button class="pill" id="replay">Play again</button></div>
    <div class="group stagger" id="motion">
      <div class="row"><span class="grow">.stagger</span><span class="val">children appear one after the other</span></div>
      <div class="row"><span class="grow">.in</span><span class="val">one thing appears: fades and rises</span></div>
      <div class="row"><span class="grow">.pop</span><span class="val">a small thing appears: fades and grows</span></div>
      <div class="row"><span class="grow">Pills</span><span class="val">give way when pressed</span></div>
    </div>`;
}

function table(title, rows, cols) {
  if (!rows || !rows.length) return '';
  return `<h2>${title}</h2><table class="api"><thead><tr>${cols.map((c) => `<th>${c[0]}</th>`).join('')}</tr></thead><tbody>${rows
    .map((r) => `<tr>${cols.map((c) => `<td>${esc(c[1](r))}</td>`).join('')}</tr>`)
    .join('')}</tbody></table>`;
}

function componentPage(d) {
  const shown = (demos[d.tag] || [])
    .map((m, i) => `<section class="demo" data-demo="${i}"><header>${esc(m.title)}${m.note ? `<small>${esc(m.note)}</small>` : ''}</header><div class="stage">${m.html}<output></output></div><pre>${esc(m.html)}</pre></section>`)
    .join('');
  return `
    <h1><code>&lt;${d.tag}&gt;</code></h1>
    <p class="lead-text">${esc(d.purpose)}</p>
    <div class="wrap"><span class="badge">Level: ${esc(d.level)}</span><span class="badge">Crate: ${esc(d.crate || 'none')}</span></div>
    <h2>States</h2>${shown}
    ${table('Attributes', d.attributes, [['Name', (r) => r.name], ['Type', (r) => r.type + (r.default ? ` = ${r.default}` : '')], ['', (r) => r.description]])}
    ${table('Properties', d.properties, [['Name', (r) => r.name], ['Type', (r) => r.type], ['', (r) => r.description]])}
    ${table('Methods', d.methods, [['Name', (r) => r.name], ['Returns', (r) => r.returns || ''], ['', (r) => r.description]])}
    ${table('Events', d.events, [['Name', (r) => r.name], ['Detail', (r) => r.detail || ''], ['', (r) => r.description]])}
    ${table('Routes', d.routes, [['Path', (r) => `${r.method} ${r.path}`], ['', () => ''], ['Answer', (r) => r.answer]])}
    <h2>Keyboard</h2><p class="lead-text">${esc(d.keyboard)}</p>`;
}

const pages = [{ id: 'design', name: 'Design', html: designPage }, ...all.map((c) => ({ id: c.describe.tag, name: c.describe.tag, html: () => componentPage(c.describe) }))];

function show() {
  const id = decodeURIComponent(location.hash.slice(1)) || 'design';
  const page = pages.find((p) => p.id === id) || pages[0];
  document.getElementById('page').innerHTML = page.html();
  document.getElementById('tabs').innerHTML = pages.map((p) => `<a class="pill small" href="#${p.id}"${p === page ? ' aria-pressed="true" aria-current="page"' : ''}>${esc(p.name)}</a>`).join('');
  // Colours are set from script: the camera's policy forbids style attributes in markup.
  document.querySelectorAll('[data-token]').forEach((el) => { el.style.background = `var(${el.dataset.token})`; });
  document.querySelector('.scroll').scrollTop = 0;
}

// What a component reports is written next to it, so every hook can be seen working.
document.addEventListener('change', (e) => {
  const out = e.target.closest?.('.stage')?.querySelector('output');
  if (out && e.detail !== undefined) out.textContent = 'change: ' + JSON.stringify(e.detail);
});
document.addEventListener('error', (e) => {
  const out = e.target.closest?.('.stage')?.querySelector('output');
  if (out && typeof e.detail === 'string') out.textContent = 'error: ' + e.detail;
});

const themeButton = document.getElementById('theme');
function paintTheme() {
  const light = document.documentElement.getAttribute('data-theme') === 'light';
  themeButton.setAttribute('aria-pressed', String(light));
}
themeButton.addEventListener('click', () => {
  const light = document.documentElement.getAttribute('data-theme') !== 'light';
  if (light) document.documentElement.setAttribute('data-theme', 'light');
  else document.documentElement.removeAttribute('data-theme');
  try { localStorage.setItem('acapkit.theme', light ? 'light' : 'dark'); } catch { /* storage is off */ }
  paintTheme();
});

// Plays the appearing of the motion example again: the animation restarts when the class returns.
document.addEventListener('click', (e) => {
  if (!e.target.closest?.('#replay')) return;
  const box = document.getElementById('motion');
  box.classList.remove('stagger');
  box.offsetWidth; // the browser must see the class gone before it comes back
  box.classList.add('stagger');
});

addEventListener('hashchange', show);
paintTheme();
show();

// The demo with insight starts with a choice that has key values.
function preset() {
  const el = document.getElementById('insight');
  if (el && !el.value) el.value = { topic: 'tnsaxis:Storage/Alert', filter: { 'tnsaxis:topic0': 'Storage', 'tnsaxis:topic1': 'Alert', disk_id: 'SD_DISK', alert: true, temperature: null } };
}
addEventListener('hashchange', preset);
preset();

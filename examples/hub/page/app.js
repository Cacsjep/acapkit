import { get, send } from './kit/kit.js';

const el = (id) => document.getElementById(id);
const said = el('said');

/** A strip with a title and a line below it, made without markup from outside. */
function strip(tag, title, sub, mono) {
  const row = document.createElement(tag);
  row.className = 'row';
  const grow = document.createElement('span');
  grow.className = 'grow';
  const head = document.createElement('span');
  head.className = 'title';
  head.textContent = title;
  const below = document.createElement('span');
  below.className = mono ? 'sub mono data' : 'sub';
  below.textContent = sub;
  grow.append(head, below);
  row.append(grow);
  return row;
}

// What was heard, newest first. Asked for again every second.
async function heard() {
  try {
    const list = await get('../api/view/heard');
    const rows = list.map((s) => {
      const row = strip('div', s.topic, s.data, true);
      const when = document.createElement('span');
      when.className = 'val';
      when.textContent = new Date(s.time).toLocaleTimeString() + (s.historical ? ', kept' : '');
      row.append(when);
      return row;
    });
    el('heard').replaceChildren(...(rows.length ? rows : [strip('div', 'Nothing yet', 'Write something above, or listen to a topic below')]));
  } catch (e) {
    said.textContent = e.message;
  }
}

// The topics. A click shows the definition and listens to the topic.
async function topics() {
  const state = el('state');
  try {
    const hub = await get('../api/view/hub');
    el('own').textContent = hub.own;
    state.textContent = `${hub.connected ? 'Connected' : 'Not connected'}, ${hub.topics.length} topics${hub.listening ? `, listening to ${hub.listening}` : ''}`;
    el('topics').replaceChildren(...hub.topics.map((name) => {
      const row = strip('button', name, name === hub.listening ? 'Listening' : name === hub.own ? 'The app listens to its own topic always' : 'Show the definition and listen');
      const cut = document.createElement('span');
      cut.className = 'cut end';
      const go = document.createElement('span');
      go.className = name === hub.listening ? 'go picked' : 'go';
      cut.append(go);
      row.append(cut);
      row.addEventListener('click', () => choose(name, name === hub.own));
      return row;
    }));
  } catch (e) {
    state.textContent = e.message;
  }
}

async function choose(name, own) {
  const box = el('definition');
  box.hidden = false;
  try {
    const definition = await get(`../api/view/topic?name=${encodeURIComponent(name)}`);
    const instances = await get(`../api/view/instances?name=${encodeURIComponent(name)}`);
    box.textContent = `${JSON.stringify(definition, null, 2)}\n\nInstances: ${JSON.stringify(instances)}`;
    if (!own) await send('POST', `../api/op/listen?topic=${encodeURIComponent(name)}`);
    said.textContent = '';
  } catch (e) {
    box.textContent = e.message;
  }
  topics();
}

el('say').addEventListener('click', () => {
  send('POST', `../api/op/say?text=${encodeURIComponent(el('text').value)}`).then(
    () => { said.textContent = ''; heard(); },
    (e) => { said.textContent = e.message; },
  );
});

topics();
heard();
setInterval(heard, 1000);

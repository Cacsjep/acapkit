import { get } from './kit/kit.js';
import { esc } from './kit/core/dom.js';

const picker = document.getElementById('picker');
picker.addEventListener('change', (e) => {
  document.getElementById('value').textContent = JSON.stringify(e.detail, null, 2);
});

// Which of the app's levels this user reaches. Each path is guarded by the camera, not by the app.
const levels = document.getElementById('levels');
for (const [segment, word] of [['view', 'Viewer'], ['op', 'Operator'], ['admin', 'Administrator']]) {
  const row = document.createElement('div');
  row.className = 'row';
  row.innerHTML = `<span class="grow">${word}<span class="sub mono">api/${segment}/level</span></span><span class="badge">Asking</span>`;
  levels.append(row);
  const badge = row.querySelector('.badge');
  get(`../api/${segment}/level`).then(
    () => { badge.textContent = 'Allowed'; badge.classList.add('on'); },
    (e) => { badge.textContent = e.status === 401 || e.status === 403 ? 'Not allowed' : e.message; badge.classList.add(e.status === 401 || e.status === 403 ? 'warn' : 'bad'); },
  );
}

const info = document.getElementById('info');
get('../api/view/info').then(
  (i) => {
    info.innerHTML = `<div class="row"><span class="grow">${esc(i.name)}</span><span class="val">${esc(i.version)}</span></div>`
      + i.missing.map((m) => `<div class="row"><span class="grow">${esc(m.what)}<span class="sub">${esc(m.why)}</span></span><span class="badge warn">Missing</span></div>`).join('');
  },
  (e) => { info.innerHTML = `<div class="row"><span class="grow">${esc(e.message)}</span><span class="badge bad">Error</span></div>`; },
);

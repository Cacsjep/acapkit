// The website's own script: the theme button, and the list at the left that follows the reading.
const button = document.getElementById('theme');
const paint = () => {
  const light = document.documentElement.getAttribute('data-theme') === 'light';
  button?.setAttribute('aria-pressed', String(light));
};
button?.addEventListener('click', () => {
  const light = document.documentElement.getAttribute('data-theme') !== 'light';
  if (light) document.documentElement.setAttribute('data-theme', 'light');
  else document.documentElement.removeAttribute('data-theme');
  try { localStorage.setItem('acapkit.theme', light ? 'light' : 'dark'); } catch { /* storage is off */ }
  paint();
});
paint();

// The heading that is being read is marked in the list.
const links = [...document.querySelectorAll('#side a[href^="#"]')];
const scroller = document.querySelector('.scroll');
if (links.length && scroller) {
  const heads = links.map((a) => document.getElementById(decodeURIComponent(a.getAttribute('href').slice(1)))).filter(Boolean);
  const mark = () => {
    const top = scroller.getBoundingClientRect().top + 90;
    let at = heads[0];
    for (const h of heads) if (h.getBoundingClientRect().top <= top) at = h;
    for (const a of links) {
      if (a.getAttribute('href') === `#${at?.id}`) a.setAttribute('aria-current', 'true');
      else a.removeAttribute('aria-current');
    }
  };
  scroller.addEventListener('scroll', mark, { passive: true });
  mark();
}

// A text to take along: the button beside it copies it and says so for a moment.
for (const button of document.querySelectorAll('[data-copy]')) {
  const text = button.closest('.row').querySelector('[data-copy-text]');
  let back = 0;
  button.addEventListener('click', async () => {
    let said = 'Copied';
    try { await navigator.clipboard.writeText(text.textContent); } catch {
      // The browser refused: mark the text, so that the usual keys copy it.
      const range = document.createRange();
      range.selectNodeContents(text);
      getSelection().removeAllRanges();
      getSelection().addRange(range);
      said = 'Marked: press Ctrl+C';
    }
    button.textContent = said;
    button.classList.add('done');
    clearTimeout(back);
    back = setTimeout(() => { button.textContent = 'Copy'; button.classList.remove('done'); }, 2000);
  });
}

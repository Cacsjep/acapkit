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

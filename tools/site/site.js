// The website of an app reads its latest release again when it is opened: a signed package that
// was added to the release after the page was built is offered without a new build.
// When GitHub does not answer, the page stays as it was built.
import { offer } from './release.js';

const repo = document.body.dataset.repo;
const link = document.getElementById('download');
if (repo && link) {
  try {
    const r = await fetch(`https://api.github.com/repos/${repo}/releases/latest`, { headers: { Accept: 'application/vnd.github+json' } });
    if (r.ok) {
      const o = offer(await r.json(), repo);
      link.href = o.url;
      if (o.version) link.textContent = `Download version ${o.version}`;
      document.getElementById('signed').hidden = !o.signed;
      document.getElementById('unsigned').hidden = o.signed;
    }
  } catch { /* offline, or asked too often: the built page is right enough */ }
}

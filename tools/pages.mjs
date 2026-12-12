// The kit's own website, for GitHub Pages: a front page, the guide, the gallery, the crates and
// the reference, all behind one navigation.
//   node tools/acap.mjs pages              into out/pages, with the crates' API (cargo doc)
//   node tools/acap.mjs pages --no-rust    without the crates' API: quick, for looking at the rest
//   node tools/acap.mjs pages --serve      builds without the API and serves it on http://localhost:5190
import { execFileSync, spawnSync } from 'node:child_process';
import { cp, mkdir, readFile, readdir, rm, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { root, serve } from './lib.mjs';

const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);
const slug = (s) => s.toLowerCase().replace(/`/g, '').replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '');

// ---------- Markdown, as much of it as the kit's own texts use

/** Text inside a block: code, links, bold, emphasis. `link` rewrites an address. */
function inline(text, link, kept = []) {
  const keep = (html) => `\u0000${kept.push(html) - 1}\u0000`;
  let t = text.replace(/`([^`]+)`/g, (_, code) => keep(`<code>${esc(code)}</code>`));
  t = t.replace(/\[([^\]]+)\]\(([^)\s]+)\)/g, (_, words, href) => keep(`<a href="${esc(link(href))}">${inline(words, link, kept)}</a>`));
  t = t.replace(/<(https?:\/\/[^>\s]+)>/g, (_, href) => keep(`<a href="${esc(href)}">${esc(href)}</a>`));
  t = esc(t).replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>').replace(/(^|[\s(])\*([^*\s][^*]*)\*(?=[\s).,;:]|$)/g, '$1<em>$2</em>');
  return t.replace(/\u0000(\d+)\u0000/g, (_, n) => kept[n]);
}

/** The cells of a table line. A bar inside code or after a backslash is not a border. */
function cells(line) {
  const out = [];
  let cell = '';
  let code = false;
  const body = line.trim().replace(/^\|/, '').replace(/\|$/, '');
  for (let i = 0; i < body.length; i++) {
    const c = body[i];
    if (c === '`') code = !code;
    if (c === '\\' && body[i + 1] === '|') { cell += '|'; i++; } else if (c === '|' && !code) { out.push(cell.trim()); cell = ''; } else cell += c;
  }
  out.push(cell.trim());
  return out;
}

/** Markdown to HTML. Answers the HTML, the first heading and the second-level headings. */
export function markdown(text, link = (href) => href) {
  const lines = text.replace(/\r/g, '').split('\n');
  const out = [];
  const heads = [];
  const used = new Set();
  let title = '';
  let i = 0;
  const marker = (l) => /^(\s*)([-*]|\d+\.)\s+(.*)$/.exec(l);
  const starts = (l) => /^\s*```/.test(l) || /^#{1,4} /.test(l) || /^\s*\|/.test(l) || /^> ?/.test(l) || !!marker(l);
  while (i < lines.length) {
    const line = lines[i];
    if (!line.trim()) { i++; continue; }
    if (/^\s*```/.test(line)) {
      const body = [];
      const kind = line.trim().slice(3).trim();
      for (i++; i < lines.length && !/^\s*```/.test(lines[i]); i++) body.push(lines[i]);
      i++;
      // A fence named "copy" is a text to take along: a strip with the text and a button that copies it.
      if (kind === 'copy') { out.push(`<div class="group copy"><div class="row"><span class="grow mono" data-copy-text>${esc(body.join(' ').trim())}</span><button class="pill" type="button" data-copy>Copy</button></div></div>`); continue; }
      const cut = Math.min(...body.filter((l) => l.trim()).map((l) => l.match(/^ */)[0].length), 99);
      out.push(`<pre><code>${esc(body.map((l) => l.slice(cut === 99 ? 0 : cut)).join('\n'))}</code></pre>`);
      continue;
    }
    const h = /^(#{1,4}) (.*)$/.exec(line);
    if (h) {
      const level = h[1].length;
      let id = slug(h[2]) || 'part';
      while (used.has(id)) id += '-';
      used.add(id);
      if (level === 1 && !title) title = h[2];
      if (level === 2) heads.push({ id, text: h[2].replace(/`/g, '') });
      out.push(`<h${level} id="${id}">${inline(h[2], link)}</h${level}>`);
      i++;
      continue;
    }
    if (/^\s*\|/.test(line) && /^\s*\|[\s:|-]+\|?\s*$/.test(lines[i + 1] || '')) {
      const head = cells(line);
      const rows = [];
      for (i += 2; i < lines.length && /^\s*\|/.test(lines[i]); i++) rows.push(cells(lines[i]));
      out.push(`<div class="tablebox"><table><thead><tr>${head.map((c) => `<th>${inline(c, link)}</th>`).join('')}</tr></thead><tbody>${rows.map((r) => `<tr>${head.map((_, n) => `<td>${inline(r[n] || '', link)}</td>`).join('')}</tr>`).join('')}</tbody></table></div>`);
      continue;
    }
    if (/^> ?/.test(line)) {
      const body = [];
      for (; i < lines.length && /^> ?/.test(lines[i]); i++) body.push(lines[i].replace(/^> ?/, ''));
      out.push(`<blockquote><p>${inline(body.join(' '), link)}</p></blockquote>`);
      continue;
    }
    if (marker(line)) {
      // Items by their indent; a line that goes on belongs to the item before it.
      const items = [];
      for (; i < lines.length; i++) {
        const m = marker(lines[i]);
        if (m) items.push({ indent: m[1].length, ordered: /\d/.test(m[2]), text: m[3] });
        else if (lines[i].trim() && /^\s+/.test(lines[i]) && !/^\s*```/.test(lines[i]) && !/^\s*\|/.test(lines[i])) items[items.length - 1].text += ' ' + lines[i].trim();
        else break;
      }
      let html = '';
      const open = [];
      for (const it of items) {
        while (open.length && open[open.length - 1].indent > it.indent) html += `</li></${open.pop().tag}>`;
        if (!open.length || open[open.length - 1].indent < it.indent) {
          const tag = it.ordered ? 'ol' : 'ul';
          open.push({ indent: it.indent, tag });
          html += `<${tag}><li>`;
        } else html += '</li><li>';
        html += inline(it.text, link);
      }
      while (open.length) html += `</li></${open.pop().tag}>`;
      out.push(html);
      continue;
    }
    const para = [];
    for (; i < lines.length && lines[i].trim() && !starts(lines[i]); i++) para.push(lines[i].trim());
    if (!para.length) { para.push(lines[i].trim()); i++; }
    out.push(`<p>${inline(para.join(' '), link)}</p>`);
  }
  return { html: out.join('\n'), title, heads };
}

// ---------- the pages

const NAV = [['guide/', 'Guide'], ['gallery/', 'UI'], ['crates/', 'Rust'], ['reference/', 'Reference']];

/** The two notches every page of the site has: where one is, and the way to the source. */
function notches(up, active, repo) {
  const links = NAV.map(([href, word]) => `<a class="pill small" href="${up}${href}"${href === active ? ' aria-pressed="true" aria-current="page"' : ''}>${word}</a>`).join('');
  return `<nav class="notch tl sitenav" aria-label="Site"><a class="pill lead" href="${up}index.html">acapkit</a>${links}</nav>
      <div class="notch tr"><a class="pill small" href="${esc(repo)}">GitHub</a><button class="pill small" id="theme" type="button" aria-pressed="false">Light</button></div>`;
}

function page({ up, active, repo, title, about, side, body, kit }) {
  return `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>${esc(title)}</title>
  <meta name="description" content="${esc(about)}">
  <link rel="icon" href="${up}gallery/icon.svg">
  <script src="${up}gallery/theme.js"></script>
  <link rel="stylesheet" href="${up}ui/design/kit.css">
  <link rel="stylesheet" href="${up}site.css">
  ${kit ? `<script type="module" src="${up}ui/kit.js"></script>` : ''}
  <script type="module" src="${up}site.js"></script>
</head>
<body>
  <div class="screen">
    <div class="pane">
      <div class="surface"><div class="scroll pad"><div class="doc${side ? '' : ' alone'}">${side ? `<nav id="side" aria-label="On this page">${side}</nav>` : ''}<main>
${body}
      </main></div></div></div>
      ${notches(up, active, repo)}
    </div>
  </div>
</body>
</html>
`;
}

const GROUPS = [
  ['The app itself', ['acapkit-http', 'acapkit-data', 'acapkit-license', 'acapkit-json', 'acapkit-sys', 'acapkit-assets']],
  ['The camera', ['acapkit-vapix', 'acapkit-event', 'acapkit-param', 'acapkit-datahub', 'acapkit-larod', 'acapkit-storage', 'acapkit-vdo', 'acapkit-jpeg']],
  ['Drawing into the video', ['acapkit-axo', 'acapkit-cairo', 'acapkit-gl']],
  ['Underneath', ['acapkit-dl', 'acapkit-glib']],
];

async function crateList(repo, withApi) {
  const about = {};
  for (const e of await readdir(join(root, 'crates'), { withFileTypes: true })) {
    if (!e.isDirectory()) continue;
    const cargo = await readFile(join(root, 'crates', e.name, 'Cargo.toml'), 'utf8');
    about[e.name] = /^description\s*=\s*"(.*)"\s*$/m.exec(cargo)?.[1] || '';
  }
  const grouped = new Set(GROUPS.flatMap((g) => g[1]));
  const groups = [...GROUPS, ['More', Object.keys(about).filter((n) => !grouped.has(n)).sort()]].filter((g) => g[1].some((n) => n in about));
  const html = groups.map(([name, list]) => `<div class="cap">${esc(name)}</div><div class="group crates">${list.filter((n) => n in about).map((n) => `<div class="row"><span class="grow"><code>${n}</code><span class="sub">${esc(about[n])}</span></span>${withApi ? `<a class="pill small" href="../rust/${n.replaceAll('-', '_')}/index.html">API</a>` : ''}<a class="pill small" href="${esc(repo)}/tree/main/crates/${n}">Source</a></div>`).join('')}</div>`).join('\n');
  return { html, count: Object.keys(about).length };
}

export async function pages(args = []) {
  const serving = args.includes('--serve');
  const withApi = !serving && !args.includes('--no-rust');
  const out = join(root, 'out/pages');
  let repo = 'https://github.com/Cacsjep/acapkit';
  if (process.env.GITHUB_REPOSITORY) repo = `https://github.com/${process.env.GITHUB_REPOSITORY}`;
  else {
    try { const from = execFileSync('git', ['remote', 'get-url', 'origin'], { cwd: root, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim().replace(/\.git$/, ''); if (/^https:\/\/github\.com\/[^@\s]+$/.test(from)) repo = from; } catch { /* no origin: the kit's own address stays */ }
  }
  await rm(out, { recursive: true, force: true });
  await mkdir(out, { recursive: true });
  for (const d of ['gallery', 'ui', 'docs']) await cp(join(root, d), join(out, d), { recursive: true });
  await cp(join(root, 'site/site.css'), join(out, 'site.css'));
  await cp(join(root, 'site/site.js'), join(out, 'site.js'));
  // GitHub Pages must serve the folders as they are, without its own site builder.
  await writeFile(join(out, '.nojekyll'), '');

  const tags = JSON.parse(await readFile(join(root, 'docs/components.json'), 'utf8')).components.length;
  const crates = await crateList(repo, withApi);
  const fill = (text) => text.replaceAll('{{repo}}', repo).replaceAll('{{tags}}', String(tags)).replaceAll('{{crates}}', String(crates.count));
  const about = 'A toolkit for apps on Axis network cameras (ACAP): a design, web components, Rust crates and the tools to build, install and check an app.';

  // The front page.
  await writeFile(join(out, 'index.html'), page({ up: '', active: '', repo, title: 'acapkit: camera apps from parts that fit together', about, body: fill(await readFile(join(root, 'site/home.html'), 'utf8')), kit: true }));

  // The guide and the crates: written as Markdown, with the list of their parts at the left.
  const side = (heads) => heads.map((h) => `<a href="#${h.id}">${esc(h.text)}</a>`).join('');
  const guide = markdown(fill(await readFile(join(root, 'site/guide.md'), 'utf8')));
  await mkdir(join(out, 'guide'), { recursive: true });
  await writeFile(join(out, 'guide/index.html'), page({ up: '../', active: 'guide/', repo, title: 'Guide: acapkit', about: 'From nothing to an app that runs on your camera, step by step.', side: side(guide.heads), body: guide.html }));
  const rust = markdown((await readFile(join(root, 'site/rust.md'), 'utf8')).replaceAll('{{repo}}', repo));
  await mkdir(join(out, 'crates'), { recursive: true });
  await writeFile(join(out, 'crates/index.html'), page({ up: '../', active: 'crates/', repo, title: 'Rust: acapkit', about: 'The Rust crates of acapkit, what each is for, and their API.', side: side(rust.heads), body: rust.html.replace('<p>{{crates}}</p>', crates.html) }));

  // The reference: every file as a page, the files listed at the left.
  const files = (await readdir(join(root, 'reference'))).filter((f) => f.endsWith('.md')).sort((a, b) => (a === 'README.md' ? -1 : b === 'README.md' ? 1 : a.localeCompare(b)));
  const address = (f) => (f === 'README.md' ? 'index.html' : f.replace(/\.md$/, '.html'));
  const link = (href) => (/^[a-z-]+\.md(#.*)?$/i.test(href) ? href.replace(/^([a-z-]+)\.md/i, (_, n) => address(`${n}.md`)) : href);
  const texts = [];
  for (const f of files) texts.push([f, markdown(await readFile(join(root, 'reference', f), 'utf8'), link)]);
  await mkdir(join(out, 'reference'), { recursive: true });
  for (const [f, doc] of texts) {
    const list = `<h3>Reference</h3>${texts.map(([g, d]) => `<a href="${address(g)}"${g === f ? ' aria-current="page"' : ''}>${esc(g === 'README.md' ? 'Overview' : d.title.replace(/^Reference: /, '').split(/[:(]/)[0].trim() || g)}</a>`).join('')}`;
    await writeFile(join(out, 'reference', address(f)), page({ up: '../', active: 'reference/', repo, title: `${doc.title || f}: acapkit`, about: 'What is known about apps on Axis cameras, with sources and measurements.', side: list, body: doc.html }));
  }

  // The gallery gets the site's navigation in place of its own two notches.
  const gallery = join(out, 'gallery/index.html');
  let g = await readFile(gallery, 'utf8');
  const before = g;
  g = g.replace(/<nav class="notch tl"[^>]*>.*?<\/nav>\s*<div class="notch tr">.*?<\/div>/s, notches('../', 'gallery/', repo).replace('class="pill small" id="theme"', 'class="pill small" id="theme"'));
  g = g.replace('<link rel="stylesheet" href="gallery.css">', '<link rel="stylesheet" href="gallery.css">\n  <link rel="stylesheet" href="../site.css">');
  if (g === before || !g.includes('sitenav')) throw new Error('The gallery page has changed: its two top notches were not found.');
  await writeFile(gallery, g.replace('<title>acapkit gallery</title>', '<title>UI: acapkit</title>'));

  if (withApi) {
    const r = spawnSync('cargo', ['doc', '--no-deps', '--workspace', '--exclude', 'akevents'], { cwd: root, encoding: 'utf8' });
    if (r.status !== 0) throw new Error(`cargo doc failed:\n${r.stderr}`);
    await cp(join(process.env.CARGO_TARGET_DIR || join(root, 'target'), 'doc'), join(out, 'rust'), { recursive: true });
  }
  console.log(`pages: ${out} (front page, guide/, gallery/, crates/, reference/ with ${files.length} pages${withApi ? ', rust/' : ''})`);
  if (serving) {
    await serve(5190, out);
    console.log('The site is on http://localhost:5190/  (Ctrl+C stops it)');
  }
}

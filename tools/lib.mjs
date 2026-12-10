// What the kit's tools share: where the repository is, and a server for its files.
import { createServer, request } from 'node:http';
import { readFile } from 'node:fs/promises';
import { join, extname, dirname, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

export const root = join(dirname(fileURLToPath(import.meta.url)), '..');

/** Where a browser for the checks may be. ACAPKIT_BROWSER names another one. */
export const BROWSERS = [process.env.ACAPKIT_BROWSER, 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', 'C:/Program Files/Microsoft/Edge/Application/msedge.exe', 'C:/Program Files/Google/Chrome/Application/chrome.exe', '/usr/bin/chromium', '/usr/bin/chromium-browser', '/usr/bin/google-chrome', '/usr/bin/microsoft-edge', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', '/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge'];

const TYPES = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.mjs': 'text/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8', '.json': 'application/json', '.svg': 'image/svg+xml', '.png': 'image/png', '.txt': 'text/plain; charset=utf-8', '.md': 'text/plain; charset=utf-8' };

/**
 * Serves the repository's files, or those of another folder. Nothing is cached, as on a camera.
 * `find`, when given, says which file an address is: it gets the path (a folder already ends in
 * index.html) and returns [folder, path inside it], a text to redirect to, or nothing for "not found".
 * `pass`, when given, is asked first: it answers a request itself and returns true, or leaves it.
 */
export function serve(port, dir = root, find = null, pass = null) {
  const server = createServer(async (req, res) => {
    if (pass && pass(req, res)) return;
    let path = decodeURIComponent(new URL(req.url, 'http://x').pathname);
    if (path === '/' && dir === root && !find) { res.writeHead(302, { Location: '/gallery/' }); return res.end(); }
    if (path.endsWith('/')) path += 'index.html';
    let base = dir;
    if (find) {
      const found = find(path);
      if (typeof found === 'string') { res.writeHead(302, { Location: found }); return res.end(); }
      if (!found) { res.writeHead(404, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' }); return res.end('{"error":"There is no such path on this machine"}'); }
      [base, path] = found;
    }
    const file = join(base, path);
    if (!file.startsWith(base + sep) || path.includes('camera.env')) { res.writeHead(403); return res.end(); }
    try {
      const body = await readFile(file);
      res.writeHead(200, { 'Content-Type': TYPES[extname(file)] || 'application/octet-stream', 'Cache-Control': 'no-store', 'Content-Security-Policy': "default-src 'self'; frame-ancestors 'self'; connect-src 'self' mediastream: blob:; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' mediastream: blob:; object-src 'none'" });
      res.end(body);
    } catch {
      res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8', 'Cache-Control': 'no-store' });
      res.end('Not found');
    }
  });
  return new Promise((ok, fail) => server.once('error', fail).listen(port, '127.0.0.1', () => ok(server)));
}

/**
 * Passes a request on to a backend on this machine and its answer back, piece by piece as it
 * comes, so that a stream of events arrives as it is sent. The backend gets the path as it came
 * and, like behind a camera's proxy, the host the browser used as X-Forwarded-Host.
 */
export function passOn(req, res, backend) {
  const to = new URL(backend);
  const headers = { ...req.headers, host: to.host, 'x-forwarded-host': req.headers.host || '' };
  const out = request({ host: to.hostname, port: to.port || 80, method: req.method, path: req.url, headers }, (answer) => {
    res.writeHead(answer.statusCode, answer.headers);
    answer.pipe(res);
  });
  out.on('error', (e) => {
    if (res.headersSent) return res.destroy();
    res.writeHead(502, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' });
    res.end(JSON.stringify({ error: `The app does not answer on ${to.host} (${e.code || e.message}). Start it on this machine first.` }));
  });
  // The browser went away (a closed page, an event stream that ended): let go of the backend too.
  res.on('close', () => out.destroy());
  req.pipe(out);
}

// Reading from the app's backend. Every component goes through here.

let fake = null;

/**
 * Serves requests from a function instead of the network: the gallery and the tests use it.
 * The function gets (method, path) and returns the answer, an Error to fail with, or undefined to
 * let the request through.
 */
export function setFake(fn) {
  fake = fn;
}

/**
 * GET a JSON document.
 * - Adds a changing query: AXIS OS blocks a client that asks for the same address about five times in 30 seconds.
 * - Never uses the browser's cache.
 * - A failure is an Error whose message is a sentence for the user; `status` holds the HTTP status when there was one.
 */
export function get(path, { signal } = {}) {
  return ask('GET', path, undefined, signal);
}

/**
 * A request that changes something: POST, PUT or DELETE. `data`, when given, is sent as JSON.
 * Answers and failures are as with `get`.
 */
export function send(method, path, data, { signal } = {}) {
  return ask(method, path, data, signal);
}

async function ask(method, path, data, signal) {
  if (fake) {
    const hit = await fake(method, path, data);
    if (signal?.aborted) throw new DOMException('Stopped', 'AbortError');
    if (hit instanceof Error) throw hit;
    if (hit !== undefined) return hit;
  }
  const url = method === 'GET' ? path + (path.includes('?') ? '&' : '?') + 'n=' + Date.now().toString(36) : path;
  const headers = { Accept: 'application/json' };
  if (data !== undefined) headers['Content-Type'] = 'application/json';
  let res;
  try {
    res = await fetch(url, { method, signal, cache: 'no-store', headers, body: data === undefined ? undefined : JSON.stringify(data) });
  } catch (e) {
    if (e.name === 'AbortError') throw e;
    throw new Error('The camera did not answer');
  }
  let body = null;
  try {
    body = await res.json();
  } catch {
    /* an answer without JSON */
  }
  if (!res.ok) {
    const denied = res.status === 401 || res.status === 403;
    const err = new Error((body && body.error) || (denied ? (method === 'GET' ? 'Your user is not allowed to see this' : 'Your user is not allowed to do this') : `The camera answered with an error (${res.status})`));
    err.status = res.status;
    throw err;
  }
  return body;
}

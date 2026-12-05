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
export async function get(path, { signal } = {}) {
  if (fake) {
    const hit = await fake('GET', path);
    if (signal?.aborted) throw new DOMException('Stopped', 'AbortError');
    if (hit instanceof Error) throw hit;
    if (hit !== undefined) return hit;
  }
  const url = path + (path.includes('?') ? '&' : '?') + 'n=' + Date.now().toString(36);
  let res;
  try {
    res = await fetch(url, { signal, cache: 'no-store', headers: { Accept: 'application/json' } });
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
    const err = new Error((body && body.error) || (denied ? 'Your user is not allowed to see this' : `The camera answered with an error (${res.status})`));
    err.status = res.status;
    throw err;
  }
  return body;
}

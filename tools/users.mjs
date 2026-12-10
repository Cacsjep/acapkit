// Test accounts on the camera, and the check that the user levels hold.
//   node tools/acap.mjs testusers <app folder> [--env <camera.env>]   makes an operator and a viewer account for tests
//   node tools/acap.mjs levels    <app folder> [--env <camera.env>]   asks every level's path as every account
//
// The passwords of the test accounts are made here at random and kept in camera-users.env beside
// the kit (never committed, never printed). Nobody needs to know them: the tools read the file.
import { spawnSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { existsSync } from 'node:fs';
import { readFile, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { root } from './lib.mjs';
import { ask, camera } from './app.mjs';

const FILE = join(root, 'camera-users.env');
const ACCOUNTS = [
  { level: 'operator', user: 'akoperator', groups: 'operator:viewer' },
  { level: 'viewer', user: 'akviewer', groups: 'viewer' },
];

async function saved() {
  const out = {};
  if (!existsSync(FILE)) return out;
  for (const line of (await readFile(FILE, 'utf8')).split(/\r?\n/)) {
    const m = /^([a-z]+)_(user|password)=(.*)$/.exec(line);
    if (m) (out[m[1]] ||= {})[m[2]] = m[3];
  }
  return out;
}

/** A POST with form fields. Everything secret goes to curl through its config on stdin. */
function post(cam, url, fields) {
  const q = (s) => String(s).replaceAll('\\', '\\\\').replaceAll('"', '\\"');
  const config = [`user = "${q(cam.username)}:${q(cam.password)}"`, ...Object.entries(fields).map(([k, v]) => `data-urlencode = "${q(k)}=${q(v)}"`)].join('\n') + '\n';
  const r = spawnSync(process.platform === 'win32' ? 'curl.exe' : 'curl', ['-sS', '-k', '-m', '60', '--anyauth', '-K', '-', url], { input: config, encoding: 'utf8' });
  if (r.status !== 0) throw new Error(`The camera could not be reached (curl exit ${r.status}): ${(r.stderr || '').trim()}`);
  return r.stdout.trim();
}

export async function testusers(dirArg, args) {
  const cam = await camera(resolve(dirArg || '.'), args);
  const have = await saved();
  const list = ask(cam, `https://${cam.ip}/axis-cgi/pwdgrp.cgi?action=get&n=${Date.now().toString(36)}`);
  const lines = [];
  for (const a of ACCOUNTS) {
    const exists = new RegExp(`[",]${a.user}[",]`).test(list);
    let password = have[a.level]?.user === a.user ? have[a.level].password : '';
    if (exists && password) {
      console.log(`${a.level}: the account "${a.user}" is there already`);
    } else {
      // Letters and digits of both cases, long enough for any password rule of the camera.
      password = 'Ak7' + randomBytes(15).toString('base64url');
      const answer = post(cam, `https://${cam.ip}/axis-cgi/pwdgrp.cgi`, exists ? { action: 'update', user: a.user, pwd: password } : { action: 'add', user: a.user, pwd: password, grp: 'users', sgrp: a.groups, comment: 'acapkit test account' });
      const said = answer.replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ').trim();
      if (!/created|modified|ok/i.test(said)) throw new Error(`The camera did not make the account "${a.user}": ${said}`);
      console.log(`${a.level}: ${said}`);
    }
    lines.push(`${a.level}_user=${a.user}`, `${a.level}_password=${password}`);
  }
  await writeFile(FILE, '# Test accounts on the dev camera, made by "acap testusers". Never commit.\n' + lines.join('\n') + '\n');
  console.log('The accounts are kept in camera-users.env beside the kit.');
}

export async function levels(dirArg, args) {
  const dir = resolve(dirArg || '.');
  const app = JSON.parse(await readFile(join(dir, 'acap.json'), 'utf8'));
  const cam = await camera(dir, args);
  const have = await saved();
  for (const a of ACCOUNTS) if (!have[a.level]?.password) throw new Error('The test accounts are missing. Run "testusers" first.');
  const who = [
    { level: 'admin', cam, may: ['view', 'op', 'admin'] },
    { level: 'operator', cam: { ip: cam.ip, username: have.operator.user, password: have.operator.password }, may: ['view', 'op'] },
    { level: 'viewer', cam: { ip: cam.ip, username: have.viewer.user, password: have.viewer.password }, may: ['view'] },
  ];
  const nowhere = process.platform === 'win32' ? 'NUL' : '/dev/null';
  let wrong = 0;
  let n = 0;
  const code = (c, path) => ask(c, `https://${cam.ip}/local/${app.name}/${path}?n=${Date.now().toString(36)}${n++}`, ['-o', nowhere, '-w', '%{http_code}']);
  console.log('account    ui    api/view  api/op  api/admin');
  for (const w of who) {
    const got = { ui: code(w.cam, 'ui/'), view: code(w.cam, 'api/view/level'), op: code(w.cam, 'api/op/level'), admin: code(w.cam, 'api/admin/level') };
    for (const seg of ['view', 'op', 'admin']) {
      const allowed = w.may.includes(seg);
      if (allowed !== (got[seg] === '200')) wrong += 1;
    }
    console.log(`${w.level.padEnd(10)} ${got.ui.padEnd(5)} ${got.view.padEnd(9)} ${got.op.padEnd(7)} ${got.admin}`);
  }
  // What the camera says about the account, and what its proxy hands to the app.
  for (const w of who.slice(1)) {
    const groups = ask(w.cam, `https://${cam.ip}/axis-cgi/usergroup.cgi?n=${Date.now().toString(36)}`).split(/\r?\n/);
    console.log(`usergroup.cgi as ${w.level}: ${groups.slice(1).join(' ').trim() || groups.join(' ')}`);
  }
  // Only the kit's example has this route: it names the headers the proxy hands over, never their values.
  const seen = ask(who[2].cam, `https://${cam.ip}/local/${app.name}/api/view/request?n=${Date.now().toString(36)}`);
  if (/^\s*\{/.test(seen) && !/"error"/.test(seen)) console.log(`headers the app gets from the proxy (as viewer): ${seen.replaceAll(cam.ip, '<camera>')}`);
  if (wrong) throw new Error(`${wrong} answer(s) are not what the levels promise.`);
  console.log('Every account reaches its own levels and no higher one.');
}

/**
 * Asks a path of the camera itself (not of the app) as one account and prints the status and the
 * start of the answer. For finding out what each level may read.
 *   node tools/acap.mjs camask <app folder> "/axis-cgi/..." [--as admin|operator|viewer] [--lines 30] [--post | --delete | --data '<json>']
 * --data sends the JSON text as the body of a POST.
 */
export async function camask(dirArg, args) {
  const path = args.find((a) => a.startsWith('/'));
  if (!path) throw new Error('Use: node tools/acap.mjs camask <app folder> "/axis-cgi/..." [--as admin|operator|viewer] [--lines 30]');
  const flag = (name, otherwise) => (args.includes('--' + name) ? args[args.indexOf('--' + name) + 1] : otherwise);
  const level = flag('as', 'admin');
  const cam = await camera(resolve(dirArg || '.'), args);
  let who = cam;
  if (level !== 'admin') {
    const have = await saved();
    if (!have[level]?.password) throw new Error(`There is no test account "${level}". Run "testusers" first.`);
    who = { ip: cam.ip, username: have[level].user, password: have[level].password };
  }
  // A body is JSON: given as text (--data) or read from a file (--data-file), sent with POST, or with PUT (--put).
  const method = args.includes('--put') ? 'PUT' : 'POST';
  const body = args.includes('--data-file') ? ['-X', method, '-H', 'Content-Type: application/json', '--data-binary', '@' + resolve(flag('data-file', ''))] : args.includes('--data') ? ['-X', method, '-H', 'Content-Type: application/json', '-d', flag('data', '{}')] : null;
  const answer = ask(who, `https://${cam.ip}${path}`, [...(body ?? (args.includes('--put') ? ['-X', 'PUT'] : args.includes('--post') ? ['-X', 'POST'] : args.includes('--delete') ? ['-X', 'DELETE'] : [])), ...(args.includes('--head') ? ['-i'] : []), '-w', '\n%{http_code}'], Number(flag('seconds', '60')));
  let lines = answer.split(/\r?\n/);
  const status = lines.pop();
  // With --head the headers come first. The login round's own answer (401) is left out: only the last one counts.
  if (args.includes('--head')) lines = lines.slice(lines.findLastIndex((l) => l.startsWith('HTTP/')));
  const most = Number(flag('lines', '30'));
  const hide = (text) => text.replaceAll(cam.ip, '<camera>').replace(/\b[0-9A-F]{12}\b/g, '<serial>');
  console.log(`${level}: ${status}`);
  console.log(hide(lines.slice(0, most).join('\n')) + (lines.length > most ? `\n(${lines.length - most} more lines)` : ''));
}

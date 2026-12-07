// Building an app for the camera and putting it there.
//   node tools/acap.mjs build  <app folder>
//   node tools/acap.mjs deploy <app folder> [--env <camera.env>]
//   node tools/acap.mjs logs   <app folder> [--env <camera.env>]
//   node tools/acap.mjs fetch  <app folder> <path under the app> [--env <camera.env>]
//
// An app folder holds acap.json (what differs between apps), Cargo.toml, src/ and page/.
// The build runs in a container that holds the Axis SDK and Rust. The sources are copied in as an
// archive, not shared as a folder: that works on every Docker setup.
import { execFileSync, execSync, spawnSync } from 'node:child_process';
import { cp, mkdir, readFile, readdir, rm, writeFile } from 'node:fs/promises';
import { existsSync, readFileSync } from 'node:fs';
import { basename, dirname, join, relative, resolve } from 'node:path';
import { root, serve } from './lib.mjs';

const BUILDER = 'acapkit-builder';
const TARGET = 'aarch64-unknown-linux-gnu';
const IMAGE = 'acapkit-build';

async function config(dir) {
  const file = join(dir, 'acap.json');
  if (!existsSync(file)) throw new Error(`${file} is missing. An app folder needs acap.json.`);
  const c = JSON.parse(await readFile(file, 'utf8'));
  for (const k of ['name', 'friendlyName', 'package', 'vendor', 'vendorId', 'minOs']) if (!c[k]) throw new Error(`${file}: "${k}" is missing`);
  // The image the build runs in. Without a name it is the kit's own, built from the kit's Dockerfile.
  c.image ||= IMAGE;
  return c;
}

const docker = (args, opts = {}) => execFileSync('docker', args, { encoding: 'utf8', maxBuffer: 64 * 1024 * 1024, env: { ...process.env, MSYS_NO_PATHCONV: '1' }, ...opts });

/** Runs a shell script in the builder and shows what it prints. Returns what it printed on stdout. */
function inBuilder(script, { quiet = false } = {}) {
  const r = spawnSync('docker', ['exec', '-i', '-w', '/src', BUILDER, 'bash', '-leo', 'pipefail', '-s'], { input: script, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024, env: { ...process.env, MSYS_NO_PATHCONV: '1' } });
  if (!quiet && r.stderr) process.stderr.write(r.stderr);
  if (r.status !== 0) throw new Error(`The build step failed (exit ${r.status}).${quiet && r.stderr ? '\n' + r.stderr : ''}`);
  return r.stdout;
}

/** The project an app belongs to: the kit itself for its examples, else the folder with the app's workspace. */
async function projectOf(dir) {
  if (!relative(root, dir).startsWith('..')) return root;
  for (let at = dir; ; at = dirname(at)) {
    if (existsSync(join(at, 'Cargo.toml')) && /^\[workspace\]/m.test(await readFile(join(at, 'Cargo.toml'), 'utf8'))) {
      if (relative(at, root).startsWith('..')) throw new Error(`The kit must be inside the project (as the submodule acapkit/), so that it travels into the build container. It is at ${root}.`);
      return at;
    }
    if (dirname(at) === at) throw new Error(`No Cargo.toml with [workspace] found at or above ${dir}.`);
  }
}

function ensureBuilder(image) {
  const have = spawnSync('docker', ['image', 'inspect', image], { stdio: 'ignore' }).status === 0;
  if (!have) {
    if (image !== IMAGE) throw new Error(`The build image "${image}" named in acap.json does not exist.`);
    console.log(`== build image ${IMAGE} (once; this takes some minutes)`);
    const r = spawnSync('docker', ['build', '-t', IMAGE, '-'], { input: readFileSync(join(root, 'Dockerfile')), stdio: ['pipe', 'inherit', 'inherit'] });
    if (r.status !== 0) throw new Error('The build image could not be built.');
  }
  const all = docker(['ps', '-a', '--format', '{{.Names}}\t{{.Image}}']).split('\n').map((l) => l.split('\t'));
  const mine = all.find((l) => l[0] === BUILDER);
  if (mine && mine[1] !== image) { docker(['rm', '-f', BUILDER]); }
  if (!mine || mine[1] !== image) {
    // The target folder and the downloaded crates are kept between builds.
    docker(['run', '-d', '--name', BUILDER, '-v', 'acapkit-target:/target', '-v', 'acapkit-registry:/opt/rust/cargo/registry', '-e', 'CARGO_TARGET_DIR=/target', image, 'sleep', 'infinity']);
  } else docker(['start', BUILDER]);
}

/** The pages of an app: its own page folder, with the kit's UI beside it as kit/. */
async function assemble(dir) {
  const dist = join(dir, 'dist');
  await rm(dist, { recursive: true, force: true });
  await cp(join(dir, 'page'), dist, { recursive: true });
  await cp(join(root, 'ui'), join(dist, 'kit'), { recursive: true, filter: (src) => !relative(join(root, 'ui'), src).startsWith('fake') });
  if (!existsSync(join(dist, 'index.html'))) throw new Error(`${join(dir, 'page')} needs an index.html`);
}

/**
 * Serves an app's pages on this machine as the camera would: at /local/<app>/ui/, with the kit
 * beside them as kit/, under the camera's content policy. There is no backend: the page answers
 * its own requests with setFake() from kit.js, which is how every state of a page is built and
 * looked at before a camera is involved. Files are read anew with every request.
 */
export async function page(dirArg, portArg) {
  const dir = resolve(dirArg || '.');
  const c = await config(dir);
  if (!existsSync(join(dir, 'page', 'index.html'))) throw new Error(`${join(dir, 'page')} needs an index.html`);
  const port = Number(portArg) || 5181;
  const mount = `/local/${c.name}/ui/`;
  await serve(port, dir, (path) => {
    if (path === '/index.html') return mount;
    if (!path.startsWith(mount)) return null;
    const rest = path.slice(mount.length);
    return rest.startsWith('kit/') ? [join(root, 'ui'), rest.slice(4)] : [join(dir, 'page'), rest];
  });
  console.log(`The page of ${c.name} is on http://localhost:${port}${mount}  (Ctrl+C stops it)
It has no backend here: let the page answer itself with setFake() from ./kit/kit.js.`);
}

function manifest(c, described) {
  // What the app says it calls over D-Bus joins what acap.json asks for.
  const resources = structuredClone(c.resources || {});
  if (described.dbus?.length) {
    resources.dbus ||= {};
    resources.dbus.requiredMethods = [...new Set([...(resources.dbus.requiredMethods || []), ...described.dbus])];
  }
  if (described.overlay) resources.overlay = { enabled: true };
  if (described.groups?.length) {
    resources.linux ||= {};
    resources.linux.user ||= {};
    resources.linux.user.groups = [...new Set([...(resources.linux.user.groups || []), ...described.groups])];
  }
  // The deep learning processor: asked for, not required, so the app installs on every camera.
  if (described.dlpu) resources.deepLearningProcessor = { enabled: true, required: false, ...(resources.deepLearningProcessor || {}) };
  if (described.dataHub) {
    // The Device Data Hub came with AXIS OS 12.11 (manifest schema 2.2.0).
    const [major, minor] = String(c.minOs).split('.').map(Number);
    if (major < 12 || (major === 12 && (minor || 0) < 11)) throw new Error(`the app uses the Device Data Hub, which needs AXIS OS 12.11: set "minOs" in acap.json to 12.11 or later (it is ${c.minOs})`);
    resources.deviceDataHub ||= {};
    resources.deviceDataHub.enabled = true;
    // The app may do everything with a topic of its own, the readers it names may read it.
    const list = (described.dataHubTopics || []).flatMap((t) => [
      { topics: [t.topic], usernames: [`acap-${c.name}`], operations: ['all'] },
      ...(t.readers.length ? [{ topics: [t.topic], usernames: t.readers.map((r) => `acap-${r}`), operations: ['read'] }] : []),
    ]);
    if (list.length) resources.deviceDataHub.accessControlList = [...(resources.deviceDataHub.accessControlList || []), ...list];
  }
  return {
    schemaVersion: '2.2.0',
    ...(Object.keys(resources).length ? { resources } : {}),
    acapPackageConf: {
      setup: { friendlyName: c.friendlyName, appName: c.name, vendor: c.vendor, vendorId: c.vendorId, version: described.version, runMode: c.runMode || 'respawn', compatibleOsVersions: [{ min: c.minOs, max: '99' }] },
      // The proxy entries come from the app's own route table: code and manifest cannot drift apart.
      // Parameters the app declared with App::param: the device creates them at the install.
      configuration: { settingPage: 'redirect.html', reverseProxy: described.reverseProxy, ...(described.params?.length ? { paramConfig: described.params } : {}) },
    },
  };
}

export async function build(dirArg) {
  const dir = resolve(dirArg || '.');
  const c = await config(dir);
  const project = await projectOf(dir);
  const rel = relative(project, dir).replaceAll('\\', '/') || '.';
  console.log(`== pages of ${c.name}`);
  await assemble(dir);

  console.log('== sources into the build container');
  ensureBuilder(c.image);
  docker(['exec', BUILDER, 'bash', '-c', 'rm -rf /src && mkdir -p /src']);
  execSync(`tar -c --exclude=.git --exclude=target --exclude=out --exclude=node_modules --exclude=build --exclude=camera.env --exclude=camera-users.env --exclude=.env -C "${project}" . | docker exec -i ${BUILDER} tar x -C /src`, { stdio: ['ignore', 'inherit', 'inherit'], env: { ...process.env, MSYS_NO_PATHCONV: '1' } });

  console.log('== tests, and the route table of the app');
  // Crates are downloaded once and kept in a volume. A project without Cargo.lock gets one, and it is copied back to be committed.
  const hadLock = existsSync(join(project, 'Cargo.lock'));
  inBuilder('cargo fetch -q');
  if (!hadLock) docker(['cp', `${BUILDER}:/src/Cargo.lock`, join(project, 'Cargo.lock')]);
  inBuilder('cargo test -q --offline --workspace 2>&1 | grep -E "test result|FAILED|error" | sort | uniq -c');
  const described = JSON.parse(inBuilder(`cargo run -q --offline -p ${c.package} -- --describe`));
  if (described.name !== c.name) throw new Error(`acap.json says "${c.name}", the app says "${described.name}". They must be the same.`);
  // On GitHub a release tag must be the version of the app.
  if (process.env.GITHUB_REF_TYPE === 'tag' && process.env.GITHUB_REF_NAME !== 'v' + described.version) throw new Error(`The tag is ${process.env.GITHUB_REF_NAME}, the version in Cargo.toml is ${described.version}. The tag must be v${described.version}.`);
  for (const p of described.reverseProxy) console.log(`   ${p.access.padEnd(8)} ${p.apiPath}`);

  const out = join(dir, 'build');
  await rm(out, { recursive: true, force: true });
  await mkdir(join(out, 'stage/html'), { recursive: true });
  await writeFile(join(out, 'stage/manifest.json'), JSON.stringify(manifest(c, described), null, 2) + '\n');
  await writeFile(join(out, 'routes.json'), JSON.stringify(described.routes, null, 2) + '\n');
  for (const f of await readdir(join(root, 'tools/html'))) {
    const text = (await readFile(join(root, 'tools/html', f), 'utf8')).replaceAll('{{friendlyName}}', c.friendlyName);
    await writeFile(join(out, 'stage/html', f), text);
  }
  await cp(existsSync(join(project, 'LICENSE')) ? join(project, 'LICENSE') : join(root, 'LICENSE'), join(out, 'stage/LICENSE'));
  docker(['exec', BUILDER, 'rm', '-rf', '/tmp/stage']);
  docker(['cp', join(out, 'stage'), `${BUILDER}:/tmp/stage`]);

  console.log(`== binary (${TARGET})`);
  inBuilder(`
cargo build --release --offline -p ${c.package} --target ${TARGET} --features embed 2>&1 | tail -3
BIN=/target/${TARGET}/release/${c.package}
echo "== libraries the binary needs (camera libraries are opened at run time, none may be here)" >&2
NEEDED=$(readelf -d "$BIN" | grep NEEDED || true)
echo "$NEEDED" >&2
if echo "$NEEDED" | grep -qvE 'lib(c|m|dl|pthread|rt|gcc_s)\\.so|ld-linux'; then echo "error: the binary is linked against a library that not every device has" >&2; exit 1; fi
cp "$BIN" /tmp/stage/${c.name}
cd /tmp/stage
. /opt/axis/acapsdk/environment-setup* >/dev/null
acap-build --build no-build . >/dev/null
ls -l /tmp/stage/*.eap >&2
`);
  const eap = inBuilder('ls /tmp/stage/*.eap', { quiet: true }).trim().split('\n')[0];
  docker(['cp', `${BUILDER}:${eap}`, join(out, basename(eap))]);
  await rm(join(out, 'stage'), { recursive: true, force: true });
  console.log(`Built ${join(dir, 'build', basename(eap))}`);
}

// ---------- the camera

/** The camera and its admin account, from a file that is never committed and never printed. */
export async function camera(dir, args) {
  const at = args.indexOf('--env');
  const file = at >= 0 ? resolve(args[at + 1]) : [join(dir, 'camera.env'), join(root, 'camera.env')].find(existsSync);
  if (!file || !existsSync(file)) throw new Error('camera.env is missing (ip, username, password). Put it into the app folder or name it with --env.');
  const cfg = {};
  for (const line of (await readFile(file, 'utf8')).split(/\r?\n/)) {
    const m = /^\s*([A-Za-z_]+)\s*[:=]\s*(.*)$/.exec(line);
    if (m) cfg[m[1].toLowerCase()] = m[2].trim();
  }
  if (!cfg.ip || !cfg.username || !cfg.password) throw new Error(`${file} must hold ip, username and password`);
  return cfg;
}

/** One request to the camera with curl. The password goes to curl through its config on stdin, so it is not in the process list. */
export function ask(cam, url, extra = [], seconds = 60) {
  const cfgText = `user = "${cam.username.replaceAll('"', '\\"')}:${cam.password.replaceAll('"', '\\"')}"\n`;
  const r = spawnSync(process.platform === 'win32' ? 'curl.exe' : 'curl', ['-sS', '-k', '-m', String(seconds), '--anyauth', '-K', '-', ...extra, url], { input: cfgText, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
  if (r.status !== 0) throw new Error(`The camera could not be reached (curl exit ${r.status}): ${(r.stderr || '').trim()}`);
  return r.stdout.trim();
}

export async function deploy(dirArg, args) {
  const dir = resolve(dirArg || '.');
  const c = await config(dir);
  const cam = await camera(dir, args);
  const eaps = existsSync(join(dir, 'build')) ? (await readdir(join(dir, 'build'))).filter((f) => f.endsWith('.eap')) : [];
  if (eaps.length !== 1) throw new Error(`Expected one .eap in ${join(dir, 'build')}, found ${eaps.length}. Run "build" first.`);
  const base = `https://${cam.ip}/axis-cgi/applications`;
  // Few calls on purpose: AXIS OS blocks a client after about five requests to the same address in 30 seconds.
  console.log('Allowing unsigned apps:', ask(cam, `${base}/config.cgi?action=set&name=AllowUnsigned&value=true`));
  console.log('Stopping the old version:', ask(cam, `${base}/control.cgi?action=stop&package=${c.name}`));
  console.log(`Installing ${eaps[0]}`);
  // Installing can take minutes; cutting it short leaves no app at all.
  const answer = ask(cam, `${base}/upload.cgi`, ['-F', `packfil=@${join(dir, 'build', eaps[0])}`], 600);
  console.log(answer);
  if (!/^OK/.test(answer)) throw new Error(`The camera refused the package: ${answer}`);
  console.log('Starting:', ask(cam, `${base}/control.cgi?action=start&package=${c.name}`));
  console.log(`Open https://<camera>/local/${c.name}/ui/`);
}

export async function logs(dirArg, args) {
  const dir = resolve(dirArg || '.');
  const c = await config(dir);
  const cam = await camera(dir, args);
  // This address takes no other query: with one more the camera answers 400.
  const text = ask(cam, `https://${cam.ip}/axis-cgi/admin/systemlog.cgi?appname=${c.name}`);
  // The camera's address and its host name (which holds the serial number) are not printed.
  console.log(text.split('\n').slice(-40).join('\n').replaceAll(cam.ip, '<camera>').replace(/axis-[0-9a-f]{12}/gi, '<camera>'));
}

/** Reads one path of the installed app as the camera's admin and prints status, headers and body. */
export async function fetchPath(dirArg, path, args) {
  const dir = resolve(dirArg || '.');
  const c = await config(dir);
  const cam = await camera(dir, args);
  const sep = path.includes('?') ? '&' : '?';
  console.log(ask(cam, `https://${cam.ip}/local/${c.name}/${path}${sep}n=${Date.now().toString(36)}`, ['-i']).replace(/\r/g, ''));
}

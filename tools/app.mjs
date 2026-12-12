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
import { root, serve, passOn } from './lib.mjs';

const BUILDER = 'acapkit-builder';
const IMAGE = 'acapkit-build';
// What a package can be built for. Each has its own SDK image and its own build container:
// the SDK of one architecture cannot link for the other.
const ARCHES = {
  aarch64: { target: 'aarch64-unknown-linux-gnu', suffix: '' },
  armv7hf: { target: 'armv7-unknown-linux-gnueabihf', suffix: '-armv7hf' },
};
// The container the build steps run in; set per architecture.
let builder = BUILDER;

async function config(dir) {
  const file = join(dir, 'acap.json');
  if (!existsSync(file)) throw new Error(`${file} is missing. An app folder needs acap.json.`);
  const c = JSON.parse(await readFile(file, 'utf8'));
  for (const k of ['name', 'friendlyName', 'package', 'vendor', 'vendorId', 'minOs']) if (!c[k]) throw new Error(`${file}: "${k}" is missing`);
  if (String(c.name).includes('_')) console.warn(`warning: ${file}: the name "${c.name}" has a "_". The camera turns it into a dot in param.cgi, and its settings dialog for the app shows only "Oops". A new app should have a name of lower-case letters and digits.`);
  // The image the build runs in. Without a name it is the kit's own, built from the kit's Dockerfile.
  c.image ||= IMAGE;
  // The architectures a build makes packages for: "arch" in acap.json, one name or a list.
  c.arch = [].concat(c.arch || 'aarch64');
  if (!/^[A-Fa-f0-9]{10}$/.test(String(c.vendorId))) console.warn(`warning: ${file}: "vendorId" is "${c.vendorId}". Manifest schema 2 wants ten hexadecimal digits, the id Axis gives out (ACAP Service Portal, or with the signing service): the SDK's packaging or the signing may refuse this one.`);
  for (const a of c.arch) if (!ARCHES[a]) throw new Error(`${file}: "arch" is "${a}". It can be ${Object.keys(ARCHES).join(' or ')}.`);
  // Licensing (acapkit-license) is on unless acap.json says "license": "off", for development.
  if (c.license !== undefined && c.license !== 'on' && c.license !== 'off') throw new Error(`${file}: "license" is "${c.license}". It can be "on" or "off".`);
  c.licenseOff = c.license === 'off';
  if (c.dbusUnlistedPackage != null) {
    if (!/^[a-z0-9][a-z0-9-]{0,15}$/.test(String(c.dbusUnlistedPackage))) throw new Error(`${file}: "dbusUnlistedPackage" is "${c.dbusUnlistedPackage}". It is the end of the second package's name: small letters, digits and "-", such as "os12".`);
    if (!c.dbusUnlisted?.length) throw new Error(`${file}: "dbusUnlistedPackage" makes a second package with the methods of "dbusUnlisted", which is missing.`);
  }
  return c;
}

const docker = (args, opts = {}) => execFileSync('docker', args, { encoding: 'utf8', maxBuffer: 64 * 1024 * 1024, env: { ...process.env, MSYS_NO_PATHCONV: '1' }, ...opts });

/** Runs a shell script in the builder and shows what it prints. Returns what it printed on stdout. */
function inBuilder(script, { quiet = false } = {}) {
  const r = spawnSync('docker', ['exec', '-i', '-w', '/src', builder, 'bash', '-leo', 'pipefail', '-s'], { input: script, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024, env: { ...process.env, MSYS_NO_PATHCONV: '1' } });
  if (!quiet && r.stderr) process.stderr.write(r.stderr);
  // What the step printed before it failed says which test or file it was.
  if (r.status !== 0) throw new Error(`The build step failed (exit ${r.status}).${r.stdout ? '\n' + r.stdout.trimEnd() : ''}${quiet && r.stderr ? '\n' + r.stderr : ''}`);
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

/** Makes sure the image and the container of one architecture exist and run. The image of armv7hf is "<image>-armv7hf". */
function ensureBuilder(base, arch) {
  const image = base + ARCHES[arch].suffix;
  builder = BUILDER + ARCHES[arch].suffix;
  const have = spawnSync('docker', ['image', 'inspect', image], { stdio: 'ignore' }).status === 0;
  if (!have) {
    if (base !== IMAGE) throw new Error(`The build image "${image}" (from "image" in acap.json, for ${arch}) does not exist.`);
    console.log(`== build image ${image} (once; this takes some minutes)`);
    const r = spawnSync('docker', ['build', '-t', image, '--build-arg', `ARCH=${arch}`, '-'], { input: readFileSync(join(root, 'Dockerfile')), stdio: ['pipe', 'inherit', 'inherit'] });
    if (r.status !== 0) throw new Error('The build image could not be built.');
  }
  const all = docker(['ps', '-a', '--format', '{{.Names}}\t{{.Image}}']).split('\n').map((l) => l.split('\t'));
  const mine = all.find((l) => l[0] === builder);
  if (mine && mine[1] !== image) { docker(['rm', '-f', builder]); }
  if (!mine || mine[1] !== image) {
    // The target folder and the downloaded crates are kept between builds; each architecture has its own target folder.
    docker(['run', '-d', '--name', builder, '-v', `acapkit-target${ARCHES[arch].suffix}:/target`, '-v', 'acapkit-registry:/opt/rust/cargo/registry', '-e', 'CARGO_TARGET_DIR=/target', image, 'sleep', 'infinity']);
  } else docker(['start', builder]);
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
 * beside them as kit/, under the camera's content policy. Files are read anew with every request.
 *
 * Without a backend the page answers its own requests with setFake() from kit.js, which is how
 * every state of a page is built and looked at before a camera is involved.
 *
 * With "--backend http://127.0.0.1:<port>" what the page asks under /local/<app>/api/ goes to
 * the app itself, started on this machine ("cargo run -- --addr 127.0.0.1:<port>"): the real page
 * on the real app, with the stand-ins its crates have for a PC. Streams of events pass as they come.
 */
export async function page(dirArg, args = []) {
  const dir = resolve(dirArg || '.');
  const c = await config(dir);
  if (!existsSync(join(dir, 'page', 'index.html'))) throw new Error(`${join(dir, 'page')} needs an index.html`);
  const at = args.indexOf('--backend');
  const backend = at < 0 ? '' : String(args[at + 1] || '');
  if (at >= 0 && !/^http:\/\/[^/]+\/?$/.test(backend)) throw new Error('Use: page <app folder> [port] --backend http://127.0.0.1:<port of the app on this machine>');
  const port = Number(args.find((a, i) => /^\d+$/.test(a) && (at < 0 || i !== at + 1))) || 5181;
  const mount = `/local/${c.name}/ui/`;
  const api = `/local/${c.name}/api/`;
  await serve(
    port,
    dir,
    (path) => {
      if (path === '/index.html') return mount;
      if (!path.startsWith(mount)) return null;
      const rest = path.slice(mount.length);
      return rest.startsWith('kit/') ? [join(root, 'ui'), rest.slice(4)] : [join(dir, 'page'), rest];
    },
    backend ? (req, res) => req.url.startsWith(api) && (passOn(req, res, backend), true) : null
  );
  console.log(`The page of ${c.name} is on http://localhost:${port}${mount}  (Ctrl+C stops it)
${backend ? `What it asks under ${api} goes to the app on ${backend}.` : 'It has no backend here: let the page answer itself with setFake() from ./kit/kit.js.'}`);
}

/** Whether acap.json names this D-Bus method as one the manifest schema does not list ("dbusUnlisted": beginnings of names). */
const unlisted = (c, method) => (c.dbusUnlisted || []).some((start) => method.startsWith(start));

/**
 * The manifest. Without `all` it leaves out the D-Bus methods acap.json names in "dbusUnlisted":
 * that one is what the SDK checks against its schema, the one with all of them goes into the package.
 */
function manifest(c, described, all = true) {
  // What the app says it calls over D-Bus joins what acap.json asks for.
  const resources = structuredClone(c.resources || {});
  if (described.dbus?.length) {
    resources.dbus ||= {};
    resources.dbus.requiredMethods = [...new Set([...(resources.dbus.requiredMethods || []), ...described.dbus])];
  }
  if (!all && resources.dbus?.requiredMethods) {
    resources.dbus.requiredMethods = resources.dbus.requiredMethods.filter((m) => !unlisted(c, m));
    if (!resources.dbus.requiredMethods.length) delete resources.dbus.requiredMethods;
    if (!Object.keys(resources.dbus).length) delete resources.dbus;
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

export async function build(dirArg, args = []) {
  const dir = resolve(dirArg || '.');
  const c = await config(dir);
  const project = await projectOf(dir);
  // "--arch armv7hf" or "--arch aarch64,armv7hf" builds for those instead of what acap.json says.
  const arches = args.includes('--arch') ? String(args[args.indexOf('--arch') + 1] || '').split(',') : c.arch;
  for (const a of arches) if (!ARCHES[a]) throw new Error(`"${a}" is no architecture. Use ${Object.keys(ARCHES).join(' or ')}.`);
  if (c.licenseOff) {
    if (!/acapkit-license/.test(await readFile(join(dir, 'Cargo.toml'), 'utf8').catch(() => ''))) throw new Error('acap.json says "license": "off", but the app does not use acapkit-license. Remove the key.');
    // A package without licensing must never become a release.
    if (process.env.GITHUB_REF_TYPE === 'tag') throw new Error('acap.json says "license": "off". A release is never built without licensing: remove the key, or set it to "on", and tag again.');
    console.warn('warning: licensing is OFF in this build ("license": "off" in acap.json). The app runs without a key. The package is named *_license_off.eap; never give it to a customer.');
  }
  console.log(`== pages of ${c.name}`);
  await assemble(dir);
  const out = join(dir, 'build');
  await rm(out, { recursive: true, force: true });

  let described;
  for (const arch of arches) {
    const target = ARCHES[arch].target;
    console.log(`== sources into the build container (${arch})`);
    ensureBuilder(c.image, arch);
    docker(['exec', builder, 'bash', '-c', 'rm -rf /src && mkdir -p /src']);
    execSync(`tar -c --exclude=.git --exclude=target --exclude=out --exclude=node_modules --exclude=build --exclude=camera.env --exclude=camera-users.env --exclude=.env -C "${project}" . | docker exec -i ${builder} tar x -C /src`, { stdio: ['ignore', 'inherit', 'inherit'], env: { ...process.env, MSYS_NO_PATHCONV: '1' } });

    // Crates are downloaded once and kept in a volume. A project without Cargo.lock gets one, and it is copied back to be committed.
    const hadLock = existsSync(join(project, 'Cargo.lock'));
    inBuilder('cargo fetch -q');
    if (!hadLock) docker(['cp', `${builder}:/src/Cargo.lock`, join(project, 'Cargo.lock')]);
    if (!described) {
      // The tests run on the build machine, so once is enough for every architecture.
      console.log('== tests, and the route table of the app');
      inBuilder('cargo test -q --offline --workspace 2>&1 | grep -E "test result|FAILED|panicked|error" | sort | uniq -c');
      described = JSON.parse(inBuilder(`cargo run -q --offline -p ${c.package} -- --describe`));
      if (described.name !== c.name) throw new Error(`acap.json says "${c.name}", the app says "${described.name}". They must be the same.`);
      // On GitHub a release tag must be the version of the app.
      if (process.env.GITHUB_REF_TYPE === 'tag' && process.env.GITHUB_REF_NAME !== 'v' + described.version) throw new Error(`The tag is ${process.env.GITHUB_REF_NAME}, the version in Cargo.toml is ${described.version}. The tag must be v${described.version}.`);
      for (const p of described.reverseProxy) console.log(`   ${p.access.padEnd(8)} ${p.apiPath}`);
      await mkdir(out, { recursive: true });
      await writeFile(join(out, 'routes.json'), JSON.stringify(described.routes, null, 2) + '\n');
    }

    await rm(join(out, 'stage'), { recursive: true, force: true });
    await mkdir(join(out, 'stage/html'), { recursive: true });
    await writeFile(join(out, 'stage/manifest.json'), JSON.stringify(manifest(c, described), null, 2) + '\n');
    // The schema of the SDK lists the D-Bus methods an app may ask for. A method of the device that
    // is not in the list ("dbusUnlisted" in acap.json) would fail that check, though the device
    // itself takes it: so the manifest is checked without those, and packed with them unchecked.
    const full = JSON.stringify(manifest(c, described));
    const checked = JSON.stringify(manifest(c, described, false));
    const hasUnlisted = full !== checked;
    // "dbusUnlistedPackage": two packages, the usual one without those methods (checked as any) and
    // one that ends in that word with them, for the devices that take them (AXIS OS 13 refuses them).
    const second = hasUnlisted && c.dbusUnlistedPackage ? String(c.dbusUnlistedPackage) : '';
    if (hasUnlisted) await writeFile(join(out, 'stage/manifest.checked.json'), JSON.stringify(manifest(c, described, false), null, 2) + '\n');
    for (const f of await readdir(join(root, 'tools/html'))) {
      const text = (await readFile(join(root, 'tools/html', f), 'utf8')).replaceAll('{{friendlyName}}', c.friendlyName);
      await writeFile(join(out, 'stage/html', f), text);
    }
    await cp(existsSync(join(project, 'LICENSE')) ? join(project, 'LICENSE') : join(root, 'LICENSE'), join(out, 'stage/LICENSE'));
    docker(['exec', builder, 'rm', '-rf', '/tmp/stage']);
    docker(['cp', join(out, 'stage'), `${builder}:/tmp/stage`]);

    // The C library of a device is the one of its AXIS OS. A binary that asks for a newer version of
    // a function ("version GLIBC_2.38 not found" in the system log) does not start there at all.
    // AXIS OS 11.11 ran binaries that ask for 2.34 (measured); the build image is AXIS OS 12.11.
    const [osMajor, osMinor] = String(c.minOs).split('.').map(Number);
    const beforeSdkOs = osMajor < 12 || (osMajor === 12 && (osMinor || 0) < 11);
    // The notices of what else is inside the binary, appended to the package's LICENSE.
    const notices = (await readFile(join(root, 'tools/notices.sh'), 'utf8')).replace(/\r/g, '');
    console.log(`== binary (${target})`);
    inBuilder(`
cargo build --release --offline -p ${c.package} --target ${target} --features "embed${c.licenseOff ? ' acapkit-license/off' : ''}" 2>&1 | tail -3
BIN=/target/${target}/release/${c.package}
echo "== libraries the binary needs (camera libraries are opened at run time, none may be here)" >&2
NEEDED=$(readelf -d "$BIN" | grep NEEDED || true)
echo "$NEEDED" >&2
if echo "$NEEDED" | grep -qvE 'lib(c|m|dl|pthread|rt|gcc_s)\\.so|ld-linux'; then echo "error: the binary is linked against a library that not every device has" >&2; exit 1; fi
GLIBC=$(readelf -V "$BIN" | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1)
echo "== newest C library version the binary asks for: $GLIBC" >&2
if [ ${beforeSdkOs ? 1 : 0} = 1 ] && [ "$(printf '%s\\n' GLIBC_2.34 "$GLIBC" | sort -V | tail -1)" != GLIBC_2.34 ]; then echo "error: the binary asks for $GLIBC and minOs in acap.json is ${c.minOs}. AXIS OS 11.11 is known to run binaries up to GLIBC_2.34 only; on an older C library the app does not start. A dependency with C code brought the newer version in: remove it, or set minOs to 12.11, the AXIS OS of the build image." >&2; exit 1; fi
cp "$BIN" /tmp/stage/${c.name}
PKG=${c.package}
TARGET=${target}
${notices}
cd /tmp/stage
. /opt/axis/acapsdk/environment-setup* >/dev/null
${hasUnlisted ? `rm -rf /tmp/check /tmp/out && mkdir /tmp/check /tmp/out && mv manifest.checked.json /tmp/check/manifest.json && cp LICENSE /tmp/check/ && cp -r html /tmp/check/ && cp ${c.name} /tmp/check/
(cd /tmp/check && acap-build --build no-build ${second ? '' : '--disable-package-creation'} . >/dev/null) || { echo "error: the manifest is not valid, also without the D-Bus methods of dbusUnlisted" >&2; exit 1; }
${second ? `for f in /tmp/check/*.eap; do mv "$f" /tmp/out/; done
echo "== the package without the D-Bus methods of dbusUnlisted, checked against the schema: $(ls /tmp/out)" >&2` : ''}
rm -rf /tmp/check
echo "== D-Bus methods the manifest schema does not list (dbusUnlisted in acap.json): packed without the schema's check" >&2
acap-build --build no-build --disable-manifest-validation . >/dev/null
${second ? `for f in /tmp/stage/*.eap; do mv "$f" "/tmp/out/$(basename "$f" .eap)_${second}.eap"; done
echo "== the package with them: its name ends in _${second}" >&2` : ''}` : 'acap-build --build no-build . >/dev/null'}
ls -l ${second ? '/tmp/out' : '/tmp/stage'}/*.eap >&2
`);
    const made = inBuilder(`ls ${second ? '/tmp/out' : '/tmp/stage'}/*.eap`, { quiet: true }).trim().split('\n');
    for (const eap of second ? made : made.slice(0, 1)) {
      // A package without licensing says so in its name, before the architecture: deploy looks for
      // "_<arch>.eap" and "_<arch>_<dbusUnlistedPackage>.eap" at the end.
      const tail = second && eap.endsWith(`_${second}.eap`) ? `_${second}` : '';
      const name = c.licenseOff ? basename(eap).replace(new RegExp(`(_[a-z0-9]+${tail}\\.eap)$`), '_license_off$1') : basename(eap);
      docker(['cp', `${builder}:${eap}`, join(out, name)]);
      console.log(`Built ${join(dir, 'build', name)}`);
    }
    await rm(join(out, 'stage'), { recursive: true, force: true });
  }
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

/** Nothing that names the device is printed: not its address, not its host name, not its serial number (also in the login realm). */
const unnamed = (cam, text) => String(text).replaceAll(cam.ip, '<camera>').replace(/axis-[0-9a-f]{12}/gi, '<camera>').replace(/[0-9A-F]{12}/g, '<serial>');

export async function deploy(dirArg, args) {
  const dir = resolve(dirArg || '.');
  const c = await config(dir);
  const cam = await camera(dir, args);
  let eaps = existsSync(join(dir, 'build')) ? (await readdir(join(dir, 'build'))).filter((f) => f.endsWith('.eap')) : [];
  if (!eaps.length) throw new Error(`There is no .eap in ${join(dir, 'build')}. Run "build" first.`);
  // The device says what it is; the package of its architecture is the one to send.
  const about = ask(cam, `https://${cam.ip}/axis-cgi/basicdeviceinfo.cgi`, ['-H', 'Content-Type: application/json', '-d', '{"apiVersion":"1.0","method":"getProperties","params":{"propertyList":["Architecture","ProdShortName","Version","Soc"]}}']);
  let device = {};
  try { device = JSON.parse(about).data.propertyList; } catch { throw new Error(`The device did not say what it is. Its answer: ${about.slice(0, 200)}`); }
  console.log(`Device: ${device.ProdShortName}, AXIS OS ${device.Version}, ${device.Soc}, ${device.Architecture}`);
  // "--package os12" sends the second package of "dbusUnlistedPackage" instead of the usual one.
  const word = args.includes('--package') ? String(args[args.indexOf('--package') + 1] || '') : '';
  if (word && word !== c.dbusUnlistedPackage) throw new Error(`"--package ${word}": acap.json makes no such package. ${c.dbusUnlistedPackage ? `It makes "${c.dbusUnlistedPackage}" ("dbusUnlistedPackage").` : 'Only "dbusUnlistedPackage" makes a second one.'}`);
  eaps = eaps.filter((f) => f.endsWith(`_${device.Architecture}${word ? `_${word}` : ''}.eap`));
  if (eaps.length !== 1) throw new Error(`The device is ${device.Architecture}, and ${join(dir, 'build')} has ${eaps.length ? 'more than one' : 'no'} package for it${word ? ` that ends in _${word}` : ''}. Run "build ${dirArg || '.'} --arch ${device.Architecture}", or add "${device.Architecture}" to "arch" in acap.json.`);
  if (!ARCHES[device.Architecture]) throw new Error(`The device is ${device.Architecture}. The kit builds for ${Object.keys(ARCHES).join(' and ')}.`);
  const base = `https://${cam.ip}/axis-cgi/applications`;
  // Few calls on purpose: AXIS OS blocks a client after about five requests to the same address in 30 seconds.
  console.log('Allowing unsigned apps:', ask(cam, `${base}/config.cgi?action=set&name=AllowUnsigned&value=true`));
  console.log('Stopping the old version:', ask(cam, `${base}/control.cgi?action=stop&package=${c.name}`));
  console.log(`Installing ${eaps[0]}`);
  // Installing can take minutes; cutting it short leaves no app at all.
  // Over a slow line HTTP/2 broke (curl error 92), probably because the device refuses the first try,
  // which has no login yet, while the file is on its way. With HTTP/1.1 curl asks before it sends.
  const answer = ask(cam, `${base}/upload.cgi`, ['--http1.1', '-F', `packfil=@${join(dir, 'build', eaps[0])}`], 600);
  console.log(answer);
  if (!/^OK/.test(answer)) {
    // The numbers of upload.cgi, as Axis documents them.
    const why = { 1: 'it is not a valid package', 2: 'its signature could not be verified: the device does not take unsigned apps. AXIS OS 13 has no "Allow unsigned apps": it takes a signed package (https://www.axis.com/support/acap-signing), or an unsigned one after the Developer Mode app for this very device was installed (https://www.axis.com/support/developer-mode-acap), and then only with the same "vendorId" as that app', 3: 'it is too large or the disk is full', 5: 'it is not made for this device: wrong architecture, or "minOs" in acap.json is newer than the AXIS OS of the device', 10: 'of an error the device does not name' }[Number(/Error: (\d+)/.exec(answer)?.[1])];
    throw new Error(`The device refused the package (${answer.trim()})${why ? ': ' + why : ''}.`);
  }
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
  console.log(unnamed(cam, text.split('\n').slice(-40).join('\n')));
}

/** Reads one path of the installed app as the camera's admin and prints status, headers and body. */
export async function fetchPath(dirArg, path, args) {
  const dir = resolve(dirArg || '.');
  const c = await config(dir);
  const cam = await camera(dir, args);
  const sep = path.includes('?') ? '&' : '?';
  console.log(unnamed(cam, ask(cam, `https://${cam.ip}/local/${c.name}/${path}${sep}n=${Date.now().toString(36)}`, ['-i']).replace(/\r/g, '')));
}

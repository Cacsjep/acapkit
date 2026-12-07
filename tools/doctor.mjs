// What must be on this machine before an app can be built, and what to install when it is not.
//   node tools/acap.mjs doctor
// It changes nothing and installs nothing: it looks, and says a sentence per tool.
import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { BROWSERS } from './lib.mjs';

/** The first line a command prints, or '' when it is not there or fails. */
function ask(cmd, args) {
  const r = spawnSync(cmd, args, { encoding: 'utf8', timeout: 30000, windowsHide: true });
  if (r.error || r.status !== 0) return '';
  return (r.stdout || r.stderr || '').trim().split('\n')[0].trim() || 'found';
}

/** How a tool is installed on this kind of machine. */
function how(win, mac, linux) {
  return process.platform === 'win32' ? win : process.platform === 'darwin' ? mac : linux;
}

export async function doctor() {
  const rows = [];
  const add = (need, name, found, why, install) => rows.push({ need, name, found, why, install });

  const node = Number(process.versions.node.split('.')[0]);
  add('needed', 'Node', node >= 20 ? `v${process.versions.node}` : '', 'runs the tools of the kit. Version 20 or newer',
    how('winget install OpenJS.NodeJS.LTS', 'brew install node', 'the package "nodejs" of your system, version 20 or newer') + ', or https://nodejs.org');

  add('needed', 'Git', ask('git', ['--version']), 'keeps the project and brings the kit in as a submodule',
    how('winget install Git.Git', 'xcode-select --install', 'the package "git" of your system') + ', or https://git-scm.com/downloads');

  const docker = ask('docker', ['--version']);
  const running = docker && ask('docker', ['info', '--format', '{{.ServerVersion}}']);
  add('needed', 'Docker', docker && running ? docker : '', docker ? 'is installed but does not answer: start Docker Desktop (or the docker service) and run this again' : 'builds the package for the camera in a container',
    docker ? '' : how('winget install Docker.DockerDesktop, then start Docker Desktop once', 'brew install --cask docker, then start Docker once', 'the package "docker.io" or Docker Engine, see https://docs.docker.com/engine/install/') + ', or https://www.docker.com/products/docker-desktop/');

  add('for the checks', 'A browser (Edge or Chrome)', BROWSERS.find((p) => p && existsSync(p)) || '', 'opens the page on the camera for "camcheck"',
    'install Microsoft Edge or Google Chrome, or set ACAPKIT_BROWSER to the path of one');

  add('optional', 'Rust (cargo)', ask('cargo', ['--version']), 'runs "cargo test" and "site" on this machine. The package itself is built in the container, also without it',
    how('winget install Rustlang.Rustup', 'brew install rustup, then rustup-init', 'https://rustup.rs') + ', or https://rustup.rs');

  const gh = ask('gh', ['--version']);
  const account = gh && ask('gh', ['auth', 'status']);
  add('for GitHub', 'GitHub CLI (gh)', gh && account ? gh : '', gh ? 'is installed but not logged in: run "gh auth login" (it opens the browser)' : 'makes the repository, switches on the website and uploads a signed package',
    gh ? '' : how('winget install GitHub.cli', 'brew install gh', 'https://github.com/cli/cli#installation') + ', then "gh auth login"');

  let missing = 0;
  for (const r of rows) {
    if (r.found) { console.log(`ok       ${r.name}: ${r.found}`); continue; }
    if (r.need === 'needed') missing++;
    console.log(`missing  ${r.name} (${r.need}): ${r.why}.${r.install ? ` Install: ${r.install}.` : ''}`);
  }
  console.log(missing
    ? `doctor: ${missing} needed tool(s) missing. Tell the user what to install, in the words above, and run this again afterwards. A new terminal may be needed before a fresh install is found.`
    : 'doctor: everything needed is there.' + (rows.some((r) => !r.found) ? ' What is listed as missing is only needed for the part named beside it.' : ''));
  if (missing) process.exit(1);
}

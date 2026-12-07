# Building and deploying a native ACAP

How the four projects turn source into an `.eap` and get it onto a camera. Two pipelines exist:

- **Rust, own pipeline** (video_acap, interstream, microapp): an image with the ACAP Native SDK plus
  Rust, a long-lived build container, sources copied in with tar.
- **Go, goxisbuilder** (cameravms, NAVE): the build is a `docker build`.

Deploy is the same script in all four. Nothing here was run for this document; every line was read
from the files named.

## 1. Overview of the Rust pipeline

```
build.ps1                      Windows entry point
  docker build -t <name>-build .        once: the image (Dockerfile)
  npm run build  in ui/                 the page, on the host, to ui/dist
  bash scripts/docker-build.sh          needs Git Bash
    container <name>-builder  (sleep infinity, volumes for /target and the cargo registry)
    tar the sources into /src
    docker exec ... bash scripts/build.sh
      cargo build --release --target aarch64-unknown-linux-gnu --features embed
      readelf check: no camera library may be linked
      stage app/ + binary, acap-build --build no-build .
    docker cp /src/build/. build/
```

(video_acap/build.ps1:9-26, video_acap/scripts/docker-build.sh:5-16, video_acap/scripts/build.sh:5-46.)

Names per project:

| | video_acap | interstream | microapp |
| --- | --- | --- | --- |
| Image | `overlaybench-build` | `interstream-build` | `microservices-build` |
| Container | `overlaybench-builder` | `interstream-builder` | `microservices-builder` (or `BUILDER`) |
| Volumes | `overlaybench-target`, `overlaybench-registry` | `interstream-target`, `interstream-registry` | `microservices-target`, `microservices-registry` |
| SDK image tag | `12.11.0-aarch64-ubuntu24.04` | same | `12.5.0-aarch64-ubuntu24.04` |
| Rust | `1.100.1` pinned | `1.100.1` pinned | `stable`, not pinned |
| Extra targets | none | none | `wasm32-wasip2` |
| Packages per build | 2 | 1 | 1 |

(video_acap/Dockerfile:4-5,14; interstream/Dockerfile:4-5,14; microapp/Dockerfile:6-7,18-19;
the three docker-build.sh files.)

The SDK versions disagree on purpose or by history: 12.11.0 with `compatibleOsVersions.min` 12.11 in
video_acap and interstream, 12.5.0 with `min` 12.0 in microapp and NAVE (see manifest.md). Neither
side tested the other's setting.

Target architecture of all Rust builds in the owner's projects: `aarch64-unknown-linux-gnu` only (the kit also builds `armv7-unknown-linux-gnueabihf`, see `compatibility.md`). armv7hf is built only by
NAVE through goxisbuilder (cameravms/build.ps1:8).

## 2. The build image

Common part, here from interstream/Dockerfile:4-23 (video_acap/Dockerfile:4-21 is the same text):

```dockerfile
ARG SDK_VERSION=12.11.0
FROM axisecp/acap-native-sdk:${SDK_VERSION}-aarch64-ubuntu24.04

ENV RUSTUP_HOME=/opt/rust/rustup \
    CARGO_HOME=/opt/rust/cargo \
    PATH=/opt/rust/cargo/bin:${PATH}

# A native compiler for build scripts; the SDK image has only the cross one.
RUN apt-get update && apt-get install -y --no-install-recommends gcc libc6-dev && rm -rf /var/lib/apt/lists/*

RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.100.1 -t aarch64-unknown-linux-gnu

RUN bash -c '. /opt/axis/acapsdk/environment-setup* >/dev/null && printf "#!/bin/bash\nexec %s \"\$@\"\n" "$CC" > /usr/local/bin/acap-cc' \
    && chmod +x /usr/local/bin/acap-cc && cat /usr/local/bin/acap-cc
ENV CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=/usr/local/bin/acap-cc

WORKDIR /src
```

Points that cost time:

- **Native gcc.** The SDK image has only the cross compiler. Cargo build scripts (`build.rs`) and
  microapp's build tools run on the build machine and need `gcc libc6-dev`
  (interstream/Dockerfile:11-12, microapp/Dockerfile:15-16).
- **Rust goes to `/opt/rust`.** `CARGO_HOME=/opt/rust/cargo` is why the registry volume is mounted at
  `/opt/rust/cargo/registry` (interstream/scripts/docker-build.sh:10).
- **The `acap-cc` linker wrapper.** Rust must link with the SDK's cross compiler, and that compiler
  needs the SDK environment (sysroot, flags). Sourcing the environment at link time fails: "cargo
  sets LD_LIBRARY_PATH and the SDK script refuses to run with it" (interstream/Dockerfile:16-18,
  microapp/CLAUDE.md:140-141). So the image reads `$CC` from the environment once, at image build
  time, and writes it into a two-line script `/usr/local/bin/acap-cc`; cargo is pointed at it with
  `CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER`. No project has a `.cargo/config.toml`.
- **`environment-setup*`** is matched with a glob: `. /opt/axis/acapsdk/environment-setup*`. The file
  name carries the architecture.
- **`.dockerignore`** in video_acap is `*`: "The image holds tools only; the sources are copied into
  a container" (video_acap/.dockerignore:1-2). microapp's image copies the manifest schema file, so
  it cannot ignore everything (microapp/Dockerfile:25).

### Additions per project

video_acap, FFmpeg as static libraries for the camera (video_acap/Dockerfile:27-30):

- `FFMPEG_VERSION=7.1.1` with a pinned `FFMPEG_SHA256`, checked with `sha256sum -c` before unpacking.
- Configured inside the SDK environment: `--enable-cross-compile --arch=aarch64 --target-os=linux
  --cc="$CC" --ar="$AR" --ranlib="$RANLIB" --nm="$NM" --strip="$STRIP"`, then
  `--disable-everything --disable-programs --disable-doc --disable-network --disable-autodetect
  --disable-avdevice --disable-swresample --disable-avfilter`, the wanted decoders, parsers,
  demuxers, `--enable-encoder=mpeg2video --enable-muxer=mpegts --enable-protocol=file`,
  `--enable-static --disable-shared --enable-pic --enable-pthreads --disable-debug`,
  `--prefix=/opt/ffmpeg`. "Only what is listed; LGPL parts only." (video_acap/Dockerfile:25).
- `ENV FFMPEG_DIR=/opt/ffmpeg` (line 30). `build.rs` panics without it (video_acap/build.rs:15), so
  the crate does not build outside the image.
- A second, native `ffmpeg` package for test clip scripts, not part of the app
  (video_acap/Dockerfile:32-33).

microapp (microapp/Dockerfile:6-25):

- SDK 12.5.0, toolchain `stable` with `-t aarch64-unknown-linux-gnu -t wasm32-wasip2`.
- wasi-sdk 25 unpacked to `/opt/wasi-sdk`, with `WASI_SDK` and `WASI_SDK_PATH` set (the script
  engine, QuickJS, is C compiled to WebAssembly).
- `COPY application-manifest-schema-v2.2.0.json /opt/axis/acapsdk/axis-acap-manifest-tools/schema/schemas/v2/`
  because SDK 12.5.0 does not bundle schema 2.2.0 (see manifest.md).

## 3. Cargo settings

Release profile, identical in the three root `Cargo.toml` files (video_acap/Cargo.toml:30-35,
interstream/Cargo.toml:13-18, microapp/Cargo.toml:14-19):

```toml
[profile.release]
opt-level = 3
lto = true
codegen-units = 1
panic = "abort"
strip = true
```

microapp adds a profile for tools that run on the build machine (microapp/Cargo.toml:22-26):

```toml
[profile.tool]
inherits = "release"
lto = false
codegen-units = 16
strip = false
```

Features:

- `embed = []` in all three: "The camera build: the built page (ui/dist) is inside the binary."
  (interstream/crates/acap/Cargo.toml:11-13, video_acap/Cargo.toml:18-20).
- microapp also `jit = ["wasmtime/cranelift"]`, `default = ["jit"]`: on the camera wasmtime has no
  compiler, so the camera build is `--no-default-features --features embed`
  (microapp/crates/host/Cargo.toml:11-16, microapp/scripts/build.sh:33).
- `wasmtime = "=51.0.0"` is pinned exactly: "a precompiled engine only loads in the version that
  made it" (microapp/Cargo.toml:10-12).

Dependencies that touch the build: `libloading = "0.8"` with the comment "Every camera library is
opened at run time (dlopen), never linked." (video_acap/Cargo.toml:27-28), `flate2 = "1"` as a build
dependency for the embedding, `cc = "1"` in video_acap for its C files (video_acap/Cargo.toml:22-24).

## 4. scripts/build.sh (inside the container)

Runs with the project at `/src` and `CARGO_TARGET_DIR=/target` (interstream/scripts/build.sh:5-6).

### 4.1 Compile

| Project | Commands | Source |
| --- | --- | --- |
| interstream | `cargo test -q -p istream-core` then `cargo build --release -p istream-acap --target aarch64-unknown-linux-gnu --features embed` | interstream/scripts/build.sh:10,13 |
| video_acap | `cargo build --release --target aarch64-unknown-linux-gnu --features embed` (both binaries) | video_acap/scripts/build.sh:18 |
| microapp | `cargo build --profile tool -p tools`; `tools gen wit build/gen`; `cargo build --release -p engine --target wasm32-wasip2`; `tools precompile engine.wasm engine.cwasm aarch64-unknown-linux-gnu`; `cargo build --release -p host --target aarch64-unknown-linux-gnu --no-default-features --features embed` | microapp/scripts/build.sh:12-33 |

Each script first checks that the page was built: `[ -f ui/dist/index.html ] || { echo "error: ui/dist
is missing ..."; exit 1; }` (interstream/scripts/build.sh:7).

The binary lands in `/target/aarch64-unknown-linux-gnu/release/<bin name>`
(interstream/scripts/build.sh:14).

### 4.2 C code in a Rust build

C files compiled by the `cc` crate must use the SDK's cross compiler, while build scripts keep the
native one. Only the target-specific variables are set (video_acap/scripts/build.sh:13-17):

```bash
SDK_CC=$(unset LD_LIBRARY_PATH; . /opt/axis/acapsdk/environment-setup* >/dev/null && echo "$CC")
SDK_AR=$(unset LD_LIBRARY_PATH; . /opt/axis/acapsdk/environment-setup* >/dev/null && echo "$AR")
export CC_aarch64_unknown_linux_gnu="$SDK_CC" AR_aarch64_unknown_linux_gnu="$SDK_AR" FFMPEG_DIR=/opt/ffmpeg
```

Note the `unset LD_LIBRARY_PATH` in the subshell, the same problem as with the linker wrapper.
microapp adds a guard: `[ -n "$SDK_CC" ] || { echo "error: the SDK environment gave no compiler" >&2; exit 1; }`
(microapp/scripts/build.sh:31).

In video_acap's `build.rs` the C files are compiled and FFmpeg is linked statically
(video_acap/build.rs:15-20):

```rust
cc::Build::new().file("src/dec.c").file("src/conv.c").include(format!("{ffmpeg}/include")).opt_level(2).compile("dec");
println!("cargo:rustc-link-search=native={ffmpeg}/lib");
for library in ["avformat", "avcodec", "swscale", "avutil"] {
    println!("cargo:rustc-link-lib=static={library}");
}
```

### 4.3 The link check

No camera library may be linked; they are opened at run time (see native-libraries.md). The check,
identical in the three scripts (interstream/scripts/build.sh:17-22):

```bash
NEEDED=$(readelf -d "$BIN" | grep NEEDED || true)
echo "$NEEDED"
if echo "$NEEDED" | grep -qvE 'lib(c|m|dl|pthread|rt|gcc_s)\.so|ld-linux'; then
  echo "error: the binary is linked against a library that not every device has" >&2
  exit 1
fi
```

Allowed: `libc`, `libm`, `libdl`, `libpthread`, `librt`, `libgcc_s` and `ld-linux`. Anything else
fails the build. The rule behind it: "A device without the library still runs the host, only
without that package." (microapp/CLAUDE.md:17-20).

### 4.4 Package

(interstream/scripts/build.sh:25-36):

```bash
STAGE=/tmp/stage
rm -rf "$STAGE" && mkdir -p "$STAGE"
cp -r app/. "$STAGE/"
cp "$BIN" "$STAGE/interstream"
(
  cd "$STAGE"
  . /opt/axis/acapsdk/environment-setup* >/dev/null
  acap-build --build no-build . >/dev/null
)
mkdir -p /src/build
rm -f /src/build/*.eap
cp "$STAGE"/*.eap /src/build/
```

- `app/` holds `manifest.json`, `LICENSE` and `html/redirect.html`; the binary is copied in under
  the manifest's `appName`.
- `acap-build --build no-build .` only packs; there is no Makefile.
- The SDK environment is sourced inside a subshell, after cargo has finished, so it does not meet
  cargo's `LD_LIBRARY_PATH`.
- video_acap wraps check and packing in a function `package <binary> <folder with manifest.json>` and
  calls it twice, with a stage folder per binary (video_acap/scripts/build.sh:22-45).
- microapp shows `acap-build`'s output; the other two send it to `/dev/null`
  (microapp/scripts/build.sh:52).
- The `.eap` name comes from `acap-build`: `<friendlyName>_<version>_<arch>.eap` with `_` for spaces
  and dots (see manifest.md).
- `rm -f /src/build/*.eap` clears only the container's folder. `docker cp` then adds to the host's
  `build/`, so old versions pile up there (video_acap/build holds 0.5.0, 0.6.0 and 0.7.0;
  microapp/build holds eight versions). A deploy script that takes "the newest `.eap`" depends on
  file times.

## 5. The page inside the binary

The built page is not in the package's `html/` folder. `build.rs` embeds it in the binary
(video_acap/build.rs:38-61, interstream/crates/acap/build.rs, microapp/crates/host/build.rs:7-25):

- Only when the feature is on: `if std::env::var_os("CARGO_FEATURE_EMBED").is_some()`. Without it the
  table is empty and the Vite dev server serves the page (video_acap/build.rs:1-3).
- It asserts `dist/index.html` exists, walks `ui/dist`, sorts the files, and writes each one
  gzip-compressed to `OUT_DIR/<folder>/<i>.gz` with `flate2::Compression::best()`.
- It writes `OUT_DIR/ui.rs` holding `pub static UI: &[(&str, &[u8])]` (video_acap: `BENCH` and
  `PLAYER`; microapp: `FILES`) with one `(name, include_bytes!(path))` per file. Names use `/` also
  on Windows: `.replace('\\', "/")` (video_acap/build.rs:54).
- The app includes the table with `include!(concat!(env!("OUT_DIR"), "/ui.rs"));`
  (video_acap/src/assets.rs:5).
- Served with `Content-Encoding: gzip` always; "every browser takes that"
  (microapp/crates/host/src/main.rs:377-380, video_acap/src/assets.rs:22-23). Reason for
  compressing at build time: "a third of the size in the binary, in memory and on the wire"
  (microapp/crates/host/build.rs:13-14).
- Caching: `Cache-Control: no-store` by default, "after an update of the app the browser must not
  show the old page"; files under `assets/` have a content hash in the name and get
  `public, max-age=31536000, immutable` (video_acap/src/http.rs:179-188, microapp/CLAUDE.md:151-152).
- `cargo:rerun-if-changed` names the `dist` folder (video_acap/build.rs:57).

Vite settings that make this work: `base: './'` (the page lives under `/local/<app>/ui/` and must
use relative addresses) and `build: { target: 'es2022', chunkSizeWarningLimit: 2000 }`
(video_acap/ui/vite.config.js:8).

NAVE does the same with Go: `build.ps1` empties `backend/ui` except `.gitkeep`, copies `dist/*`
into it, and `//go:embed all:ui` puts it into the binary (cameravms/build.ps1:17-19,
cameravms/backend/ui.go:9-13). "a plain `go build` embeds only the placeholder, and the UI then
answers 404" (cameravms/backend/ui.go:9-10).

## 6. scripts/docker-build.sh (on the host)

(interstream/scripts/docker-build.sh:4-16):

```bash
set -euo pipefail
cd "$(dirname "$0")/.."
export MSYS_NO_PATHCONV=1
C=interstream-builder
if [ -z "$(docker ps -q -f name=^$C\$)" ]; then
  docker rm -f $C >/dev/null 2>&1 || true
  docker run -d --name $C -v interstream-target:/target -v interstream-registry:/opt/rust/cargo/registry interstream-build sleep infinity >/dev/null
fi
docker exec $C bash -c 'rm -rf /src && mkdir -p /src'
tar -c --exclude=./ui/node_modules --exclude=./target --exclude=./build --exclude=./results --exclude=./.git --exclude=./camera.env . | docker exec -i $C tar -x -C /src
docker exec $C bash scripts/build.sh "$@"
mkdir -p build
docker cp $C:/src/build/. build/
```

- **No folder is shared with Docker.** The header of each script and Dockerfile says so
  (interstream/scripts/docker-build.sh:2-3). Sources go in through a tar pipe, the result comes back
  with `docker cp`. The scripts give no further reason; microapp's CI uses a bind mount on Linux
  instead (section 9), so the choice belongs to the Windows setup.
- **Named volumes keep the caches**: `<name>-target` at `/target` (with `CARGO_TARGET_DIR=/target`)
  and `<name>-registry` at `/opt/rust/cargo/registry`. The container can be removed without losing
  them. Cargo's git checkouts (`/opt/rust/cargo/git`) have no volume.
- **The container lives on** (`sleep infinity`) and is reused when it runs; a stopped one of the
  same name is removed first.
- **`/src` is wiped every time**, so a file deleted on the host is gone in the build.
- **`MSYS_NO_PATHCONV=1`**: without it Git Bash rewrites arguments such as `/src` and `/target` into
  Windows paths before `docker` sees them.
- **tar excludes**: `node_modules`, `target`, `build`, `.git`, and `./camera.env`, so the credentials
  never enter the container. video_acap also excludes `./player-ui/node_modules`, `./clips`,
  `./results` (video_acap/scripts/docker-build.sh:13); microapp excludes `./node_modules` and
  `./ui/node_modules` (microapp/scripts/docker-build.sh:24). `ui/dist` is not excluded: the build
  needs it.
- Arguments pass through to `build.sh` (`"$@"`), which microapp uses for `engine`.

### Parallel builds: BUILDER (microapp)

(microapp/scripts/docker-build.sh:5-22.) `BUILDER=<name>` names the container. Each name has its own
container, source copy and target volume (`<name>-target`); the registry volume is shared. A new
builder's target volume is seeded from the default one, so its first build is quick:

```bash
docker run --rm -v microservices-target:/from:ro -v $TARGET:/to microservices-build bash -c 'cp -a /from/. /to/'
```

Used with separate working copies of the project made by `scripts/agent-copy.sh <name>`, which tars
the tree to a sibling folder without `target`, `node_modules`, `.git` and old packages
(microapp/scripts/agent-copy.sh:1-13). Note that this copy includes `camera.env`
(microapp/scripts/agent-copy.sh:4-5).

## 7. build.ps1 and Windows specifics

(video_acap/build.ps1:5-26.)

```powershell
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

# Asked this way because a failing native command with redirected errors stops Windows PowerShell 5.1.
if (-not (docker images -q overlaybench-build)) {
  docker build -t overlaybench-build .
  if ($LASTEXITCODE) { throw 'docker build failed' }
}
```

- The scripts are written for Windows PowerShell 5.1. A native command that fails while its error
  output is redirected stops a script with `$ErrorActionPreference = 'Stop'`, so the image is looked
  up with `docker images -q <name>` (empty output when missing) and not with a failing
  `docker image inspect` (video_acap/build.ps1:8-9).
- After every native command: `if ($LASTEXITCODE) { throw '...' }`. `Stop` does not catch a non-zero
  exit code by itself.
- The image is built once. A changed Dockerfile needs `docker build` by hand (or removing the image).
- Pages: `npm install --no-audit --no-fund` only when `node_modules` is missing, then
  `npm run build`, inside `Push-Location` / `finally { Pop-Location }` (video_acap/build.ps1:15-22).
- `bash scripts/docker-build.sh` needs Git Bash on the PATH (video_acap/build.ps1:24).
- microapp: `.\build.ps1 -Engine` builds only the script engine and the generated files into
  `build\gen`, which a host on the PC needs (microapp/build.ps1:6,16-20).
- Elsewhere the same steps by hand: `npm ci && npm run build` in each page folder,
  `docker build -t <name>-build .`, `bash scripts/docker-build.sh` (video_acap/README.md:179-185).

## 8. NAVE: Go with goxisbuilder

(cameravms/build.ps1:7-28.)

```powershell
param([ValidateSet('aarch64', 'armv7hf')][string]$Arch = 'aarch64', [string]$Sdk = '12.5.0')
npm run build                         # vue-tsc --noEmit && vite build, to dist/
# empty backend/ui except .gitkeep, then Copy-Item dist/* backend/ui -Recurse
goxisbuilder -dockerfile ./Dockerfile -appdir backend -sdk $Sdk -arch $Arch -upx=false `
  -ignore '.git .env node_modules src dist build public backend/localdata backend/dev.json'
```

- goxisbuilder is installed with `go install github.com/Cacsjep/goxisbuilder@latest`
  (cameravms/build.ps1:2-3); CI pins `@v1.3.1`, "the version the Dockerfile was copied from"
  (cameravms/.github/workflows/build.yaml:89-90).
- The Dockerfile is goxisbuilder's own plus the schema copy line; "If goxisbuilder is upgraded,
  re-sync the rest of this file from its Dockerfile." (cameravms/Dockerfile:1-7).
- The build happens during `docker build`: `FROM ${REPO}/${SDK}:${VERSION}-${ARCH}-ubuntu${UBUNTU_VERSION}`
  (the ARG default `VERSION=12.2.0` is replaced by `-sdk 12.5.0`), Go 1.25.3 downloaded,
  `CGO_ENABLED=1 GOOS=linux GOARCH=${GO_ARCH}`, `python generate_makefile.py`, the SDK environment
  sourced, `make build`, optional UPX (switched off with `-upx=false`), `acap-build . ${ACAP_FILES}`
  (cameravms/Dockerfile:9-14,20,35-40,78-87).
- The `.eap` is renamed with the SDK version: `${file%.eap}_sdk_${VERSION}.eap`
  (cameravms/Dockerfile:102-104), giving `NAVE_0_1_3_aarch64_sdk_12.5.0.eap`.
- `-ignore` keeps `.env` and `backend/dev.json` (both hold passwords) and `backend/localdata` out of
  the build context (cameravms/build.ps1:25-26, cameravms/CLAUDE.md:141).
- `go.mod` is at the repository root (`module nave`, `go 1.22`), because the Dockerfile copies
  `go.mod go.sum` from the context root (cameravms/Dockerfile:73, cameravms/go.mod:1-3).
- No `npm install` in the script; `.npmrc` has `ignore-scripts=true` (cameravms/.npmrc:1).
- The build script removes old packages first: `Get-ChildItem build -Filter *.eap | Remove-Item`
  (cameravms/build.ps1:24). The Rust scripts do not.
- No readelf check here; a Go binary built with cgo is not checked for linked camera libraries.

## 9. CI in short

| Project | File | What it does |
| --- | --- | --- |
| video_acap | .github/workflows/build.yml | every push and pull request; Node 22; `npm ci && npm run build` in `ui` and `player-ui`; `docker build -t overlaybench-build .`; `bash scripts/docker-build.sh`; uploads `build/*.eap` (lines 3-25) |
| microapp | .github/workflows/build.yaml | pushes to master, `v*` tags, pull requests; Node 24.12.0; image built with buildx and the GitHub cache; then a bind mount instead of the tar copy: `docker run --rm -v "$PWD:/src" -v "$PWD/.ci/target:/target" -v "$PWD/.ci/registry:/opt/rust/cargo/registry" microservices-build bash scripts/build.sh`, followed by `sudo chown -R` of `build` and `.ci` because the container writes as root; a tag makes a release with `gh release create "$TAG" *.eap` (lines 5-86) |
| cameravms | .github/workflows/build.yaml | `check` job (`npm ci`, `npx vue-tsc --noEmit`, `go vet ./...`, `go test ./...`), then a matrix `aarch64` and `armv7hf` with goxisbuilder, files renamed `NAVE_<tag or sha7>_<arch>.eap`; a tag makes a release with notes cut from `CHANGELOG.md` (lines 15-122) |
| interstream | none | not under version control |

## 10. Deploy

`deploy.ps1` is the same script in all four projects apart from the app name and the name of the
credentials file (diff of video_acap/deploy.ps1 against interstream, microapp and cameravms). It is
four requests to the camera's application endpoints.

### 10.1 The requests

Base: `https://<camera>/axis-cgi/applications` (video_acap/deploy.ps1:19).

| Step | Request | Answer and meaning | Source |
| --- | --- | --- | --- |
| 1 | `GET <base>/config.cgi?action=set&name=AllowUnsigned&value=true` | "The app is not signed, so the camera must accept unsigned apps (AXIS OS 12 refuses them by default)." | video_acap/deploy.ps1:27-28 |
| 2 | `GET <base>/control.cgi?action=stop&package=<appName>` | an error "only means it was not running or not installed" | video_acap/deploy.ps1:29-30 |
| 3 | `POST <base>/upload.cgi` with the form field `packfil=@build/<file>.eap`, timeout 600 s | must start with `OK`, otherwise the script throws "The camera refused the package" | video_acap/deploy.ps1:33-35 |
| 4 | `GET <base>/control.cgi?action=start&package=<appName>` | `Error: 6` "means already running, which is fine" | video_acap/deploy.ps1:36-37 |

Then it prints `https://<camera>/local/<appName>/ui/` and the log address (lines 39-40).

The curl call (video_acap/deploy.ps1:21-25):

```powershell
function Invoke-Camera([string]$what, [string[]]$curlArgs, [int]$seconds = 60) {
  $out = curl.exe -sS -k -m $seconds --anyauth -u $auth @curlArgs
  if ($LASTEXITCODE) { throw "$what failed: curl exit $LASTEXITCODE" }
  "$out".Trim()
}
```

- `curl.exe`, not `curl`: in Windows PowerShell 5.1 `curl` is an alias of `Invoke-WebRequest`.
- `-k` accepts the camera's self-signed certificate. `--anyauth` lets curl find out whether the
  camera wants digest or basic. `-m` is the total timeout: 60 s by default, 600 s for the upload.
- The form field is named `packfil` (without an e).

### 10.2 Rules the script encodes

- **Wait for the upload.** "Installing can take minutes while the camera is busy; cutting it short
  leaves no app at all." (video_acap/deploy.ps1:32). NAVE's notes: "An interrupted upload removes the
  app. Installing takes over 2 minutes when the camera is busy; `deploy.ps1` waits 10."
  (cameravms/CLAUDE.md:172-173, also microapp/CLAUDE.md:144). Never put a shorter timeout around the
  script.
- **Few calls on purpose.** "AXIS OS blocks a client for minutes after about 5 requests to the same
  URL in 30 seconds (System.PreventDoSAttack), and every page then answers \"Forbidden\"."
  (cameravms/deploy.ps1:6-7). Running the deploy script several times in a row repeats the same
  addresses. No status poll, no wait loop.
- **Stop before upload, start after.** The order is always allow, stop, upload, start.
- **`curl -F` wants a relative path on Windows** (cameravms/CLAUDE.md:174). Hence
  `Set-Location $PSScriptRoot` and `packfil=@build/<name>` (video_acap/deploy.ps1:11,33).
- **Unsigned packages.** A build of one's own is not signed. Besides the endpoint in step 1 the
  camera's Apps page has the switch "Allow unsigned apps" (video_acap/README.md:41-42).
  microapp's releases "carry a signed package as well" (microapp/README.md:49-50); how it is signed
  is not in these sources.
- **Which package.** video_acap and interstream take the newest file matching the friendly-name
  prefix (`Video_Overlay_*.eap`); microapp and NAVE take the newest `*.eap` in `build`
  (video_acap/deploy.ps1:15-16, cameravms/deploy.ps1:13). Old packages stay in `build/` in the Rust
  projects, so "newest" is by file time.
- **After a deploy reload the page explicitly**: "Hash-only navigation does not reload a page"
  (cameravms/CLAUDE.md:178).

### 10.3 Credentials files

Never committed, never copied into a container, never opened for this document. Key names as the
scripts read them:

| Projects | File | Keys | Line format | Source |
| --- | --- | --- | --- | --- |
| video_acap, interstream, microapp | `camera.env` | `ip`, `username`, `password` (case ignored) | `key: value` or `key=value`, regex `^\s*([A-Za-z_]+)\s*[:=]\s*(.*)$` | video_acap/deploy.ps1:12-14 |
| cameravms | `.env` | `CAMERA`, `CAMERA_USER`, `CAMERA_PASS` | `KEY=value`, regex `^\s*([A-Z_]+)\s*=\s*(.*)$` | cameravms/deploy.ps1:10-12 |

The account must be an administrator (the application endpoints and `/axis-cgi/admin/` need it;
"its admin account", video_acap/deploy.ps1:2).

### 10.4 The system log

The app's log lines are read at:

```
https://<camera>/axis-cgi/admin/systemlog.cgi?appname=<appName>
```

(video_acap/deploy.ps1:40, microapp/CLAUDE.md:130-131, cameravms/CLAUDE.md:145-146.)

- The apps write with `eprintln!` (Rust) or `log.Printf` (Go) and nothing else; there is no syslog
  call. That these lines show up under `appname=` is how the projects use it
  (microapp/crates/host/src/main.rs:77,84, cameravms/backend/main.go:36).
- No script fetches the log; `deploy.ps1` only prints the address. Open it in a browser that is
  logged in to the camera, or fetch it once with the same curl flags as above.
- It is one address: fetching it repeatedly runs into the request blocking. Add a changing query
  (for example `&n=<time>`) when reading it more than a few times; that this works for this
  endpoint is not verified, the changing query is verified for app routes and `param.cgi` style
  calls only (see platform.md).

### 10.5 One camera, several builders

`scripts/camera-lock.sh` (microapp/scripts/camera-lock.sh:1-47): a lock made with `mkdir`, so taking
it is atomic.

```
bash scripts/camera-lock.sh acquire <who>    waits up to 30 minutes (360 tries, 5 s apart)
bash scripts/camera-lock.sh release <who>    only the holder can
bash scripts/camera-lock.sh status
```

- "Hold it only for install + test (a few minutes), and always release it, also after a failure."
- A lock older than 20 minutes counts as forgotten and is replaced. It is moved aside first, "of two
  waiters only one move succeeds, so nobody removes a fresh lock" (line 21-22).
- The lock path is hard-coded to the main project folder (line 8), so all working copies share it.
- Take it before `deploy.ps1` when others may be testing (microapp/CLAUDE.md:119-121).

## 11. Working on the page without redeploying

`npm run dev` in a page folder serves the page from the PC with hot reload and sends the API and the
video socket to the app that is installed on the camera (video_acap/ui/vite.config.js:4-26):

```js
const origin = 'https://' + env.ip
const camera = { target: origin, changeOrigin: true, secure: false, auth: env.username + ':' + env.password, headers: { Origin: origin } }
proxy: {
  '/api': { ...camera, rewrite: (path) => '/local/overlaybench' + path },
  '/axis-cgi': camera,
  '/rtsp-over-websocket': { ...camera, ws: true },
}
```

- `secure: false`: the camera's certificate is self-signed (microapp/ui/vite.config.js:23).
- `headers: { Origin: origin }`: "The app only accepts state-changing requests from a page of the
  camera itself." (microapp/ui/vite.config.js:25-26). Without it every POST, PUT and DELETE is
  refused by the app's origin check (see platform.md).
- `rewrite` adds the mount `/local/<appName>`.
- The config reads `../camera.env` itself with the same regex as the deploy script.
- Dev ports are unique per page: 5173 NAVE, 5174 microapp, 5175 overlaybench, 5176 videooverlay,
  5177 interstream (cameravms/vite.config.ts:14, microapp/ui/vite.config.js:35,
  video_acap/ui/vite.config.js:19, video_acap/player-ui/vite.config.js:19,
  interstream/ui/vite.config.js:19).
- microapp has two modes: `npm run dev` talks to a host on the PC (`http://127.0.0.1:2719`, started
  with `cargo run --release -p host -- --dev`, needs `build\gen`), `npm run dev:camera`
  (`vite --mode camera`) talks to the camera (microapp/ui/vite.config.js:6-12,
  microapp/ui/package.json:7-8, microapp/CLAUDE.md:125-127).
- Known side effect: "the Vite proxy keeps a run's stream open after the browser is gone, so a
  script left running there is not stopped by the host" (microapp/CLAUDE.md:212-213).
- NAVE: `npm run dev` shows fake data; a real backend on the PC is `cd backend; go run . -dev -data
  dev.json` plus `VITE_BACKEND=http://localhost:2718` in `.env.local` (cameravms/CLAUDE.md:140-141).

## 12. Checklist for a new app

1. Dockerfile: SDK image, `gcc libc6-dev`, rustup with the aarch64 target, the `acap-cc` wrapper and
   `CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER`. Copy the schema file when the SDK is older than
   12.11.
2. `Cargo.toml`: the release profile above, feature `embed`, `libloading`, `flate2` as a build
   dependency.
3. `build.rs`: gzip table of `ui/dist` behind `CARGO_FEATURE_EMBED`.
4. `scripts/build.sh`: check `ui/dist/index.html`, cargo build, readelf check, stage `app/` plus the
   binary named like `appName`, `acap-build --build no-build .`.
5. `scripts/docker-build.sh`: `MSYS_NO_PATHCONV=1`, named volumes, tar in without `camera.env`,
   `docker cp` out.
6. `build.ps1`: image once, page with npm, then the bash script; check `$LASTEXITCODE` after each
   native command.
7. `deploy.ps1`: allow unsigned, stop, upload with 600 s, check `OK`, start. Run it once and let it
   finish.
8. Read the log at `systemlog.cgi?appname=<appName>`.

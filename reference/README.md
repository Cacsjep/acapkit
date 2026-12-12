# Reference: building apps for Axis network cameras (ACAP native apps)

This folder records what four projects by the same author established about AXIS OS, the camera's
web server, the SDK libraries, the build and the browser side. It is written for AI agents, so that
none of it has to be found out again. It is a record of what these projects did and measured, not a
copy of the vendor's documentation.

## The four source projects

| Short name | Folder | What it is |
| --- | --- | --- |
| microapp | `G:\microapp` | Rust host that runs scripts in WebAssembly ("Micro Services"); the widest set of bindings |
| video_acap | `G:\video_acap` | Rust; two apps, Video Overlay (clip player) and Overlay Bench (benchmark) |
| interstream | `G:\interstream` | Rust; Interactive Stream (cursor and buttons drawn into the video) |
| cameravms | `G:\cameravms` | Go and Vue; NAVE, a small video management system that runs on a camera |

## Files

| File | Holds |
| --- | --- |
| [platform.md](platform.md) | AXIS OS and the camera's web server: content security policy, reverse proxy, user levels, request blocking, local addresses, origin checks |
| [manifest.md](manifest.md) | Every `manifest.json` field the projects use, with examples and mistakes to avoid |
| [build.md](build.md) | Cross-compiling in the SDK image, the linker wrapper, the link check, packaging, deploying, reading the log |
| [native-libraries.md](native-libraries.md) | Opening the camera's libraries at run time: file names, symbols, signatures, struct layouts, threading, memory ownership |
| [events.md](events.md) | axevent declare, send and subscribe; listing events with GetEventInstances; how NAVE uses conditions; virtual inputs; common topics |
| [video.md](video.md) | Live video in a browser, NAVE's player and relay, VDO capture inside the app, view areas, measured delay and load |
| [overlay.md](overlay.md) | axoverlay, cairo, the GPU path, redraw models, measured costs and limits, the camera's own overlay API |
| [vapix-inside-app.md](vapix-inside-app.md) | Calling the camera's API from an app: the service account from D-Bus, the local address, and a catalogue of endpoints with requests |
| [datahub.md](datahub.md) | The Device Data Hub: what an app needs, topic names and definitions, the topics of the device with their data, writing, reading, every error, all measured on a camera |
| [license.md](license.md) | License keys of the app's vendor, checked on the device: the format, what is checked, licensing off for development, making keys |
| [larod.md](larod.md) | Larod: running a model on the deep learning processor, the device names of each chip, what a model must bring, why a run may wait |
| [versions.md](versions.md) | Read from Axis's documentation and examples, not measured: what each AXIS OS from 11.11 to 13 has, the rules of AXIS OS 13 (signing, Developer Mode, vendorId), which chip has which library, what the manifest schema allows, and the APIs the kit has no crate for |
| [compatibility.md](compatibility.md) | Per crate and component: the library on the device, the manifest entry and the call that writes it, the lowest AXIS OS, what was tried |
| [storage-and-params.md](storage-and-params.md) | `localdata`, safe writes, axparameter, SD card and network share, limits |
| [http-api-conventions.md](http-api-conventions.md) | The conventions the apps share for their own API: routes, error shape, server-sent events, upload in pieces |
| [ui-patterns.md](ui-patterns.md) | The design in short (tokens, notches) and UI lessons: testing with real mouse events, fake data, tooltips, confirm |
| [pitfalls.md](pitfalls.md) | A flat checklist of everything that cost time: symptom, cause, fix, source |

## How to use it

1. Before starting work on a camera app, read `pitfalls.md` once. It is the shortest way to avoid
   the known traps.
2. For a task, open the topic file. Each file stands alone and can be read without the others.
3. A fact is followed by its source in parentheses, as a path with a line number inside one of the
   four projects, for example `(microapp/crates/host/src/packages/event.rs:578)`. Line numbers are
   those of December 2026 and move when the source changes: search for the quoted name if a line
   no longer matches.
4. "not verified" marks a statement that a comment or document makes but that no code or
   measurement in the projects confirms. Treat it as a hint and test it.
5. Where projects disagree, both positions are written down with their sources. The reference does
   not pick a winner unless a measurement does.
6. Several files end with open questions for a real camera. Answer one, then write the answer and how
   it was measured into the file.

## What the reference never contains

Camera addresses, serial numbers, user names and passwords. Examples use placeholders such as
`<camera>`, `<user>` and `<app>`. The only addresses written out are the loopback ones that are
platform facts: `127.0.0.1` (the app's own server) and `127.0.0.12` (the camera's API as seen by
an app).

## Disagreements and unexplained observations worth knowing first

- **Request blocking (PreventDoSAttack).** Most sources say about 5 requests to the same URL in
  30 seconds block a client for minutes, the whole URL counts, and a changing query avoids it.
  One comment in NAVE's backend says the query is not counted. See `platform.md` and `pitfalls.md`.
- **Inline scripts.** The camera's policy forbids inline scripts in the apps' pages, yet every
  `html/redirect.html` holds an inline script and works. Not explained by any source. See
  `platform.md` and `manifest.md`.
- **`axo_match_camera`.** interstream's spec quotes the header as "does not work, do not use";
  video_acap's binding says it is missing from the 12.11 header but present in the library;
  microapp uses it as its only way to match streams. See `overlay.md` and `native-libraries.md`.
- **SDK versions.** video_acap and interstream build with SDK 12.11.0 and need AXIS OS 12.11;
  microapp and NAVE build with 12.5.0 and need 12.0. See `build.md` and `manifest.md`.
- **Stateful events.** microapp decides from `aev:isProperty`; NAVE ignores that attribute and
  looks for a boolean data item. See `events.md`.
- **Origin check.** video_acap and interstream let a request without an `Origin` header pass;
  microapp refuses it. See `platform.md`.

# Overlays: pixels in the camera's video

How the four projects put their own pixels into the video (axoverlay2, cairo, the GPU), what it
costs, and the camera's own overlay API (texts, pictures, privacy masks) as a second, different way.

Sources: `video_acap` (GPU video player and benchmark), `interstream` (cursor and buttons, CPU),
`microapp` (shape lists for scripts, and `std/overlays` for the camera's own overlays). NAVE
(`cameravms`) draws no overlays. Symbol tables with full signatures are in `native-libraries.md`;
the manifest keys are in `manifest.md`.

Every measured number here comes from one device: AXIS P3265-V, ARTPEC-8, 4 x Cortex-A53,
AXIS OS 12.11 (video_acap/docs/poc-results.md:3, :56; interstream/docs/poc-results.md:3). Nothing
is known about other chips (video_acap/README.md:157).

## 0. What the kit has for this, and what was measured with it

`acapkit-axo` holds the binding of section 2 to 8 (CPU buffers only) and `Layers`: a layer has a
place and a size as fractions of the picture and a closure that draws it with `acapkit-cairo`; one
thread asks `acapkit-vdo` for the streams twice a second and keeps one overlay per layer and
stream, by stream id, sized for that stream. `App::overlay()` makes the build write
`resources.overlay.enabled` into the manifest.

Measured with the example app on the dev camera (AXIS P3265-V, AXIS OS 12.11, December 2026):

- With a 1920x1080 stream of another client and the page's own 1280x720 stream running, the two
  layers gave four overlays, and `error` stayed empty.
- The picture the browser decoded showed the layers: the middle of the picture was grey
  (116 116 116), with the mark shown it was 255 40 255 (drawn as #ff00ff, then through H.264), a
  little below the mark still grey, and grey again 1.5 s after the mark was hidden. The badge's
  dark fill was there at its left end (45 45 45).
- A layer was in the picture within two seconds of being shown; the exact delay was not measured.
- cairo's text writes "Fontconfig error: No writable cache directories" into the app's log, once
  per first use. The text is drawn all the same. Not looked into further.

## 1. Two different things called "overlay"

| | axoverlay2 (library) | The camera's overlay API (VAPIX) |
| --- | --- | --- |
| Who draws | The app, pixel by pixel | The camera, from a text or a stored picture |
| Lifetime | Gone when removed or when the app's process ends (microapp/crates/host/src/packages/overlay.rs:7-8, :371-372) | Stays after the app ends and after a restart, until removed (microapp/stdlib/overlays.js:9-12) |
| Reached through | `libaxoverlay2.so.2`, opened at run time | HTTP on the device, see section 14 |
| Manifest | `"resources": { "overlay": { "enabled": true } }` (interstream/app/manifest.json:4, microapp/app/manifest.json:16, video_acap/app/manifest.json:11) | The VAPIX service account, see `vapix-inside-app.md` |

## 2. The model of axoverlay2

- No callbacks and no main loop. The client creates an overlay (properties plus which streams it
  matches), asks for a buffer, draws into it and submits it. The device keeps showing the submitted
  buffer until the next one, until the overlay is removed, or until the client's connection ends
  (microapp/crates/host/src/packages/overlay.rs:5-8; interstream/SPEC.md:70).
- A buffer is device memory that is also reachable as a dma-buf, which is how the GPU renders into
  it (video_acap/src/axo.rs:3-4).
- **One pixel of the buffer is one pixel of each matching stream** (video_acap/src/axo.rs:5). A
  stream of lower resolution therefore shows the same overlay larger in relation to the picture:
  "480 pixels are a quarter of the width at 1920 x 1080 and three quarters at 640 x 360"
  (microapp/wit/deps/overlay/overlay.wit:19-22; seen on a P3265-V, overlay.rs:9-10). An overlay is
  cut off on a smaller stream, which is why microapp's live view asks for the default resolution
  (microapp/CLAUDE.md:157-159).
- Binding sources: `axoverlay2.h` of ACAP Native SDK 12.11.0 (video_acap/src/axo.rs:1,
  interstream/crates/acap/src/axo.rs:2) and of 12.5.0 (microapp overlay.rs:2-3).

### Start and stop

```rust
// axo_start(NULL, &err) once per process; kept started for the life of the process
(axo.0.axo_start)(std::ptr::null_mut(), &mut err)      // interstream/crates/acap/src/axo.rs:121
(self.0.axo_stop)(std::ptr::null_mut())                // interstream/crates/acap/src/axo.rs:227
```

- `axo_start` returns `bool`; on false the `axo_err` is read (`axo_err_get_code`,
  `axo_err_get_message`) and freed with `axo_err_clear(&mut err)` (interstream axo.rs:129-138). A
  null error after a failure is possible, the bindings then say "The library gave no reason"
  (axo.rs:130-131).
- `axo_stop` "Ends the library: every overlay of this process leaves the picture" (interstream
  axo.rs:225-228). Only interstream calls it. video_acap's binding does not have the symbol
  (diff of the two `axo.rs` files); microapp relies on "the device removes what is left of a client
  when its process ends" (microapp overlay.rs:371-372).
- Thread rule as the projects state it: "The library holds no thread-bound state that we know of;
  one render thread uses it at a time" (interstream axo.rs:111-113). interstream has exactly one
  thread that calls axoverlay (interstream/crates/acap/src/render.rs:1); microapp serialises every
  call through one mutex (microapp overlay.rs:310-311, :382-383). Calls from several threads at once
  were not tested by any project: not verified.

### Error codes

| Code | Name in the bindings | Meaning as used |
| --- | --- | --- |
| 0 | | internal (microapp/wit/deps/overlay/overlay.wit:7) |
| 1 | | invalid argument (overlay.wit:7) |
| 2 | | unsupported (overlay.wit:7) |
| 3 | `ERR_WAIT` | no free buffer right now, try again shortly (interstream axo.rs:15, :240; microapp overlay.rs:513) |
| 4 | `ERR_NO_STREAM` | the stream is gone; "A stream that is gone takes its overlays with it" (interstream axo.rs:16; interstream/SPEC.md:71) |
| 5 | `ERR_NOT_AVAILABLE` | declared only in interstream (axo.rs:17; SPEC.md:299). No code path tests for it: meaning not verified |

`ERR_WAIT` and `ERR_NO_STREAM` are answers "in normal operation", not failures
(interstream/SPEC.md:71). The refusal of one overlay too many arrives as an error whose **message**
contains `TooManyOverlays` or `Too many overlays`; interstream matches on the text, not the code
(interstream render.rs:457).

## 3. Formats

- All three projects use ARGB32 only: `AXO_FORMAT_ARGB32 = 1` (interstream axo.rs:18, microapp
  overlay.rs:232).
- Palette formats (1 and 4 bit) exist in the header, but "the platform may support only a single
  global palette that is shared between all applications"; not used anywhere
  (interstream/SPEC.md:74).
- Two ways to set the format, and the projects differ:

| | Call | Who |
| --- | --- | --- |
| Plain format | `axo_props_set_format(props, AXO_FORMAT_ARGB32)` | microapp (overlay.rs:483), bound against SDK 12.5.0 |
| Detailed format | `axo_suggest_detailed_format(AXO_FORMAT_ARGB32, flags, &err)` then `axo_props_set_detailed_format(props, detailed)` | video_acap and interstream (interstream axo.rs:167, :180), bound against SDK 12.11.0 |

- The detailed format tells how the device stores the pixels: a DRM fourcc
  (`axo_detailed_format_get_drm_fourcc`) and a modifier (`axo_detailed_format_get_drm_modifier(d, 0)`)
  (interstream axo.rs:152, :171). `Format::fourcc_text()` prints the fourcc as four letters, "for
  example AR24" (axo.rs:86-89). The detailed format must be freed with `axo_detailed_format_free`
  after the overlay is created (axo.rs:201).
- Flags for `axo_suggest_detailed_format` (interstream axo.rs:19-21):

```rust
pub const FLAGS_NONE: c_int = 0;            // CPU drawing
pub const FLAGS_COMPRESSED: c_int = 1 << 1;
pub const FLAGS_GPU: c_int = 1 << 2;
```

  The benchmark asks for `FLAGS_GPU`, optionally `| FLAGS_COMPRESSED` (video_acap/src/bin/overlaybench/bench.rs:320),
  and its capability report lists the format for `FLAGS_NONE`, `FLAGS_GPU` and
  `FLAGS_GPU | FLAGS_COMPRESSED` (video_acap/src/bin/overlaybench/caps.rs:32-38). The player uses
  `FLAGS_GPU` (video_acap/src/bin/videooverlay/player.rs:353), interstream `FLAGS_NONE`
  (render.rs:474). Which fourcc and modifier a P3265-V answers for each flag is not written down in
  the docs: not verified.
- Alpha: cairo writes premultiplied alpha, and that "looks right on half transparent buttons,
  without bright rims". Whether the device expects premultiplied or straight alpha was "not tested
  on its own" (interstream/docs/poc-results.md:27). The benchmark's CPU painter and the GPU shaders
  write straight colour with a separate alpha (bench.rs:513; player.rs:227), which nobody compared
  against premultiplied. Open question.
- Pixel word layout for CPU drawing: `alpha << 24 | r << 16 | g << 8 | b` as a native `u32`
  (bench.rs:513; interstream/crates/acap/src/sprites.rs:78).

## 4. Properties of an overlay

The complete create sequence of interstream (interstream axo.rs:164-207), the superset of the others:

```rust
let detailed = axo_suggest_detailed_format(FORMAT_ARGB32, flags, &mut err);
axo_detailed_format_get_aligned_size(detailed, width, height, &mut full_width, &mut full_height);
if gpu { full_width = (full_width + 15) & !15; full_height = (full_height + 15) & !15; }
let props = axo_props_new();
axo_props_set_detailed_format(props, detailed);
axo_props_set_size(props, full_width, full_height);
axo_props_set_position_reference(props, c"channel".as_ptr());
axo_props_set_anchor_point(props, anchor.0, anchor.1);
if z != 0 { axo_props_set_z_priority(props, z); }
axo_props_set_position(props, x * 2.0 - 1.0, y * 2.0 - 1.0);
axo_props_set_nbr_of_buffers(props, buffers);
if gpu { axo_props_set_manual_dma_sync(props, true); }
let matching = axo_match_new();
axo_match_stream_id(matching, id as c_int);        // or axo_match_camera(matching, c"1".as_ptr())
let id = axo_create_overlay(props, matching, &mut err);   // id < 0: failed
axo_props_free(props); axo_match_free(matching); axo_detailed_format_free(detailed);
```

- **Size and alignment.** Ask the detailed format for the aligned size and create the overlay with
  that size; the buffers then have "the padding the device and the GPU want" (interstream
  axo.rs:97-99, :173). For GPU drawing round up further to a multiple of 16 in both directions:
  "The GPU driver may want more than the overlay system: 16 x 16 is taken to be enough (Axis
  example)" (video_acap/src/axo.rs:168-170). microapp passes the asked size unchanged and reads the
  real size back from the buffer: "The buffer can be larger than the overlay that was asked for
  (alignment of the hardware)" (microapp overlay.rs:484, :558-559).
- The apps additionally keep sizes even and at least 2 pixels:
  `(((fraction.clamp(0.0, 1.0) * of as f64).round() as u32) & !1).clamp(2.min(of), of)`
  (video_acap player.rs:351; interstream/crates/core/src/layout.rs:8).
- **Position reference** `"channel"`: -1 is the left or top edge of the picture, +1 the right or
  bottom edge (interstream axo.rs:182-183). It can only be set at creation; the library refuses
  later with "reference can be set only when overlay is created" (microapp overlay.rs:402-403).
- **Position**: all projects keep positions as fractions 0 to 1 of the picture from its top left
  corner and convert with `x * 2.0 - 1.0, y * 2.0 - 1.0` (interstream axo.rs:188; microapp
  overlay.rs:411).
- **Anchor point**: a point inside the overlay in fractions of its own size; (0, 0) is its top left
  corner, and the position is where the anchor goes (interstream axo.rs:159-160). video_acap and
  microapp always use (0, 0) (video_acap/src/axo.rs:176-178; microapp overlay.rs:407-409).
  interstream uses the anchor as the cursor's hot spot, so the overlay position is the cursor
  position "no offset arithmetic" (interstream/SPEC.md:69; sprites.rs:92-97).
- **z priority**: higher is in front, default 0 (interstream/SPEC.md:68). interstream: buttons 0,
  cursor 100 (render.rs:38-39); measured: "The cursor (100) is in front of the buttons (0). Against
  the camera's own text overlay: not tested" (interstream/docs/poc-results.md:28).
- **Number of buffers**: "For animation double or triple buffering must be used to prevent
  flickering" (header, quoted in interstream/SPEC.md:70). interstream uses 2 (render.rs:474, :483),
  the player 3 (player.rs:353), the benchmark takes it from the request (bench.rs:306, :321).
  microapp does not set it (overlay.rs:482-485).
- **Manual dma sync** `axo_props_set_manual_dma_sync(props, true)` for buffers that only the GPU
  draws, "so the CPU cache is not synchronized" (interstream axo.rs:162, :190-192).
- **Hanging over the edge is allowed.** "The cursor in the bottom right corner is cut off at the
  edge, no error" (interstream/docs/poc-results.md:26).
- `axo_props_set_timesynced` (non blocking buffers) needs the group `overlay-restricted`; not used
  (interstream/SPEC.md:73).

## 5. Which streams: per stream id, or match-camera

The projects disagree. Both positions:

| Position | Source |
| --- | --- |
| `axo_match_camera` "is in the restricted header with 'does not work, do not use'". Match by number with `axo_match_stream_id` instead | interstream/SPEC.md:72 |
| "Not in the 12.11 header, but in the library: matches every stream of a video channel, also streams that start later. Used by the benchmark app only; the player matches streams by number." | video_acap/src/axo.rs:42-44 |
| Used as the only way: `axo_match_camera(matching, c"1")`, "Every stream of the first video channel shows the overlay, also streams that start later" | microapp/crates/host/src/packages/overlay.rs:486-488 (bound against SDK 12.5.0) |
| Used with `None` as stream: one overlay for all streams of channel 1 | video_acap/src/bin/overlaybench/bench.rs:306, :321 |

So on the measured device (AXIS OS 12.11) match-camera works in practice for microapp and the
benchmark, while the SDK header warns against it. acapkit's decision is one overlay per stream by
stream id (G:\acapkit\SPEC.md, section 6, decision 6).

Consequences of each:

- **match-camera**: one overlay, one pixel size for all streams. It appears on streams that start
  later without any work by the app. On a small stream the overlay is relatively larger and can be
  cut off (section 2). microapp's `std/draw` therefore asks the user for the stream size and builds
  a "canvas" of that size (microapp/stdlib/draw.js:20-23, :93-95).
- **per stream id**: the app keeps geometry as fractions and makes an overlay per open stream,
  sized for it, so "the clip covers the same part of the picture in all of them"
  (video_acap player.rs:4-7; interstream/SPEC.md:59). The app must follow the stream list itself
  (section 6). In a stream of another shape than the camera's (4:3 from a 16:9 camera) the content
  covers the same fractions, so its shape follows the stream's (video_acap/README.md:162-163).
  Rotated streams are untested (interstream/SPEC.md:516-517).

## 6. Following the streams (per stream overlays)

Stream ids come from VDO (`vdo_stream_get_all`, see `video.md` and `native-libraries.md`). The
pattern is the same in the player and in interstream:

- Asking VDO for the streams "takes too long for the time between two pictures", so a thread named
  "streams" asks every 500 ms (`park_timeout`, woken early on stop) and keeps the last list plus a
  count of failures in a row (video_acap player.rs:242-285; interstream render.rs:187-227).
- Only streams of video channel 1 are taken: "channel 0 are streams the camera makes for itself"
  (player.rs:254-255).
- One failed answer changes nothing. After `SILENT_LIMIT = 10` failures in a row (5 seconds) the
  player gives up the clip with an error (player.rs:297-298, :439-441); interstream reports it in
  its status instead (render.rs:362).
- `follow()` each tick when the list changed: remove overlays whose stream is gone "or another
  stream under the same number (another size)", create overlays for new streams (player.rs:334-364;
  render.rs:422-450).
- A stream that refuses an overlay goes on a `refused` list and is asked again after
  `ASK_AGAIN = 3 s` (player.rs:299-300, :357-361; render.rs:30, :443-447).
- Removing an overlay of a stream that has closed fails with `ERR_NO_STREAM`; that is no failure
  (player.rs:321-326; render.rs:406-410).
- Any error on `get_buffer`, `submit` or `adjust` other than `ERR_WAIT` means the stream is lost:
  remove its overlays, put the stream on the refused list, make them again later
  (player.rs:492-493, :531-540; render.rs:598-604, :633-640).

## 7. The buffer cycle

```rust
let ptr = axo_get_buffer(id, NULL, &mut err);        // null: read err (ERR_WAIT, ERR_NO_STREAM, ...)
let buffer_id = axo_buffer_get_id(ptr);              // c_ulong, stable per buffer of the overlay
// CPU: axo_buffer_get_data(ptr, &mut err) -> *mut c_char, axo_buffer_get_byte_size, _get_width, _get_height
// GPU: axo_buffer_get_dma_buf_fd(ptr) -> c_int (negative: none)
axo_submit_buffer(ptr, NULL, &mut err);              // bool
```
(interstream axo.rs:241-277)

Rules that cost time:

- **A buffer that was handed out is always submitted, there is no other way to give it back**
  (interstream axo.rs:252; microapp overlay.rs:551-552). Submit also when drawing failed, then
  report the drawing error (render.rs:651-655; bench.rs:420-425; overlay.rs:577-582).
- `axo_get_buffer` "Blocks until the device has one, or gives ERR_WAIT" (interstream axo.rs:240).
  Measured: "A picture into an overlay (get, copy, submit) takes about 1 ms, longest 5 to 10 ms. No
  wait on one stream; 4 waits in 40 s with 16 buttons on 8 streams"
  (interstream/docs/poc-results.md:30).
- On `ERR_WAIT`: interstream leaves the change marked as wanted and tries at the next tick
  (render.rs:593-597, :648); the player counts the picture as not drawn for that stream ("a stream
  slower than the clip", player.rs:490-491); microapp retries every 50 ms for up to 2 s and checks
  for Stop (overlay.rs:34-36, :500-521).
- **Row layout for CPU drawing**: the stride is the buffer's width x 4, where width is
  `axo_buffer_get_width` (the padded width), not the width that was asked for (bench.rs:524;
  render.rs:670; overlay.rs:563). Check `width * 4 * height <= byte_size` before writing
  (render.rs:664; bench.rs:525).
- **Zero the padding.** Rows and columns beyond the picture must be written transparent, since a
  buffer comes back with old content: interstream and the benchmark fill them with 0
  (render.rs:668-677; bench.rs:540-547); microapp zeroes the whole buffer first
  (`write_bytes(data, 0, size)`, overlay.rs:570). Each buffer of an overlay has "its own past"
  (interstream/SPEC.md:339-340), so a partial update must be done per buffer.
- "Overlay buffers are device memory: draw in ordinary memory first, then copy the rows"
  (microapp overlay.rs:569). cairo draws into its own image surface, never into the buffer.
- With the GPU, per buffer one render target is made the first time the buffer id is seen and kept
  in a map by buffer id (player.rs:238-239, :399-405).

## 8. Moving without drawing: `axo_adjust_overlay`

```rust
let props = axo_props_new();
axo_props_set_position(props, x * 2.0 - 1.0, y * 2.0 - 1.0);   // only the position
let ok = axo_adjust_overlay(id, props, &mut err);
axo_props_free(props);
```
(interstream axo.rs:211-223; microapp overlay.rs:523-537)

- Header: "after a successful adjustment, the overlay does not need to be re-drawn"
  (interstream/SPEC.md:67). Do not set the position reference again here (section 4).
- Measured cost: "0.9 to 1.0 ms a call on average, longest 9 ms on one stream. It moves the cursor
  without a redraw" (interstream/docs/poc-results.md:24).
- It can answer `ERR_WAIT` (handled as "try next tick") and `ERR_NO_STREAM` (render.rs:617-626).

## 9. Redraw models of the three apps

### interstream: draw only on change (CPU)

"One rule: the fastest pixel is the one that is not drawn" (interstream render.rs:3).

- Per chosen stream: one small overlay per button (or group of buttons) and one for the cursor
  (render.rs:3-6, :452-490). All `FLAGS_NONE`, 2 buffers, no manual dma sync.
- A button overlay gets a new picture only when a look in it changes (normal, hover, pressed, on).
  Each overlay remembers what is drawn (`drawn: Option<Vec<Key>>`) and is skipped when it matches
  (render.rs:166-167, :578-580).
- The cursor overlay is drawn once per look and then only moved with `axo_adjust_overlay`
  (render.rs:607-616). A hidden cursor is a transparent sprite submitted once; the overlay stays
  (interstream/SPEC.md:333-334; render.rs:559-562).
- Sprites (ARGB32 as `Vec<u32>`) are made once with cairo per (what, look, width, height) and cached;
  the cache is thrown away when the settings change (render.rs:246, :330-333, :510-529).
- All sprites of a stream are made when the stream appears, "drawing text takes cairo long enough to
  be seen as a late hover or press if it is done at the first use" (render.rs:531-551).
- Tick loop (render.rs:287-325): wait on a condvar until a report, a press, a settings change or a
  timer; idle wait 200 ms (`IDLE`), 33 ms when a buffer was refused; never tick more often than every
  33 ms (`TICK`), "no stream of the camera shows more than 30 pictures a second" (render.rs:25-28).
- Overlay limit handling: try 6 button overlays per stream, then 3, then 1 when the camera says
  "too many"; buttons that share an overlay are composed into one sprite and redrawn together
  (render.rs:35-37, :453-462, :492-508).
- Settings change: every overlay and every sprite is removed and made again (render.rs:330-338).

### video_acap player: a frame per video picture (GPU)

- Overlays exist only while a clip plays (player.rs:6-7). One overlay per stream, `FLAGS_GPU`,
  3 buffers, manual dma sync (player.rs:353).
- Pacing: `due = started + period * frame`; sleep until due; when behind by whole pictures the frame
  counter moves on with the time, "the clip does not skip ahead" (player.rs:467-476).
- Per picture: get a buffer of every stream first, upload the three planes once, draw into every
  buffer, call `glFinish` once, then submit all: "waiting per stream costs a multiple with several
  streams" (player.rs:484-529).
- Nobody watches (no streams): a looped clip waits in 100 ms steps and takes no CPU; a clip played
  once goes on in time so it ends when it should (player.rs:449-466).
- `MAX_FPS = 30.5`: "Fastest playback the drawing path holds (measured on ARTPEC-8: about 32 ms per
  full HD frame)" (player.rs:24-25). Clips above 1920 x 1088 or 30.5 pictures a second are refused
  (player.rs:99-107).

### video_acap benchmark: fixed rate, one overlay (CPU or GPU)

- One overlay for all streams (`None`, match-camera) (bench.rs:306, :321).
- 12 warm-up frames that are not counted: "the first frames create the buffers, the render targets
  and the textures" (bench.rs:355-375).
- Per frame it times get, draw, submit separately and counts frames over the frame time; `ERR_WAIT`
  and `ERR_NO_STREAM` on `get_buffer` are counted and the frame is skipped (bench.rs:408-446).
- Modes: `idle`, `e1-gpu`, `e1-cpu`, `e2-rgba`, `e2-yuv`, `e5-video`
  (video_acap/docs/poc-results.md:22-29; bench.rs:44-49).

### microapp: draw on `show` (CPU, shape list)

- A script builds a list of shapes per overlay (text, rect, line); `overlay.show(id)` draws the list
  with cairo into a fresh transparent surface and submits it (microapp overlay.rs:12-13, :202-207,
  :418-475; overlay.wit:91-99).
- Limits: 8 overlays per run, 500 shapes per overlay, 500 bytes per text, at most 1920 x 1080 pixels
  in total per overlay ("8 MB per buffer") (overlay.rs:26-33).
- Overlays belong to the run and are removed in `Drop` however the run ends (overlay.rs:85-108).
- Package error codes beside the library's: 101 unknown overlay, 102 bad argument, 103 limit,
  104 drawing failed, 100 package not available (overlay.rs:38-42, :117).

## 10. Drawing with cairo (CPU)

Opened at run time as `libcairo.so.2`; signatures from `cairo/cairo.h` of SDK 12.11.0 (interstream
sprites.rs:2) and 12.5.0 (microapp overlay.rs:2-3).

Constants used (sprites.rs:16-21; overlay.rs:233-237):

```rust
CAIRO_FORMAT_ARGB32 = 0; CAIRO_OPERATOR_SOURCE = 1; CAIRO_OPERATOR_OVER = 2;
CAIRO_FONT_SLANT_NORMAL = 0; CAIRO_FONT_WEIGHT_NORMAL = 0; WEIGHT_BOLD = 1; LINE_JOIN_ROUND = 1;
```

The common skeleton (sprites.rs:115-144; overlay.rs:418-475):

```rust
let surface = cairo_image_surface_create(FORMAT_ARGB32, width, height);
let cr = cairo_create(surface);
cairo_set_operator(cr, OPERATOR_SOURCE);          // clear to transparent
cairo_set_source_rgba(cr, 0.0, 0.0, 0.0, 0.0);
cairo_paint(cr);
cairo_set_operator(cr, OPERATOR_OVER);
// ... draw ...
let mut status = cairo_status(cr);
cairo_destroy(cr);
if status == 0 { status = cairo_surface_status(surface); }
cairo_surface_flush(surface);                     // before reading the pixels
let data = cairo_image_surface_get_data(surface);
let stride = cairo_image_surface_get_stride(surface);   // may be larger than width * 4
// copy row by row: data + y * stride, width * 4 bytes
cairo_surface_destroy(surface);
```

- Copy with cairo's stride on the source side and the buffer's `width * 4` on the target side, and
  `min` of the two as the length (overlay.rs:572-574).
- Colours go in as red, green, blue, alpha from 0 to 1 (`cairo_set_source_rgba`); the surface holds
  words with alpha in the highest byte, premultiplied (sprites.rs:78;
  interstream/docs/poc-results.md:27).
- Text is cairo's "toy" API: `cairo_select_font_face(cr, c"sans-serif", slant, weight)`,
  `cairo_set_font_size`, `cairo_show_text` (sprites.rs:179-195; overlay.rs:425-435).
  (interstream/SPEC.md:305 says the face "sans"; the code uses "sans-serif".) Which font file the
  camera resolves that to is not recorded: not verified.
- `cairo_move_to` wants the baseline. For a top-left text position add `font_extents.ascent`
  (overlay.rs:431-434). To centre a label: `x = (w - extents.width) / 2 - extents.x_bearing`,
  `y = (h + font.ascent - font.descent) / 2` (sprites.rs:194).
- Fit a label: start at 0.42 of the button height and shrink until `text_extents.width` fits, floor
  6 (sprites.rs:180-190). microapp scripts cannot measure text at all: "its width cannot be measured"
  (microapp/docs/guide.md:108; draw.js:115-116).
- Struct layouts passed by pointer (all `f64`, `#[repr(C)]`): `cairo_font_extents_t { ascent,
  descent, height, max_x_advance, max_y_advance }` and `cairo_text_extents_t { x_bearing, y_bearing,
  width, height, x_advance, y_advance }` (sprites.rs:23-44).
- An outline that lies inside a rectangle: inset by half the line width (overlay.rs:439-443;
  sprites.rs:173-177). Rounded rectangle: four `cairo_arc` calls after `cairo_new_sub_path`, then
  `cairo_close_path` (sprites.rs:161-169).
- `cairo_status_to_string` returns text that "belongs to cairo and is never freed" (overlay.rs:468).
- Thread note: "cairo keeps no state between calls here: every sprite has a surface and a context of
  its own" (sprites.rs:105-107).
- Cost: drawing text is slow enough to show as a late hover (render.rs:531-532); creating the
  overlays and sprites of a new stream took 90 to 320 ms (section 13).

## 11. Drawing with the GPU (video_acap)

Needs the manifest group `gpu` (video_acap/app/manifest.json:6-7; video_acap/player-app/manifest.json:6-8;
interstream/SPEC.md:343) and `axo_buffer_dma_buf_supported()` to be true, otherwise the player
answers "This camera does not hand out overlay buffers the GPU can draw into" (player.rs:309-311).

Context without a window (video_acap/src/gl.rs:1-7, :168-225):

1. `libEGL.so.1` and `libGLESv2.so.2` opened at run time.
2. `eglGetDisplay(NULL)`, `eglInitialize`, `eglBindAPI(EGL_OPENGL_ES_API = 0x30A0)`.
3. `eglChooseConfig` with `[EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT, EGL_NONE]`.
4. `eglCreateContext` with `[EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE]`.
5. `eglCreatePbufferSurface` 1 x 1, `eglMakeCurrent`.
6. Extension functions through `eglGetProcAddress`: `eglCreateImageKHR`, `eglDestroyImageKHR`,
   `glEGLImageTargetTexture2DOES`; each may be missing (kept as `Option`).

"A context belongs to the thread that created it: create, use and drop a `Gl` on one thread"
(gl.rs:7). The player creates it on the render thread per clip (player.rs:312).

Overlay buffer as render target (gl.rs:265-307), the way "Axis' axoverlay2-skia example does it"
(gl.rs:5):

```rust
let attribs = [
    EGL_WIDTH, width, EGL_HEIGHT, height,                    // the padded (full) size
    EGL_LINUX_DRM_FOURCC_EXT, format.fourcc,                 // from the detailed format
    EGL_DMA_BUF_PLANE0_FD_EXT, fd,                           // axo_buffer_get_dma_buf_fd
    EGL_DMA_BUF_PLANE0_OFFSET_EXT, 0,
    EGL_DMA_BUF_PLANE0_PITCH_EXT, width * 4,
    EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT, modifier & 0xffff_ffff,
    EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT, modifier >> 32,
    EGL_NONE,
];
let image = eglCreateImageKHR(display, NULL, EGL_LINUX_DMA_BUF_EXT /*0x3270*/, NULL, attribs);
glGenTextures; glBindTexture(TEXTURE_2D, t); glEGLImageTargetTexture2DOES(TEXTURE_2D, image);
glGenFramebuffers; glBindFramebuffer(FRAMEBUFFER, f);
glFramebufferTexture2D(FRAMEBUFFER, COLOR_ATTACHMENT0, TEXTURE_2D, t, 0);
glCheckFramebufferStatus(FRAMEBUFFER) == FRAMEBUFFER_COMPLETE
```

- Use the padded size (`full_width`, `full_height`) for the import, and the asked size for the
  viewport; clear the padding transparent first (player.rs:404-414).
- Orientation: "Row 0 of the overlay buffer is the top of the picture and y = -1 of the
  framebuffer", so the vertex shader maps `uv = pos * 0.5 + 0.5` without a flip (player.rs:205-212).
  Scissor rectangles likewise count y from the top: "Row 0 of the buffer is y = 0 of the
  framebuffer" (video_acap/src/bin/overlaybench/bench.rs:750).
- **`glFinish()` before submit**: "The buffers are submitted next, so the GPU must be done with
  them" (player.rs:516-518). This wait is the fixed cost of the GPU path (section 13).
- Video planes: three `R8` textures (luma full size, cb and cr half size, `div_ceil(2)`), uploaded
  with `glTexSubImage2D` straight from the decoder's memory using `GL_UNPACK_ROW_LENGTH` = the
  plane's stride and `GL_UNPACK_ALIGNMENT` 1 (player.rs:369-393, :498-506). Conversion in the
  fragment shader, BT.709 limited range (player.rs:214-228):

```glsl
float y = 1.1644 * (texture(luma, uv).r - 0.0627);
float u = texture(cb, uv).r - 0.5;
float v = texture(cr, uv).r - 0.5;
color = vec4(y + 1.7927 * v, y - 0.2132 * u - 0.5329 * v, y + 2.1124 * u, alpha);
```

- Scaling to the rectangle is done by the GPU with `LINEAR` filtering (player.rs:387-389).
- Release per target: delete framebuffer, texture, then `eglDestroyImageKHR` (gl.rs:309-322); on
  drop: `eglMakeCurrent(display, NULL, NULL, NULL)`, destroy surface and context (gl.rs:385-393).
- Compressed textures: the capability report lists `GL_COMPRESSED_TEXTURE_FORMATS` by name
  (ETC1, ETC2/EAC, ASTC, S3TC, ...) (gl.rs:246-252, :403-445). Which ones the P3265-V reports is not
  in the docs: not verified. The compressed overlay format (`FLAGS_COMPRESSED`) is selectable in the
  benchmark (bench.rs:320) but no result for it is written down.
- Device named in the results: Vivante GC8000ULVX (video_acap/docs/poc-results.md:56).
- Not done: Skia. "Axis' unchanged `axoverlay2-skia` example ... has not been built or run"
  (video_acap/docs/poc-results.md:46-47).

## 12. Cleanup when the app ends

- interstream installs handlers for SIGTERM (15) and SIGINT (2) with libc `signal`, which only set an
  atomic flag. A thread named "signals" polls the flag every 100 ms, tells the render thread to stop
  (it removes all its overlays), joins it, calls `axo_stop`, then `exit(0)`: "When the camera stops
  the app, the overlays leave the picture before the process ends"
  (interstream/crates/acap/src/main.rs:54-63, :115-136; render.rs:292-296).
- video_acap and microapp install nothing. microapp states that the device removes what is left of a
  client when its process ends (microapp overlay.rs:371-372). What a viewer sees between the kill and
  the device's own cleanup was not measured: not verified.
- The player removes its overlays when a clip ends or is stopped, and `stop()` joins the render
  thread, so the HTTP answer comes after the overlay is gone (player.rs:159-173, :316-327).

## 13. Measured costs and limits

Conditions for the first table: P3265-V, AXIS OS 12.11.147, 1920 x 1080 overlay at 25 updates a
second, 60 s per mode, one 1080p25 H.264 stream pulled, Dec 4, 2026
(video_acap/docs/poc-results.md:56-57).

| Mode | Shown | Dropped | Work per frame avg / max | Upload | App CPU (one core) | Stream |
| --- | --- | --- | --- | --- | --- | --- |
| idle | | | | | 0.3 % | 25 fps, 18 kbit/s |
| e1-gpu (GPU draws into the dma-buf) | 1501 | 0 | 15.8 / 40.6 ms | | 4.6 % | 25 fps, 335 kbit/s |
| e1-cpu (CPU writes the whole buffer) | 1501 | 0 | 4.9 / 8.7 ms | | 6.5 % | 25 fps, 303 kbit/s |
| e2-rgba, version 0.1.1 (RGBA texture upload per frame) | 1501 | 0 | 27.3 / 65.6 ms | 9.5 ms | 27 % | 24.6 fps, lowest second 12, longest gap 460 ms |
| e2-yuv, version 0.1.1 (luma + half-size chroma, shader) | 1501 | 0 | 23.9 / 31.0 ms | 3.8 ms | 13.2 % | 25.0 fps, lowest second 24 |

(video_acap/docs/poc-results.md:60-75)

Conclusions written there:

- "Drawing with the GPU costs about 14 to 19 ms of every frame at full HD whatever is drawn (the wait
  for the GPU to finish): fine at 25 updates a second, too much for 50" (poc-results.md:80-81).
- A full RGBA upload per frame fails: 9.5 ms "and the camera's own stream loses frames with calm
  content too". Planes with a shader pass: upload under 5 ms, nothing dropped (poc-results.md:77-79).
- `e1-gpu` for 600 s: 15001 frames, 0 dropped, 0 over the frame time, work 15.9 ms avg and 24.2 ms
  max, 4.1 % of a core (poc-results.md:85-86).
- With a decoder running, drawing takes about 26 ms instead of 18 ms (poc-results.md:104-105).
- The stream measurement counts delivered frames and bytes only; it does not prove every frame
  carries a new overlay picture (poc-results.md:49-51).

Decoding plus drawing (1920 x 1080, 25 fps clips of hard content, looped, 40 s per run;
poc-results.md:92-99):

| Clip | Decoder threads | Dropped | App CPU (one core = 100 %) | Device CPU (4 cores) |
| --- | --- | --- | --- | --- |
| MPEG-2, 8 Mbit/s | 1 | 0 of 1001 | 95 % | 52 % |
| MPEG-2, 8 Mbit/s | 2 | 0 of 1001 | 104 % | 54 % |
| H.264 baseline, no deblocking, 1 reference, 4 slices, 4 Mbit/s | 2 | 0 of 1001 | 107 % | 54 % |
| H.264 high, 4 Mbit/s | 2 | 150 of 1001 | 193 % | 77 % |

Player 0.7, clips of 10 s played once with a viewer on the 1080p stream, share of the whole CPU
(four cores), no picture lost unless said (video_acap/README.md:140-151):

| Clip | App's share of the CPU |
| --- | --- |
| 1920 x 1080 MPEG-2 without B-frames, 6 Mbit/s | 10 to 12 % |
| Test pattern with noise, 1920 x 1080 MPEG-2 without B-frames, 8 Mbit/s | 15 % |
| The same with B-frames | 21 % |
| 1280 x 720 MPEG-2 without B-frames | 8 % |
| 960 x 540 as a window | 6 to 7 % |
| 960 x 540 window drawn into seven streams at once (320 x 180 to 1920 x 1080) | 8 % |
| H.264 high profile, 1920 x 1080, 4 Mbit/s | 48 %, and 15 % of the pictures lost |

"Seven streams at once cost little more than one when the GPU is waited for once"
(interstream/SPEC.md:61). A full HD clip on many streams at once was not measured
(video_acap/README.md:160-161).

Small CPU overlays (interstream 0.1.0, P3265-V, 1920 x 1080 at 25 a second, 2026-12-05;
interstream/docs/poc-results.md):

| What | Measured | Line |
| --- | --- | --- |
| `axo_adjust_overlay` | 0.9 to 1.0 ms average, longest 9 ms, one stream | :24 |
| One picture into an overlay (get, copy, submit) | about 1 ms, longest 5 to 10 ms | :30 |
| Overlays per stream | 7 of one app (6 buttons and the cursor); the 8th is refused with `TooManyOverlays` | :25 |
| Overlays across streams | no limit met: 8 streams x 7 = 56 | :25 |
| Idle, connected, nobody moves | 0.5 % of a core (1.0 % with no server, while it tries to connect) | :38 |
| Cursor moving all the time, 3 buttons, one stream | 3.3 % of a core | :39 |
| The same on 8 streams | 7.4 % | :40 |
| Camera's stream while the cursor moves | 25.0 a second, longest gap 40 ms | :41 |
| Tick time, one stream | average 2.0 ms, longest 10 ms; on 8 streams average 16 ms | :42 |
| Report received to overlay call returned, 95 of 100 | 35 to 38 ms on one stream, 73 ms on 8 | :43 |
| Memory | 8 to 14 MB; 29 MB with 16 buttons on 8 streams | :44 |
| A new stream appears (create overlays, paint sprites on the render thread) | stall of 90 to 320 ms, once 1980 ms; the cursor stands still on all streams | :51-54 |
| Cost per stream and tick | about 2 ms (two calls), streams handled one after the other | :55-57 |
| Hover with 16 buttons (shared overlays) | about 1 ms on one stream, 4.6 ms average on 8 | :58-59 |

Rules of thumb derived in interstream/SPEC.md:56-58: no GPU for a few small things (a fixed 15 ms per
frame); "A 300 x 100 button is 1.4 % of those pixels: far below 0.1 ms"; never upload full pictures.

Delay budget for something drawn in reaction to input (interstream/SPEC.md:481-490): waiting for the
next tick 0 to 33 ms, the tick itself, then "up to one frame, 40 ms at 25 a second" until the camera
puts the overlay into a picture; after that the viewer's own chain, "about 100 to 300 ms in a VMS
client, more in a browser", which cannot be changed from inside the camera.

Limits to remember:

- The overlay limit of 7 per stream "is measured on this one camera model"
  (interstream/docs/poc-results.md:63).
- An overlay is burnt into the picture: every viewer and every recording of that stream has it
  (interstream/SPEC.md:509-510).
- 8 MB per full HD buffer (microapp overlay.rs:32; interstream/SPEC.md:340); multiply by the number
  of buffers and overlays.
- Ways out named but not built: create and paint for a new stream on a helper thread; one worker per
  stream (interstream/docs/poc-results.md:54, :56-57).

### An app's own pixels on every stream, measured with the kit (AXIS P3265-V (ARTPEC-8), AXIS OS 12.11.147, December 2026)

An edge filter over the whole picture, 30 pictures a second, pictures of 1280 x 720 taken with
`Feed` of `acapkit-vdo`, shown on one 1920 x 1080 stream unless said otherwise. Milliseconds per
picture, from the camera's pixels to the overlay shown.

| How | ms |
| --- | --- |
| GPU, one pass at the size of the stream, 9 texture readings per pixel (`acapkit-gl`) | 88 |
| GPU, the edges at 1280 x 720 into a texture (4 readings), then one reading per pixel of the stream | 42 |
| Edges with NEON on the CPU, the GPU only colours and scales (one reading per pixel) | 25 |
| Edges with NEON, pixels written with NEON into the overlay memory (`Stage::write` of `acapkit-axo`), three threads | 11 |
| The same with a 1280 x 720 stream beside the 1920 x 1080 one | 17 |
| Pictures of 1920 x 1080 at 50 a second, Sobel in bytes (means, never wider than a byte), pixels woven with zips instead of the interleaved store, four threads | 7 to 10 |

- The GPU (Vivante GC8000ULVX) is bound by the pixels it fills: about 17 to 19 ms for a
  1920 x 1080 overlay with the simplest shader, 8.5 ms more for a 1280 x 720 stream beside it,
  and about 22 ms per million pixels drawn into a texture with 4 readings. Clearing a
  buffer's padding with every picture fills the buffer once more: `Gl::aim` clears it once per buffer.
- Giving a one-byte texture to the GPU (`Gl::upload`, waited for): 0.7 ms at 640 x 360, 2.3 ms
  at 1280 x 720, 6.4 ms at 1920 x 1080.
- Writing overlay memory from three threads, row by row, front to back, each row made in
  ordinary memory first: no tearing seen, and the camera's own stream kept its rate.
- The app's own overlay did not come back in the pictures `Feed` took (asked for with
  `overlays` off): the edges did not feed on themselves.
- On the four Cortex-A53 of this chip the arithmetic costs, not the memory: 8 MB are filled in
  1.2 ms, but a Sobel in sixteen-bit lanes took 10 ms a thread for two million pixels, and the
  store of four interleaved vectors (`vst4q_u8`) 5.6 ms where zips and four plain stores take 3.
  Four threads were 1.5 to 2.5 times as fast as one, on a device 54 % busy with its own work.
- Filling 3840 x 2160 from pictures of 1920 x 1080 (every pixel four times) took 10 to 14 ms in
  memory of the app. This camera has no such stream: on a real one it is not tried.
- Not tried: a restart of the video system while a stage and a feed run (the code paths are
  the ones a closed stream and a refused buffer take, which were tried by changing the size of
  the pictures and by streams that came and went), other chips, rotated streams, premultiplied
  against straight alpha on a see-through ground beyond one look at the picture.

## 14. The camera's own overlay API (microapp `std/overlays`)

Called from inside the app through the VAPIX service account (`vapix-inside-app.md`). These overlays
belong to the camera and stay after the script ends and after a restart, so code that adds one must
look with `list` first "or it adds another one at every start" (microapp/stdlib/overlays.js:9-12).

Endpoints (overlays.js:56-58, :252, :280, :298, :364, :451):

| Endpoint | Kind | Methods or queries |
| --- | --- | --- |
| `/axis-cgi/dynamicoverlay/dynamicoverlay.cgi` | JSON API (POST, `method` + `params`) | `getOverlayCapabilities`, `list`, `addText`, `setText`, `addImage`, `setImage`, `remove` |
| `/axis-cgi/manageoverlayimages.cgi` | JSON API | `listImages`, `supportedFormats`, `deleteImage`, `getDefaultImage`, `setDefaultImage` |
| `/axis-cgi/uploadoverlayimage.cgi` | multipart POST | part `json` with `{ apiVersion: "1.0", context, method: "uploadOverlayImage", params: { scaleToResolution, alpha? } }`, part `image` with the file |
| `/axis-cgi/overlaymodifiers.cgi` | GET, JSON answer | the codes a text may hold, under `data.groups` |
| `/axis-cgi/dynamicoverlay.cgi?action=gettext&text_index=<1..16>` | GET | reads dynamic text `#D<n>` |
| `/axis-cgi/dynamicoverlay.cgi?action=settext&text_index=<n>&text=<urlencoded>` | GET | sets it |
| `/axis-cgi/privacymask.cgi?query=listpxjson` | GET | masks with pixel corners under `listpx` |
| `/axis-cgi/privacymask.cgi?action=add|update&name=<n>&pxpolygon=<x,y:x,y:...>` | GET | add or move a mask |
| `/axis-cgi/privacymask.cgi?action=remove&name=<n>`, `action=enable_all`, `action=disable_all` | GET | |

Request examples as the library builds them:

```js
// addText (overlays.js:179): camera defaults to 1 (the view area)
call("/axis-cgi/dynamicoverlay/dynamicoverlay.cgi", "addText",
     { camera: 1, text: "Gate 2  %F %T", position: "topLeft", textColor: "white", textBGColor: "semiTransparent" })
// answer: data.identity (a number), used by setText, setImage, remove
call(OVERLAY, "setText", { identity: 3, text: "3 people" })        // what is left out stays (overlays.js:184-195)
call(OVERLAY, "remove", { identity: 3 })
```

Facts recorded in the library's comments:

- Position: a corner name (`topLeft`, `top`, `topRight`, `bottomLeft`, `bottom`, `bottomRight`) or
  `[x, y]` with both from -1 to 1, `[0, 0]` the middle, `[-1, -1]` the top left (overlays.js:14-15).
- Colours: `black`, `white`, `red`, `transparent`, `semiTransparent` (overlays.js:16).
- Text options: `text` (may hold codes and `%0A` for a new line, 512 characters at most), `camera`,
  `position`, `fontSize`, `rotation` (-180 to 180), `textColor`, `textBGColor`, `textOLColor`
  (outline), `scrollSpeed`, `indicator`, `indicatorSize`, `indicatorColor`, `indicatorBG`,
  `indicatorOL` (overlays.js:37-43).
- `list` answers `textOverlays` and `imageOverlays`; a text overlay carries `identity`, `camera`,
  `text`, `position`, `fontSize`, `rotation`, colours, `size` (width and height in pixels),
  `visible`, `zIndex` (overlays.js:45-50, :163-165).
- `getOverlayCapabilities` answers among others `numAvailableSlots`, `minFontSize`, `maxFontSize`,
  `maxTextLength`, `maxImageWidth`, `maxImageHeight`, `rotationSupported` (overlays.js:142-143).
- Codes in a text: `%T` time, `%F` date, `#i` IP address, `#n` host name, `#b` bit rate, `#D1` a
  dynamic text; a code that takes a number (`#D`, `#TC`) is listed without one (overlays.js:243-246).
- **Dynamic texts** `#D1` to `#D16`: setting one updates every overlay text that holds its code at
  once, "the cheap way to keep a number in the video up to date, also in an overlay the user made in
  the camera's own pages" (overlays.js:286-288). Reading a text that was never set answers error
  2103, which the library turns into "" (overlays.js:281).
- Error codes of the overlay API are 100 to 321; the library adds 1000 so they do not read as HTTP
  statuses: 1300 no overlay slot is free, 1302 no overlay with that id, 1303 to 1321 a value was not
  taken. Picture store: 1005 too big, 1006 format not supported, 1007 no space, 1010 a picture with
  that name exists, 1011 to 1014 the picture is in use (overlays.js:20-24, :95-101).
- A 404 means the camera does not have that part of the API (overlays.js:114, :128). The plain CGIs
  can answer 200 with a body that starts with `Error` (overlays.js:130).
- Picture store: formats `png`, `bmp`, `jpeg`, `svg` (overlays.js:319); the camera renames an upload,
  for example `/etc/overlays/logo(128x44).ovl`, and that path is what `addImage` takes
  (overlays.js:337). `scaleToResolution: true` lets a picture grow and shrink with the stream's size;
  `alpha` is a colour to see through for formats without transparency ("ffffff" for white in a BMP)
  (overlays.js:335, :351-352). A picture an overlay shows cannot be deleted (overlays.js:379).
- The multipart body must be sent as bytes (`vapix.postBytes`) (microapp/CLAUDE.md:202-203).
- Privacy masks: corners go to the camera as pixels of the camera's largest resolution, read from
  the parameter `Properties.Image.Resolution` (a comma separated list of `WxH`), joined as
  `x,y:x,y:...` (overlays.js:424-438, :478; microapp/CLAUDE.md:204-205). Corners clockwise; "Most
  cameras take up to 10 corners, some only 4" (overlays.js:488). Mask name 1 to 128 characters
  (overlays.js:474). `points` is empty while a mask is out of view on a PTZ camera (overlays.js:54).
  The colour of all masks is the parameter `Image.I0.Overlay.MaskWindows.Color` (overlays.js:485-486).
  A name in use, too many corners or masks: error code 9 (overlays.js:490).

## 15. `std/draw` on top of the overlay package (microapp)

For scripts; shows what a shape-list API needs in practice (microapp/stdlib/draw.js:1-36):

- A widget is one overlay placed in a corner 40 pixels from the edges (`corner(settings, w, h)`
  returns the fractions for `overlay.add`), with `frame()` as its background.
- `canvas(settings)` is one overlay over the whole picture for boxes, lines and areas given in
  fractions; "A stream larger than 1920 x 1080 gets a canvas of half its size" because of the pixel
  limit (draw.js:93-95).
- Every function that places something needs the stream's size (`streamWidth`, `streamHeight`),
  because an overlay is drawn in stream pixels and placed by fractions (draw.js:20-23).
- Only text, rectangles and lines exist; a filled circle is made of thin rows (draw.js:70). 500
  shapes are about 100 boxes (draw.js:25-26).
- Redraw is `overlay.clear`, the shapes, `overlay.show` (microapp/docs/guide.md:108-110).

## 16. Open questions for a real camera

- Premultiplied or straight alpha in ARGB32 buffers (U4, interstream/docs/poc-results.md:27, :70).
- z priority against the camera's own text overlays (poc-results.md:28).
- Whether `axo_match_camera` keeps working on newer AXIS OS, given the header's warning.
- The overlay limit per stream on other models, and whether it is per app or per stream in total.
- Meaning and occurrence of error 5 (`ERR_NOT_AVAILABLE`).
- Rotated streams, ARTPEC-9, ARTPEC-7, AXIS OS 13 (video_acap/README.md:157-158).
- Fourcc and modifier answered for `FLAGS_NONE`, `FLAGS_GPU`, `FLAGS_GPU | FLAGS_COMPRESSED`, and
  whether the compressed format saves anything.

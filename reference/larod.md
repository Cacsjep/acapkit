# Larod: running a model on the camera

What `acapkit-larod` rests on. Sources: `larod.h` of ACAP Native SDK 12.11.0 (larod 3.6,
`liblarod.so.1`), and what was seen on an AXIS P3265-V (ARTPEC-8) with AXIS OS 12.11. What was
not tried says so.

## What it is

Larod is a service of the device. An app connects, loads a model file (`.tflite`) onto one of the
service's devices and runs jobs on it. The memory of the inputs and outputs is made by the
service and mapped by the app.

## The manifest

`resources.deepLearningProcessor: { "enabled": true, "required": false }` (manifest schema 2.x).
`.dlpu()` on the `App` writes it. With `required: true` the install fails on a device without a
deep learning processor; the kit asks without requiring, and the app says itself what is missing.
Axis's docs: from AXIS OS 13 (larod 4.0) the service refuses the processor to an app without the
entry. On AXIS OS 12.11 a model without it was **not tried**. No user group is needed for larod;
Axis's examples that also take pictures from the video system ask for the group `video`
(`video.md`).

## Devices

A device is a name; `Larod::devices()` lists them. The names differ from chip to chip and are
not built by a rule:

| Chip | Architecture | Runs a model | Model file | Changes pictures (pre-processing) |
|---|---|---|---|---|
| ARTPEC-6, i.MX6 | `armv7hf` | nothing: no larod device | | |
| ARTPEC-7 | `armv7hf` | `google-edge-tpu-tflite` (only devices with that chip), `axis-a7-gpu-tflite`, `cpu-tflite` | `.tflite`; for the Edge TPU one compiled for it | `cpu-proc`, `axis-a7-gpu-proc` (deprecated) |
| ARTPEC-8 | `aarch64` | `axis-a8-dlpu-tflite`, `cpu-tflite` | `.tflite`, quantised to int8 or uint8 **per tensor** | `cpu-proc`, `axis-a8-gpu-proc`, `axis-a8-dlpu-proc`, `axis-ace-proc` |
| ARTPEC-9 | `aarch64` | `a9-dlpu-tflite` (no `axis-` in front), `armnn-cpu-tflite`, `cpu-tflite` | `.tflite`, int8 or uint8 | `cpu-proc`, `a9-gpu-proc` |
| Ambarella CV25 | `aarch64` | `ambarella-cvflow`, `cpu-tflite` | `.bin`, made from `.onnx` with Ambarella's tools (not public) | `cpu-proc`, `ambarella-cvflow-proc` |
| Ambarella CV75 | `aarch64` | `cv75-dlpu-native`, `cpu-tflite` | `.bin`, made from `.onnx` | `cpu-proc`, `cv75-dlpu-proc` |

The P3265-V (ARTPEC-8, AXIS OS 12.11.147) lists `cpu-tflite`, `axis-ace-proc`, `cpu-proc`,
`axis-a8-dlpu-tflite`, `axis-a8-dlpu-native`, `axis-a8-dlpu-proc` and `axis-a8-gpu-proc`
(measured; a model ran on `axis-a8-dlpu-tflite` only). Every other name is read from
Axis's pages (developer.axis.com/computer-vision, the model conversion page of each chip, and the
larod page "nn-inference") and **not tried** here. `Larod::first_of(&[..])` takes the first name
of a list that the camera has. An app for several chips ships one model per chip and picks by the
device it found: a `.tflite` does not run on the processor of a CV25 or CV75, and a list that
names only ARTPEC devices ends at `cpu-tflite` on every other chip.

More that Axis's pages say per chip (read, not tried):

- ARTPEC-7: sizes fixed in the model, at most 3 inner dimensions other than 1. No device with an
  Edge TPU gets AXIS OS 13.
- ARTPEC-8: quantise per tensor, not per channel. A maintainer measured MobileNetV2 at 7 ms per
  tensor, 84 ms per channel and 64 ms on the CPU. More than 16 parts of a model that fall back to
  the CPU are refused ("Model contains too many graph partitions"). A batch above 1 gave wrong
  numbers in one report.
- ARTPEC-9: batch 1, layout NHWC, at most 4 dimensions. The GPU device is missing on cameras that
  need the GPU themselves (PTZ with 3D masking).
- CV25, CV75: the model wants planar RGB (NCHW), not interleaved. No Axoverlay 2, OpenCL or
  OpenGL ES on these chips.
- Not every ARTPEC-7 device has a processor for models, and ARTPEC-6 has none at all.

## Models

- A model is made for a chip. The same `.tflite` may load and run on another chip and give wrong
  numbers without an error: try a model on every chip it is shipped for, with a picture whose
  answer is known.
- Larod tells the size, the shape and the name of every input and output, not the scale and the
  zero point of a quantised one. They belong to the model and must come with it.
- The outputs come in the order of the model file. Two outputs of the same size cannot be told
  apart at run time when the model gives them no names.
- `Larod::load` takes the model as bytes (`include_bytes!` puts it into the binary) and hands it
  to the service as a file in memory (`memfd_create`). Seen on ARTPEC-8: a model of 1.1 MB loads
  in 3.5 to 9 seconds, the first time after an install the longest.
- A device holds at most 64 models ("Maximum number of loaded models (64) reached for device").
  Seen on ARTPEC-8 before December 2026: a connection that loaded and dropped models again and
  again reached the limit. larod.h says why: `larodDestroyModel` frees the app's handle only,
  "the model will not be deleted in the server by this call", `larodDeleteModel` does that. The
  crate now deletes a dropped model in the service. Measured on the P3265-V (AXIS OS 12.11.147):
  70 loads and drops of a 1.6 MB model through one connection, each with a run, all succeed, at
  about 2.5 seconds a load (the first one 5.9).
- The first load of a model on ARTPEC-8 and ARTPEC-9 converts it for the processor and can take
  minutes (Axis's example says up to 5); the result is kept on the camera (64 MiB, 16 files on
  ARTPEC-8) and later loads are fast. `Larod::load` waits that long: call it from a thread of its
  own, never from a route handler.
- Loading needs memory in the service, not in the app. Reports from devices with 1 GB: "Out of
  memory: Killed process (larod)", and the app then sees "Could not load model: Asynchronous
  connection has been closed". Not tried here.
- When a model does not load, larod's sentence hides the reason: "Could not allocate tensors"
  (-2) stands for an operation the device cannot do, a wrong device or a model made with a newer
  TensorFlow Lite. The reason is in the camera's log of the service (`journalctl -u larod`, over
  SSH), and `larod-client -g <model> -c <device>` on the camera tries a model without any app.
- A wrong answer without an error has happened on single AXIS OS versions (reports: ARTPEC-9 on
  12.10 to 12.11.77 with one kind of model; the ARTPEC-8 processor on 10.11, 10.12 and 11.3 to
  11.5). The check that finds it: run the same picture on `cpu-tflite` and compare.

## Time

- The first run after loading takes longer. Run once before measuring.
- The deep learning processor is one for the whole device. A run waits while another job is on
  it, also one of another app or of the device's own analytics, and a job is not broken off.
  Seen on ARTPEC-8 with AXIS Object Analytics running: a detector of 320 x 320 that takes 8 ms
  alone took 85 ms on average, run after run. `larodSetJobRequestPriority` orders the jobs of one
  connection only, so it does not help against another app.
- `Model::run` waits for the job. Run it on a thread of its own, never on the one that makes
  pictures.
- The service switches a processor off when nothing uses it, and a load or a run can then fail
  with the code -15 (`LAROD_ERROR_POWER_NOT_AVAILABLE`, since AXIS OS 11.4). The crate tries such
  a call again every quarter of a second, for up to five seconds, as Axis's examples do. The
  retry was **not tried** on a device that says -15.
- larod.h: "This library is not thread safe." The crate lets one call at a time through a
  connection, so two models loaded through the same `Larod` run one after the other, also from
  two threads. `Larod::connect()` once more gives a model a connection of its own. Measured on
  the P3265-V: two models of one connection, 50 runs each on two threads, give the same answer.

## 32-bit devices

The crate gives the service a model as a file in memory and maps the memory of the tensors. Until
December 2026 it called `lseek` and `mmap` with a 64-bit offset, which is right on `aarch64` and
wrong on `armv7hf`, where those two take 32 bits. It now calls `lseek64` and `mmap64`, which take
64 bits on both. larod on a 32-bit device (ARTPEC-7) was **not tried**, before or after.

## What changed with AXIS OS (read from larod's own list of changes)

| AXIS OS | larod | What |
|---|---|---|
| 10.7 | 3.0 | the functions this crate uses (devices by name) |
| 10.8 | 3.1.9 | `larodGetTensorByteSize` |
| 11.4 | 3.2.0 | the error -15, no power |
| 11.8 | 3.2.69 | models that other connections can see are deprecated; the crate loads private ones |
| 12.4 | 3.3.0 | `larodExportModel` |
| 12.5 | 3.4.2 | no limit on tracked tensors |
| 12.7 | 3.5.0, 3.6.0 | `larodBuildTensorDims`, `larodBuildTensorPitches`, `larodConvertVmemFdToDmabuf` |
| 13.0 | 4.0 | the functions of larod 1 and 2 and the `.larod` model format are gone; the processor only with the manifest entry |

Everything the crate calls exists since 10.7. A function from a later row belongs into the
`optional { .. }` block of `library!`. Whether the library is still `liblarod.so.1` on AXIS OS 13
is not said by the docs and was **not tried**.

## Pictures for a model

A model wants its own size and RGB; the camera gives NV12 in the size of a stream. Larod does
the step between on a device for pictures. `Larod::convert(device, from, to)` makes it (it is a
"model" without a file, described by sizes and formats), and it is used like a model: picture
into `input(0)`, `run`, result in `output(0)`. `Model::crop(x, y, width, height)` picks the part
of the incoming picture that is taken, and can be set anew before every run.

Measured on the P3265-V (ARTPEC-8, AXIS OS 12.11.147), NV12 1280 x 720 to RGB 320 x 320, with a
made picture (left half bright, right half dark) whose pixels came out right on each device, and
the crop of the left half too:

| Device | Made in | One run |
|---|---|---|
| `cpu-proc` | 1 ms | about 6 ms |
| `axis-a8-gpu-proc` | 5 s | about 60 ms |
| `axis-a8-dlpu-proc` | 8 s | about 80 ms |
| `axis-ace-proc` | refused: "Input width is not equal to output width". It converts without changing the size |

So on this camera `cpu-proc` is the one to use, and it exists on every chip. It wants even
widths, heights and pitches. The other chips' devices are read from Axis's pages and **not
tried**: `a9-gpu-proc` (ARTPEC-9), `ambarella-cvflow-proc` (CV25, pitch a multiple of 32, gives
planar RGB), `cv75-dlpu-proc` (CV75, pitch a multiple of 128).

The whole way, measured on the same camera: a picture of `Capture` (1280 x 720, pitch 1280)
copied into the converter 1.5 ms, converted 7.3 ms, copied into the model's input 0.3 ms. Give
`Image::nv12(..).pitch(capture.pitch)` when the pitch is more than the width.

```rust
let capture = Capture::start(&Want::channel(1).size(1280, 720))?;
let mut shrink = larod.convert("cpu-proc", Image::nv12(capture.width, capture.height).pitch(capture.pitch), Image::rgb(320, 320))?;
let mut model = larod.load(&device, "name", MODEL)?;
// for every picture:
let frame = capture.newest(Duration::from_secs(1))?.ok_or("no picture")?;
shrink.input(0)[..frame.data().len()].copy_from_slice(frame.data());
shrink.run()?;
model.input(0).copy_from_slice(shrink.output(0));
model.run()?;
```

## Not in the crate

Asynchronous jobs (priorities work only for those), memory the app brings itself (a picture of
the video system as an input without a copy: `vdo_buffer_get_fd`, `larodSetTensorFd`,
`larodTrackTensor`; the two copies it would save cost under 2 ms a picture, measured above), the
type and layout of a tensor, a model from a file on disk, and helpers for what comes out (boxes
of SSD or YOLO models, labels). When an app needs one of them, add it to the crate, not to the
app.

Whether the file descriptor of a tensor (`larodGetTensorFd`) is the app's to close is not said by
larod.h. Axis's example `vdo-larod` closes it; the crate does not, and leaves the memory to
`larodDestroyTensors` and the end of the connection. **Not tried** which is right.

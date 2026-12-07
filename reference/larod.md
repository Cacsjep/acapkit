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
Whether a model runs without the entry was **not tried**. No user group is needed.

## Devices

A device is a name; `Larod::devices()` lists them. The names differ from chip to chip and are
not built by a rule:

| Chip | Deep learning processor | Other |
|---|---|---|
| ARTPEC-8 | `axis-a8-dlpu-tflite` | `cpu-tflite` |
| ARTPEC-9 | `a9-dlpu-tflite` (no `axis-` in front) | `cpu-tflite`, `armnn-cpu-tflite`, `a9-gpu-proc` |

ARTPEC-8 was seen; the ARTPEC-9 names are from another project's notes and **not tried** here.
`Larod::first_of(&[..])` takes the first name of a list that the camera has.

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
- The service counts every model a connection ever loaded, also the ones destroyed since. Only a
  new connection gives the places back ("Maximum number of loaded models (64) reached for
  device").

## Time

- The first run after loading takes longer. Run once before measuring.
- The deep learning processor is one for the whole device. A run waits while another job is on
  it, also one of another app or of the device's own analytics, and a job is not broken off.
  Seen on ARTPEC-8 with AXIS Object Analytics running: a detector of 320 x 320 that takes 8 ms
  alone took 85 ms on average, run after run. `larodSetJobRequestPriority` orders the jobs of one
  connection only, so it does not help against another app.
- `Model::run` waits for the job. Run it on a thread of its own, never on the one that makes
  pictures.

## Not in the crate

Asynchronous jobs, job parameters (such as a crop for a pre-processing model), the
pre-processing devices (`cpu-proc`, `a9-gpu-proc`), memory the app brings itself (dma-buf),
and a model from a file on disk.

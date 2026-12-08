//! Larod, the inference service of AXIS OS. A model (a `.tflite` file) is loaded onto one of the
//! camera's devices, such as its deep learning processor, and run on bytes:
//!
//! ```no_run
//! use acapkit_larod::Larod;
//! # fn main() -> Result<(), String> {
//! let larod = Larod::connect()?;
//! let device = larod.first_of(&["axis-a8-dlpu-tflite", "a9-dlpu-tflite", "cpu-tflite"])?;
//! let mut model = larod.load(&device, "faces", include_bytes!("lib.rs"))?;
//! model.input(0).fill(0);
//! model.run()?;
//! let first = model.output(0)[0];
//! # let _ = first; Ok(())
//! # }
//! ```
//!
//! The names in the list are those of ARTPEC-8, ARTPEC-9 and the CPU. Other chips have other
//! names and take another kind of model file (`reference/larod.md` has the table), so an app
//! for several chips brings one model per chip and picks by the device it found.
//!
//! Larod also turns a picture into what a model takes: another size, RGB from NV12, a part of
//! it. That is a "model" of its own, made with [`Larod::convert`] on a device such as `cpu-proc`:
//!
//! ```no_run
//! use acapkit_larod::{Image, Larod};
//! # fn main() -> Result<(), String> {
//! # let larod = Larod::connect()?;
//! # let nv12: Vec<u8> = Vec::new();
//! let mut shrink = larod.convert("cpu-proc", Image::nv12(1280, 720), Image::rgb(320, 320))?;
//! shrink.crop(280, 0, 720, 720)?;            // the square in the middle, optional
//! shrink.input(0)[..nv12.len()].copy_from_slice(&nv12);
//! shrink.run()?;
//! let rgb = shrink.output(0);                // 320 x 320 x 3 bytes, for the model's input
//! # let _ = rgb; Ok(())
//! # }
//! ```
//!
//! Larod says nothing about what the bytes mean: the order of the outputs, their scale and zero
//! point belong to the model and come with it. What a tensor is called and how large it is,
//! `Model::inputs()` and `Model::outputs()` tell.
//!
//! The library is opened at run time. On a machine without it `Larod::connect` is an error that
//! names it.

mod sys;

use std::ffi::{c_int, c_void, CStr, CString};
use std::ptr::null_mut;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;
use sys::{Lib, Ptr};

fn lib() -> Result<&'static Lib, String> {
    static LIB: OnceLock<Result<Lib, String>> = OnceLock::new();
    LIB.get_or_init(|| Lib::open(sys::FILE)).as_ref().map_err(Clone::clone)
}

/// Whether the error larod left says that the processor has no power just now. The service
/// switches a processor off when nothing uses it, and says so since AXIS OS 11.4: the call is
/// then made again a little later. Such an error is cleared here.
unsafe fn no_power(lib: &Lib, error: &mut *mut sys::Error, tries: &mut u32) -> bool {
    if error.is_null() || (**error).code != sys::POWER_NOT_AVAILABLE || *tries >= 20 {
        return false;
    }
    (lib.larodClearError)(error);
    *tries += 1;
    std::thread::sleep(Duration::from_millis(250));
    true
}

/// Takes the error larod left, as a sentence, and gives its memory back.
unsafe fn said(lib: &Lib, error: &mut *mut sys::Error, doing: &str) -> String {
    if error.is_null() {
        return format!("Larod could not {doing}");
    }
    let text = if (**error).msg.is_null() { String::new() } else { CStr::from_ptr((**error).msg).to_string_lossy().into_owned() };
    let code = (**error).code;
    (lib.larodClearError)(error);
    format!("Larod could not {doing}: {text} ({code})")
}

struct Connection {
    lib: &'static Lib,
    conn: Ptr,
    /// Held during every call that takes the connection.
    busy: Mutex<()>,
}

// larod.h says "This library is not thread safe": a connection is shared by the models loaded
// through it, which may live on several threads, so every call with it waits for `busy`.
unsafe impl Send for Connection {}
unsafe impl Sync for Connection {}

impl Connection {
    fn alone(&self) -> MutexGuard<'_, ()> {
        self.busy.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        unsafe {
            let mut error = null_mut();
            if !(self.lib.larodDisconnect)(&mut self.conn, &mut error) {
                (self.lib.larodClearError)(&mut error);
            }
        }
    }
}

/// A connection to the inference service.
///
/// Models loaded through one connection run one after the other, also from several threads:
/// the library allows one call at a time. Connect once more for a model that must not wait.
#[derive(Clone)]
pub struct Larod {
    connection: Arc<Connection>,
}

impl Larod {
    pub fn connect() -> Result<Larod, String> {
        let lib = lib()?;
        unsafe {
            let mut conn = null_mut();
            let mut error = null_mut();
            if !(lib.larodConnect)(&mut conn, &mut error) {
                return Err(said(lib, &mut error, "be reached"));
            }
            Ok(Larod { connection: Arc::new(Connection { lib, conn, busy: Mutex::new(()) }) })
        }
    }

    /// The names of the devices this camera can run a model on, such as `axis-a8-dlpu-tflite`
    /// (the deep learning processor of ARTPEC-8), `a9-dlpu-tflite` (of ARTPEC-9) and `cpu-tflite`.
    pub fn devices(&self) -> Result<Vec<String>, String> {
        let c = &self.connection;
        let _alone = c.alone();
        unsafe {
            let mut count = 0usize;
            let mut error = null_mut();
            let list = (c.lib.larodListDevices)(c.conn, &mut count, &mut error);
            if list.is_null() {
                return Err(said(c.lib, &mut error, "list its devices"));
            }
            let mut names = Vec::new();
            for i in 0..count {
                let name = (c.lib.larodGetDeviceName)(*list.add(i), &mut error);
                if name.is_null() {
                    (c.lib.larodClearError)(&mut error);
                    continue;
                }
                names.push(CStr::from_ptr(name).to_string_lossy().into_owned());
            }
            Ok(names)
        }
    }

    /// The first of `wanted` that this camera has. The names differ from chip to chip, so an app
    /// lists what it can use, the best first.
    pub fn first_of(&self, wanted: &[&str]) -> Result<String, String> {
        let have = self.devices()?;
        wanted.iter().find(|w| have.iter().any(|h| h == *w)).map(|w| w.to_string()).ok_or_else(|| format!("This camera has none of {}; it has {}", wanted.join(", "), have.join(", ")))
    }

    /// Loads a model onto a device. `name` is what the service calls it in its own log. The
    /// memory of every input and output is made by the service and mapped here.
    pub fn load(&self, device: &str, name: &str, model: &[u8]) -> Result<Model, String> {
        let file = memory::file(model)?;
        self.load_from(device, name, file.0, null_mut())
    }

    /// Something that turns one picture into another on a device for pictures, such as
    /// `cpu-proc` (every chip has it): another size, another format, or both. The result is used
    /// like a model: write the picture into `input(0)`, `run`, read `output(0)`. [`Model::crop`]
    /// picks the part of the picture that is taken.
    ///
    /// `cpu-proc` wants even widths, heights and pitches. The devices of a chip (`devices()`
    /// lists them, their names end in `-proc`) are faster and take fewer formats; which takes
    /// what is in `reference/larod.md`.
    pub fn convert(&self, device: &str, from: Image, to: Image) -> Result<Model, String> {
        let c = &self.connection;
        let map = Map::new(c.lib)?;
        map.text(c"image.input.format", from.format.name())?;
        map.pair(c"image.input.size", from.width, from.height)?;
        if let Some(pitch) = from.pitch {
            map.number(c"image.input.row-pitch", pitch)?;
        }
        map.text(c"image.output.format", to.format.name())?;
        map.pair(c"image.output.size", to.width, to.height)?;
        if let Some(pitch) = to.pitch {
            map.number(c"image.output.row-pitch", pitch)?;
        }
        // No file: the description is the model.
        self.load_from(device, "convert", -1, map.map)
    }

    fn load_from(&self, device: &str, name: &str, file: c_int, params: Ptr) -> Result<Model, String> {
        let c = &self.connection;
        let device_name = CString::new(device).map_err(|_| "The name of the device holds a zero byte".to_string())?;
        let model_name = CString::new(name).map_err(|_| "The name of the model holds a zero byte".to_string())?;
        let alone = c.alone();
        unsafe {
            let mut error = null_mut();
            let dev = (c.lib.larodGetDevice)(c.conn, device_name.as_ptr(), 0, &mut error);
            if dev.is_null() {
                return Err(said(c.lib, &mut error, &format!("find the device {device}")));
            }
            let mut tries = 0;
            let handle = loop {
                let handle = (c.lib.larodLoadModel)(c.conn, file, dev, sys::ACCESS_PRIVATE, model_name.as_ptr(), params, &mut error);
                if !handle.is_null() {
                    break handle;
                }
                if !no_power(c.lib, &mut error, &mut tries) {
                    return Err(said(c.lib, &mut error, &format!("load the model onto {device}")));
                }
            };
            // From here on, dropping `model` gives back whatever was made so far. The drop takes
            // the connection itself, so it is given up before every return.
            drop(alone);
            let mut model = Model { connection: c.clone(), model: handle, request: null_mut(), params: None, ins: null_mut(), outs: null_mut(), counts: (0, 0), inputs: Vec::new(), outputs: Vec::new() };
            let mut count = 0usize;
            let alone = c.alone();
            model.ins = (c.lib.larodAllocModelInputs)(c.conn, handle, sys::FD_READWRITE_MAP, &mut count, null_mut(), &mut error);
            drop(alone);
            if model.ins.is_null() {
                return Err(said(c.lib, &mut error, "make the inputs of the model"));
            }
            model.counts.0 = count;
            for i in 0..count {
                model.inputs.push(Tensor::map(c.lib, *model.ins.add(i), "input", i)?);
            }
            let alone = c.alone();
            model.outs = (c.lib.larodAllocModelOutputs)(c.conn, handle, sys::FD_READWRITE_MAP, &mut count, null_mut(), &mut error);
            drop(alone);
            if model.outs.is_null() {
                return Err(said(c.lib, &mut error, "make the outputs of the model"));
            }
            model.counts.1 = count;
            for i in 0..count {
                model.outputs.push(Tensor::map(c.lib, *model.outs.add(i), "output", i)?);
            }
            model.request = (c.lib.larodCreateJobRequest)(handle, model.ins, model.inputs.len(), model.outs, model.outputs.len(), null_mut(), &mut error);
            if model.request.is_null() {
                return Err(said(c.lib, &mut error, "prepare a run of the model"));
            }
            Ok(model)
        }
    }
}

/// How the pixels of a picture lie in memory, for [`Larod::convert`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Brightness, then one row of (cb, cr) pairs for every two rows: what `acapkit-vdo` gives.
    Nv12,
    /// Red, green, blue for every pixel, pixel after pixel: what a `.tflite` model takes.
    Rgb,
    /// All red, then all green, then all blue: what a model on an Ambarella chip takes.
    RgbPlanar,
}

impl Format {
    fn name(self) -> &'static CStr {
        match self {
            Format::Nv12 => c"nv12",
            Format::Rgb => c"rgb-interleaved",
            Format::RgbPlanar => c"rgb-planar",
        }
    }
}

/// A picture as [`Larod::convert`] takes or gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Image {
    pub format: Format,
    pub width: u32,
    pub height: u32,
    /// Bytes from one row to the next, when that is more than the row itself needs.
    pub pitch: Option<u32>,
}

impl Image {
    pub fn nv12(width: u32, height: u32) -> Image {
        Image { format: Format::Nv12, width, height, pitch: None }
    }
    pub fn rgb(width: u32, height: u32) -> Image {
        Image { format: Format::Rgb, width, height, pitch: None }
    }
    pub fn rgb_planar(width: u32, height: u32) -> Image {
        Image { format: Format::RgbPlanar, width, height, pitch: None }
    }
    /// Bytes from one row to the next, as `Capture::pitch` says for a picture of the camera.
    pub fn pitch(mut self, bytes: u32) -> Image {
        self.pitch = Some(bytes);
        self
    }
}

/// A `larodMap`: names with values, destroyed when dropped.
struct Map {
    lib: &'static Lib,
    map: Ptr,
}

// Only ever used by the thread that holds the model it belongs to.
unsafe impl Send for Map {}

impl Map {
    fn new(lib: &'static Lib) -> Result<Map, String> {
        unsafe {
            let mut error = null_mut();
            let map = (lib.larodCreateMap)(&mut error);
            if map.is_null() {
                return Err(said(lib, &mut error, "make a list of settings"));
            }
            Ok(Map { lib, map })
        }
    }

    fn done(&self, ok: bool, mut error: *mut sys::Error, key: &CStr) -> Result<(), String> {
        if ok {
            return Ok(());
        }
        Err(unsafe { said(self.lib, &mut error, &format!("take the setting {}", key.to_string_lossy())) })
    }

    fn text(&self, key: &CStr, value: &CStr) -> Result<(), String> {
        let mut error = null_mut();
        let ok = unsafe { (self.lib.larodMapSetStr)(self.map, key.as_ptr(), value.as_ptr(), &mut error) };
        self.done(ok, error, key)
    }

    fn number(&self, key: &CStr, value: u32) -> Result<(), String> {
        let mut error = null_mut();
        let ok = unsafe { (self.lib.larodMapSetInt)(self.map, key.as_ptr(), value as i64, &mut error) };
        self.done(ok, error, key)
    }

    fn pair(&self, key: &CStr, a: u32, b: u32) -> Result<(), String> {
        let mut error = null_mut();
        let ok = unsafe { (self.lib.larodMapSetIntArr2)(self.map, key.as_ptr(), a as i64, b as i64, &mut error) };
        self.done(ok, error, key)
    }

    fn four(&self, key: &CStr, v: [u32; 4]) -> Result<(), String> {
        let mut error = null_mut();
        let ok = unsafe { (self.lib.larodMapSetIntArr4)(self.map, key.as_ptr(), v[0] as i64, v[1] as i64, v[2] as i64, v[3] as i64, &mut error) };
        self.done(ok, error, key)
    }
}

impl Drop for Map {
    fn drop(&mut self) {
        unsafe { (self.lib.larodDestroyMap)(&mut self.map) };
    }
}

/// One input or output of a model: its bytes, and what the service says about it.
pub struct Tensor {
    at: *mut u8,
    len: usize,
    /// The name the model gives it. Often empty.
    pub name: String,
    /// Its sizes, such as `[1, 320, 320, 3]`.
    pub shape: Vec<usize>,
}

impl Tensor {
    unsafe fn map(lib: &Lib, tensor: Ptr, kind: &str, index: usize) -> Result<Tensor, String> {
        let mut error = null_mut();
        let mut len = 0usize;
        if !(lib.larodGetTensorFdSize)(tensor, &mut len, &mut error) {
            return Err(said(lib, &mut error, &format!("tell the size of {kind} {index}")));
        }
        let fd = (lib.larodGetTensorFd)(tensor, &mut error);
        if fd == sys::INVALID_FD {
            return Err(said(lib, &mut error, &format!("give the memory of {kind} {index}")));
        }
        let mut shape = Vec::new();
        let dims = (lib.larodGetTensorDims)(tensor, &mut error);
        if dims.is_null() {
            (lib.larodClearError)(&mut error);
        } else {
            let dims = &*dims;
            shape.extend_from_slice(&dims.dims[..dims.len.min(12)]);
        }
        let name = (lib.larodGetTensorName)(tensor, &mut error);
        let name = if name.is_null() {
            (lib.larodClearError)(&mut error);
            String::new()
        } else {
            CStr::from_ptr(name).to_string_lossy().into_owned()
        };
        if len == 0 {
            return Err(format!("Larod gave {kind} {index} no memory"));
        }
        let at = memory::map(fd, len).map_err(|e| format!("The memory of {kind} {index} could not be mapped: {e}"))?;
        Ok(Tensor { at, len, name, shape })
    }

    /// How many bytes it holds.
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl Drop for Tensor {
    fn drop(&mut self) {
        memory::unmap(self.at, self.len);
    }
}

/// A loaded model with its memory. Write the inputs, `run`, read the outputs.
pub struct Model {
    connection: Arc<Connection>,
    model: Ptr,
    request: Ptr,
    /// The settings of the runs (a crop), kept as long as the request may read them.
    params: Option<Map>,
    ins: *mut Ptr,
    outs: *mut Ptr,
    /// How many tensors the two lists hold, also when not all of them could be mapped.
    counts: (usize, usize),
    inputs: Vec<Tensor>,
    outputs: Vec<Tensor>,
}

// A model is used by one thread at a time (`run` takes `&mut self`), and may move to another.
unsafe impl Send for Model {}

impl Model {
    /// What the model takes, in the order of the model.
    pub fn inputs(&self) -> &[Tensor] {
        &self.inputs
    }

    /// What the model gives, in the order of the model. Two outputs of the same size cannot be
    /// told apart by larod when a model gives them no names: the order is part of the model.
    pub fn outputs(&self) -> &[Tensor] {
        &self.outputs
    }

    /// The bytes of an input, to be written before `run`.
    pub fn input(&mut self, index: usize) -> &mut [u8] {
        let t = &self.inputs[index];
        unsafe { std::slice::from_raw_parts_mut(t.at, t.len) }
    }

    /// The bytes of an output, as the last `run` left them.
    pub fn output(&self, index: usize) -> &[u8] {
        let t = &self.outputs[index];
        unsafe { std::slice::from_raw_parts(t.at, t.len) }
    }

    /// For a model made by [`Larod::convert`]: the part of the incoming picture that is taken,
    /// in its pixels, from the next `run` on. Without it the whole picture is taken. It can be
    /// set anew before every run, which is how a model looks at one thing in a large picture.
    pub fn crop(&mut self, x: u32, y: u32, width: u32, height: u32) -> Result<(), String> {
        let c = &self.connection;
        let map = Map::new(c.lib)?;
        map.four(c"image.input.crop", [x, y, width, height])?;
        let _alone = c.alone();
        unsafe {
            let mut error = null_mut();
            if !(c.lib.larodSetJobRequestParams)(self.request, map.map, &mut error) {
                return Err(said(c.lib, &mut error, "take the part of the picture"));
            }
        }
        // The header does not say whether the request copies the list: it lives as long as the request.
        self.params = Some(map);
        Ok(())
    }

    /// Runs the model once and waits for it. The first run after loading takes longer. When the
    /// processor has no power just now, the run is tried again for up to five seconds.
    pub fn run(&mut self) -> Result<(), String> {
        let c = &self.connection;
        let _alone = c.alone();
        unsafe {
            let mut error = null_mut();
            let mut tries = 0;
            while !(c.lib.larodRunJob)(c.conn, self.request, &mut error) {
                if !no_power(c.lib, &mut error, &mut tries) {
                    return Err(said(c.lib, &mut error, "run the model"));
                }
            }
        }
        Ok(())
    }
}

impl Drop for Model {
    fn drop(&mut self) {
        let c = &self.connection;
        let _alone = c.alone();
        unsafe {
            if !self.request.is_null() {
                (c.lib.larodDestroyJobRequest)(&mut self.request);
            }
            self.params = None;
            // The mappings go before the tensors that own the memory.
            self.inputs.clear();
            self.outputs.clear();
            let mut error = null_mut();
            for (list, count) in [(&mut self.ins, self.counts.0), (&mut self.outs, self.counts.1)] {
                if !list.is_null() && !(c.lib.larodDestroyTensors)(c.conn, list, count, &mut error) {
                    (c.lib.larodClearError)(&mut error);
                }
            }
            if !self.model.is_null() {
                // Destroying frees the handle here only; the service keeps the model, and its
                // place among the 64 of a device, until it is deleted there.
                if !(c.lib.larodDeleteModel)(c.conn, self.model, &mut error) {
                    (c.lib.larodClearError)(&mut error);
                }
                (c.lib.larodDestroyModel)(&mut self.model);
            }
        }
    }
}

/// What the C library of the device gives: a file in memory for the model, and mapped memory.
#[cfg(unix)]
mod memory {
    use super::*;

    extern "C" {
        fn memfd_create(name: *const std::ffi::c_char, flags: u32) -> c_int;
        fn write(fd: c_int, data: *const c_void, count: usize) -> isize;
        // The two with "64" take an offset of 64 bits on every chip. The plain ones take 32
        // bits on 32-bit ARM, where a 64-bit argument lands in other registers.
        fn lseek64(fd: c_int, offset: i64, whence: c_int) -> i64;
        fn close(fd: c_int) -> c_int;
        fn mmap64(at: *mut c_void, len: usize, protection: c_int, flags: c_int, fd: c_int, offset: i64) -> *mut c_void;
        fn munmap(at: *mut c_void, len: usize) -> c_int;
    }

    /// A file descriptor that is closed when it is dropped.
    pub struct File(pub c_int);

    impl Drop for File {
        fn drop(&mut self) {
            unsafe { close(self.0) };
        }
    }

    /// The model as a file that exists in memory only: the service reads a model from a file.
    pub fn file(bytes: &[u8]) -> Result<File, String> {
        unsafe {
            let fd = memfd_create(c"model".as_ptr(), 0);
            if fd < 0 {
                return Err(format!("No memory file for the model: {}", std::io::Error::last_os_error()));
            }
            let file = File(fd);
            let mut done = 0;
            while done < bytes.len() {
                let n = write(fd, bytes[done..].as_ptr() as *const c_void, bytes.len() - done);
                if n <= 0 {
                    return Err(format!("The model could not be written into memory: {}", std::io::Error::last_os_error()));
                }
                done += n as usize;
            }
            lseek64(fd, 0, 0);
            Ok(file)
        }
    }

    pub fn map(fd: c_int, len: usize) -> Result<*mut u8, String> {
        // PROT_READ | PROT_WRITE, MAP_SHARED
        let at = unsafe { mmap64(null_mut(), len, 1 | 2, 1, fd, 0) };
        if at as isize == -1 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(at as *mut u8)
    }

    pub fn unmap(at: *mut u8, len: usize) {
        unsafe { munmap(at as *mut c_void, len) };
    }
}

/// Not a camera: there is no larod, so nothing here is ever reached.
#[cfg(not(unix))]
mod memory {
    use super::*;

    pub struct File(pub c_int);

    pub fn file(_bytes: &[u8]) -> Result<File, String> {
        Err("Larod is only on a camera".into())
    }

    pub fn map(_fd: c_int, _len: usize) -> Result<*mut u8, String> {
        Err("Larod is only on a camera".into())
    }

    pub fn unmap(_at: *mut u8, _len: usize) {
        let _: Option<*mut c_void> = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_machine_without_larod_says_which_library_is_missing() {
        // On a camera this connects; everywhere else the sentence names the library.
        if let Err(e) = Larod::connect() {
            assert!(e.starts_with("liblarod.so.1: "), "{e}");
        }
    }
}

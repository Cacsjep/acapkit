//! Overlays in the camera's video (Axoverlay 2, libaxoverlay2.so.2). Signatures from axoverlay2.h
//! of ACAP Native SDK 12.11.0. The library is opened at run time.
//!
//! Two levels:
//!
//! - [`Layers`] is what an app normally uses. A layer has a place and a size as fractions of the
//!   picture and a closure that draws it. The layers appear on every stream of a video channel,
//!   each drawn in that stream's own pixels, also on streams that start later.
//! - [`Axo`] is the library itself: create an overlay, ask for a buffer, fill it, submit it.
//!   [`Axo::create_gpu`] makes an overlay whose buffers the GPU draws into (as dma-bufs); the
//!   crate `acapkit-gl` does that drawing.
//!
//! ```no_run
//! use acapkit_axo::{Layer, Layers};
//! let layers = Layers::open(1)?;
//! let badge = layers.add(Layer::at(0.02, 0.04).size(0.2, 0.07), |c, w, h| {
//!     c.color(0.0, 0.0, 0.0, 0.6);
//!     c.round_rect(0.0, 0.0, w, h, h / 2.0);
//!     c.fill();
//!     c.color(1.0, 1.0, 1.0, 1.0);
//!     c.text_in(0.0, 0.0, w, h, h * 0.5, true, "Recording");
//! });
//! badge.place(0.5, 0.5); // moves without drawing again
//! badge.redraw();        // after what the closure reads has changed
//! # Ok::<(), String>(())
//! ```

mod layers;
mod stage;

pub use acapkit_cairo::{Canvas, Picture};
pub use layers::{Handle, Layer, Layers, Status};
pub use stage::{Area, Drawn, Held, Stage};

use acapkit_dl::library;
use std::ffi::{c_char, c_int, c_uint, c_ulong, c_void, CStr};

pub type Ptr = *mut c_void;
/// axo_err: only the library can create and read it.
type AxoErr = *mut c_void;

/// No free buffer right now: try again shortly. An answer in normal operation, not a failure.
pub const ERR_WAIT: u32 = 3;
/// The stream is gone, and its overlays with it. An answer in normal operation, not a failure.
pub const ERR_NO_STREAM: u32 = 4;
pub const ERR_NOT_AVAILABLE: u32 = 5;
const FORMAT_ARGB32: c_int = 1;
const FLAGS_NONE: c_int = 0;
const FLAGS_GPU: c_int = 1 << 2;

library! {
    Lib {
        fn axo_start(Ptr, *mut AxoErr) -> bool;
        fn axo_stop(*mut AxoErr) -> bool;
        fn axo_adjust_overlay(c_int, Ptr, *mut AxoErr) -> bool;
        fn axo_create_overlay(Ptr, Ptr, *mut AxoErr) -> c_int;
        fn axo_remove_overlay(c_int, *mut AxoErr) -> bool;
        fn axo_suggest_detailed_format(c_int, c_int, *mut AxoErr) -> Ptr;
        fn axo_detailed_format_free(Ptr);
        fn axo_detailed_format_get_aligned_size(Ptr, c_uint, c_uint, *mut c_uint, *mut c_uint);
        fn axo_props_new() -> Ptr;
        fn axo_props_free(Ptr);
        fn axo_props_set_detailed_format(Ptr, Ptr);
        fn axo_props_set_size(Ptr, c_uint, c_uint);
        fn axo_props_set_position(Ptr, f64, f64);
        fn axo_props_set_position_reference(Ptr, *const c_char);
        fn axo_props_set_anchor_point(Ptr, f64, f64);
        fn axo_props_set_nbr_of_buffers(Ptr, c_uint);
        fn axo_match_new() -> Ptr;
        fn axo_match_free(Ptr);
        fn axo_match_stream_id(Ptr, c_int);
        fn axo_get_buffer(c_int, Ptr, *mut AxoErr) -> Ptr;
        fn axo_submit_buffer(Ptr, Ptr, *mut AxoErr) -> bool;
        fn axo_buffer_get_id(Ptr) -> c_ulong;
        fn axo_buffer_get_data(Ptr, *mut AxoErr) -> *mut c_char;
        fn axo_buffer_get_byte_size(Ptr) -> usize;
        fn axo_buffer_get_width(Ptr) -> c_uint;
        fn axo_buffer_get_height(Ptr) -> c_uint;
        fn axo_err_get_message(AxoErr) -> *const c_char;
        fn axo_err_get_code(AxoErr) -> c_int;
        fn axo_err_clear(*mut AxoErr);
    }
    optional {
        // Not in AXIS OS 11.11 (measured on a Q1700-LE); in 12.11.
        fn axo_props_set_z_priority(Ptr, c_int);
    }
}

library! {
    /// What only overlays drawn by the GPU need. Looked up when the first one is made, so that a
    /// device without these functions still draws with the CPU.
    GpuLib {
        fn axo_detailed_format_get_drm_fourcc(Ptr) -> u32;
        fn axo_detailed_format_get_drm_modifier(Ptr, c_uint) -> u64;
        fn axo_props_set_manual_dma_sync(Ptr, bool);
        fn axo_buffer_get_dma_buf_fd(Ptr) -> c_int;
        fn axo_buffer_dma_buf_supported() -> bool;
    }
}

/// How the device stores the pixels of an overlay the GPU draws into: what the GPU driver must be
/// told when it takes a buffer as its target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Format {
    /// The DRM fourcc, such as AR24.
    pub fourcc: u32,
    pub modifier: u64,
}

impl Format {
    /// The fourcc as its four letters, for example "AR24".
    pub fn fourcc_text(&self) -> String {
        self.fourcc.to_le_bytes().iter().map(|&b| if b.is_ascii_graphic() { b as char } else { '?' }).collect()
    }
}

#[derive(Debug, Clone)]
pub struct Error {
    pub code: u32,
    pub message: String,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} (axoverlay code {})", self.message, self.code)
    }
}

impl Error {
    /// The device has no room for one more overlay. It says so in the message, not in the code.
    pub fn too_many(&self) -> bool {
        self.message.contains("TooManyOverlays") || self.message.contains("Too many overlays")
    }
}

/// Where an overlay goes and how large it is.
#[derive(Debug, Clone, Copy)]
pub struct Place {
    /// The stream's number in the video system (from `acapkit-vdo`).
    pub stream: u32,
    /// The size in pixels of that stream.
    pub width: u32,
    pub height: u32,
    /// Where the anchor point is, as fractions of the picture from 0 to 1.
    pub x: f64,
    pub y: f64,
    /// The point inside the overlay that is put at (x, y), as fractions of its size: (0, 0) is
    /// its top left corner, (0.5, 0.5) its middle.
    pub anchor: (f64, f64),
    /// An overlay with a higher number is in front.
    pub z: i32,
    /// How many buffers the overlay cycles through; 2 is what the measured apps use.
    pub buffers: u32,
}

/// An overlay that exists on a stream.
#[derive(Debug)]
pub struct Overlay {
    pub id: i32,
    /// The size that was asked for.
    pub width: u32,
    pub height: u32,
    /// The size of the buffers, with the padding the device wants.
    pub full_width: u32,
    pub full_height: u32,
    /// How the pixels are stored, for an overlay made with [`Axo::create_gpu`].
    pub format: Option<Format>,
}

/// A buffer that was handed out. It must be given back with [`Axo::submit`], also when drawing failed.
pub struct Buffer {
    ptr: Ptr,
    pub id: u64,
}

/// The library, started. It stays started for the life of the value.
pub struct Axo(Lib, Result<GpuLib, String>);

// The library holds no thread-bound state that we know of. Use it from one thread at a time:
// calls from several threads at once were never tested.
unsafe impl Send for Axo {}

impl Axo {
    pub fn open() -> Result<Axo, String> {
        let lib = Lib::open("libaxoverlay2.so.2")?;
        let axo = Axo(lib, GpuLib::open("libaxoverlay2.so.2"));
        unsafe {
            let mut err: AxoErr = std::ptr::null_mut();
            if !(axo.0.axo_start)(std::ptr::null_mut(), &mut err) {
                return Err(format!("axo_start: {}", axo.take(err)));
            }
        }
        Ok(axo)
    }

    /// Copies an axo_err into Rust and frees it.
    unsafe fn take(&self, mut err: AxoErr) -> Error {
        if err.is_null() {
            return Error { code: 0, message: "The library gave no reason".into() };
        }
        let code = (self.0.axo_err_get_code)(err) as u32;
        let text = (self.0.axo_err_get_message)(err);
        let message = if text.is_null() { String::new() } else { CStr::from_ptr(text).to_string_lossy().into_owned() };
        (self.0.axo_err_clear)(&mut err);
        Error { code, message }
    }

    /// Creates an overlay of ARGB pixels on one stream. One pixel of it is one pixel of the stream.
    pub fn create(&self, place: &Place) -> Result<Overlay, Error> {
        self.make(place, None)
    }

    /// Whether this device hands out overlay buffers the GPU can draw into. The error says what
    /// is missing.
    pub fn gpu(&self) -> Result<(), String> {
        let gpu = self.1.as_ref().map_err(|why| format!("The overlay library has no buffers for the GPU: {why}"))?;
        if unsafe { (gpu.axo_buffer_dma_buf_supported)() } {
            Ok(())
        } else {
            Err("This camera does not hand out overlay buffers the GPU can draw into".into())
        }
    }

    /// Creates an overlay like [`Axo::create`] whose buffers are drawn by the GPU only: each
    /// buffer is a dma-buf ([`Axo::dma_buf`]) in the [`Format`] of the overlay, and its size is
    /// padded to what the GPU driver wants. Three buffers suit a picture that changes with every
    /// frame. The app needs the group "gpu" (`.group("gpu")` on the `App`).
    pub fn create_gpu(&self, place: &Place) -> Result<Overlay, Error> {
        match &self.1 {
            Ok(gpu) => self.make(place, Some(gpu)),
            Err(why) => Err(Error { code: ERR_NOT_AVAILABLE, message: format!("The overlay library has no buffers for the GPU: {why}") }),
        }
    }

    /// The buffer as a dma-buf, for an overlay made with [`Axo::create_gpu`]. The descriptor
    /// belongs to the buffer: do not close it.
    pub fn dma_buf(&self, buffer: &Buffer) -> Option<i32> {
        let gpu = self.1.as_ref().ok()?;
        let fd = unsafe { (gpu.axo_buffer_get_dma_buf_fd)(buffer.ptr) };
        (fd >= 0).then_some(fd)
    }

    fn make(&self, place: &Place, gpu: Option<&GpuLib>) -> Result<Overlay, Error> {
        unsafe {
            let mut err: AxoErr = std::ptr::null_mut();
            let detailed = (self.0.axo_suggest_detailed_format)(FORMAT_ARGB32, if gpu.is_some() { FLAGS_GPU } else { FLAGS_NONE }, &mut err);
            if detailed.is_null() {
                return Err(self.take(err));
            }
            let (mut full_width, mut full_height) = (0, 0);
            (self.0.axo_detailed_format_get_aligned_size)(detailed, place.width, place.height, &mut full_width, &mut full_height);
            let format = gpu.map(|gpu| Format { fourcc: (gpu.axo_detailed_format_get_drm_fourcc)(detailed), modifier: (gpu.axo_detailed_format_get_drm_modifier)(detailed, 0) });
            if gpu.is_some() {
                // The GPU driver may want more than the overlay system: 16 x 16 is taken to be
                // enough (Axis' axoverlay2-skia example).
                full_width = (full_width + 15) & !15;
                full_height = (full_height + 15) & !15;
            }
            let props = (self.0.axo_props_new)();
            (self.0.axo_props_set_detailed_format)(props, detailed);
            (self.0.axo_props_set_size)(props, full_width, full_height);
            // "channel": -1 is the left or top edge of the picture, +1 the right or bottom edge.
            (self.0.axo_props_set_position_reference)(props, c"channel".as_ptr());
            (self.0.axo_props_set_anchor_point)(props, place.anchor.0, place.anchor.1);
            // Without the function (AXIS OS 11.11) the overlays lie in the order they were made.
            if let (true, Some(set_z)) = (place.z != 0, self.0.axo_props_set_z_priority) {
                set_z(props, place.z);
            }
            (self.0.axo_props_set_position)(props, place.x * 2.0 - 1.0, place.y * 2.0 - 1.0);
            (self.0.axo_props_set_nbr_of_buffers)(props, place.buffers.max(1));
            if let Some(gpu) = gpu {
                // Only the GPU draws: the CPU's cache is not synchronized with the buffer.
                (gpu.axo_props_set_manual_dma_sync)(props, true);
            }
            let matching = (self.0.axo_match_new)();
            (self.0.axo_match_stream_id)(matching, place.stream as c_int);
            let id = (self.0.axo_create_overlay)(props, matching, &mut err);
            (self.0.axo_props_free)(props);
            (self.0.axo_match_free)(matching);
            (self.0.axo_detailed_format_free)(detailed);
            if id < 0 {
                return Err(self.take(err));
            }
            Ok(Overlay { id, width: place.width, height: place.height, full_width, full_height, format })
        }
    }

    /// Moves an overlay: its anchor point goes to (x, y), fractions of the picture. Nothing has to
    /// be drawn again.
    pub fn place(&self, id: i32, x: f64, y: f64) -> Result<(), Error> {
        unsafe {
            let props = (self.0.axo_props_new)();
            (self.0.axo_props_set_position)(props, x * 2.0 - 1.0, y * 2.0 - 1.0);
            let mut err: AxoErr = std::ptr::null_mut();
            let ok = (self.0.axo_adjust_overlay)(id, props, &mut err);
            (self.0.axo_props_free)(props);
            if !ok {
                return Err(self.take(err));
            }
            Ok(())
        }
    }

    pub fn remove(&self, id: i32) -> Result<(), Error> {
        unsafe {
            let mut err: AxoErr = std::ptr::null_mut();
            if !(self.0.axo_remove_overlay)(id, &mut err) {
                return Err(self.take(err));
            }
            Ok(())
        }
    }

    /// A free buffer of the overlay. Blocks until the device has one, or gives [`ERR_WAIT`].
    pub fn get_buffer(&self, id: i32) -> Result<Buffer, Error> {
        unsafe {
            let mut err: AxoErr = std::ptr::null_mut();
            let ptr = (self.0.axo_get_buffer)(id, std::ptr::null_mut(), &mut err);
            if ptr.is_null() {
                return Err(self.take(err));
            }
            Ok(Buffer { ptr, id: (self.0.axo_buffer_get_id)(ptr) as u64 })
        }
    }

    /// Shows a buffer. A buffer that was handed out is always submitted: there is no other way to
    /// give it back.
    pub fn submit(&self, buffer: Buffer) -> Result<(), Error> {
        unsafe {
            let mut err: AxoErr = std::ptr::null_mut();
            if !(self.0.axo_submit_buffer)(buffer.ptr, std::ptr::null_mut(), &mut err) {
                return Err(self.take(err));
            }
            Ok(())
        }
    }

    /// The pixels of a buffer that is not one for the GPU: where they are, and the width and
    /// height of the buffer (rows of `width * 4` bytes). The size has been checked.
    pub(crate) fn pixels(&self, buffer: &Buffer) -> Result<(*mut u8, usize, usize), Error> {
        unsafe {
            let mut err: AxoErr = std::ptr::null_mut();
            let data = (self.0.axo_buffer_get_data)(buffer.ptr, &mut err) as *mut u8;
            if data.is_null() {
                return Err(self.take(err));
            }
            let size = (self.0.axo_buffer_get_byte_size)(buffer.ptr);
            let (width, height) = ((self.0.axo_buffer_get_width)(buffer.ptr) as usize, (self.0.axo_buffer_get_height)(buffer.ptr) as usize);
            if width == 0 || height == 0 || width * 4 * height > size {
                return Err(Error { code: 0, message: format!("The buffer of {size} bytes does not fit {width} x {height} pixels") });
            }
            Ok((data, width, height))
        }
    }

    /// Copies a picture into a buffer. The buffer can be larger than the overlay that was asked
    /// for (the hardware's alignment), and it comes back with old content: what lies beyond the
    /// picture is written see-through.
    pub fn fill(&self, buffer: &Buffer, picture: &Picture) -> Result<(), Error> {
        unsafe {
            let mut err: AxoErr = std::ptr::null_mut();
            let data = (self.0.axo_buffer_get_data)(buffer.ptr, &mut err) as *mut u8;
            if data.is_null() {
                return Err(self.take(err));
            }
            let size = (self.0.axo_buffer_get_byte_size)(buffer.ptr);
            let (width, height) = ((self.0.axo_buffer_get_width)(buffer.ptr) as usize, (self.0.axo_buffer_get_height)(buffer.ptr) as usize);
            if width == 0 || width * 4 * height > size {
                return Err(Error { code: 0, message: format!("The buffer of {size} bytes does not fit {width} x {height} pixels") });
            }
            let (pw, ph) = ((picture.width as usize).min(width), (picture.height as usize).min(height));
            for y in 0..height {
                // One row of the buffer, checked above; device memory is aligned to pages.
                let row = std::slice::from_raw_parts_mut(data.add(y * width * 4) as *mut u32, width);
                if y < ph {
                    let from = y * picture.width as usize;
                    row[..pw].copy_from_slice(&picture.pixels[from..from + pw]);
                    row[pw..].fill(0);
                } else {
                    row.fill(0);
                }
            }
            Ok(())
        }
    }

    /// Puts a picture into the overlay and shows it. `Ok(false)`: no free buffer right now, try
    /// again shortly.
    pub fn show(&self, overlay: i32, picture: &Picture) -> Result<bool, Error> {
        let buffer = match self.get_buffer(overlay) {
            Ok(buffer) => buffer,
            Err(e) if e.code == ERR_WAIT => return Ok(false),
            Err(e) => return Err(e),
        };
        let filled = self.fill(&buffer, picture);
        let submitted = self.submit(buffer);
        filled?;
        submitted?;
        Ok(true)
    }
}

impl Drop for Axo {
    /// Ends the library: every overlay of this process leaves the picture.
    fn drop(&mut self) {
        unsafe { (self.0.axo_stop)(std::ptr::null_mut()) };
    }
}

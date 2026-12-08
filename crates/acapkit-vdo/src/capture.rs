//! The camera's pictures as pixels: a stream of raw pictures from the video system (VDO).
//! Signatures from vdo-stream.h, vdo-buffer.h, vdo-frame.h, vdo-map.h and vdo-error.h of ACAP
//! Native SDK 12.11.0.
//!
//! Two levels:
//!
//! - [`Feed`] is what an app normally uses. It opens the stream, hands out the newest picture and
//!   opens the stream again by itself when the video system went away: the video service is
//!   restarted for maintenance, and it restarts every stream when the rotation or the capture
//!   mode of the camera changes. vdo-stream.h says so: after any error but "no data" the stream
//!   must be made anew.
//! - [`Capture`] is one stream: started, read, and gone for good after its first error.
//!
//! ```no_run
//! use acapkit_vdo::{Feed, Next, Pixels, Want};
//! use std::time::Duration;
//! let mut feed = Feed::new(Want::channel(1).size(640, 360).fps(15.0).pixels(Pixels::Nv12));
//! loop {
//!     match feed.next(Duration::from_millis(100)) {
//!         Next::Frame(frame) => { let luma = frame.luma(); /* luma.data, luma.pitch */ }
//!         Next::Nothing => {}                       // no new picture in that time
//!         Next::Down => eprintln!("{}", feed.why()), // it tries again by itself
//!     }
//! #   break;
//! }
//! ```

use crate::{GError, GLib, GObject, Ptr};
use acapkit_dl::library;
use std::ffi::{c_char, c_int, c_uint, CStr, CString};
use std::sync::Arc;
use std::time::{Duration, Instant};

// vdo-types.h: VdoFormat, VdoBufferStrategy. vdo-error.h: the codes.
const VDO_FORMAT_YUV: u32 = 3;
const VDO_BUFFER_STRATEGY_INFINITE: u32 = 4;
/// No picture right now: ask again. The only error after which a stream lives on.
pub const ERROR_NO_DATA: u32 = 13;
/// The video service is shut down, as it is during maintenance.
pub const ERROR_INTERFACE_DOWN: u32 = 16;
/// A code of this crate: the stream is open and sends nothing.
pub const ERROR_SILENT: u32 = 1000;

library! {
    Lib {
        fn vdo_map_new() -> Ptr;
        fn vdo_map_set_uint32(Ptr, *const c_char, u32);
        fn vdo_map_set_double(Ptr, *const c_char, f64);
        fn vdo_map_set_boolean(Ptr, *const c_char, c_int);
        fn vdo_map_set_string(Ptr, *const c_char, *const c_char);
        fn vdo_map_get_uint32(Ptr, *const c_char, u32) -> u32;
        fn vdo_stream_new(Ptr, Ptr, *mut *mut GError) -> Ptr;
        fn vdo_stream_get_id(Ptr) -> c_uint;
        fn vdo_stream_get_fd(Ptr, *mut *mut GError) -> c_int;
        fn vdo_stream_get_info(Ptr, *mut *mut GError) -> Ptr;
        fn vdo_stream_start(Ptr, *mut *mut GError) -> c_int;
        fn vdo_stream_stop(Ptr);
        fn vdo_stream_get_buffer(Ptr, *mut *mut GError) -> Ptr;
        fn vdo_stream_buffer_unref(Ptr, *mut Ptr, *mut *mut GError) -> c_int;
        fn vdo_buffer_get_data(Ptr) -> Ptr;
        fn vdo_buffer_get_frame(Ptr) -> Ptr;
        fn vdo_frame_get_size(Ptr) -> usize;
        fn vdo_frame_get_sequence_nbr(Ptr) -> c_uint;
        fn vdo_error_is_expected(*mut *mut GError) -> c_int;
    }
}

/// Why the video system refused or a stream ended.
#[derive(Debug, Clone, PartialEq)]
pub struct Error {
    /// A code of vdo-error.h, [`ERROR_SILENT`], or 0 when a library is missing.
    pub code: u32,
    pub message: String,
    /// The video system says this is what happens while it is restarted (vdo_error_is_expected):
    /// nothing to report as a failure, only to wait for.
    pub expected: bool,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} (vdo code {})", self.message, self.code)
    }
}

/// How the pixels of a picture are laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pixels {
    /// Brightness as one byte per pixel, then one row of (cb, cr) pairs for every two rows of
    /// the picture, each pair for two pixels: YUV 4:2:0, subformat "NV12".
    Nv12,
    /// Brightness only, one byte per pixel: subformat "Y800".
    Grey,
}

/// The stream an app asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Want {
    /// The video channel (view area), 1 for the first.
    pub channel: u32,
    /// The size asked for. A size the channel does not give for raw pictures is brought to the
    /// nearest one it gives, in the same shape (see [`fit`]): read the real one from the
    /// [`Capture`].
    pub width: u32,
    pub height: u32,
    /// Pictures a second.
    pub fps: f64,
    pub pixels: Pixels,
    /// Whether the pictures carry the overlays of the camera and of apps. Off by default: an app
    /// that draws into the video would otherwise get its own drawing back.
    pub overlays: bool,
}

impl Want {
    /// 640 x 360 pictures of a channel, 15 a second, as NV12, without overlays.
    pub fn channel(channel: u32) -> Want {
        Want { channel, width: 640, height: 360, fps: 15.0, pixels: Pixels::Nv12, overlays: false }
    }
    pub fn size(mut self, width: u32, height: u32) -> Want {
        self.width = width;
        self.height = height;
        self
    }
    pub fn fps(mut self, fps: f64) -> Want {
        self.fps = fps;
        self
    }
    pub fn pixels(mut self, pixels: Pixels) -> Want {
        self.pixels = pixels;
        self
    }
    pub fn overlays(mut self, on: bool) -> Want {
        self.overlays = on;
        self
    }
}

/// The size to ask the video system for, from the size an app wants and the smallest and largest
/// raw picture of the channel (`Vdo::raw_sizes`). Measured on a P3265-V (AXIS OS 12.11): any even
/// size between the two is given as asked, whatever its shape; a larger one, or an odd one, is
/// refused with "Invalid argument", a smaller one with "Invalid height". So the wanted size is
/// made smaller or larger in its own shape until it fits, and then made even.
pub fn fit(want: (u32, u32), min: (u32, u32), max: (u32, u32)) -> (u32, u32) {
    let (mut w, mut h) = (want.0.max(1) as f64, want.1.max(1) as f64);
    let down = (max.0 as f64 / w).min(max.1 as f64 / h).min(1.0);
    (w, h) = (w * down, h * down);
    let up = (min.0 as f64 / w).max(min.1 as f64 / h).max(1.0);
    (w, h) = (w * up, h * up);
    // A shape the channel cannot hold at all (very wide or very tall) ends at its borders.
    let even = |v: f64, most: u32| ((v.round() as u32).min(most).max(2)) & !1;
    (even(w, max.0), even(h, max.1))
}

/// The started stream. It is stopped and released when the capture and every picture of it are gone.
struct Stream {
    lib: Lib,
    glib: GLib,
    gobject: GObject,
    stream: Ptr,
    /// The connection to the video service, for waiting; -1 when the library gave none.
    fd: c_int,
}

// The stream is read by one thread at a time (`Capture` is not `Sync`); a picture only gives its
// buffer back, which the library does with a request of its own.
unsafe impl Send for Stream {}
unsafe impl Sync for Stream {}

/// Copies a GError into Rust and frees it.
unsafe fn take(lib: &Lib, glib: &GLib, mut error: *mut GError) -> Error {
    if error.is_null() {
        return Error { code: 0, message: "The video system gave no reason".into(), expected: false };
    }
    let expected = (lib.vdo_error_is_expected)(&mut error) != 0;
    let code = (*error).code as u32;
    let message = if (*error).message.is_null() { String::new() } else { CStr::from_ptr((*error).message).to_string_lossy().into_owned() };
    (glib.g_error_free)(error);
    Error { code, message, expected: expected || code == ERROR_INTERFACE_DOWN }
}

impl Stream {
    unsafe fn take(&self, error: *mut GError) -> Error {
        take(&self.lib, &self.glib, error)
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        unsafe {
            (self.lib.vdo_stream_stop)(self.stream);
            (self.gobject.g_object_unref)(self.stream);
        }
    }
}

/// One plane of a picture: rows of `pitch` bytes, of which `width` are pixels.
#[derive(Debug, Clone, Copy)]
pub struct Plane<'a> {
    pub data: &'a [u8],
    /// Pixels in a row. In the colour plane of NV12 a pixel is two bytes (cb, cr).
    pub width: u32,
    pub height: u32,
    /// Bytes from one row to the next.
    pub pitch: u32,
}

/// One picture. Its memory belongs to the video system and goes back when the frame is dropped:
/// do not keep it longer than the work on it takes.
pub struct Frame {
    stream: Arc<Stream>,
    buffer: Ptr,
    data: *const u8,
    size: usize,
    /// Counts up with every picture the camera made for this stream. A gap means pictures were
    /// not read in time.
    pub sequence: u32,
    pub width: u32,
    pub height: u32,
    pub pitch: u32,
    pub pixels: Pixels,
}

// The memory is the frame's own until it is dropped.
unsafe impl Send for Frame {}

impl Frame {
    /// The whole picture as the camera laid it out.
    pub fn data(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.data, self.size) }
    }

    /// The brightness of every pixel.
    pub fn luma(&self) -> Plane<'_> {
        let end = layout(self.size, self.width, self.height, self.pitch).map(|l| l.luma).unwrap_or(0);
        Plane { data: &self.data()[..end], width: self.width, height: self.height, pitch: self.pitch }
    }

    /// The colour of NV12 pictures: (cb, cr) pairs at half the size. None for grey pictures.
    pub fn chroma(&self) -> Option<Plane<'_>> {
        if self.pixels != Pixels::Nv12 {
            return None;
        }
        let l = layout(self.size, self.width, self.height, self.pitch)?;
        let (width, height) = (self.width.div_ceil(2), self.height.div_ceil(2));
        let need = self.pitch as usize * (height as usize - 1) + width as usize * 2;
        (self.size >= l.chroma + need).then(|| Plane { data: &self.data()[l.chroma..], width, height, pitch: self.pitch })
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        unsafe {
            let mut error: *mut GError = std::ptr::null_mut();
            if (self.stream.lib.vdo_stream_buffer_unref)(self.stream.stream, &mut self.buffer, &mut error) == 0 && !error.is_null() {
                (self.stream.glib.g_error_free)(error);
            }
        }
    }
}

/// Where the planes of a picture lie in its bytes.
#[derive(Debug, PartialEq)]
pub(crate) struct Layout {
    /// The bytes of the brightness plane that may be read.
    luma: usize,
    /// Where the colour plane starts.
    chroma: usize,
}

/// The planes of a picture of `size` bytes. The brightness plane must lie inside the data before
/// any of it is read. The colour plane follows the rows of the brightness plane; a device may
/// keep more rows than the picture is high (alignment), which shows in the size: two thirds of
/// an NV12 picture are brightness.
pub(crate) fn layout(size: usize, width: u32, height: u32, pitch: u32) -> Option<Layout> {
    let (width, height, pitch) = (width as usize, height as usize, pitch as usize);
    if width == 0 || height == 0 || pitch < width {
        return None;
    }
    let luma = pitch * (height - 1) + width;
    if size < luma {
        return None;
    }
    let rows = (size / pitch * 2 / 3).max(height);
    Some(Layout { luma, chroma: pitch * rows })
}

/// One stream of raw pictures. After its first error it is over: make a new one, or use [`Feed`].
pub struct Capture {
    stream: Arc<Stream>,
    /// The stream's number in the video system. It is listed by `Vdo::streams` like any other.
    pub id: u32,
    /// The size the camera gave, which may differ from the size asked for.
    pub width: u32,
    pub height: u32,
    /// Bytes from one row of a picture to the next, at least `width`.
    pub pitch: u32,
    pub pixels: Pixels,
}

impl Capture {
    /// Makes the stream and starts it.
    pub fn start(want: &Want) -> Result<Capture, Error> {
        let missing = |message: String| Error { code: 0, message, expected: false };
        let (lib, glib, gobject) = (Lib::open("libvdostream.so.1").map_err(missing)?, GLib::open("libglib-2.0.so.0").map_err(missing)?, GObject::open("libgobject-2.0.so.0").map_err(missing)?);
        // What the channel gives for raw pictures decides the size. Where it cannot be asked
        // the size goes out as wanted, and the video system says what it thinks of it.
        let (width, height) = match crate::Vdo::open().and_then(|vdo| vdo.raw_sizes(want.channel)) {
            Ok((min, max)) => fit((want.width, want.height), min, max),
            Err(_) => (want.width, want.height),
        };
        let want = &Want { width, height, ..*want };
        unsafe {
            let settings = (lib.vdo_map_new)();
            (lib.vdo_map_set_uint32)(settings, c"format".as_ptr(), VDO_FORMAT_YUV);
            (lib.vdo_map_set_string)(settings, c"subformat".as_ptr(), if want.pixels == Pixels::Nv12 { c"NV12" } else { c"Y800" }.as_ptr());
            (lib.vdo_map_set_uint32)(settings, c"channel".as_ptr(), want.channel);
            (lib.vdo_map_set_uint32)(settings, c"width".as_ptr(), want.width);
            (lib.vdo_map_set_uint32)(settings, c"height".as_ptr(), want.height);
            (lib.vdo_map_set_double)(settings, c"framerate".as_ptr(), want.fps);
            (lib.vdo_map_set_uint32)(settings, c"buffer.strategy".as_ptr(), VDO_BUFFER_STRATEGY_INFINITE);
            // Pictures are asked for without waiting; the descriptor tells when one is there.
            (lib.vdo_map_set_boolean)(settings, c"socket.blocking".as_ptr(), 0);
            let overlays = CString::new(if want.overlays { "all" } else { "off" }).unwrap_or_default();
            (lib.vdo_map_set_string)(settings, c"overlays".as_ptr(), overlays.as_ptr());
            let mut error: *mut GError = std::ptr::null_mut();
            let handle = (lib.vdo_stream_new)(settings, std::ptr::null_mut(), &mut error);
            (gobject.g_object_unref)(settings);
            if handle.is_null() {
                return Err(take(&lib, &glib, error));
            }
            // From here on dropping `stream` stops and releases it.
            let mut stream = Stream { lib, glib, gobject, stream: handle, fd: -1 };
            let mut fd_error: *mut GError = std::ptr::null_mut();
            stream.fd = (stream.lib.vdo_stream_get_fd)(handle, &mut fd_error);
            if !fd_error.is_null() {
                (stream.glib.g_error_free)(fd_error);
                stream.fd = -1;
            }
            if (stream.lib.vdo_stream_start)(handle, &mut error) == 0 {
                return Err(stream.take(error));
            }
            // What the stream really is: the camera may have chosen another size.
            let info = (stream.lib.vdo_stream_get_info)(handle, &mut error);
            if info.is_null() {
                return Err(stream.take(error));
            }
            let number = |name: &CStr, default: u32| (stream.lib.vdo_map_get_uint32)(info, name.as_ptr(), default);
            let (width, height) = (number(c"width", want.width), number(c"height", want.height));
            let pitch = number(c"pitch", width).max(width);
            (stream.gobject.g_object_unref)(info);
            let id = (stream.lib.vdo_stream_get_id)(handle);
            Ok(Capture { stream: Arc::new(stream), id, width, height, pitch, pixels: want.pixels })
        }
    }

    /// Asks once for a picture. `None` when there is none right now.
    fn poll(&self) -> Result<Option<Frame>, Error> {
        unsafe {
            let s = &self.stream;
            let mut error: *mut GError = std::ptr::null_mut();
            let buffer = (s.lib.vdo_stream_get_buffer)(s.stream, &mut error);
            if buffer.is_null() {
                let e = s.take(error);
                return if e.code == ERROR_NO_DATA { Ok(None) } else { Err(e) };
            }
            let frame = (s.lib.vdo_buffer_get_frame)(buffer);
            let data = (s.lib.vdo_buffer_get_data)(buffer) as *const u8;
            let size = if frame.is_null() { 0 } else { (s.lib.vdo_frame_get_size)(frame) };
            let sequence = if frame.is_null() { 0 } else { (s.lib.vdo_frame_get_sequence_nbr)(frame) };
            // The frame gives its buffer back when it is dropped, also the one that is refused here.
            let frame = Frame { stream: s.clone(), buffer, data, size, sequence, width: self.width, height: self.height, pitch: self.pitch, pixels: self.pixels };
            if data.is_null() || layout(size, self.width, self.height, self.pitch).is_none() {
                return Err(Error { code: 0, message: format!("The camera sent a picture of {size} bytes, which is not {} x {} pixels", self.width, self.height), expected: false });
            }
            Ok(Some(frame))
        }
    }

    /// The newest picture: waits for one at most `wait`, then skips those that already wait
    /// behind it. `Ok(None)`: no picture came in that time. An error ends the capture.
    pub fn newest(&self, wait: Duration) -> Result<Option<Frame>, Error> {
        let end = Instant::now() + wait;
        let mut frame = loop {
            let left = end.saturating_duration_since(Instant::now());
            if readable(self.stream.fd, left.as_millis().min(100) as c_int) {
                if let Some(frame) = self.poll()? {
                    break frame;
                }
                // Readable, but not a whole picture yet.
                std::thread::sleep(Duration::from_millis(2));
            }
            if Instant::now() >= end {
                return Ok(None);
            }
        };
        for _ in 0..16 {
            if self.stream.fd < 0 || !readable(self.stream.fd, 0) {
                break;
            }
            match self.poll()? {
                Some(newer) => frame = newer,
                None => break,
            }
        }
        Ok(Some(frame))
    }
}

/// True when the descriptor has something to read within `ms` milliseconds. Without a descriptor
/// it only waits a moment and says yes: the caller then simply asks the library.
#[cfg(unix)]
fn readable(fd: c_int, ms: c_int) -> bool {
    /// struct pollfd of poll.h.
    #[repr(C)]
    struct PollFd {
        fd: c_int,
        events: i16,
        revents: i16,
    }
    const POLLIN: i16 = 1;
    extern "C" {
        // poll.h, part of libc.
        fn poll(fds: *mut PollFd, count: std::ffi::c_ulong, timeout: c_int) -> c_int;
    }
    if fd < 0 {
        std::thread::sleep(Duration::from_millis(ms.clamp(0, 20) as u64));
        return true;
    }
    let mut p = PollFd { fd, events: POLLIN, revents: 0 };
    unsafe { poll(&mut p, 1, ms) > 0 }
}

/// The library only exists on the camera; elsewhere this is never reached.
#[cfg(not(unix))]
fn readable(_fd: c_int, ms: c_int) -> bool {
    std::thread::sleep(Duration::from_millis(ms.clamp(0, 20) as u64));
    true
}

/// A stream that sends nothing for this long is taken to be dead and made anew.
const SILENT: Duration = Duration::from_secs(3);

/// How long to wait before the next try, after `tries` failures in a row: half a second, then
/// twice as long each time, five seconds at most.
pub(crate) fn pause(tries: u32) -> Duration {
    Duration::from_millis((500u64 << tries.saturating_sub(1).min(4)).min(5000))
}

/// What [`Feed::next`] gives.
pub enum Next {
    Frame(Frame),
    /// The stream runs and no new picture came in the time given.
    Nothing,
    /// There is no stream right now; [`Feed::why`] says why. It is tried again by itself.
    Down,
}

/// Pictures of the camera that keep coming: when the stream fails, for whatever reason, it is
/// closed and opened again, with pauses that grow to five seconds. Use it from one thread.
pub struct Feed {
    want: Want,
    capture: Option<Capture>,
    /// Why there is no stream, while there is none.
    down: Option<Error>,
    again: Instant,
    tries: u32,
    opened: u64,
    last: Instant,
}

impl Feed {
    /// Nothing is opened yet: the first [`Feed::next`] does that.
    pub fn new(want: Want) -> Feed {
        Feed { want, capture: None, down: None, again: Instant::now(), tries: 0, opened: 0, last: Instant::now() }
    }

    /// The newest picture, waited for at most `wait`. While there is no stream it sleeps for
    /// that time, or until the next try is due, and says [`Next::Down`].
    pub fn next(&mut self, wait: Duration) -> Next {
        if self.capture.is_none() {
            let now = Instant::now();
            if now < self.again {
                std::thread::sleep(wait.min(self.again - now));
                return Next::Down;
            }
            match Capture::start(&self.want) {
                Ok(capture) => {
                    self.capture = Some(capture);
                    self.opened += 1;
                    self.last = Instant::now();
                }
                Err(e) => {
                    self.fail(e);
                    return Next::Down;
                }
            }
        }
        let got = match &self.capture {
            Some(capture) => capture.newest(wait),
            None => return Next::Down,
        };
        match got {
            Ok(Some(frame)) => {
                self.last = Instant::now();
                self.tries = 0;
                self.down = None;
                Next::Frame(frame)
            }
            Ok(None) if self.last.elapsed() < SILENT => Next::Nothing,
            Ok(None) => {
                self.fail(Error { code: ERROR_SILENT, message: format!("The camera sent no picture for {} seconds", SILENT.as_secs()), expected: false });
                Next::Down
            }
            Err(e) => {
                self.fail(e);
                Next::Down
            }
        }
    }

    fn fail(&mut self, error: Error) {
        self.capture = None;
        self.tries += 1;
        self.again = Instant::now() + pause(self.tries);
        self.down = Some(error);
    }

    /// The stream that runs, with the size the camera gave.
    pub fn capture(&self) -> Option<&Capture> {
        self.capture.as_ref()
    }

    /// Why there is no stream, as a sentence. Empty while pictures come.
    pub fn why(&self) -> String {
        match &self.down {
            None => String::new(),
            Some(e) if e.expected => "The camera's video system is restarting".into(),
            Some(e) => e.to_string(),
        }
    }

    /// The error behind [`Feed::why`].
    pub fn error(&self) -> Option<&Error> {
        self.down.as_ref()
    }

    /// How many times a stream was opened. One means it never had to be opened again.
    pub fn opened(&self) -> u64 {
        self.opened
    }

    pub fn want(&self) -> &Want {
        &self.want
    }

    /// Asks for another stream. The one that runs is closed; the next [`Feed::next`] opens the new one.
    pub fn set(&mut self, want: Want) {
        if want != self.want {
            self.want = want;
            self.close();
        }
    }

    /// Closes the stream, which frees the camera's scaler: for the time nobody needs pictures.
    /// The next [`Feed::next`] opens it again at once.
    pub fn close(&mut self) {
        self.capture = None;
        self.down = None;
        self.tries = 0;
        self.again = Instant::now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_planes_lie_inside_the_picture() {
        // 640 x 360 with rows of 640 bytes: brightness, then colour at half the height.
        assert_eq!(layout(640 * 360 * 3 / 2, 640, 360, 640), Some(Layout { luma: 640 * 360, chroma: 640 * 360 }));
        // Rows longer than the picture is wide.
        assert_eq!(layout(704 * 360 * 3 / 2, 640, 360, 704), Some(Layout { luma: 704 * 359 + 640, chroma: 704 * 360 }));
        // A device that keeps 368 rows for 360: the colour starts after them.
        assert_eq!(layout(640 * 368 * 3 / 2, 640, 360, 640).map(|l| l.chroma), Some(640 * 368));
        // Grey pictures have no colour, and the rows of the picture are all there is.
        assert_eq!(layout(640 * 360, 640, 360, 640).map(|l| l.luma), Some(640 * 360));
        // Too few bytes, or rows shorter than the picture: nothing is read.
        assert_eq!(layout(1000, 640, 360, 640), None);
        assert_eq!(layout(640 * 360, 640, 360, 320), None);
        assert_eq!(layout(0, 0, 0, 0), None);
    }

    #[test]
    fn the_pause_grows_to_five_seconds() {
        let ms: Vec<u128> = (1..=7).map(|n| pause(n).as_millis()).collect();
        assert_eq!(ms, vec![500, 1000, 2000, 4000, 5000, 5000, 5000]);
    }

    #[test]
    fn a_feed_without_a_video_system_says_why_and_tries_again() {
        // On a build machine there is no video system: the feed is down with a sentence, and
        // goes on trying instead of failing for good.
        let mut feed = Feed::new(Want::channel(1));
        if let Next::Down = feed.next(Duration::from_millis(1)) {
            assert!(feed.why().contains(".so"), "{}", feed.why());
            assert_eq!(feed.opened(), 0);
            assert!(matches!(feed.next(Duration::from_millis(1)), Next::Down));
        }
    }

    #[test]
    fn asking_for_another_stream_closes_the_one_that_runs() {
        let mut feed = Feed::new(Want::channel(1));
        feed.set(Want::channel(1).size(1280, 720).fps(25.0).pixels(Pixels::Grey).overlays(true));
        assert_eq!((feed.want().width, feed.want().height, feed.want().pixels, feed.want().overlays), (1280, 720, Pixels::Grey, true));
        assert!(feed.capture().is_none());
    }
}

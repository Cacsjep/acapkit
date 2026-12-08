//! What the camera's video system (VDO, libvdostream.so.1) knows about pictures and streams.
//! Signatures from vdo-stream.h, vdo-channel.h, vdo-map.h and vdo-types.h of ACAP Native SDK 12.11.0.
//!
//! An overlay is drawn in pixels of one stream, and streams of one camera have different sizes.
//! So whoever wants an overlay at the same place of the picture in every stream needs the list of
//! streams with their sizes: that is what this crate gives.
//!
//! [`Feed`] and [`Capture`] give the pictures themselves, as raw pixels (see `capture.rs`).
//!
//! The libraries are opened at run time. On a device without them [`Vdo::open`] says which is
//! missing and the app goes on without.

mod capture;

pub use capture::{fit, Capture, Error, Feed, Frame, Next, Pixels, Plane, Want, ERROR_INTERFACE_DOWN, ERROR_NO_DATA, ERROR_SILENT};

use acapkit_dl::library;
use std::ffi::{c_char, c_int, c_uint, c_void, CStr};

pub(crate) type Ptr = *mut c_void;

#[repr(C)]
pub(crate) struct GError {
    pub(crate) domain: u32,
    pub(crate) code: c_int,
    pub(crate) message: *const c_char,
}

#[repr(C)]
struct GList {
    data: Ptr,
    next: *mut GList,
    prev: *mut GList,
}

/// VdoResolutionSet: a count, then that many (width, height).
#[repr(C)]
struct ResolutionSet {
    count: usize,
    resolutions: [[u32; 2]; 0],
}

library! {
    VdoLib {
        fn vdo_stream_get_all(*mut *mut GError) -> *mut GList;
        fn vdo_stream_get_id(Ptr) -> c_uint;
        fn vdo_stream_get_info(Ptr, *mut *mut GError) -> Ptr;
        fn vdo_stream_get_settings(Ptr, *mut *mut GError) -> Ptr;
        fn vdo_map_get_uint32(Ptr, *const c_char, u32) -> u32;
        fn vdo_map_get_string(Ptr, *const c_char, *mut usize, *const c_char) -> *const c_char;
        fn vdo_channel_get(c_uint, *mut *mut GError) -> Ptr;
        fn vdo_channel_get_resolutions(Ptr, Ptr, *mut *mut GError) -> *mut ResolutionSet;
        fn vdo_channel_get_info(Ptr, *mut *mut GError) -> Ptr;
        fn vdo_map_new() -> Ptr;
        fn vdo_map_set_uint32(Ptr, *const c_char, u32);
        fn vdo_map_set_string(Ptr, *const c_char, *const c_char);
    }
}

library! {
    #[allow(dead_code)]
    GLib {
        fn g_error_free(*mut GError);
        fn g_list_free(*mut GList);
        fn g_free(Ptr);
    }
}

library! {
    GObject {
        fn g_object_unref(Ptr);
    }
}

/// A stream somebody is watching or recording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stream {
    /// The stream's number in the video system. An overlay is tied to it.
    pub id: u32,
    pub width: u32,
    pub height: u32,
    /// The video channel the stream shows: 1, 2, .. are the view areas, 0 is the overview (the
    /// whole sensor), as vdo-stream.h says.
    pub channel: u32,
    /// Whether the stream takes overlays. One that was asked for with `"overlays": "off"`, as
    /// `Capture` does for pictures to analyse, does not: drawing for it is wasted.
    pub overlays: bool,
}

pub struct Vdo {
    vdo: VdoLib,
    glib: GLib,
    gobject: GObject,
}

// Every call is a request to the video system of its own; the library keeps no state per thread.
unsafe impl Send for Vdo {}
unsafe impl Sync for Vdo {}

impl Vdo {
    pub fn open() -> Result<Vdo, String> {
        Ok(Vdo { vdo: VdoLib::open("libvdostream.so.1")?, glib: GLib::open("libglib-2.0.so.0")?, gobject: GObject::open("libgobject-2.0.so.0")? })
    }

    /// Copies a GError into Rust and frees it.
    unsafe fn take(&self, error: *mut GError) -> String {
        if error.is_null() {
            return "The video system gave no reason".into();
        }
        let message = if (*error).message.is_null() { String::new() } else { CStr::from_ptr((*error).message).to_string_lossy().into_owned() };
        (self.glib.g_error_free)(error);
        message
    }

    /// The streams that exist right now, by number. A stream without a size (not started yet) is
    /// left out. Asking takes long enough that it should not be done between two pictures: ask
    /// from a thread of its own, a few times a second at most.
    pub fn streams(&self) -> Result<Vec<Stream>, String> {
        unsafe {
            let mut error: *mut GError = std::ptr::null_mut();
            let list = (self.vdo.vdo_stream_get_all)(&mut error);
            if list.is_null() {
                // No stream at all is an empty list, which is a null pointer too.
                return if error.is_null() { Ok(Vec::new()) } else { Err(self.take(error)) };
            }
            let mut streams = Vec::new();
            let mut item = list;
            while !item.is_null() {
                let stream = (*item).data;
                if !stream.is_null() {
                    let id = (self.vdo.vdo_stream_get_id)(stream);
                    let mut ignored: *mut GError = std::ptr::null_mut();
                    let info = (self.vdo.vdo_stream_get_info)(stream, &mut ignored);
                    if !ignored.is_null() {
                        (self.glib.g_error_free)(ignored);
                        ignored = std::ptr::null_mut();
                    }
                    let settings = (self.vdo.vdo_stream_get_settings)(stream, &mut ignored);
                    if !ignored.is_null() {
                        (self.glib.g_error_free)(ignored);
                    }
                    let value = |map: Ptr, name: &CStr, default: u32| if map.is_null() { default } else { (self.vdo.vdo_map_get_uint32)(map, name.as_ptr(), default) };
                    // The size as it is (info), else as it was asked for (settings).
                    let width = value(info, c"width", value(settings, c"width", 0));
                    let height = value(info, c"height", value(settings, c"height", 0));
                    let channel = value(settings, c"channel", value(settings, c"input", 1));
                    // The map keeps the text; it is read before the map is given back.
                    let overlays = settings.is_null() || {
                        let text = (self.vdo.vdo_map_get_string)(settings, c"overlays".as_ptr(), std::ptr::null_mut(), c"".as_ptr());
                        text.is_null() || CStr::from_ptr(text).to_bytes() != b"off"
                    };
                    if id != 0 && width > 0 && height > 0 {
                        streams.push(Stream { id, width, height, channel, overlays });
                    }
                    for map in [info, settings] {
                        if !map.is_null() {
                            (self.gobject.g_object_unref)(map);
                        }
                    }
                    (self.gobject.g_object_unref)(stream);
                }
                item = (*item).next;
            }
            (self.glib.g_list_free)(list);
            streams.sort_by_key(|s| s.id);
            Ok(streams)
        }
    }

    /// The sizes a video channel offers (1 for the first), largest first.
    pub fn resolutions(&self, channel: u32) -> Result<Vec<(u32, u32)>, String> {
        unsafe {
            let mut error: *mut GError = std::ptr::null_mut();
            let handle = (self.vdo.vdo_channel_get)(channel, &mut error);
            if handle.is_null() {
                return Err(self.take(error));
            }
            let set = (self.vdo.vdo_channel_get_resolutions)(handle, std::ptr::null_mut(), &mut error);
            (self.gobject.g_object_unref)(handle);
            if set.is_null() {
                return Err(self.take(error));
            }
            let mut list: Vec<(u32, u32)> = std::slice::from_raw_parts((*set).resolutions.as_ptr(), (*set).count).iter().map(|[w, h]| (*w, *h)).collect();
            (self.glib.g_free)(set as Ptr);
            list.sort_by_key(|(w, h)| std::cmp::Reverse(*w as u64 * *h as u64));
            list.dedup();
            Ok(list)
        }
    }

    /// The smallest and the largest raw picture (YUV: NV12, Y800) a video channel gives. Raw
    /// pictures are scaled, so any size between the two can be asked for. The largest is what
    /// Axis recommends for the device and may be smaller than the largest encoded stream.
    pub fn raw_sizes(&self, channel: u32) -> Result<((u32, u32), (u32, u32)), String> {
        unsafe {
            let mut error: *mut GError = std::ptr::null_mut();
            let handle = (self.vdo.vdo_channel_get)(channel, &mut error);
            if handle.is_null() {
                return Err(self.take(error));
            }
            let filter = (self.vdo.vdo_map_new)();
            // VDO_FORMAT_YUV
            (self.vdo.vdo_map_set_uint32)(filter, c"format".as_ptr(), 3);
            (self.vdo.vdo_map_set_string)(filter, c"select".as_ptr(), c"minmax".as_ptr());
            let set = (self.vdo.vdo_channel_get_resolutions)(handle, filter, &mut error);
            (self.gobject.g_object_unref)(filter);
            (self.gobject.g_object_unref)(handle);
            if set.is_null() {
                return Err(self.take(error));
            }
            let list: Vec<(u32, u32)> = std::slice::from_raw_parts((*set).resolutions.as_ptr(), (*set).count).iter().map(|[w, h]| (*w, *h)).collect();
            (self.glib.g_free)(set as Ptr);
            match list[..] {
                [min, max, ..] => Ok((min, max)),
                [only] => Ok((only, only)),
                [] => Err("The video channel lists no size for raw pictures".into()),
            }
        }
    }

    /// How far the picture of a video channel is turned: 0, 90, 180 or 270 degrees.
    pub fn rotation(&self, channel: u32) -> Result<u32, String> {
        unsafe {
            let mut error: *mut GError = std::ptr::null_mut();
            let handle = (self.vdo.vdo_channel_get)(channel, &mut error);
            if handle.is_null() {
                return Err(self.take(error));
            }
            let info = (self.vdo.vdo_channel_get_info)(handle, &mut error);
            (self.gobject.g_object_unref)(handle);
            if info.is_null() {
                return Err(self.take(error));
            }
            let rotation = (self.vdo.vdo_map_get_uint32)(info, c"rotation".as_ptr(), 0);
            (self.gobject.g_object_unref)(info);
            Ok(rotation)
        }
    }

    /// The largest picture of a video channel: the camera's own resolution. A channel that does
    /// not exist offers no sizes, which is said as an error.
    pub fn picture(&self, channel: u32) -> Result<(u32, u32), String> {
        self.resolutions(channel)?.first().copied().ok_or("The video channel lists no resolution".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wanted_size_is_brought_into_what_the_channel_gives() {
        let (min, max) = ((160, 90), (1920, 1080));
        assert_eq!(fit((640, 360), min, max), (640, 360));
        assert_eq!(fit((1000, 1000), min, max), (1000, 1000));
        assert_eq!(fit((3840, 2160), min, max), (1920, 1080));
        assert_eq!(fit((5000, 3000), min, max), (1800, 1080));
        assert_eq!(fit((64, 36), min, max), (160, 90));
        assert_eq!(fit((641, 361), min, max), (640, 360));
        // A fisheye has square pictures only.
        assert_eq!(fit((1280, 720), (160, 160), (2016, 2016)), (1280, 720));
        assert_eq!(fit((0, 0), min, max), (160, 160));
    }

    #[test]
    fn says_which_library_is_missing_on_a_pc() {
        // On a build machine there is no video system. The app must hear that as a sentence.
        if let Err(why) = Vdo::open() {
            assert!(why.contains("libvdostream.so.1") || why.contains("libglib") || why.contains("libgobject"), "{why}");
        }
    }
}

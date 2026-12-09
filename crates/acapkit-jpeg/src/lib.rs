//! JPEG pictures with libjpeg-turbo (libturbojpeg.so.0), which the camera has. The library is
//! opened at run time. Signatures from turbojpeg.h of ACAP Native SDK 12.11.0; only the functions
//! that libjpeg-turbo has had since its version 1.4 are used, so an older library works too.
//!
//! The SDK holds the header but not the library itself, and Axis does not list it among the
//! libraries of an app. It was found on a device (see `reference/compatibility.md`); where it is
//! missing, [`Jpeg::open`] says so and the app goes on without pictures.
//!
//! ```no_run
//! use acapkit_jpeg::{Jpeg, Picture};
//! let mut jpeg = Jpeg::open()?;
//! let pixels = vec![0u8; 320 * 240 * 3];
//! let file = jpeg.encode(&Picture::rgb(&pixels, 320, 240), 80)?;
//! std::fs::write("picture.jpg", file).map_err(|e| e.to_string())?;
//! # Ok::<(), String>(())
//! ```
//!
//! A [`Jpeg`] holds one compressor and one decompressor. It can be sent to another thread, and
//! is used by one thread at a time (`&mut self`).

use acapkit_dl::library;
use std::ffi::{c_char, c_int, c_ulong, c_void, CStr};

/// The file name of the library on a camera.
pub const LIBRARY: &str = "libturbojpeg.so.0";

type Handle = *mut c_void;

// TJPF_* and TJSAMP_* of turbojpeg.h.
const PIXELS_RGB: c_int = 0;
const PIXELS_GRAY: c_int = 6;
const COLOUR_444: c_int = 0;
const COLOUR_420: c_int = 2;
const COLOUR_GRAY: c_int = 3;

library! {
    Lib {
        fn tjInitCompress() -> Handle;
        fn tjInitDecompress() -> Handle;
        fn tjDestroy(Handle) -> c_int;
        fn tjCompress2(Handle, *const u8, c_int, c_int, c_int, c_int, *mut *mut u8, *mut c_ulong, c_int, c_int, c_int) -> c_int;
        fn tjDecompressHeader3(Handle, *const u8, c_ulong, *mut c_int, *mut c_int, *mut c_int, *mut c_int) -> c_int;
        fn tjDecompress2(Handle, *const u8, c_ulong, *mut u8, c_int, c_int, c_int, c_int, c_int) -> c_int;
        fn tjFree(*mut u8);
        fn tjGetErrorStr() -> *mut c_char;
    }
}

/// Pixels to be made into a JPEG: where they are, and how they lie there.
#[derive(Clone, Copy, Debug)]
pub struct Picture<'a> {
    data: &'a [u8],
    width: u32,
    height: u32,
    /// Bytes from the start of a row to the start of the next.
    pitch: u32,
    gray: bool,
    fine: bool,
}

impl<'a> Picture<'a> {
    /// Three bytes a pixel: red, green, blue. Rows follow each other without a gap unless
    /// [`Picture::pitch`] says otherwise.
    pub fn rgb(data: &'a [u8], width: u32, height: u32) -> Picture<'a> {
        Picture { data, width, height, pitch: width * 3, gray: false, fine: false }
    }

    /// One byte a pixel: its brightness. The luma plane of a camera picture (NV12) is this.
    pub fn gray(data: &'a [u8], width: u32, height: u32) -> Picture<'a> {
        Picture { data, width, height, pitch: width, gray: true, fine: false }
    }

    /// Bytes from the start of a row to the start of the next, when a row is longer than its
    /// pixels.
    pub fn pitch(mut self, bytes: u32) -> Picture<'a> {
        self.pitch = bytes;
        self
    }

    /// Keeps the colour of every pixel (4:4:4) instead of one colour for four pixels (4:2:0).
    /// For text and thin coloured lines; the file is about a third larger. Nothing changes
    /// for a gray picture.
    pub fn fine(mut self) -> Picture<'a> {
        self.fine = true;
        self
    }

    fn bytes_a_pixel(&self) -> u32 {
        if self.gray {
            1
        } else {
            3
        }
    }

    /// Whether the data holds what the sizes say; the library would read beyond it otherwise.
    fn check(&self) -> Result<(), String> {
        if self.width == 0 || self.height == 0 || self.width > 65_535 || self.height > 65_535 {
            return Err(format!("A JPEG is 1 to 65535 pixels wide and high, not {} x {}", self.width, self.height));
        }
        let row = self.width as u64 * self.bytes_a_pixel() as u64;
        if (self.pitch as u64) < row {
            return Err(format!("A row of {} pixels takes {row} bytes, the pitch is only {}", self.width, self.pitch));
        }
        let needed = self.pitch as u64 * (self.height as u64 - 1) + row;
        if (self.data.len() as u64) < needed {
            return Err(format!("A picture of {} x {} takes {needed} bytes, there are only {}", self.width, self.height, self.data.len()));
        }
        Ok(())
    }
}

/// A picture read from a JPEG: three bytes a pixel (red, green, blue), rows without a gap.
#[derive(Clone, Debug, PartialEq)]
pub struct Decoded {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// The opened library with a compressor and a decompressor.
pub struct Jpeg {
    lib: Lib,
    pack: Handle,
    unpack: Handle,
}

// A TurboJPEG handle belongs to no thread; it must only not be used by two at once, which
// `&mut self` sees to.
unsafe impl Send for Jpeg {}

impl Jpeg {
    /// Opens the library. Fails on a PC and on a device without it; the sentence names the
    /// library.
    pub fn open() -> Result<Jpeg, String> {
        let lib = Lib::open(LIBRARY).map_err(|why| format!("This device has no JPEG library the app can use: {why}"))?;
        let (pack, unpack) = unsafe { ((lib.tjInitCompress)(), (lib.tjInitDecompress)()) };
        let jpeg = Jpeg { lib, pack, unpack };
        if jpeg.pack.is_null() || jpeg.unpack.is_null() {
            return Err(format!("The JPEG library could not be started: {}", jpeg.why()));
        }
        Ok(jpeg)
    }

    /// The library's last error as text.
    fn why(&self) -> String {
        let text = unsafe { (self.lib.tjGetErrorStr)() };
        if text.is_null() {
            return "no reason given".into();
        }
        unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned()
    }

    /// Makes a JPEG file of a picture. `quality` is 1 (small and coarse) to 100; 80 is a good
    /// picture, 90 a very good one.
    pub fn encode(&mut self, picture: &Picture, quality: u8) -> Result<Vec<u8>, String> {
        picture.check()?;
        let (pixels, colour) = match (picture.gray, picture.fine) {
            (true, _) => (PIXELS_GRAY, COLOUR_GRAY),
            (false, true) => (PIXELS_RGB, COLOUR_444),
            (false, false) => (PIXELS_RGB, COLOUR_420),
        };
        // The library makes the memory for the file and says how much of it is the file.
        let mut file: *mut u8 = std::ptr::null_mut();
        let mut size: c_ulong = 0;
        let failed = unsafe {
            (self.lib.tjCompress2)(self.pack, picture.data.as_ptr(), picture.width as c_int, picture.pitch as c_int, picture.height as c_int, pixels, &mut file, &mut size, colour, quality.clamp(1, 100) as c_int, 0)
        };
        let made = if failed != 0 || file.is_null() {
            Err(format!("The picture could not be made into a JPEG: {}", self.why()))
        } else {
            Ok(unsafe { std::slice::from_raw_parts(file, size as usize) }.to_vec())
        };
        if !file.is_null() {
            unsafe { (self.lib.tjFree)(file) };
        }
        made
    }

    /// The size of the picture in a JPEG file, without reading the picture: (width, height).
    pub fn size(&mut self, file: &[u8]) -> Result<(u32, u32), String> {
        let (mut width, mut height, mut colour, mut space) = (0 as c_int, 0 as c_int, 0 as c_int, 0 as c_int);
        let failed = unsafe { (self.lib.tjDecompressHeader3)(self.unpack, file.as_ptr(), file.len() as c_ulong, &mut width, &mut height, &mut colour, &mut space) };
        if failed != 0 || width <= 0 || height <= 0 {
            return Err(format!("This is not a JPEG the camera can read: {}", self.why()));
        }
        Ok((width as u32, height as u32))
    }

    /// Reads the picture of a JPEG file, at most `most` pixels in all: a file from outside can
    /// claim any size.
    pub fn decode(&mut self, file: &[u8], most: u64) -> Result<Decoded, String> {
        let (width, height) = self.size(file)?;
        if width as u64 * height as u64 > most {
            return Err(format!("The picture is {width} x {height}, which is more than the {most} pixels allowed"));
        }
        let mut data = vec![0u8; width as usize * height as usize * 3];
        let failed = unsafe { (self.lib.tjDecompress2)(self.unpack, file.as_ptr(), file.len() as c_ulong, data.as_mut_ptr(), width as c_int, (width * 3) as c_int, height as c_int, PIXELS_RGB, 0) };
        if failed != 0 {
            return Err(format!("The JPEG could not be read: {}", self.why()));
        }
        Ok(Decoded { data, width, height })
    }
}

impl Drop for Jpeg {
    fn drop(&mut self) {
        for handle in [self.pack, self.unpack] {
            if !handle.is_null() {
                unsafe { (self.lib.tjDestroy)(handle) };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_whose_data_is_too_short_is_refused_before_the_library_sees_it() {
        let data = vec![0u8; 10 * 10 * 3];
        assert!(Picture::rgb(&data, 10, 10).check().is_ok());
        assert!(Picture::rgb(&data, 10, 11).check().unwrap_err().contains("there are only 300"));
        assert!(Picture::rgb(&data, 10, 5).pitch(20).check().unwrap_err().contains("the pitch is only 20"));
        // A longer row than its pixels: the last row needs only its pixels.
        assert!(Picture::rgb(&data, 8, 10).pitch(30).check().is_ok());
        assert!(Picture::gray(&data, 30, 10).check().is_ok());
        assert!(Picture::rgb(&data, 0, 10).check().is_err());
    }

    #[test]
    fn without_the_library_opening_says_which_one_is_missing() {
        match Jpeg::open() {
            Err(why) => assert!(why.contains(LIBRARY), "{why}"),
            // On a machine that has it: a picture comes back nearly as it went in.
            Ok(mut jpeg) => {
                let pixels: Vec<u8> = (0..64 * 48 * 3).map(|i| ((i / 3) % 64 * 4) as u8).collect();
                let file = jpeg.encode(&Picture::rgb(&pixels, 64, 48).fine(), 95).unwrap();
                assert_eq!(&file[..2], &[0xff, 0xd8]);
                assert_eq!(jpeg.size(&file).unwrap(), (64, 48));
                let back = jpeg.decode(&file, 1 << 20).unwrap();
                assert!(back.data.iter().zip(&pixels).all(|(a, b)| a.abs_diff(*b) < 16));
                assert!(jpeg.decode(&file, 100).is_err());
                assert!(jpeg.size(b"not a picture").is_err());
            }
        }
    }
}

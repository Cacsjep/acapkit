//! Drawing with cairo (libcairo.so.2), which every camera has. Signatures from cairo/cairo.h of
//! ACAP Native SDK 12.11.0. The library is opened at run time.
//!
//! [`Cairo::draw`] gives a transparent [`Canvas`] of a size in pixels, lets a closure draw on it,
//! and returns the [`Picture`]: rows of pixels as an overlay wants them (alpha in the highest
//! byte, colours multiplied by alpha).
//!
//! ```no_run
//! let cairo = acapkit_cairo::Cairo::open()?;
//! let badge = cairo.draw(240, 60, |c| {
//!     c.color(0.0, 0.0, 0.0, 0.6);
//!     c.round_rect(0.0, 0.0, 240.0, 60.0, 30.0);
//!     c.fill();
//!     c.color(1.0, 1.0, 1.0, 1.0);
//!     c.text_in(0.0, 0.0, 240.0, 60.0, 28.0, true, "Recording");
//! })?;
//! # Ok::<(), String>(())
//! ```

use acapkit_dl::library;
use std::ffi::{c_char, c_int, c_void, CString};

type Ptr = *mut c_void;

const FORMAT_ARGB32: c_int = 0;
const OPERATOR_SOURCE: c_int = 1;
const OPERATOR_OVER: c_int = 2;
const SLANT_NORMAL: c_int = 0;
const WEIGHT_NORMAL: c_int = 0;
const WEIGHT_BOLD: c_int = 1;
const LINE_JOIN_ROUND: c_int = 1;

/// cairo_font_extents_t
#[repr(C)]
#[derive(Default)]
struct FontExtents {
    ascent: f64,
    descent: f64,
    height: f64,
    max_x_advance: f64,
    max_y_advance: f64,
}

/// cairo_text_extents_t
#[repr(C)]
#[derive(Default)]
struct TextExtents {
    x_bearing: f64,
    y_bearing: f64,
    width: f64,
    height: f64,
    x_advance: f64,
    y_advance: f64,
}

library! {
    Lib {
        fn cairo_image_surface_create(c_int, c_int, c_int) -> Ptr;
        fn cairo_image_surface_get_data(Ptr) -> *mut u8;
        fn cairo_image_surface_get_stride(Ptr) -> c_int;
        fn cairo_surface_flush(Ptr);
        fn cairo_surface_status(Ptr) -> c_int;
        fn cairo_surface_destroy(Ptr);
        fn cairo_create(Ptr) -> Ptr;
        fn cairo_destroy(Ptr);
        fn cairo_status(Ptr) -> c_int;
        fn cairo_set_operator(Ptr, c_int);
        fn cairo_set_source_rgba(Ptr, f64, f64, f64, f64);
        fn cairo_paint(Ptr);
        fn cairo_new_sub_path(Ptr);
        fn cairo_move_to(Ptr, f64, f64);
        fn cairo_line_to(Ptr, f64, f64);
        fn cairo_arc(Ptr, f64, f64, f64, f64, f64);
        fn cairo_close_path(Ptr);
        fn cairo_fill(Ptr);
        fn cairo_stroke(Ptr);
        fn cairo_stroke_preserve(Ptr);
        fn cairo_set_line_width(Ptr, f64);
        fn cairo_set_line_join(Ptr, c_int);
        fn cairo_select_font_face(Ptr, *const c_char, c_int, c_int);
        fn cairo_set_font_size(Ptr, f64);
        fn cairo_font_extents(Ptr, *mut FontExtents);
        fn cairo_text_extents(Ptr, *const c_char, *mut TextExtents);
        fn cairo_show_text(Ptr, *const c_char);
    }
}

/// A drawing that is done: `width` x `height` pixels, row after row. A pixel is a word with alpha
/// in the highest byte, then red, green, blue, each colour already multiplied by alpha.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
}

pub struct Cairo(Lib);

// cairo keeps no state between calls here: every drawing has a surface and a context of its own.
unsafe impl Send for Cairo {}
unsafe impl Sync for Cairo {}

/// What a closure draws on. Lengths are pixels, the origin is the top left corner, colours and
/// alpha go from 0 to 1. Shapes are first laid out (`rect`, `circle`, `line`, ...) and then
/// filled or stroked with the colour set last.
pub struct Canvas<'a> {
    c: &'a Lib,
    cr: Ptr,
}

impl Cairo {
    pub fn open() -> Result<Cairo, String> {
        Ok(Cairo(Lib::open("libcairo.so.2")?))
    }

    /// Draws into a new transparent picture. A size of nothing is drawn as one pixel.
    pub fn draw(&self, width: u32, height: u32, paint: impl FnOnce(&mut Canvas)) -> Result<Picture, String> {
        let (width, height) = (width.clamp(1, 8192), height.clamp(1, 8192));
        let c = &self.0;
        unsafe {
            let surface = (c.cairo_image_surface_create)(FORMAT_ARGB32, width as c_int, height as c_int);
            let cr = (c.cairo_create)(surface);
            (c.cairo_set_operator)(cr, OPERATOR_SOURCE);
            (c.cairo_set_source_rgba)(cr, 0.0, 0.0, 0.0, 0.0);
            (c.cairo_paint)(cr);
            (c.cairo_set_operator)(cr, OPERATOR_OVER);
            (c.cairo_set_line_join)(cr, LINE_JOIN_ROUND);
            (c.cairo_select_font_face)(cr, c"sans-serif".as_ptr(), SLANT_NORMAL, WEIGHT_NORMAL);
            paint(&mut Canvas { c, cr });
            let mut status = (c.cairo_status)(cr);
            (c.cairo_destroy)(cr);
            if status == 0 {
                status = (c.cairo_surface_status)(surface);
            }
            let result = if status == 0 {
                // Before the pixels are read, cairo must have written them.
                (c.cairo_surface_flush)(surface);
                let (data, stride) = ((c.cairo_image_surface_get_data)(surface), (c.cairo_image_surface_get_stride)(surface) as usize);
                let mut pixels = vec![0u32; width as usize * height as usize];
                // cairo's rows may be longer than the picture is wide.
                for y in 0..height as usize {
                    std::ptr::copy_nonoverlapping(data.add(y * stride), pixels.as_mut_ptr().add(y * width as usize) as *mut u8, width as usize * 4);
                }
                Ok(Picture { width, height, pixels })
            } else {
                Err(format!("cairo could not draw a {width} x {height} picture (status {status})"))
            };
            (c.cairo_surface_destroy)(surface);
            result
        }
    }
}

impl Canvas<'_> {
    /// The colour for what is filled, stroked or written next.
    pub fn color(&mut self, red: f64, green: f64, blue: f64, alpha: f64) {
        unsafe { (self.c.cairo_set_source_rgba)(self.cr, red, green, blue, alpha) }
    }

    /// The colour from "#rrggbb" or "#rrggbbaa". Anything else is magenta, so that a mistake shows.
    pub fn hex(&mut self, text: &str) {
        let [r, g, b, a] = parse_hex(text).unwrap_or([1.0, 0.0, 1.0, 1.0]);
        self.color(r, g, b, a);
    }

    /// Makes the whole picture transparent again.
    pub fn clear(&mut self) {
        unsafe {
            (self.c.cairo_set_operator)(self.cr, OPERATOR_SOURCE);
            (self.c.cairo_set_source_rgba)(self.cr, 0.0, 0.0, 0.0, 0.0);
            (self.c.cairo_paint)(self.cr);
            (self.c.cairo_set_operator)(self.cr, OPERATOR_OVER);
        }
    }

    pub fn rect(&mut self, x: f64, y: f64, width: f64, height: f64) {
        self.polygon(&[(x, y), (x + width, y), (x + width, y + height), (x, y + height)]);
    }

    /// A rectangle with round corners. The radius is at most half the shorter side.
    pub fn round_rect(&mut self, x: f64, y: f64, width: f64, height: f64, radius: f64) {
        let r = radius.max(0.0).min(width / 2.0).min(height / 2.0);
        let quarter = std::f64::consts::FRAC_PI_2;
        unsafe {
            (self.c.cairo_new_sub_path)(self.cr);
            (self.c.cairo_arc)(self.cr, x + width - r, y + r, r, -quarter, 0.0);
            (self.c.cairo_arc)(self.cr, x + width - r, y + height - r, r, 0.0, quarter);
            (self.c.cairo_arc)(self.cr, x + r, y + height - r, r, quarter, 2.0 * quarter);
            (self.c.cairo_arc)(self.cr, x + r, y + r, r, 2.0 * quarter, 3.0 * quarter);
            (self.c.cairo_close_path)(self.cr);
        }
    }

    pub fn circle(&mut self, x: f64, y: f64, radius: f64) {
        unsafe {
            (self.c.cairo_new_sub_path)(self.cr);
            (self.c.cairo_arc)(self.cr, x, y, radius.max(0.0), 0.0, 2.0 * std::f64::consts::PI);
            (self.c.cairo_close_path)(self.cr);
        }
    }

    /// An open line through the points.
    pub fn line(&mut self, points: &[(f64, f64)]) {
        unsafe {
            (self.c.cairo_new_sub_path)(self.cr);
            for (i, (x, y)) in points.iter().enumerate() {
                if i == 0 {
                    (self.c.cairo_move_to)(self.cr, *x, *y);
                } else {
                    (self.c.cairo_line_to)(self.cr, *x, *y);
                }
            }
        }
    }

    /// A closed shape through the points.
    pub fn polygon(&mut self, points: &[(f64, f64)]) {
        self.line(points);
        unsafe { (self.c.cairo_close_path)(self.cr) }
    }

    /// Fills what was laid out, and forgets it.
    pub fn fill(&mut self) {
        unsafe { (self.c.cairo_fill)(self.cr) }
    }

    /// Draws the outline of what was laid out, and forgets it. Half of the line lies outside the
    /// shape: lay a shape out smaller by half the width to keep its outline inside.
    pub fn stroke(&mut self, width: f64) {
        unsafe {
            (self.c.cairo_set_line_width)(self.cr, width);
            (self.c.cairo_stroke)(self.cr);
        }
    }

    /// Draws the outline and keeps the shape, to fill it afterwards (set another colour between).
    pub fn stroke_keep(&mut self, width: f64) {
        unsafe {
            (self.c.cairo_set_line_width)(self.cr, width);
            (self.c.cairo_stroke_preserve)(self.cr);
        }
    }

    fn font(&mut self, size: f64, bold: bool) {
        unsafe {
            (self.c.cairo_select_font_face)(self.cr, c"sans-serif".as_ptr(), SLANT_NORMAL, if bold { WEIGHT_BOLD } else { WEIGHT_NORMAL });
            (self.c.cairo_set_font_size)(self.cr, size.max(1.0));
        }
    }

    /// How wide a text is and how high its line, in pixels.
    pub fn text_size(&mut self, size: f64, bold: bool, text: &str) -> (f64, f64) {
        self.font(size, bold);
        let text = c_text(text);
        let (mut t, mut f) = (TextExtents::default(), FontExtents::default());
        unsafe {
            (self.c.cairo_text_extents)(self.cr, text.as_ptr(), &mut t);
            (self.c.cairo_font_extents)(self.cr, &mut f);
        }
        (t.x_advance, f.ascent + f.descent)
    }

    /// Writes a line of text with its top left corner at (x, y).
    pub fn text(&mut self, x: f64, y: f64, size: f64, bold: bool, text: &str) {
        self.font(size, bold);
        let text = c_text(text);
        let mut f = FontExtents::default();
        unsafe {
            (self.c.cairo_font_extents)(self.cr, &mut f);
            // cairo wants the baseline.
            (self.c.cairo_move_to)(self.cr, x, y + f.ascent);
            (self.c.cairo_show_text)(self.cr, text.as_ptr());
        }
    }

    /// Writes a line of text in the middle of a box. A text that is too wide is written smaller
    /// until it fits, down to 6 pixels. Returns the size it was written in.
    #[allow(clippy::too_many_arguments)]
    pub fn text_in(&mut self, x: f64, y: f64, width: f64, height: f64, size: f64, bold: bool, text: &str) -> f64 {
        let label = c_text(text);
        let mut size = size.max(6.0);
        let (mut t, mut f) = (TextExtents::default(), FontExtents::default());
        loop {
            self.font(size, bold);
            unsafe { (self.c.cairo_text_extents)(self.cr, label.as_ptr(), &mut t) };
            if t.width <= width || size <= 6.0 {
                break;
            }
            size = (size - 1.0).max(6.0);
        }
        unsafe {
            (self.c.cairo_font_extents)(self.cr, &mut f);
            (self.c.cairo_move_to)(self.cr, x + (width - t.width) / 2.0 - t.x_bearing, y + (height + f.ascent - f.descent) / 2.0);
            (self.c.cairo_show_text)(self.cr, label.as_ptr());
        }
        size
    }
}

/// A text for C: it ends at the first zero byte, so those become spaces.
fn c_text(text: &str) -> CString {
    CString::new(text.replace('\0', " ")).unwrap_or_default()
}

/// "#rrggbb" or "#rrggbbaa" as red, green, blue, alpha from 0 to 1.
pub fn parse_hex(text: &str) -> Option<[f64; 4]> {
    let digits = text.strip_prefix('#')?;
    if !(digits.len() == 6 || digits.len() == 8) || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let part = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).map(|n| n as f64 / 255.0).ok();
    Some([part(0)?, part(2)?, part(4)?, if digits.len() == 8 { part(6)? } else { 1.0 }])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_colours() {
        assert_eq!(parse_hex("#ff0000"), Some([1.0, 0.0, 0.0, 1.0]));
        assert_eq!(parse_hex("#00ff0080").map(|c| (c[1], (c[3] * 100.0).round())), Some((1.0, 50.0)));
        for wrong in ["", "ff0000", "#ff00", "#gg0000", "#ff00000", "#äöü"] {
            assert_eq!(parse_hex(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn draws_where_the_library_is() {
        // A build machine may or may not have cairo. Where it has, a filled picture is checked.
        let Ok(cairo) = Cairo::open() else { return };
        let picture = cairo
            .draw(4, 2, |c| {
                c.color(1.0, 0.0, 0.0, 1.0);
                c.rect(0.0, 0.0, 2.0, 2.0);
                c.fill();
            })
            .unwrap();
        assert_eq!((picture.width, picture.height, picture.pixels.len()), (4, 2, 8));
        assert_eq!(picture.pixels[0], 0xffff0000, "red, not see-through");
        assert_eq!(picture.pixels[3], 0, "untouched pixels are see-through");
    }
}

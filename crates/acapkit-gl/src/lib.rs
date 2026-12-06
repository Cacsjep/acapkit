//! Drawing into the camera's video with its GPU (EGL and OpenGL ES 3: libEGL.so.1, libGLESv2.so.2).
//! Signatures from the Khronos headers EGL/egl.h, EGL/eglext.h and GLES3/gl3.h. The libraries are
//! opened at run time.
//!
//! Two levels:
//!
//! - [`Stage`] is what an app normally uses. It has an area of the picture, given as fractions,
//!   and keeps one overlay over that area on every stream of a video channel, each in that
//!   stream's own pixels, also on streams that start later. [`Stage::draw`] runs a closure once
//!   per stream with the GPU aimed at that stream's overlay.
//! - [`Gl`] is the GPU itself: a context without a window, programs made of a fragment shader,
//!   textures filled from bytes (such as the planes of a camera picture from `acapkit-vdo`), and
//!   overlay buffers as targets.
//!
//! The app needs `.overlay()` and `.group("gpu")` on its `App`.
//!
//! ```no_run
//! use acapkit_gl::{Area, Stage, Texel};
//! // Everything of a stage happens on the thread that opened it.
//! let mut stage = Stage::open(1)?;
//! stage.set_area(Area { x: 0.25, y: 0.25, width: 0.5, height: 0.5 });
//! let invert = stage.gl().program("uniform sampler2D picture;
//! void main() { color = vec4(vec3(1.0 - texture(picture, uv).r), 1.0); }")?;
//! let luma = stage.gl().texture(Texel::One, 640, 360)?;
//! // Per picture: stage.gl().upload(&luma, plane.data, plane.pitch)?; then
//! stage.draw(|gl, _width, _height| {
//!     gl.sampler(&invert, c"picture", 0);
//!     gl.paint(&invert, &[&luma]);
//!     Ok(())
//! })?;
//! # Ok::<(), String>(())
//! ```
//!
//! Measured in video_acap on an AXIS P3265-V (ARTPEC-8, AXIS OS 12.11): the wait for the GPU
//! before the buffers are shown costs 14 to 19 ms of every picture at 1920 x 1080 whatever is
//! drawn, so 25 pictures a second are fine and 50 are not. `Stage::draw` waits once for all streams.

mod stage;

pub use acapkit_axo::Format;
pub use stage::{Area, Drawn, Stage};

use acapkit_dl::library;
use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};

type Ptr = *mut c_void;

library! {
    Egl {
        fn eglGetDisplay(Ptr) -> Ptr;
        fn eglInitialize(Ptr, *mut c_int, *mut c_int) -> c_uint;
        fn eglBindAPI(c_uint) -> c_uint;
        fn eglChooseConfig(Ptr, *const c_int, *mut Ptr, c_int, *mut c_int) -> c_uint;
        fn eglCreateContext(Ptr, Ptr, Ptr, *const c_int) -> Ptr;
        fn eglCreatePbufferSurface(Ptr, Ptr, *const c_int) -> Ptr;
        fn eglMakeCurrent(Ptr, Ptr, Ptr, Ptr) -> c_uint;
        fn eglDestroyContext(Ptr, Ptr) -> c_uint;
        fn eglDestroySurface(Ptr, Ptr) -> c_uint;
        fn eglGetError() -> c_int;
        fn eglGetProcAddress(*const c_char) -> Ptr;
    }
}

library! {
    Gles {
        fn glGetString(c_uint) -> *const c_char;
        fn glGetError() -> c_uint;
        fn glGenTextures(c_int, *mut c_uint);
        fn glBindTexture(c_uint, c_uint);
        fn glActiveTexture(c_uint);
        fn glTexParameteri(c_uint, c_uint, c_int);
        fn glTexImage2D(c_uint, c_int, c_int, c_int, c_int, c_int, c_uint, c_uint, *const c_void);
        fn glTexSubImage2D(c_uint, c_int, c_int, c_int, c_int, c_int, c_uint, c_uint, *const c_void);
        fn glPixelStorei(c_uint, c_int);
        fn glDeleteTextures(c_int, *const c_uint);
        fn glGenFramebuffers(c_int, *mut c_uint);
        fn glBindFramebuffer(c_uint, c_uint);
        fn glFramebufferTexture2D(c_uint, c_uint, c_uint, c_uint, c_int);
        fn glCheckFramebufferStatus(c_uint) -> c_uint;
        fn glDeleteFramebuffers(c_int, *const c_uint);
        fn glViewport(c_int, c_int, c_int, c_int);
        fn glClearColor(f32, f32, f32, f32);
        fn glClear(c_uint);
        fn glCreateShader(c_uint) -> c_uint;
        fn glShaderSource(c_uint, c_int, *const *const c_char, *const c_int);
        fn glCompileShader(c_uint);
        fn glGetShaderiv(c_uint, c_uint, *mut c_int);
        fn glGetShaderInfoLog(c_uint, c_int, *mut c_int, *mut c_char);
        fn glDeleteShader(c_uint);
        fn glCreateProgram() -> c_uint;
        fn glAttachShader(c_uint, c_uint);
        fn glBindAttribLocation(c_uint, c_uint, *const c_char);
        fn glLinkProgram(c_uint);
        fn glGetProgramiv(c_uint, c_uint, *mut c_int);
        fn glGetProgramInfoLog(c_uint, c_int, *mut c_int, *mut c_char);
        fn glDeleteProgram(c_uint);
        fn glUseProgram(c_uint);
        fn glGetUniformLocation(c_uint, *const c_char) -> c_int;
        fn glUniform1f(c_int, f32);
        fn glUniform2f(c_int, f32, f32);
        fn glUniform3f(c_int, f32, f32, f32);
        fn glUniform4f(c_int, f32, f32, f32, f32);
        fn glUniform1i(c_int, c_int);
        fn glGenBuffers(c_int, *mut c_uint);
        fn glBindBuffer(c_uint, c_uint);
        fn glBufferData(c_uint, isize, *const c_void, c_uint);
        fn glVertexAttribPointer(c_uint, c_int, c_uint, u8, c_int, *const c_void);
        fn glEnableVertexAttribArray(c_uint);
        fn glDrawArrays(c_uint, c_int, c_int);
        fn glFinish();
    }
}

const EGL_OPENGL_ES_API: c_uint = 0x30A0;
const EGL_SURFACE_TYPE: c_int = 0x3033;
const EGL_PBUFFER_BIT: c_int = 0x0001;
const EGL_RENDERABLE_TYPE: c_int = 0x3040;
const EGL_OPENGL_ES3_BIT: c_int = 0x0040;
const EGL_NONE: c_int = 0x3038;
const EGL_CONTEXT_CLIENT_VERSION: c_int = 0x3098;
const EGL_WIDTH: c_int = 0x3057;
const EGL_HEIGHT: c_int = 0x3056;
const EGL_LINUX_DMA_BUF_EXT: c_uint = 0x3270;
const EGL_LINUX_DRM_FOURCC_EXT: c_int = 0x3271;
const EGL_DMA_BUF_PLANE0_FD_EXT: c_int = 0x3272;
const EGL_DMA_BUF_PLANE0_OFFSET_EXT: c_int = 0x3273;
const EGL_DMA_BUF_PLANE0_PITCH_EXT: c_int = 0x3274;
const EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT: c_int = 0x3443;
const EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT: c_int = 0x3444;

const RENDERER: c_uint = 0x1F01;
const UNPACK_ROW_LENGTH: c_uint = 0x0CF2;
const UNPACK_ALIGNMENT: c_uint = 0x0CF5;
const TEXTURE_2D: c_uint = 0x0DE1;
const TEXTURE0: c_uint = 0x84C0;
const TEXTURE_MAG_FILTER: c_uint = 0x2800;
const TEXTURE_MIN_FILTER: c_uint = 0x2801;
const TEXTURE_WRAP_S: c_uint = 0x2802;
const TEXTURE_WRAP_T: c_uint = 0x2803;
const LINEAR: c_int = 0x2601;
const CLAMP_TO_EDGE: c_int = 0x812F;
const RGBA: c_uint = 0x1908;
const RGBA8: c_uint = 0x8058;
const RED: c_uint = 0x1903;
const R8: c_uint = 0x8229;
const RG: c_uint = 0x8227;
const RG8: c_uint = 0x822B;
const UNSIGNED_BYTE: c_uint = 0x1401;
const FRAMEBUFFER: c_uint = 0x8D40;
const COLOR_ATTACHMENT0: c_uint = 0x8CE0;
const FRAMEBUFFER_COMPLETE: c_uint = 0x8CD5;
const COLOR_BUFFER_BIT: c_uint = 0x4000;
const VERTEX_SHADER: c_uint = 0x8B31;
const FRAGMENT_SHADER: c_uint = 0x8B30;
const COMPILE_STATUS: c_uint = 0x8B81;
const LINK_STATUS: c_uint = 0x8B82;
const ARRAY_BUFFER: c_uint = 0x8892;
const STATIC_DRAW: c_uint = 0x88E4;
const FLOAT: c_uint = 0x1406;
const TRIANGLE_STRIP: c_uint = 0x0005;

type CreateImage = unsafe extern "C" fn(Ptr, Ptr, c_uint, Ptr, *const c_int) -> Ptr;
type DestroyImage = unsafe extern "C" fn(Ptr, Ptr) -> c_uint;
type ImageTargetTexture = unsafe extern "C" fn(c_uint, Ptr);

/// Every program has this vertex shader: one rectangle over the whole target.
const VERTEX: &str = "#version 300 es
in vec2 pos;
out vec2 uv;
void main() {
  // Row 0 of an overlay buffer is the top of the picture and y = -1 of the framebuffer.
  uv = pos * 0.5 + 0.5;
  gl_Position = vec4(pos, 0.0, 1.0);
}";

/// What [`Gl::program`] puts before the fragment shader an app writes.
const FRAGMENT_HEAD: &str = "#version 300 es
precision highp float;
in vec2 uv;
out vec4 color;
";

/// What one pixel of a texture holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Texel {
    /// One byte, read in a shader as `.r`: brightness, or any single plane.
    One,
    /// Two bytes, read as `.r` and `.g`: the colour plane of an NV12 picture (cb, cr).
    Two,
    /// Four bytes: red, green, blue, alpha.
    Four,
}

impl Texel {
    fn bytes(self) -> usize {
        match self {
            Texel::One => 1,
            Texel::Two => 2,
            Texel::Four => 4,
        }
    }
    fn formats(self) -> (c_uint, c_uint) {
        match self {
            Texel::One => (R8, RED),
            Texel::Two => (RG8, RG),
            Texel::Four => (RGBA8, RGBA),
        }
    }
}

/// A picture on the GPU that shaders read. Give it back with [`Gl::drop_texture`].
#[derive(Debug)]
pub struct Texture {
    id: c_uint,
    pub texel: Texel,
    pub width: u32,
    pub height: u32,
}

/// A fragment shader, compiled. Give it back with [`Gl::drop_program`].
#[derive(Debug)]
pub struct Program(c_uint);

/// An overlay buffer as what the GPU draws into: the dma-buf as an EGL image, a texture of it,
/// and a framebuffer with that texture as its colour. Give it back with [`Gl::release`].
#[derive(Debug)]
pub struct Target {
    image: Ptr,
    texture: c_uint,
    framebuffer: c_uint,
    /// Whether the padding of the buffer still has to be made see-through.
    fresh: std::cell::Cell<bool>,
}

/// A texture that programs draw into, for work in two steps: an expensive program runs once at
/// a small size into a canvas, and a cheap one scales the canvas onto every stream. Read it
/// through `texture`. Give it back with [`Gl::drop_canvas`].
#[derive(Debug)]
pub struct Canvas {
    pub texture: Texture,
    framebuffer: c_uint,
}

/// The GPU, with a context that is current on the thread that made it. A context belongs to its
/// thread: create, use and drop a `Gl` on one thread (it is neither `Send` nor `Sync`).
pub struct Gl {
    egl: Egl,
    gl: Gles,
    display: Ptr,
    context: Ptr,
    surface: Ptr,
    create_image: Option<CreateImage>,
    destroy_image: Option<DestroyImage>,
    image_target_texture: Option<ImageTargetTexture>,
}

impl Gl {
    /// Creates an OpenGL ES 3 context without a window and makes it current on this thread. The
    /// error is a sentence that names what is missing.
    pub fn new() -> Result<Gl, String> {
        let egl = Egl::open("libEGL.so.1")?;
        let gl = Gles::open("libGLESv2.so.2")?;
        unsafe {
            let fail = |what: &str| format!("The GPU could not be used: {what} failed (EGL error 0x{:04x})", (egl.eglGetError)());
            let display = (egl.eglGetDisplay)(std::ptr::null_mut());
            if display.is_null() {
                return Err(fail("eglGetDisplay"));
            }
            // The display stays initialized for the life of the process; EGL counts nothing here.
            if (egl.eglInitialize)(display, std::ptr::null_mut(), std::ptr::null_mut()) == 0 {
                return Err(fail("eglInitialize"));
            }
            if (egl.eglBindAPI)(EGL_OPENGL_ES_API) == 0 {
                return Err(fail("eglBindAPI"));
            }
            let config_attribs = [EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT, EGL_NONE];
            let mut config: Ptr = std::ptr::null_mut();
            let mut count = 0;
            if (egl.eglChooseConfig)(display, config_attribs.as_ptr(), &mut config, 1, &mut count) == 0 || count < 1 {
                return Err(fail("eglChooseConfig (OpenGL ES 3 with a pbuffer)"));
            }
            let context_attribs = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
            let context = (egl.eglCreateContext)(display, config, std::ptr::null_mut(), context_attribs.as_ptr());
            if context.is_null() {
                return Err(fail("eglCreateContext"));
            }
            let surface_attribs = [EGL_WIDTH, 1, EGL_HEIGHT, 1, EGL_NONE];
            let surface = (egl.eglCreatePbufferSurface)(display, config, surface_attribs.as_ptr());
            if surface.is_null() {
                let e = fail("eglCreatePbufferSurface");
                (egl.eglDestroyContext)(display, context);
                return Err(e);
            }
            if (egl.eglMakeCurrent)(display, surface, surface, context) == 0 {
                let e = fail("eglMakeCurrent");
                (egl.eglDestroySurface)(display, surface);
                (egl.eglDestroyContext)(display, context);
                return Err(e);
            }
            let proc = |name: &CStr| (egl.eglGetProcAddress)(name.as_ptr());
            let create_image = proc(c"eglCreateImageKHR");
            let destroy_image = proc(c"eglDestroyImageKHR");
            let image_target_texture = proc(c"glEGLImageTargetTexture2DOES");
            let made = Gl {
                create_image: (!create_image.is_null()).then(|| std::mem::transmute::<Ptr, CreateImage>(create_image)),
                destroy_image: (!destroy_image.is_null()).then(|| std::mem::transmute::<Ptr, DestroyImage>(destroy_image)),
                image_target_texture: (!image_target_texture.is_null()).then(|| std::mem::transmute::<Ptr, ImageTargetTexture>(image_target_texture)),
                egl,
                gl,
                display,
                context,
                surface,
            };
            // The one rectangle every program draws, as vertex attribute 0.
            static QUAD: [f32; 8] = [-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0];
            let g = &made.gl;
            let mut buffer = 0;
            (g.glGenBuffers)(1, &mut buffer);
            (g.glBindBuffer)(ARRAY_BUFFER, buffer);
            (g.glBufferData)(ARRAY_BUFFER, std::mem::size_of_val(&QUAD) as isize, QUAD.as_ptr() as *const c_void, STATIC_DRAW);
            (g.glVertexAttribPointer)(0, 2, FLOAT, 0, 0, std::ptr::null());
            (g.glEnableVertexAttribArray)(0);
            (g.glPixelStorei)(UNPACK_ALIGNMENT, 1);
            made.check("setting up the GPU")?;
            Ok(made)
        }
    }

    /// The name of the GPU, as its driver gives it.
    pub fn renderer(&self) -> String {
        unsafe {
            let text = (self.gl.glGetString)(RENDERER);
            if text.is_null() {
                String::new()
            } else {
                CStr::from_ptr(text).to_string_lossy().into_owned()
            }
        }
    }

    /// The first pending OpenGL error, as an Err that names what was being done.
    pub fn check(&self, what: &str) -> Result<(), String> {
        let code = unsafe { (self.gl.glGetError)() };
        if code == 0 {
            return Ok(());
        }
        // Empty the queue, so the next check reports its own error.
        while unsafe { (self.gl.glGetError)() } != 0 {}
        Err(format!("The GPU refused {what} (OpenGL error 0x{code:04x})"))
    }

    /// Compiles a fragment shader in the OpenGL ES 3 shading language. Before it come the
    /// version, `precision highp float`, `in vec2 uv` (0, 0 at the top left of the target and
    /// 1, 1 at its bottom right) and `out vec4 color`: write the uniforms and `main`. An error
    /// carries the compiler's own words.
    pub fn program(&self, fragment: &str) -> Result<Program, String> {
        unsafe {
            let g = &self.gl;
            let vs = self.shader(VERTEX_SHADER, VERTEX)?;
            let fs = match self.shader(FRAGMENT_SHADER, &format!("{FRAGMENT_HEAD}{fragment}")) {
                Ok(fs) => fs,
                Err(e) => {
                    (g.glDeleteShader)(vs);
                    return Err(e);
                }
            };
            let program = (g.glCreateProgram)();
            (g.glAttachShader)(program, vs);
            (g.glAttachShader)(program, fs);
            (g.glBindAttribLocation)(program, 0, c"pos".as_ptr());
            (g.glLinkProgram)(program);
            (g.glDeleteShader)(vs);
            (g.glDeleteShader)(fs);
            let mut ok = 0;
            (g.glGetProgramiv)(program, LINK_STATUS, &mut ok);
            if ok == 0 {
                let mut log = vec![0u8; 1024];
                let mut length = 0;
                (g.glGetProgramInfoLog)(program, log.len() as c_int, &mut length, log.as_mut_ptr() as *mut c_char);
                (g.glDeleteProgram)(program);
                return Err(format!("The shader does not link: {}", String::from_utf8_lossy(&log[..length.clamp(0, 1024) as usize]).trim()));
            }
            Ok(Program(program))
        }
    }

    unsafe fn shader(&self, kind: c_uint, source: &str) -> Result<c_uint, String> {
        let g = &self.gl;
        let text = CString::new(source).map_err(|_| "The shader holds a zero byte".to_string())?;
        let shader = (g.glCreateShader)(kind);
        let pointer = text.as_ptr();
        (g.glShaderSource)(shader, 1, &pointer, std::ptr::null());
        (g.glCompileShader)(shader);
        let mut ok = 0;
        (g.glGetShaderiv)(shader, COMPILE_STATUS, &mut ok);
        if ok == 0 {
            let mut log = vec![0u8; 1024];
            let mut length = 0;
            (g.glGetShaderInfoLog)(shader, log.len() as c_int, &mut length, log.as_mut_ptr() as *mut c_char);
            (g.glDeleteShader)(shader);
            return Err(format!("The shader does not compile: {}", String::from_utf8_lossy(&log[..length.clamp(0, 1024) as usize]).trim()));
        }
        Ok(shader)
    }

    pub fn drop_program(&self, program: Program) {
        unsafe { (self.gl.glDeleteProgram)(program.0) };
    }

    /// Sets a uniform of one to four floats (`float`, `vec2`, `vec3`, `vec4`). A name the shader
    /// does not use is left alone.
    pub fn set(&self, program: &Program, name: &CStr, value: &[f32]) {
        unsafe {
            let g = &self.gl;
            (g.glUseProgram)(program.0);
            let at = (g.glGetUniformLocation)(program.0, name.as_ptr());
            match *value {
                [a] => (g.glUniform1f)(at, a),
                [a, b] => (g.glUniform2f)(at, a, b),
                [a, b, c] => (g.glUniform3f)(at, a, b, c),
                [a, b, c, d] => (g.glUniform4f)(at, a, b, c, d),
                _ => {}
            }
        }
    }

    /// Says which of the textures given to [`Gl::paint`] a `sampler2D` of the shader reads: 0 is
    /// the first.
    pub fn sampler(&self, program: &Program, name: &CStr, unit: u32) {
        unsafe {
            (self.gl.glUseProgram)(program.0);
            (self.gl.glUniform1i)((self.gl.glGetUniformLocation)(program.0, name.as_ptr()), unit as c_int);
        }
    }

    /// Makes an empty texture. A shader reads between its pixels (linear), and beyond its edge
    /// it reads the edge.
    pub fn texture(&self, texel: Texel, width: u32, height: u32) -> Result<Texture, String> {
        unsafe {
            let g = &self.gl;
            let mut id = 0;
            (g.glGenTextures)(1, &mut id);
            (g.glActiveTexture)(TEXTURE0);
            (g.glBindTexture)(TEXTURE_2D, id);
            for (name, value) in [(TEXTURE_MIN_FILTER, LINEAR), (TEXTURE_MAG_FILTER, LINEAR), (TEXTURE_WRAP_S, CLAMP_TO_EDGE), (TEXTURE_WRAP_T, CLAMP_TO_EDGE)] {
                (g.glTexParameteri)(TEXTURE_2D, name, value);
            }
            let (inner, format) = texel.formats();
            (g.glTexImage2D)(TEXTURE_2D, 0, inner as c_int, width as c_int, height as c_int, 0, format, UNSIGNED_BYTE, std::ptr::null());
            let texture = Texture { id, texel, width, height };
            if let Err(e) = self.check(&format!("a texture of {width} x {height} pixels")) {
                self.drop_texture(texture);
                return Err(e);
            }
            Ok(texture)
        }
    }

    /// Fills a texture from bytes whose rows are `pitch` bytes apart, as the planes of a camera
    /// picture are. Nothing is read when the bytes do not hold the whole texture.
    pub fn upload(&self, texture: &Texture, data: &[u8], pitch: u32) -> Result<(), String> {
        let bytes = texture.texel.bytes();
        let (width, height, pitch) = (texture.width as usize, texture.height as usize, pitch as usize);
        if width == 0 || height == 0 || pitch < width * bytes || pitch % bytes != 0 || data.len() < pitch * (height - 1) + width * bytes {
            return Err(format!("{} bytes in rows of {pitch} do not fill a texture of {width} x {height} pixels of {bytes} bytes", data.len()));
        }
        unsafe {
            let g = &self.gl;
            (g.glActiveTexture)(TEXTURE0);
            (g.glBindTexture)(TEXTURE_2D, texture.id);
            // Straight from the source, whose rows may be longer than the picture is wide.
            (g.glPixelStorei)(UNPACK_ROW_LENGTH, (pitch / bytes) as c_int);
            (g.glTexSubImage2D)(TEXTURE_2D, 0, 0, 0, width as c_int, height as c_int, texture.texel.formats().1, UNSIGNED_BYTE, data.as_ptr() as *const c_void);
            (g.glPixelStorei)(UNPACK_ROW_LENGTH, 0);
        }
        Ok(())
    }

    pub fn drop_texture(&self, texture: Texture) {
        unsafe { (self.gl.glDeleteTextures)(1, &texture.id) };
    }

    /// Makes a canvas of this size. Its row 0 is where `uv.y` is 0 for the program that draws
    /// into it and for the one that reads it, so a picture keeps its direction through a canvas.
    pub fn canvas(&self, texel: Texel, width: u32, height: u32) -> Result<Canvas, String> {
        let texture = self.texture(texel, width, height)?;
        unsafe {
            let g = &self.gl;
            let mut framebuffer = 0;
            (g.glGenFramebuffers)(1, &mut framebuffer);
            (g.glBindFramebuffer)(FRAMEBUFFER, framebuffer);
            (g.glFramebufferTexture2D)(FRAMEBUFFER, COLOR_ATTACHMENT0, TEXTURE_2D, texture.id, 0);
            let status = (g.glCheckFramebufferStatus)(FRAMEBUFFER);
            (g.glBindFramebuffer)(FRAMEBUFFER, 0);
            let canvas = Canvas { texture, framebuffer };
            if status != FRAMEBUFFER_COMPLETE {
                self.drop_canvas(canvas);
                return Err(format!("The GPU cannot draw into a texture of {width} x {height} pixels (framebuffer status 0x{status:04x})"));
            }
            Ok(canvas)
        }
    }

    /// Aims at a canvas: [`Gl::paint`] then fills it.
    pub fn onto(&self, canvas: &Canvas) {
        unsafe {
            (self.gl.glBindFramebuffer)(FRAMEBUFFER, canvas.framebuffer);
            (self.gl.glViewport)(0, 0, canvas.texture.width as c_int, canvas.texture.height as c_int);
        }
    }

    pub fn drop_canvas(&self, canvas: Canvas) {
        unsafe {
            (self.gl.glBindFramebuffer)(FRAMEBUFFER, 0);
            (self.gl.glDeleteFramebuffers)(1, &canvas.framebuffer);
        }
        self.drop_texture(canvas.texture);
    }

    /// Takes an overlay buffer (a dma-buf of `width` x `height` pixels of four bytes, in the
    /// format its overlay was made with) as a target to draw into.
    pub fn target(&self, fd: i32, width: u32, height: u32, format: Format) -> Result<Target, String> {
        let (Some(create_image), Some(image_target_texture)) = (self.create_image, self.image_target_texture) else {
            return Err("The GPU driver cannot draw into an overlay buffer: it has no eglCreateImageKHR or glEGLImageTargetTexture2DOES".into());
        };
        unsafe {
            let attribs = [
                EGL_WIDTH, width as c_int,
                EGL_HEIGHT, height as c_int,
                EGL_LINUX_DRM_FOURCC_EXT, format.fourcc as c_int,
                EGL_DMA_BUF_PLANE0_FD_EXT, fd,
                EGL_DMA_BUF_PLANE0_OFFSET_EXT, 0,
                EGL_DMA_BUF_PLANE0_PITCH_EXT, (width * 4) as c_int,
                EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT, (format.modifier & 0xffff_ffff) as u32 as c_int,
                EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT, (format.modifier >> 32) as u32 as c_int,
                EGL_NONE,
            ];
            let image = create_image(self.display, std::ptr::null_mut(), EGL_LINUX_DMA_BUF_EXT, std::ptr::null_mut(), attribs.as_ptr());
            if image.is_null() {
                return Err(format!("The GPU did not take the overlay buffer (EGL error 0x{:04x}, {width} x {height}, format {} modifier 0x{:x})", (self.egl.eglGetError)(), format.fourcc_text(), format.modifier));
            }
            let mut target = Target { image, texture: 0, framebuffer: 0, fresh: std::cell::Cell::new(true) };
            let g = &self.gl;
            (g.glGenTextures)(1, &mut target.texture);
            (g.glActiveTexture)(TEXTURE0);
            (g.glBindTexture)(TEXTURE_2D, target.texture);
            image_target_texture(TEXTURE_2D, image);
            let bound = self.check("the overlay buffer as a texture");
            (g.glBindTexture)(TEXTURE_2D, 0);
            (g.glGenFramebuffers)(1, &mut target.framebuffer);
            (g.glBindFramebuffer)(FRAMEBUFFER, target.framebuffer);
            (g.glFramebufferTexture2D)(FRAMEBUFFER, COLOR_ATTACHMENT0, TEXTURE_2D, target.texture, 0);
            let status = (g.glCheckFramebufferStatus)(FRAMEBUFFER);
            let result = bound.and_then(|_| if status == FRAMEBUFFER_COMPLETE { Ok(()) } else { Err(format!("The GPU cannot draw into the overlay buffer (framebuffer status 0x{status:04x})")) });
            if let Err(e) = result {
                self.release(target);
                return Err(e);
            }
            Ok(target)
        }
    }

    pub fn release(&self, target: Target) {
        unsafe {
            (self.gl.glBindFramebuffer)(FRAMEBUFFER, 0);
            if target.framebuffer != 0 {
                (self.gl.glDeleteFramebuffers)(1, &target.framebuffer);
            }
            if target.texture != 0 {
                (self.gl.glDeleteTextures)(1, &target.texture);
            }
            if let Some(destroy_image) = self.destroy_image {
                destroy_image(self.display, target.image);
            }
        }
    }

    /// Aims at a target. What lies outside `width` x `height` (the padding of the buffer, which
    /// is `full_width` x `full_height`) is made see-through the first time, and stays so because
    /// nothing draws there; [`Gl::paint`] then fills the rest. The padding is not cleared with
    /// every picture: this GPU is bound by the pixels it fills, and a clear fills the buffer once more.
    pub fn aim(&self, target: &Target, width: u32, height: u32, full_width: u32, full_height: u32) {
        unsafe {
            let g = &self.gl;
            (g.glBindFramebuffer)(FRAMEBUFFER, target.framebuffer);
            if target.fresh.replace(false) && (full_width, full_height) != (width, height) {
                (g.glViewport)(0, 0, full_width as c_int, full_height as c_int);
                (g.glClearColor)(0.0, 0.0, 0.0, 0.0);
                (g.glClear)(COLOR_BUFFER_BIT);
            }
            (g.glViewport)(0, 0, width as c_int, height as c_int);
        }
    }

    /// Runs a program over the whole of what is aimed at. The textures are what its samplers
    /// read, in the order of [`Gl::sampler`].
    pub fn paint(&self, program: &Program, textures: &[&Texture]) {
        unsafe {
            let g = &self.gl;
            (g.glUseProgram)(program.0);
            for (unit, texture) in textures.iter().enumerate() {
                (g.glActiveTexture)(TEXTURE0 + unit as c_uint);
                (g.glBindTexture)(TEXTURE_2D, texture.id);
            }
            (g.glDrawArrays)(TRIANGLE_STRIP, 0, 4);
        }
    }

    /// Waits until the GPU has drawn everything. A buffer must not be shown before.
    pub fn finish(&self) {
        unsafe { (self.gl.glFinish)() };
    }
}

impl Drop for Gl {
    fn drop(&mut self) {
        unsafe {
            (self.egl.eglMakeCurrent)(self.display, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
            (self.egl.eglDestroySurface)(self.display, self.surface);
            (self.egl.eglDestroyContext)(self.display, self.context);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_is_missing_on_a_pc() {
        // A build machine has no GPU libraries of a camera: the app hears a sentence.
        if let Err(why) = Gl::new() {
            assert!(why.contains(".so") || why.contains("GPU"), "{why}");
        }
    }

    #[test]
    fn a_texel_knows_its_bytes() {
        assert_eq!((Texel::One.bytes(), Texel::Two.bytes(), Texel::Four.bytes()), (1, 2, 4));
        assert_eq!(Texel::Two.formats(), (RG8, RG));
    }
}

//! The stage for the GPU: an area of the picture that a shader draws on every stream.
//!
//! Following the streams and keeping one overlay per stream is `Stage` of `acapkit-axo`; this
//! one adds the GPU: a render target per overlay buffer, and one wait for all streams.

use crate::{Gl, Target};
use acapkit_vdo::Stream;
use std::collections::HashMap;

pub use acapkit_axo::{Area, Drawn};

/// An area of the picture that the GPU draws on every stream of a video channel. Keep it for as
/// long as the drawing shall be there: when it is dropped, its overlays leave the picture.
/// Everything of a stage happens on the thread that opened it.
pub struct Stage {
    /// A target per overlay buffer, made when the buffer is first handed out: by the overlay
    /// (as the stage counts them) and the buffer's number.
    targets: HashMap<(u64, u64), Target>,
    stage: acapkit_axo::Stage,
    // Last: the targets and the overlays go before the context does.
    gl: Gl,
}

impl Stage {
    /// Opens the video system, the overlay library and the GPU, and starts following the streams
    /// of a video channel (1 for the first). The error is a sentence that names what is missing.
    pub fn open(channel: u32) -> Result<Stage, String> {
        let stage = acapkit_axo::Stage::open_gpu(channel)?;
        Ok(Stage { targets: HashMap::new(), stage, gl: Gl::new()? })
    }

    /// The GPU, for making programs and textures and for drawing inside [`Stage::draw`].
    pub fn gl(&self) -> &Gl {
        &self.gl
    }

    /// Where on the picture the stage is. The overlays are made anew for another area.
    pub fn set_area(&mut self, area: Area) {
        self.stage.set_area(area);
        self.tidy();
    }

    pub fn area(&self) -> Area {
        self.stage.area()
    }

    /// Streams that get no overlay, by their number in the video system: the app's own stream of
    /// pictures (`Capture::id` of `acapkit-vdo`), which is listed like any other.
    pub fn skip(&mut self, streams: &[u32]) {
        self.stage.skip(streams);
        self.tidy();
    }

    /// The streams of the channel that run right now and that the stage draws on: whoever
    /// watches or records. Empty while nobody does, and then there is nothing to draw for.
    pub fn viewers(&self) -> Vec<Stream> {
        self.stage.viewers()
    }

    /// A sentence when the video system has not listed its streams for five seconds, as while it
    /// is restarted. The stage goes on asking.
    pub fn silent(&self) -> Option<String> {
        self.stage.silent()
    }

    /// What went wrong last with an overlay, when something did and it still holds.
    pub fn said(&self) -> Option<&str> {
        self.stage.said()
    }

    /// Takes the stage out of the picture on every stream. The next [`Stage::draw`] puts it back.
    pub fn clear(&mut self) {
        self.stage.clear();
        self.tidy();
    }

    /// Gives back the targets of overlays that are gone.
    fn tidy(&mut self) {
        let alive = self.stage.alive();
        let gone: Vec<(u64, u64)> = self.targets.keys().filter(|(born, _)| !alive.contains(born)).copied().collect();
        for key in gone {
            if let Some(target) = self.targets.remove(&key) {
                self.gl.release(target);
            }
        }
    }

    /// Draws one picture on every stream. `paint` runs once per stream with the GPU aimed at
    /// that stream's overlay, and gets the size of the area in pixels of that stream: set what
    /// differs per stream and call [`Gl::paint`]. Fill the textures before, once for all streams.
    /// The GPU is waited for once, then every stream shows its picture.
    ///
    /// An error is a failure of the GPU itself. A stream that is gone or slow is none: see [`Drawn`].
    pub fn draw(&mut self, mut paint: impl FnMut(&Gl, u32, u32) -> Result<(), String>) -> Result<Drawn, String> {
        let held = self.stage.take();
        self.tidy();
        let mut failed = Ok(());
        for one in &held {
            if failed.is_err() {
                break;
            }
            failed = (|| {
                let key = (one.born, one.buffer.id);
                if !self.targets.contains_key(&key) {
                    let fd = self.stage.dma_buf(&one.buffer).ok_or("The overlay buffer cannot be given to the GPU: it has no dma-buf")?;
                    self.targets.insert(key, self.gl.target(fd, one.full.0, one.full.1, one.format)?);
                }
                self.gl.aim(&self.targets[&key], one.size.0, one.size.1, one.full.0, one.full.1);
                paint(&self.gl, one.size.0, one.size.1)
            })();
        }
        if !held.is_empty() {
            // The buffers are shown next, so the GPU must be done with them.
            self.gl.finish();
            if failed.is_ok() {
                failed = self.gl.check("drawing a picture");
            }
        }
        let drawn = self.stage.show(held);
        self.tidy();
        failed?;
        Ok(drawn)
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        self.clear();
    }
}

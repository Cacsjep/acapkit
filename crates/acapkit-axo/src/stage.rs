//! The stage: an area of the picture that an app fills with its own pixels on every stream.
//!
//! An overlay is made of pixels of one stream, so the stage asks the video system which streams
//! run (on a thread of its own: asking takes too long for the time between two pictures) and
//! keeps one overlay per stream, sized for that stream. Streams come and go at any time, also
//! all at once when the video system is restarted: an overlay whose stream is gone is forgotten,
//! and made again when the stream is back.

use crate::{Axo, Buffer, Format, Place, ERR_NO_STREAM, ERR_WAIT};
use acapkit_vdo::{Stream, Vdo};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How often the streams are asked for.
const LOOK: Duration = Duration::from_millis(500);
/// Asking for the streams may fail this many times in a row (5 seconds) before it is said.
const SILENT_LIMIT: u32 = 10;
/// How long a stream that refused an overlay is left alone.
const ASK_AGAIN: Duration = Duration::from_secs(3);

/// A part of the picture, as fractions of it from 0 to 1, from its top left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Area {
    /// The whole picture.
    pub const FULL: Area = Area { x: 0.0, y: 0.0, width: 1.0, height: 1.0 };

    /// The area inside the picture: a side that hangs over an edge is cut there, and what is
    /// left is at least a hundredth of the picture.
    pub fn inside(self) -> Area {
        let clean = |v: f64, d: f64| if v.is_finite() { v } else { d };
        let x = clean(self.x, 0.0).clamp(0.0, 0.99);
        let y = clean(self.y, 0.0).clamp(0.0, 0.99);
        Area { x, y, width: clean(self.width, 1.0).clamp(0.01, 1.0 - x), height: clean(self.height, 1.0).clamp(0.01, 1.0 - y) }
    }

    /// The area in pixels of a stream: even, at least 2, and never more than the stream.
    pub fn pixels(&self, stream: &Stream) -> (u32, u32) {
        let side = |fraction: f64, of: u32| (((fraction.clamp(0.0, 1.0) * of as f64).round() as u32) & !1).clamp(2.min(of), of);
        (side(self.width, stream.width), side(self.height, stream.height))
    }
}

/// What one [`Stage::draw`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Drawn {
    /// The streams that have an overlay of the stage.
    pub streams: usize,
    /// On how many of them the new picture is shown.
    pub drawn: usize,
    /// How many had no free buffer this time (a stream slower than the drawing): they keep the
    /// picture of before.
    pub waiting: usize,
}

/// The overlay of one stream.
struct Out {
    stream: Stream,
    overlay: i32,
    /// Which overlay of the stage this is, counted up: the camera gives a number of an overlay
    /// that was removed to a new one.
    born: u64,
    /// The area in pixels of this stream, and the size of the buffers with their padding.
    size: (u32, u32),
    full: (u32, u32),
    format: Format,
    /// The buffers whose padding has been made see-through (when the stage writes pixels itself).
    seen: Vec<u64>,
}

/// A buffer of one stream's overlay, taken with [`Stage::take`] to draw the next picture into.
/// Every one goes back with [`Stage::show`].
pub struct Held {
    /// The number of the stream in the video system.
    pub stream: u32,
    /// Which overlay of the stage the buffer belongs to. It differs for every overlay the stage
    /// ever makes: what is kept per buffer (a render target) is kept under this and `buffer.id`.
    pub born: u64,
    /// The area in pixels of this stream.
    pub size: (u32, u32),
    /// The size of the buffer, which has the padding the device wants.
    pub full: (u32, u32),
    /// The pixel format, when the stage is one for the GPU.
    pub format: Format,
    pub buffer: Buffer,
}

/// An area of the picture that an app fills with pixels of its own on every stream of a video
/// channel, in each stream's own size. Keep it for as long as the drawing shall be there: when it
/// is dropped, its overlays leave the picture. Everything of a stage happens on one thread.
///
/// [`Stage::write`] hands out the pixels themselves: the fastest way on a camera whose GPU is
/// slow at filling (see `reference/overlay.md`). A stage opened with [`Stage::open_gpu`] has
/// buffers the GPU draws into; `acapkit-gl` builds on that with [`Stage::take`] and [`Stage::show`].
pub struct Stage {
    outs: HashMap<u32, Out>,
    refused: Vec<(Stream, Instant)>,
    known: Vec<Stream>,
    area: Area,
    /// Streams that never get an overlay.
    skip: Vec<u32>,
    said: Option<String>,
    /// Streams whose overlay failed since the last [`Stage::take`], and how many had no buffer.
    lost: Vec<u32>,
    waiting: usize,
    born: u64,
    gpu: bool,
    watch: Watch,
    axo: Axo,
}

impl Stage {
    /// Opens the video system and the overlay library, and starts following the streams of a
    /// video channel (1 for the first). The error is a sentence that names what is missing.
    pub fn open(channel: u32) -> Result<Stage, String> {
        Stage::make(channel, false)
    }

    /// The same with buffers the GPU can draw into. Use `Stage` of `acapkit-gl`, which does that.
    pub fn open_gpu(channel: u32) -> Result<Stage, String> {
        Stage::make(channel, true)
    }

    fn make(channel: u32, gpu: bool) -> Result<Stage, String> {
        let vdo = Vdo::open()?;
        let axo = Axo::open()?;
        if gpu {
            axo.gpu()?;
        }
        Ok(Stage { outs: HashMap::new(), refused: Vec::new(), known: Vec::new(), area: Area::FULL, skip: Vec::new(), said: None, lost: Vec::new(), waiting: 0, born: 0, gpu, watch: Watch::start(vdo, channel), axo })
    }

    /// Where on the picture the stage is. The overlays are made anew for another area.
    pub fn set_area(&mut self, area: Area) {
        let area = area.inside();
        if area != self.area {
            self.area = area;
            self.clear();
        }
    }

    pub fn area(&self) -> Area {
        self.area
    }

    /// Streams that get no overlay, by their number in the video system: the app's own stream of
    /// pictures (`Capture::id` of `acapkit-vdo`), which is listed like any other.
    pub fn skip(&mut self, streams: &[u32]) {
        if self.skip != streams {
            self.skip = streams.to_vec();
            let gone: Vec<u32> = self.outs.keys().filter(|id| streams.contains(id)).copied().collect();
            for id in gone {
                self.forget(id);
            }
        }
    }

    /// The streams of the channel that run right now and that the stage draws on: whoever
    /// watches or records. Empty while nobody does, and then there is nothing to draw for.
    pub fn viewers(&self) -> Vec<Stream> {
        let list = self.watch.list.lock().unwrap_or_else(|e| e.into_inner());
        list.0.iter().filter(|s| !self.skip.contains(&s.id)).copied().collect()
    }

    /// A sentence when the video system has not listed its streams for five seconds, as while it
    /// is restarted. The stage goes on asking.
    pub fn silent(&self) -> Option<String> {
        let list = self.watch.list.lock().unwrap_or_else(|e| e.into_inner());
        (list.1 >= SILENT_LIMIT).then(|| format!("The video system does not list its streams: {}", list.2))
    }

    /// What went wrong last with an overlay, when something did and it still holds.
    pub fn said(&self) -> Option<&str> {
        self.said.as_deref()
    }

    /// Takes the stage out of the picture on every stream. The next picture puts it back.
    pub fn clear(&mut self) {
        let ids: Vec<u32> = self.outs.keys().copied().collect();
        for id in ids {
            self.forget(id);
        }
        self.refused.clear();
        self.known.clear();
    }

    /// The overlays the stage has right now, as [`Held::born`] names them.
    pub fn alive(&self) -> Vec<u64> {
        self.outs.values().map(|out| out.born).collect()
    }

    /// The dma-buf of a buffer of a stage for the GPU.
    pub fn dma_buf(&self, buffer: &Buffer) -> Option<i32> {
        self.axo.dma_buf(buffer)
    }

    fn forget(&mut self, id: u32) {
        if let Some(out) = self.outs.remove(&id) {
            // A stream that has closed took its overlay with it: that is no failure.
            let _ = self.axo.remove(out.overlay);
        }
    }

    /// Makes the overlays match the streams that exist: one per stream, none for a stream that is gone.
    fn follow(&mut self) {
        let streams = self.viewers();
        if streams == self.known && self.outs.len() + self.refused.len() == streams.len() && !self.refused.iter().any(|(_, since)| since.elapsed() >= ASK_AGAIN) {
            return;
        }
        // Gone, or another stream under the same number (another size).
        let gone: Vec<u32> = self.outs.iter().filter(|(_, out)| !streams.contains(&out.stream)).map(|(id, _)| *id).collect();
        for id in gone {
            self.forget(id);
        }
        self.refused.retain(|(stream, since)| streams.contains(stream) && since.elapsed() < ASK_AGAIN);
        let mut said = None;
        for stream in &streams {
            if self.outs.contains_key(&stream.id) || self.refused.iter().any(|(r, _)| r == stream) {
                continue;
            }
            let size = self.area.pixels(stream);
            // Three buffers: one shown, one waiting, one to draw the next picture into.
            let place = Place { stream: stream.id, width: size.0, height: size.1, x: self.area.x, y: self.area.y, anchor: (0.0, 0.0), z: 0, buffers: 3 };
            match if self.gpu { self.axo.create_gpu(&place) } else { self.axo.create(&place) } {
                Ok(overlay) => {
                    self.born += 1;
                    self.outs.insert(stream.id, Out { stream: *stream, overlay: overlay.id, born: self.born, size, full: (overlay.full_width, overlay.full_height), format: overlay.format.unwrap_or_default(), seen: Vec::new() });
                }
                // A stream that takes no overlays, or one that closed meanwhile: left alone for a while.
                Err(e) => {
                    if e.code != ERR_NO_STREAM {
                        said = Some(if e.too_many() { "The camera has no room for more overlays".to_string() } else { format!("No overlay on the stream of {} x {} pixels: {e}", stream.width, stream.height) });
                    }
                    self.refused.push((*stream, Instant::now()));
                }
            }
        }
        if said.is_some() || self.refused.is_empty() {
            self.said = said;
        }
        self.known = streams;
    }

    /// A buffer of every stream that has a free one, to draw the next picture into. A buffer of
    /// every stream first, then all are drawn, then all are shown: with the GPU that is one wait
    /// for all streams. Every buffer taken must go to [`Stage::show`].
    pub fn take(&mut self) -> Vec<Held> {
        self.follow();
        self.lost.clear();
        self.waiting = 0;
        let mut held = Vec::new();
        for (id, out) in self.outs.iter() {
            match self.axo.get_buffer(out.overlay) {
                Ok(buffer) => held.push(Held { stream: *id, born: out.born, size: out.size, full: out.full, format: out.format, buffer }),
                Err(e) if e.code == ERR_WAIT => self.waiting += 1,
                // The stream has closed, or the overlay is in trouble: it is made again later.
                Err(_) => self.lost.push(*id),
            }
        }
        held
    }

    /// Shows what was drawn into the buffers. A buffer that was handed out is always submitted:
    /// there is no other way to give it back.
    pub fn show(&mut self, held: Vec<Held>) -> Drawn {
        let mut drawn = Drawn { streams: self.outs.len(), drawn: 0, waiting: self.waiting };
        for one in held {
            match self.axo.submit(one.buffer) {
                Ok(()) => drawn.drawn += 1,
                Err(_) => self.lost.push(one.stream),
            }
        }
        for id in std::mem::take(&mut self.lost) {
            if let Some(stream) = self.outs.get(&id).map(|out| out.stream) {
                self.forget(id);
                // Not made again at once for this stream, which is probably closing.
                self.refused.push((stream, Instant::now()));
            }
        }
        drawn
    }

    /// Writes one picture on every stream. `paint` runs once per stream with the pixels of that
    /// stream's overlay: `height` rows, each `pitch` bytes apart, of which the first `width * 4`
    /// bytes are the row's pixels as blue, green, red, alpha (alpha 0 is see-through, and the
    /// colours are already multiplied by alpha). Write every pixel: a buffer comes back with an
    /// older picture. The slice is device memory: write it from front to back and do not read it.
    /// It may be shared among threads by rows.
    ///
    /// A stream that is gone or slow is no failure: see [`Drawn`].
    pub fn write(&mut self, mut paint: impl FnMut(&mut [u8], usize, usize, usize)) -> Drawn {
        let held = self.take();
        for one in &held {
            let Ok((data, full_width, full_height)) = self.axo.pixels(&one.buffer) else {
                self.lost.push(one.stream);
                continue;
            };
            let (width, height, pitch) = ((one.size.0 as usize).min(full_width), (one.size.1 as usize).min(full_height), full_width * 4);
            // The bytes of the buffer, whose size `pixels` has checked.
            let all = unsafe { std::slice::from_raw_parts_mut(data, pitch * full_height) };
            // What lies beyond the area is made see-through once per buffer and never written again.
            let seen = self.outs.get_mut(&one.stream).map(|out| &mut out.seen);
            if seen.is_some_and(|seen| {
                let new = !seen.contains(&one.buffer.id);
                if new {
                    seen.push(one.buffer.id);
                }
                new
            }) {
                all[height * pitch..].fill(0);
                if width < full_width {
                    for row in all[..height * pitch].chunks_exact_mut(pitch) {
                        row[width * 4..].fill(0);
                    }
                }
            }
            paint(&mut all[..height * pitch], width, height, pitch);
        }
        self.show(held)
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        self.clear();
    }
}

/// The streams of the camera, asked for twice a second on a thread of its own.
struct Watch {
    /// The streams as last heard of, how many times in a row asking has failed since, and why:
    /// one failed answer changes nothing, only a video system that stays silent does.
    list: Arc<Mutex<(Vec<Stream>, u32, String)>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Watch {
    fn start(vdo: Vdo, channel: u32) -> Watch {
        let ask = move |vdo: &Vdo| vdo.streams().map(|list| list.into_iter().filter(|s| s.channel == channel).collect::<Vec<_>>());
        let first = match ask(&vdo) {
            Ok(streams) => (streams, 0, String::new()),
            Err(e) => (Vec::new(), 1, e),
        };
        let list = Arc::new(Mutex::new(first));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (list, stop) = (list.clone(), stop.clone());
            std::thread::Builder::new().name("streams".into()).spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    // Woken early when the stage ends, so that ending does not wait for this.
                    std::thread::park_timeout(LOOK);
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let now = ask(&vdo);
                    let mut list = list.lock().unwrap_or_else(|e| e.into_inner());
                    match now {
                        Ok(streams) => *list = (streams, 0, String::new()),
                        Err(e) => {
                            list.1 += 1;
                            list.2 = e;
                        }
                    }
                }
            })
        };
        Watch { list, stop, thread: thread.ok() }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_area_has_the_same_share_of_every_stream() {
        let area = Area { x: 0.25, y: 0.25, width: 0.5, height: 0.5 };
        assert_eq!(area.pixels(&Stream { id: 1, width: 1920, height: 1080, channel: 1, overlays: true }), (960, 540));
        assert_eq!(area.pixels(&Stream { id: 2, width: 640, height: 360, channel: 1, overlays: true }), (320, 180));
        // Even, never nothing and never more than the stream.
        assert_eq!(Area { x: 0.0, y: 0.0, width: 0.0001, height: 0.3 }.pixels(&Stream { id: 3, width: 161, height: 91, channel: 1, overlays: true }), (2, 26));
        assert_eq!(Area::FULL.pixels(&Stream { id: 3, width: 160, height: 90, channel: 1, overlays: true }), (160, 90));
    }

    #[test]
    fn an_area_stays_inside_the_picture() {
        assert_eq!(Area { x: 0.8, y: -1.0, width: 0.5, height: 2.0 }.inside(), Area { x: 0.8, y: 0.0, width: 1.0 - 0.8, height: 1.0 });
        assert_eq!(Area { x: 0.2, y: 0.2, width: 0.0, height: 0.3 }.inside().width, 0.01);
        assert_eq!(Area { x: f64::NAN, y: 0.0, width: f64::INFINITY, height: 1.0 }.inside(), Area::FULL);
        assert_eq!(Area::FULL.inside(), Area::FULL);
    }

    #[test]
    fn says_what_is_missing_on_a_pc() {
        // A build machine has neither the video system nor the GPU of a camera.
        if let Err(why) = Stage::open(1) {
            assert!(why.contains(".so"), "{why}");
        }
    }
}

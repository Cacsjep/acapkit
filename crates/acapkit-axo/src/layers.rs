//! Layers: overlays that keep their place on the picture in every stream.
//!
//! One thread owns the overlay library. It asks the video system for the streams twice a second,
//! makes an overlay per layer on each stream of the channel, sized for that stream, and draws a
//! layer again only when the app says its content changed.

use crate::{Axo, Error, Place, ERR_NO_STREAM};
use acapkit_cairo::{Cairo, Canvas, Picture};
use acapkit_vdo::{Stream, Vdo};
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How often the streams are asked for.
const LOOK: Duration = Duration::from_millis(500);
/// How soon a buffer is asked for again when none was free.
const AGAIN: Duration = Duration::from_millis(50);
/// How long a stream that refused an overlay is left alone.
const ASK_AGAIN: Duration = Duration::from_secs(3);

/// Where a layer is and how large, all as fractions of the picture from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layer {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// The point of the layer that is put at (x, y): (0, 0) its top left corner, (0.5, 0.5) its
    /// middle, (1, 1) its bottom right corner.
    pub anchor: (f64, f64),
    /// A layer with a higher number is in front.
    pub z: i32,
}

impl Layer {
    /// A layer with its top left corner at (x, y), a tenth of the picture in size.
    pub fn at(x: f64, y: f64) -> Layer {
        Layer { x, y, width: 0.1, height: 0.1, anchor: (0.0, 0.0), z: 0 }
    }
    pub fn size(mut self, width: f64, height: f64) -> Layer {
        self.width = width;
        self.height = height;
        self
    }
    pub fn anchor(mut self, x: f64, y: f64) -> Layer {
        self.anchor = (x, y);
        self
    }
    pub fn z(mut self, z: i32) -> Layer {
        self.z = z;
        self
    }
}

/// What the layers are doing, for a status page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Status {
    /// The streams of the channel that run right now.
    pub streams: Vec<(u32, u32, u32)>,
    /// The overlays that exist, over all streams.
    pub overlays: usize,
    /// What went wrong last, when something did and it still holds.
    pub error: Option<String>,
}

type Paint = Arc<dyn Fn(&mut Canvas, f64, f64) + Send + Sync>;

struct Entry {
    id: u64,
    layer: Layer,
    paint: Paint,
    /// Counts up when the content changed.
    drawn: u64,
    /// Counts up when the place changed.
    placed: u64,
    shown: bool,
    removed: bool,
}

#[derive(Default)]
struct State {
    entries: Vec<Entry>,
    ids: u64,
    stop: bool,
    /// Something changed that the thread has not looked at yet.
    news: bool,
    status: Status,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        // A panic in a paint closure must not end the overlays of the whole app.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn change(&self, id: u64, change: impl FnOnce(&mut Entry)) {
        let mut state = self.state();
        if let Some(entry) = state.entries.iter_mut().find(|e| e.id == id) {
            change(entry);
            state.news = true;
            self.wake.notify_all();
        }
    }
}

/// The layers of one video channel. Keep it for as long as the overlays shall be there: when it
/// is dropped, they leave the picture.
pub struct Layers {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

/// One layer, for changing it later. Dropping the handle changes nothing: call `remove`.
#[derive(Clone)]
pub struct Handle {
    id: u64,
    shared: Arc<Shared>,
}

impl Layers {
    /// Opens the overlay library, the video system and cairo, and starts following the streams of
    /// a video channel (1 for the first). The error is a sentence that names what is missing.
    pub fn open(channel: u32) -> Result<Layers, String> {
        let vdo = Vdo::open()?;
        let cairo = Cairo::open()?;
        let axo = Axo::open()?;
        let shared = Arc::new(Shared { state: Mutex::new(State::default()), wake: Condvar::new() });
        let for_thread = shared.clone();
        let thread = std::thread::Builder::new()
            .name("overlays".into())
            .spawn(move || Worker { axo, vdo, cairo, channel, shared: for_thread, outs: HashMap::new(), refused: HashMap::new(), streams: Vec::new(), looked: None, silent: 0 }.run())
            .map_err(|e| format!("The overlay thread could not start: {e}"))?;
        Ok(Layers { shared, thread: Some(thread) })
    }

    /// Adds a layer. `paint` draws it: it gets a see-through canvas and its width and height in
    /// pixels, which differ from stream to stream, so draw in fractions of them. It runs on the
    /// overlay thread, once per stream, and again after `redraw`.
    pub fn add(&self, layer: Layer, paint: impl Fn(&mut Canvas, f64, f64) + Send + Sync + 'static) -> Handle {
        let mut state = self.shared.state();
        state.ids += 1;
        let id = state.ids;
        state.entries.push(Entry { id, layer, paint: Arc::new(paint), drawn: 1, placed: 1, shown: true, removed: false });
        state.news = true;
        self.shared.wake.notify_all();
        Handle { id, shared: self.shared.clone() }
    }

    pub fn status(&self) -> Status {
        self.shared.state().status.clone()
    }
}

impl Drop for Layers {
    fn drop(&mut self) {
        self.shared.state().stop = true;
        self.shared.wake.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Handle {
    /// Draws the layer again, on every stream. Call it after what the paint closure reads changed.
    pub fn redraw(&self) {
        self.shared.change(self.id, |e| e.drawn += 1);
    }
    /// Moves the layer: its anchor goes to (x, y), fractions of the picture. Nothing is drawn again.
    pub fn place(&self, x: f64, y: f64) {
        self.shared.change(self.id, |e| {
            if (e.layer.x, e.layer.y) != (x, y) {
                e.layer.x = x;
                e.layer.y = y;
                e.placed += 1;
            }
        });
    }
    /// Takes the layer out of the picture, or puts it back.
    pub fn show(&self, on: bool) {
        self.shared.change(self.id, |e| e.shown = on);
    }
    /// Removes the layer for good.
    pub fn remove(&self) {
        self.shared.change(self.id, |e| e.removed = true);
    }
}

/// An overlay that was made for a layer on a stream.
struct Made {
    overlay: i32,
    drawn: u64,
    placed: u64,
}

struct Out {
    stream: Stream,
    made: HashMap<u64, Made>,
}

/// A layer as the thread works with it: a copy taken under the lock.
struct Want {
    id: u64,
    layer: Layer,
    paint: Paint,
    drawn: u64,
    placed: u64,
    there: bool,
}

struct Worker {
    axo: Axo,
    vdo: Vdo,
    cairo: Cairo,
    channel: u32,
    shared: Arc<Shared>,
    outs: HashMap<u32, Out>,
    refused: HashMap<u32, Instant>,
    streams: Vec<Stream>,
    looked: Option<Instant>,
    /// How many times in a row the video system did not answer.
    silent: u32,
}

/// The size of a layer on a stream, in whole pixels. Never nothing: an overlay has a pixel at least.
pub(crate) fn pixels(layer: &Layer, stream: &Stream) -> (u32, u32) {
    let side = |fraction: f64, of: u32| ((fraction.clamp(0.0, 1.0) * of as f64).round() as u32).clamp(1, of.max(1));
    (side(layer.width, stream.width), side(layer.height, stream.height))
}

impl Worker {
    fn run(mut self) {
        let mut soon = false;
        loop {
            let wants: Vec<Want> = {
                let mut state = self.shared.state();
                if !state.stop && !state.news {
                    let wait = if soon { AGAIN } else { LOOK };
                    state = self.shared.wake.wait_timeout(state, wait).map(|(s, _)| s).unwrap_or_else(|e| e.into_inner().0);
                }
                if state.stop {
                    break;
                }
                state.news = false;
                state.entries.iter().map(|e| Want { id: e.id, layer: e.layer, paint: e.paint.clone(), drawn: e.drawn, placed: e.placed, there: e.shown && !e.removed }).collect()
            };
            let mut error = self.look();
            self.follow();
            soon = false;
            let now = Instant::now();
            self.refused.retain(|_, until| *until > now);
            let streams: Vec<Stream> = self.streams.iter().filter(|s| !self.refused.contains_key(&s.id)).copied().collect();
            for stream in streams {
                match self.tend(&stream, &wants) {
                    Ok(waiting) => soon |= waiting,
                    Err(e) => {
                        // The stream is lost or refuses: its overlays go, and it is asked again later.
                        self.drop_stream(stream.id);
                        self.refused.insert(stream.id, Instant::now() + ASK_AGAIN);
                        if e.code != ERR_NO_STREAM {
                            error = Some(if e.too_many() { "The camera has no room for more overlays".to_string() } else { format!("An overlay could not be shown: {e}") });
                        }
                    }
                }
            }
            let mut state = self.shared.state();
            // A removed layer is forgotten once none of its overlays is left.
            let outs = &self.outs;
            state.entries.retain(|e| !e.removed || outs.values().any(|o| o.made.contains_key(&e.id)));
            state.status = Status { streams: self.streams.iter().map(|s| (s.id, s.width, s.height)).collect(), overlays: self.outs.values().map(|o| o.made.len()).sum(), error };
        }
        // Dropping `self.axo` ends the library, which takes every overlay out of the picture.
    }

    /// Asks for the streams when it is time. One failed answer changes nothing; the list of
    /// before stays. After ten in a row it is said.
    fn look(&mut self) -> Option<String> {
        if self.looked.is_some_and(|at| at.elapsed() < LOOK) {
            return None;
        }
        self.looked = Some(Instant::now());
        match self.vdo.streams() {
            Ok(all) => {
                self.silent = 0;
                self.streams = all.into_iter().filter(|s| s.channel == self.channel && s.overlays).collect();
                None
            }
            Err(why) => {
                self.silent += 1;
                (self.silent >= 10).then(|| format!("The video system does not list its streams: {why}"))
            }
        }
    }

    /// Forgets the overlays of streams that are gone, or that came back under the same number
    /// with another size.
    fn follow(&mut self) {
        let gone: Vec<u32> = self.outs.iter().filter(|(id, out)| !self.streams.iter().any(|s| s.id == **id && *s == out.stream)).map(|(id, _)| *id).collect();
        for id in gone {
            self.drop_stream(id);
        }
    }

    fn drop_stream(&mut self, id: u32) {
        if let Some(out) = self.outs.remove(&id) {
            for made in out.made.values() {
                // A stream that has closed took its overlays with it: that is no failure.
                let _ = self.axo.remove(made.overlay);
            }
        }
    }

    /// Brings one stream to what is wanted. Ok(true): a buffer was not free, come back soon.
    fn tend(&mut self, stream: &Stream, wants: &[Want]) -> Result<bool, Error> {
        let out = self.outs.entry(stream.id).or_insert_with(|| Out { stream: *stream, made: HashMap::new() });
        let mut waiting = false;
        // What is no longer wanted goes first, so that there is room for what is.
        let leaving: Vec<u64> = out.made.keys().filter(|id| !wants.iter().any(|w| w.id == **id && w.there)).copied().collect();
        for id in leaving {
            if let Some(made) = out.made.remove(&id) {
                match self.axo.remove(made.overlay) {
                    Err(e) if e.code != ERR_NO_STREAM => return Err(e),
                    _ => {}
                }
            }
        }
        for want in wants.iter().filter(|w| w.there) {
            let (width, height) = pixels(&want.layer, stream);
            if let std::collections::hash_map::Entry::Vacant(slot) = out.made.entry(want.id) {
                let overlay = self.axo.create(&Place { stream: stream.id, width, height, x: want.layer.x, y: want.layer.y, anchor: want.layer.anchor, z: want.layer.z, buffers: 2 })?;
                slot.insert(Made { overlay: overlay.id, drawn: 0, placed: want.placed });
            }
            let Some(made) = out.made.get_mut(&want.id) else { continue };
            if made.placed != want.placed {
                self.axo.place(made.overlay, want.layer.x, want.layer.y)?;
                made.placed = want.placed;
            }
            if made.drawn != want.drawn {
                let paint = &want.paint;
                let picture = self.cairo.draw(width, height, |canvas| paint(canvas, width as f64, height as f64)).unwrap_or_else(|_| Picture { width: 1, height: 1, pixels: vec![0] });
                if self.axo.show(made.overlay, &picture)? {
                    made.drawn = want.drawn;
                } else {
                    waiting = true;
                }
            }
        }
        Ok(waiting)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layer_has_the_same_share_of_every_stream() {
        let layer = Layer::at(0.1, 0.1).size(0.25, 0.1);
        assert_eq!(pixels(&layer, &Stream { id: 1, width: 1920, height: 1080, channel: 1, overlays: true }), (480, 108));
        assert_eq!(pixels(&layer, &Stream { id: 2, width: 640, height: 360, channel: 1, overlays: true }), (160, 36));
        // Never nothing and never more than the stream.
        assert_eq!(pixels(&Layer::at(0.0, 0.0).size(0.0, 0.0001), &Stream { id: 3, width: 160, height: 90, channel: 1, overlays: true }), (1, 1));
        assert_eq!(pixels(&Layer::at(0.0, 0.0).size(3.0, 1.0), &Stream { id: 3, width: 160, height: 90, channel: 1, overlays: true }), (160, 90));
    }

    #[test]
    fn says_what_is_missing_on_a_pc() {
        // A build machine has no overlay library: the app hears a sentence and goes on without.
        if let Err(why) = Layers::open(1) {
            assert!(why.contains(".so"), "{why}");
        }
    }

    #[test]
    fn builds_a_layer_step_by_step() {
        let layer = Layer::at(0.5, 0.9).size(0.4, 0.08).anchor(0.5, 1.0).z(3);
        assert_eq!(layer, Layer { x: 0.5, y: 0.9, width: 0.4, height: 0.08, anchor: (0.5, 1.0), z: 3 });
    }
}

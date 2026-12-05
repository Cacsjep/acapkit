//! Example: the Device Data Hub on a camera.
//!
//!   GET  api/view/hub          whether the hub is connected, and the names of all its topics
//!   GET  api/view/topic        the definition of one topic: ?name=...
//!   GET  api/view/instances    the instances of one topic: ?name=...
//!   GET  api/view/heard        the last samples heard, newest first
//!   POST api/op/say            writes {"text": ..., "count": n} to the app's own topic: ?text=...
//!   DELETE api/admin/topic     deletes the app's own topic; it is made again when the app starts
//!   POST api/op/listen         listens to one more topic, or to none with an empty name: ?topic=...
//!
//! On a PC it runs on a stand-in hub in memory, so the page can be built and tried without a camera.

use acapkit_datahub::{Hub, Sample, Subscriber, Subscription, Topic};
use acapkit_http::{document, error, ok, App, Level};
use acapkit_json as json;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

include!(concat!(env!("OUT_DIR"), "/pages.rs"));

/// The app's own topic. The manifest gives the app every right on it (`data_hub_topic` below).
const OWN: &str = "com.example.akhub.said.v1";
/// What is written to it: a sentence and a count.
const SCHEMA: &str = r#"{"type":"object","properties":{"text":{"type":"string"},"count":{"type":"integer"}},"required":["text"]}"#;
/// How many samples the page can look back on.
const KEPT: usize = 30;

type Heard = Arc<Mutex<VecDeque<Sample>>>;

/// A listener of the hub: it only copies the sample. Listeners run on threads of the library.
fn keep(heard: &Heard) -> impl Fn(&Sample) + Send + Sync + 'static {
    let heard = heard.clone();
    move |sample| {
        let mut heard = heard.lock().unwrap_or_else(|e| e.into_inner());
        heard.push_front(sample.clone());
        heard.truncate(KEPT);
    }
}

fn main() {
    acapkit_sys::stop::listen();
    let mut missing = Vec::new();
    let hub = Hub::connect("akhub").unwrap_or_else(|why| {
        missing.push(("data hub".to_string(), format!("A stand-in in memory is used: {why}")));
        Hub::stand_in("akhub")
    });
    let heard: Heard = Arc::new(Mutex::new(VecDeque::new()));

    // The app's own topic: made at the first start, written to by `say`, and listened to.
    let writer = hub.ensure(&Topic::new(OWN, "What a user typed into the acapkit Data Hub example").schema(SCHEMA)).and_then(|()| hub.writer("said", OWN)).map_err(|why| missing.push(("own topic".to_string(), why.to_string()))).ok();
    let own = hub.subscriber("own").and_then(|s| {
        s.on_data(keep(&heard));
        s.subscribe(&Subscription::to(OWN)).map(|()| s)
    });
    let _own = own.map_err(|why| missing.push(("own subscription".to_string(), why.to_string()))).ok();
    // One more topic, chosen on the page.
    let other: Arc<Mutex<Option<(String, Subscriber)>>> = Arc::new(Mutex::new(None));
    let count = AtomicU32::new(0);

    let (h1, h2, h3, h4) = (hub.clone(), hub.clone(), hub.clone(), hub.clone());
    let (heard1, heard2) = (heard.clone(), heard.clone());
    let (other1, other2) = (other.clone(), other.clone());
    let app = App::new("akhub", env!("CARGO_PKG_VERSION"), 2732)
        .data_hub_topic(OWN, &[])
        .pages(Level::Viewer, PAGES)
        .info(missing)
        .get(Level::Viewer, "hub", "Whether the data hub is connected, its topics, and the one listened to.", move |_, _| match h1.topics() {
            Ok(topics) => {
                let listening = other1.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(name, _)| name.clone()).unwrap_or_default();
                document(format!("{{\"connected\":{},\"own\":{},\"listening\":{},\"topics\":{}}}", h1.connected(), json::string(OWN), json::string(&listening), json::strings(&topics)))
            }
            Err(why) => error(500, &format!("{why} (code {})", why.code)),
        })
        .get(Level::Viewer, "topic", "The definition of one topic: ?name=...", move |r, _| match h2.topic(&r.param("name").unwrap_or_default()) {
            Ok(definition) => document(definition),
            Err(why) => error(if why.no_topic() { 404 } else { 500 }, &format!("{why} (code {})", why.code)),
        })
        .get(Level::Viewer, "instances", "The instances of one topic: ?name=...", move |r, _| match h3.instances(&r.param("name").unwrap_or_default()) {
            Ok(instances) => {
                let items: Vec<String> = instances.iter().map(|i| format!("{{\"keys\":{},\"info\":{}}}", i.keys.to_json(), json::string(&i.info))).collect();
                document(json::list(&items))
            }
            Err(why) => error(if why.no_topic() { 404 } else { 500 }, &format!("{why} (code {})", why.code)),
        })
        .get(Level::Viewer, "heard", "The last samples heard, newest first.", move |_, _| {
            let items: Vec<String> = heard1.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|s| format!("{{\"topic\":{},\"id\":{},\"historical\":{},\"time\":{},\"data\":{}}}", json::string(&s.topic), s.id, s.historical, s.time_ms, json::string(&s.json))).collect();
            document(json::list(&items))
        })
        .post(Level::Operator, "say", "Writes a sentence to the app's own topic: ?text=...", move |r, _| {
            let Some(writer) = &writer else { return error(503, "The app's own topic could not be made. The reason is under App.") };
            let n = count.fetch_add(1, Ordering::Relaxed) + 1;
            match writer.write(None, &format!("{{\"text\":{},\"count\":{n}}}", json::string(&r.param("text").unwrap_or_default())), None) {
                Ok(()) => ok(),
                Err(why) => error(500, &format!("{why} (code {})", why.code)),
            }
        })
        .delete(Level::Admin, "topic", "Deletes the app's own topic. It is made again when the app starts.", {
            let hub = hub.clone();
            move |_, _| match hub.delete_topic(OWN) {
                Ok(()) => ok(),
                Err(why) => error(if why.no_topic() { 404 } else { 500 }, &format!("{why} (code {})", why.code)),
            }
        })
        .post(Level::Operator, "listen", "Listens to one more topic, or to none with an empty name: ?topic=...", move |r, _| {
            let topic = r.param("topic").unwrap_or_default();
            let mut other = other2.lock().unwrap_or_else(|e| e.into_inner());
            // Dropping the subscriber ends what it listened to.
            *other = None;
            if topic.is_empty() {
                return ok();
            }
            let made = h4.subscriber("other").and_then(|s| {
                s.on_data(keep(&heard2));
                s.subscribe(&Subscription::to(&topic).from_oldest()).map(|()| s)
            });
            match made {
                Ok(subscriber) => {
                    *other = Some((topic, subscriber));
                    ok()
                }
                Err(why) => error(if why.not_allowed() { 403 } else { 500 }, &format!("{why} (code {})", why.code)),
            }
        });
    if let Err(e) = app.run() {
        eprintln!("akhub could not start: {e}");
        std::process::exit(1);
    }
}

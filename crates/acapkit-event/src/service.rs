//! The routes behind `<ak-event-picker>`: the list of the camera's events, and one event watched live.
//!
//! ```no_run
//! # use acapkit_http::{App, Level};
//! # use acapkit_event::{routes, Source};
//! # fn f(app: App, source: Source) -> App {
//! routes(app, Level::Operator, source)
//! # }
//! ```
//!
//! adds `GET api/op/events` and `GET api/op/events/watch`.

use crate::{list, to_json, Event, Events};
use acapkit_http::{document, error, send_event, Answer, App, Level};
use acapkit_vapix::Vapix;
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Where the routes get the events from.
#[derive(Default)]
pub struct Source {
    /// The camera's API, for the list. Without it the stand-in is served.
    pub vapix: Option<Arc<Vapix>>,
    /// The event system, for watching. Without it watching answers that it is missing.
    pub events: Option<Events>,
    /// `{"events":[...]}` served where the camera cannot be asked: on a PC.
    pub stand_in: Option<String>,
}

/// How long a read list is used again. Opening the picker and then an insight asks twice.
const KEEP: Duration = Duration::from_secs(20);

struct Listed {
    source: Source,
    last: Mutex<Option<(Instant, Arc<Vec<Event>>)>>,
}

impl Listed {
    fn events(&self) -> Result<Arc<Vec<Event>>, String> {
        let Some(vapix) = &self.source.vapix else { return Err("The camera's events cannot be read on this device".into()) };
        if let Some((when, events)) = self.last.lock().unwrap().as_ref() {
            if when.elapsed() < KEEP {
                return Ok(events.clone());
            }
        }
        let events = Arc::new(list(vapix)?);
        *self.last.lock().unwrap() = Some((Instant::now(), events.clone()));
        Ok(events)
    }
}

/// Adds the two routes under `api/<level>/events`.
pub fn routes(app: App, level: Level, source: Source) -> App {
    let listed = Arc::new(Listed { source, last: Mutex::new(None) });
    let for_list = listed.clone();
    app.get(level, "events", "Lists every event the camera knows, for the event picker.", move |_, _| {
        if for_list.source.vapix.is_none() {
            return match &for_list.source.stand_in {
                Some(text) => document(text.clone()),
                None => error(503, "The camera's events cannot be read on this device"),
            };
        }
        match for_list.events() {
            Ok(events) => document(to_json(&events)),
            Err(sentence) => error(502, &sentence),
        }
    })
    .get(level, "events/watch", "Watches one event live as server-sent events. Query: topic, and a value per key to narrow it.", move |request, _| {
        let Some(events) = listed.source.events.clone() else { return error(503, "Events cannot be watched on this device") };
        let Some(topic) = request.param("topic") else { return error(400, "The topic is missing") };
        let known = match listed.events() {
            Ok(all) => all,
            Err(sentence) => return error(502, &sentence),
        };
        let Some(event) = known.iter().find(|e| e.topic == topic) else { return error(404, "The camera does not list this event") };
        let chosen: Vec<(String, String)> = event.keys.iter().filter_map(|k| request.param(&k.name).map(|v| (k.name.clone(), v))).collect();
        let filter = event.filter_with(&chosen);
        Answer::Stream(Box::new(move |stream| {
            let subscription = match events.subscribe(&filter) {
                Ok(s) => s,
                Err(why) => {
                    let _ = send_event(stream, Some("failed"), &format!("The event could not be watched: {why}"));
                    return;
                }
            };
            if send_event(stream, Some("ready"), "{}").is_err() {
                return;
            }
            let mut quiet = Instant::now();
            loop {
                match subscription.next(Duration::from_secs(1)) {
                    Some(arrived) => {
                        if send_event(stream, None, &arrived.to_json()).is_err() {
                            return;
                        }
                        quiet = Instant::now();
                    }
                    // A line that is no event: it tells a closed connection from a quiet one.
                    None if quiet.elapsed() > Duration::from_secs(10) => {
                        if stream.write_all(b": quiet\n\n").and_then(|_| stream.flush()).is_err() {
                            return;
                        }
                        quiet = Instant::now();
                    }
                    None => {}
                }
            }
        }))
    })
}

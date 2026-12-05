//! Example app: the event picker on a camera.
//!
//! It shows the parts every app has: pages in the binary, routes with user levels, `api/view/info`,
//! a clean stop, and the camera's own events read through `acapkit-vapix` and `acapkit-event`.
//!
//! Routes:
//!   GET api/view/info      name, version, what is missing
//!   GET api/view/level     answers for a viewer and above
//!   GET api/op/level       answers for an operator and above
//!   GET api/admin/level    answers for an administrator
//!   GET api/view/request   the names of the headers the proxy handed over
//!   GET api/op/events      the events, for <ak-event-picker>

use acapkit_http::{document, error, App, Level};
use acapkit_json as json;
use acapkit_vapix::Vapix;

include!(concat!(env!("OUT_DIR"), "/pages.rs"));

/// The list shown where the camera's own cannot be read: on a PC.
const STAND_IN: &str = include_str!("events.json");

fn main() {
    acapkit_sys::stop::listen();
    acapkit_sys::stop::then(|| eprintln!("akevents stops"));
    // On a PC there is no camera to ask: the app says so and serves a stand-in list.
    let (vapix, missing) = match Vapix::open("akevents") {
        Ok(v) => (Some(v), Vec::new()),
        Err(why) => (None, vec![("vapix".to_string(), format!("The camera's own events cannot be read, a stand-in list is shown: {why}"))]),
    };
    let app = App::new("akevents", env!("CARGO_PKG_VERSION"), 2731)
        .dbus(acapkit_vapix::DBUS_METHOD)
        .pages(Level::Viewer, PAGES)
        .info(missing)
        .get(Level::Viewer, "level", "Answers for a viewer and above.", |_, _| document("{\"level\":\"viewer\"}"))
        .get(Level::Operator, "level", "Answers for an operator and above.", |_, _| document("{\"level\":\"operator\"}"))
        .get(Level::Admin, "level", "Answers for an administrator.", |_, _| document("{\"level\":\"admin\"}"))
        .get(Level::Viewer, "request", "Names the headers the camera's proxy handed to the app with this request (names only).", |r, _| {
            let names: Vec<String> = r.header_names().map(json::string).collect();
            document(format!("{{\"headers\":{}}}", json::list(&names)))
        })
        .get(Level::Operator, "events", "Lists every event the camera knows, for the event picker.", move |_, _| match &vapix {
            Some(v) => match acapkit_event::list(v) {
                Ok(events) => document(acapkit_event::to_json(&events)),
                Err(sentence) => error(502, &sentence),
            },
            None => document(STAND_IN),
        });
    if let Err(e) = app.run() {
        eprintln!("akevents could not start: {e}");
        std::process::exit(1);
    }
}

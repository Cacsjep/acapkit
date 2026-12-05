//! Example app: the event picker on a camera.
//!
//! It shows the parts every app has: pages in the binary, routes with user levels, `api/view/info`,
//! and a clean stop. The list of events is a stand-in until `acapkit-event` reads the camera's own.
//!
//! Routes:
//!   GET api/view/info      name, version, what is missing
//!   GET api/view/level     answers for a viewer and above
//!   GET api/op/level       answers for an operator and above
//!   GET api/admin/level    answers for an administrator
//!   GET api/view/request   the names of the headers the proxy handed over
//!   GET api/op/events      the events, for <ak-event-picker>

use acapkit_http::{document, App, Level};
use acapkit_json as json;

include!(concat!(env!("OUT_DIR"), "/pages.rs"));

const EVENTS: &str = include_str!("events.json");

fn main() {
    acapkit_sys::stop::listen();
    acapkit_sys::stop::then(|| eprintln!("akevents stops"));
    let missing = vec![("events".to_string(), "The list of events is a stand-in until the kit reads the camera's own".to_string())];
    let app = App::new("akevents", env!("CARGO_PKG_VERSION"), 2731)
        .pages(Level::Viewer, PAGES)
        .info(missing)
        .get(Level::Viewer, "level", "Answers for a viewer and above.", |_, _| document("{\"level\":\"viewer\"}"))
        .get(Level::Operator, "level", "Answers for an operator and above.", |_, _| document("{\"level\":\"operator\"}"))
        .get(Level::Admin, "level", "Answers for an administrator.", |_, _| document("{\"level\":\"admin\"}"))
        .get(Level::Viewer, "request", "Names the headers the camera's proxy handed to the app with this request (names only).", |r, _| {
            let names: Vec<String> = r.header_names().map(json::string).collect();
            document(format!("{{\"headers\":{}}}", json::list(&names)))
        })
        .get(Level::Operator, "events", "Lists the camera's events for the event picker (a stand-in list for now).", |_, _| document(EVENTS));
    if let Err(e) = app.run() {
        eprintln!("akevents could not start: {e}");
        std::process::exit(1);
    }
}

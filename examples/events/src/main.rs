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
//!   POST api/op/demo/switch   the app's own event with a state, on or off
//!   POST api/op/demo/pulse    the app's own event without a state
//!   GET api/op/events      the events, for <ak-event-picker>

use acapkit_event::Events;
use acapkit_http::{document, error, ok, App, Level};
use acapkit_json as json;
use acapkit_vapix::Vapix;

include!(concat!(env!("OUT_DIR"), "/pages.rs"));

/// The list shown where the camera's own cannot be read: on a PC.
const STAND_IN: &str = include_str!("events.json");

fn main() {
    acapkit_sys::stop::listen();
    acapkit_sys::stop::then(|| eprintln!("akevents stops"));
    // On a PC there is no camera to ask: the app says so and serves a stand-in list.
    let mut missing = Vec::new();
    let vapix = Vapix::open("akevents").map_err(|why| missing.push(("vapix".to_string(), format!("The camera's own events cannot be read, a stand-in list is shown: {why}")))).ok();
    // The app's own events, one of each kind. They appear in the picker under the app's name.
    let own = Events::open("AkEvents", "acapkit Events").and_then(|events| {
        let switch = events.stateful("DemoSwitch", "Demo switch").declare()?;
        let pulse = events.stateless("DemoPulse", "Demo pulse").data("count", "Count", 0).declare()?;
        Ok((switch, pulse))
    });
    let (switch, pulse) = match own {
        Ok((switch, pulse)) => (Some(switch), Some(pulse)),
        Err(why) => {
            missing.push(("events".to_string(), format!("The app cannot send events: {why}")));
            (None, None)
        }
    };
    let count = std::sync::atomic::AtomicI32::new(0);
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
        .post(Level::Operator, "demo/switch", "Turns the app's demo event with a state on (on=true) or off (on=false).", move |r, _| {
            let Some(switch) = &switch else { return error(503, "The app cannot send events on this device") };
            match switch.set(r.param("on").as_deref() == Some("true")) {
                Ok(()) => ok(),
                Err(why) => error(502, &format!("The event was not sent: {why}")),
            }
        })
        .post(Level::Operator, "demo/pulse", "Lets the app's demo event without a state happen, with a running count.", move |_, _| {
            let Some(pulse) = &pulse else { return error(503, "The app cannot send events on this device") };
            let n = count.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            match pulse.send(&[("count", n.into())]) {
                Ok(()) => document(format!("{{\"count\":{n}}}")),
                Err(why) => error(502, &format!("The event was not sent: {why}")),
            }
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

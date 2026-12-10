//! Example app: the event picker on a camera.
//!
//! It shows the parts every app has: pages in the binary, routes with user levels, `api/view/info`,
//! a clean stop, the camera's own events (list and live), and events of the app's own.
//!
//! Routes:
//!   GET  api/view/info         name, version, what is missing
//!   GET  api/view/level        answers for a viewer and above
//!   GET  api/op/level          answers for an operator and above
//!   GET  api/admin/level       answers for an administrator
//!   GET  api/view/request      the names of the headers the proxy handed over
//!   GET  api/op/events         the events, for <ak-event-picker>
//!   GET  api/op/events/watch   one event live
//!   POST api/op/demo/switch    the app's own event with a state, on or off
//!   POST api/op/demo/pulse     the app's own event without a state
//!   GET  api/view/settings     the settings, to look at
//!   GET  api/admin/settings    the settings, for <ak-params>
//!   PUT  api/admin/settings    changes settings
//!   GET  api/view/params       the app's own camera parameters, as they are kept
//!   GET  api/admin/camera      camera parameters as a form, for a second <ak-params>; PUT changes them
//!   GET  api/admin/param       one camera parameter by name, the app's own or any of the device; POST sets it
//!   GET  api/view/overlays     what the overlays are doing
//!   POST api/op/demo/mark      shows (on=true) or hides the demo mark in the middle of the video
//!   POST api/op/demo/log       writes one line to the camera's log: level=info, warn or error
//!   GET  api/view/demo/bytes   three bytes with a header of the app's own beside them
//!   GET  api/view/demo/rows    count= lines of text, written piece by piece
//!   GET  api/view/card         how the SD card stands
//!   GET  api/admin/card        the user's files on the SD card, as api/admin/files
//!   GET  api/admin/files       the user's files, for <ak-files>; PUT, POST and DELETE change them

use acapkit_axo::{Layer, Layers};
use acapkit_data::{Field, Files, Folder, Limits, Settings};
use acapkit_param::{Params, Type};
use acapkit_storage::{Storage, SD_CARD};
use acapkit_event::{Events, Source};
use acapkit_http::{document, error, ok, Answer, App, Level, Response};
use acapkit_json as json;
use acapkit_vapix::Vapix;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Arc;

include!(concat!(env!("OUT_DIR"), "/pages.rs"));

/// The list shown where the camera's own cannot be read: on a PC.
const STAND_IN: &str = include_str!("events.json");

/// What the user can set. The form on the page is built from this list.
fn fields() -> Vec<Field> {
    vec![
        Field::text("note", "Note").hint("Shown in the video, top left, on every stream").max(60),
        Field::number("step", "Pulse step", 1.0, 10.0).hint("How far the demo pulse counts on each time").default(1.0),
        Field::choice("tone", "Tone", &[("calm", "Calm"), ("busy", "Busy")]).group("More"),
        Field::flag("loud", "Write each pulse to the log").group("More"),
    ]
}

fn main() {
    acapkit_sys::stop::listen();
    acapkit_sys::stop::then(|| eprintln!("akevents stops"));

    // What this device does not have is said in api/view/info, with the reason.
    let mut missing = Vec::new();
    let vapix = Vapix::open("akevents").map_err(|why| missing.push(("vapix".to_string(), format!("The camera's own events cannot be read, a stand-in list is shown: {why}")))).ok().map(Arc::new);
    let events = Events::open("AkEvents", "acapkit Events").map_err(|why| missing.push(("events".to_string(), format!("The app cannot send or watch events: {why}")))).ok();

    // The app's own events, one of each kind. They appear in the picker under the app's name.
    let own = events.as_ref().and_then(|events| {
        let declared = (|| Ok::<_, String>((events.stateful("DemoSwitch", "Demo switch").declare()?, events.stateless("DemoPulse", "Demo pulse").data("count", "Count", 0).declare()?)))();
        declared.map_err(|why| missing.push(("own events".to_string(), format!("The app's own events could not be declared: {why}")))).ok()
    });
    let (switch, pulse) = match own {
        Some((switch, pulse)) => (Some(switch), Some(pulse)),
        None => (None, None),
    };
    let count = AtomicI32::new(0);

    // Settings are kept in the app's data folder. Where that cannot be used they live in memory.
    let mut files = None;
    let settings = match Folder::app() {
        Ok(folder) => {
            // The user's files live beside the settings, 16 MB at most together in this example.
            files = Files::open(&folder, "files").map_err(|why| missing.push(("files".to_string(), why))).ok().map(|f| Arc::new(f.limits(Limits { file: 8 * 1024 * 1024, total: 16 * 1024 * 1024, count: 20, endings: Vec::new(), reserve: 0 })));
            if let Some(files) = &files {
                files.tidy();
            }
            let (settings, wrong) = Settings::open(fields(), &folder, "settings.json");
            if let Some(wrong) = wrong {
                eprintln!("{wrong}");
            }
            settings
        }
        Err(why) => {
            missing.push(("keeping settings".to_string(), format!("Settings are lost when the app stops: {why}")));
            Settings::new(fields())
        }
    };
    let settings = Arc::new(settings);
    let for_pulse = settings.clone();

    // Overlays: a badge with the note of the settings, and a mark that a route shows and hides.
    // Both are placed as fractions of the picture, so they are at the same place in every stream.
    let layers = Layers::open(1).map_err(|why| missing.push(("overlays".to_string(), format!("Nothing is drawn into the video: {why}")))).ok().map(Arc::new);
    let mark = layers.as_ref().map(|layers| {
        let for_badge = settings.clone();
        let badge = layers.add(Layer::at(0.02, 0.04).size(0.34, 0.075).z(1), move |c, w, h| {
            let note = for_badge.text("note");
            c.hex("#000000a0");
            c.round_rect(0.0, 0.0, w, h, h / 2.0);
            c.fill();
            c.hex("#ffffff");
            c.text_in(h * 0.4, 0.0, w - h * 0.8, h, h * 0.5, true, if note.is_empty() { "acapkit" } else { &note });
        });
        // The note is read when the badge is drawn: after a change it is drawn again.
        settings.on_change(move |_| badge.redraw());
        let mark = layers.add(Layer::at(0.5, 0.5).size(0.1, 0.1).anchor(0.5, 0.5).z(2), |c, w, h| {
            c.hex("#ff00ff");
            c.rect(0.0, 0.0, w, h);
            c.fill();
        });
        mark.show(false);
        mark
    });
    let for_status = layers.clone();

    // Camera parameters. Three are declared in the manifest (see `.param` below), one is added by
    // the app when it first runs, and two of the device itself are shown without being changed.
    let params = Params::open("akevents").map_err(|why| missing.push(("camera parameters".to_string(), why))).ok();
    // The library keeps most of the device's parameters from an app: those go through param.cgi.
    let params = match (params, &vapix) {
        (Some(params), Some(vapix)) => Some(params.through(vapix.clone())),
        (params, _) => params,
    };
    let camera = params.as_ref().map(|params| {
        if let Err(why) = params.ensure("Added", "3", &Type::whole().min(0).max(9)) {
            eprintln!("{why}");
        }
        let (form, wrong) = acapkit_param::form(
            params,
            vec![
                Field::text("Greeting", "Greeting").max(40).hint("A parameter of the app, declared in the manifest"),
                Field::choice("Level", "Level", &[("1", "Low"), ("10", "Medium"), ("30", "High")]),
                Field::flag("Loud", "Loud"),
                Field::number("Added", "Added", 0.0, 9.0).hint("Added by the app when it first ran"),
                Field::text("root.Brand.ProdShortName", "Model").group("Of the device").read_only(),
                Field::text("root.Properties.Firmware.Version", "AXIS OS").group("Of the device").read_only(),
                Field::text("root.Network.Bonjour.FriendlyName", "Bonjour name").group("Of the device").hint("Read and set through param.cgi").max(63),
            ],
        );
        for sentence in wrong {
            eprintln!("{sentence}");
        }
        form.on_change(|form| println!("camera parameters: greeting \"{}\", level {}, loud {}", form.text("Greeting"), form.text("Level"), form.flag("Loud")));
        form
    });

    let app = App::new("akevents", env!("CARGO_PKG_VERSION"), 2731)
        .param("Greeting", "hello", &Type::text().max_len(40).to_string())
        .param("Level", "10", &Type::choice(&[("1", "Low"), ("10", "Medium"), ("30", "High")]).to_string())
        .param("Loud", "no", &Type::flag().to_string())
        .overlay()
        .group("storage")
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
        .get(Level::Viewer, "demo/bytes", "Answers three bytes with a header of the app's own (X-Akevents-Progress), to see that it reaches the page.", |_, _| {
            Answer::Full(Response::new(200, "application/octet-stream", vec![1u8, 2, 3]).header("X-Akevents-Progress", "20/42"))
        })
        .get(Level::Viewer, "demo/rows", "Answers count= lines of text (2 million at most), written piece by piece and never held in memory as a whole.", |r, _| {
            let count: u64 = r.param("count").and_then(|c| c.parse().ok()).unwrap_or(1000).min(2_000_000);
            acapkit_http::pieces("text/plain; charset=utf-8", move |out| {
                for row in 0..count {
                    writeln!(out, "row {row} of {count}")?;
                }
                Ok(())
            })
        })
        .post(Level::Operator, "demo/log", "Writes one line to the camera's log with a level (level=info, warn or error), to see it in the log.", |r, _| {
            match r.param("level").as_deref() {
                Some("error") => acapkit_sys::log::error("akevents demo: a line that is an error"),
                Some("warn") => acapkit_sys::log::warn("akevents demo: a line that is a warning"),
                Some("info") | None => acapkit_sys::log::info("akevents demo: a line that is information"),
                Some(_) => return error(422, "The level is info, warn or error"),
            }
            ok()
        })
        .post(Level::Operator, "demo/pulse", "Lets the app's demo event without a state happen, with a running count.", move |_, _| {
            let Some(pulse) = &pulse else { return error(503, "The app cannot send events on this device") };
            let step = for_pulse.number("step") as i32;
            let n = count.fetch_add(step, Ordering::Relaxed) + step;
            if for_pulse.flag("loud") {
                eprintln!("akevents pulse {n}");
            }
            match pulse.send(&[("count", n.into())]) {
                Ok(()) => document(format!("{{\"count\":{n}}}")),
                Err(why) => error(502, &format!("The event was not sent: {why}")),
            }
        });
    let app = app
        .get(Level::Viewer, "overlays", "Says what the overlays are doing: the streams, how many overlays there are, and what went wrong last.", move |_, _| match &for_status {
            None => error(503, "Nothing is drawn into the video on this device"),
            Some(layers) => {
                let s = layers.status();
                let streams: Vec<String> = s.streams.iter().map(|(id, w, h)| format!("{{\"id\":{id},\"width\":{w},\"height\":{h}}}")).collect();
                document(format!("{{\"streams\":{},\"overlays\":{},\"error\":{}}}", json::list(&streams), s.overlays, s.error.as_deref().map(json::string).unwrap_or("null".into())))
            }
        })
        .post(Level::Operator, "demo/mark", "Shows (on=true) or hides the demo mark, a square in the middle of the video.", move |r, _| match &mark {
            None => error(503, "Nothing is drawn into the video on this device"),
            Some(mark) => {
                mark.show(r.param("on").as_deref() == Some("true"));
                ok()
            }
        });
    // The two routes behind <ak-event-picker>: the list, and one event live.
    let app = acapkit_event::routes(app, Level::Operator, Source { vapix, events, stand_in: Some(STAND_IN.to_string()) });
    // The two routes behind <ak-params>.
    let app = acapkit_data::routes(app, Level::Viewer, Level::Admin, settings);
    let app = match (params, camera) {
        (Some(params), Some(camera)) => {
            let (for_get, for_set) = (params.clone(), params.clone());
            acapkit_param::form_routes(app, Level::Viewer, Level::Admin, "camera", camera)
                .get(Level::Viewer, "params", "The app's own camera parameters, as they are kept.", move |_, _| match params.to_json() {
                    Ok(json) => document(json),
                    Err(why) => error(500, &why.to_string()),
                })
                // Any parameter by its name: a short one of the app, or a full root. path of the device.
                .get(Level::Admin, "param", "One camera parameter: ?name=Level or ?name=root.Brand.ProdShortName.", move |r, _| match for_get.get(&r.param("name").unwrap_or_default()) {
                    Ok(value) => document(format!("{{\"value\":{}}}", json::string(&value))),
                    Err(why) => error(if why.missing() { 404 } else { 500 }, &format!("{why} (code {})", why.code)),
                })
                .post(Level::Admin, "param", "Sets one camera parameter: ?name=...&value=...", move |r, _| match for_set.set(&r.param("name").unwrap_or_default(), &r.param("value").unwrap_or_default()) {
                    Ok(()) => ok(),
                    Err(why) => error(if why.missing() { 404 } else { 422 }, &format!("{why} (code {})", why.code)),
                })
        }
        _ => app,
    };
    // The routes behind <ak-files>, when the data folder can be used.
    let app = match files {
        Some(files) => acapkit_data::file_routes(app, Level::Viewer, Level::Admin, files),
        None => app,
    };
    // A second folder on the SD card. The card comes and goes: the folder is asked for with every
    // request, and while there is none the answer is the sentence that says why.
    let card = Storage::watch(SD_CARD);
    let on_card = Arc::new(Files::following(move || card.folder().map(|folder| folder.join("files"))).limits(Limits { file: 4 * 1024 * 1024 * 1024, total: u64::MAX / 4, count: 5000, endings: Vec::new(), reserve: 32 * 1024 * 1024 }));
    on_card.tidy();
    let app = acapkit_storage::route(app, Level::Viewer, "card", card);
    let app = acapkit_data::file_routes_at(app, Level::Viewer, Level::Admin, "card", on_card);
    if let Err(e) = app.run() {
        eprintln!("akevents could not start: {e}");
        std::process::exit(1);
    }
}

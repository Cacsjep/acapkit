//! __FRIENDLY__: __ABOUT__
//!
//! Routes are registered with the lowest user level that may call them. The build reads this
//! table and writes the proxy entries of the manifest from it.

use acapkit_data::{Field, Folder, Settings};
use acapkit_http::{document, App, Level};
use std::sync::Arc;

include!(concat!(env!("OUT_DIR"), "/pages.rs"));

/// What the user can set. The form on the page (<ak-params>) is built from this list, and the
/// app reads a value with `settings.text("note")`, `.number(..)` or `.flag(..)`.
fn fields() -> Vec<Field> {
    vec![Field::text("note", "Note").hint("An example. Replace it with what your app needs.").max(60)]
}

/// `missing` is what this device does not have, each with the reason; api/view/info says it.
fn app(settings: Arc<Settings>, missing: Vec<(String, String)>) -> App {
    let app = App::new("__NAME__", env!("CARGO_PKG_VERSION"), __PORT__)
        .pages(Level::Viewer, PAGES)
        .info(missing)
        .get(Level::Viewer, "level", "Answers for a viewer and above.", |_, _| document("{\"level\":\"viewer\"}"))
        .get(Level::Operator, "level", "Answers for an operator and above.", |_, _| document("{\"level\":\"operator\"}"))
        .get(Level::Admin, "level", "Answers for an administrator.", |_, _| document("{\"level\":\"admin\"}"));
    // A viewer may look at the settings, an administrator may change them.
    acapkit_data::routes(app, Level::Viewer, Level::Admin, settings)
}

fn main() {
    acapkit_sys::stop::listen();
    acapkit_sys::stop::then(|| eprintln!("__NAME__ stops"));
    // Settings are kept in the app's data folder. Where that cannot be used they live in memory.
    let mut missing = Vec::new();
    let settings = match Folder::app() {
        Ok(folder) => {
            let (settings, wrong) = Settings::open(fields(), &folder, "settings.json");
            if let Some(wrong) = wrong {
                eprintln!("{wrong}");
            }
            settings
        }
        Err(why) => {
            missing.push(("Keeping settings".to_string(), format!("They are lost when the app stops: {why}")));
            Settings::new(fields())
        }
    };
    if let Err(e) = app(Arc::new(settings), missing).run() {
        eprintln!("__NAME__ could not start: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acapkit_http::{Answer, Request};

    fn app() -> App {
        super::app(Arc::new(Settings::new(fields())), Vec::new())
    }

    #[test]
    fn the_app_says_who_it_is() {
        match app().handle(Request::new("GET", "/local/__NAME__/api/view/info", &[], b"")) {
            Answer::Full(r) => {
                assert_eq!(r.status, 200);
                assert!(String::from_utf8_lossy(&r.body).contains("\"name\":\"__NAME__\""));
            }
            _ => panic!("info is a whole answer"),
        }
    }

    #[test]
    fn a_setting_that_does_not_fit_is_refused() {
        let a = app();
        let put = |body: &str| match a.handle(Request::new("PUT", "/local/__NAME__/api/admin/settings", &[], body.as_bytes())) {
            Answer::Full(r) => r.status,
            _ => panic!("a whole answer"),
        };
        assert_eq!(put("{\"note\":\"Hello\"}"), 200);
        assert_eq!(put("{\"note\":5}"), 422);
    }

    #[test]
    fn an_operator_route_is_not_under_the_viewer_path() {
        let a = app();
        assert!(a.proxy().iter().any(|(path, _, access)| path == "api/op" && *access == "operator"));
    }
}

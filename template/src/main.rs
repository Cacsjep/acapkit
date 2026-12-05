//! __FRIENDLY__: __ABOUT__
//!
//! Routes are registered with the lowest user level that may call them. The build reads this
//! table and writes the proxy entries of the manifest from it.

use acapkit_http::{document, App, Level};

include!(concat!(env!("OUT_DIR"), "/pages.rs"));

fn app() -> App {
    App::new("__NAME__", env!("CARGO_PKG_VERSION"), __PORT__)
        .pages(Level::Viewer, PAGES)
        .info(Vec::new())
        .get(Level::Viewer, "level", "Answers for a viewer and above.", |_, _| document("{\"level\":\"viewer\"}"))
        .get(Level::Operator, "level", "Answers for an operator and above.", |_, _| document("{\"level\":\"operator\"}"))
        .get(Level::Admin, "level", "Answers for an administrator.", |_, _| document("{\"level\":\"admin\"}"))
}

fn main() {
    acapkit_sys::stop::listen();
    acapkit_sys::stop::then(|| eprintln!("__NAME__ stops"));
    if let Err(e) = app().run() {
        eprintln!("__NAME__ could not start: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acapkit_http::{Answer, Request};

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
    fn an_operator_route_is_not_under_the_viewer_path() {
        let a = app();
        assert!(a.proxy().iter().any(|(path, _, access)| path == "api/op" && *access == "operator"));
    }
}

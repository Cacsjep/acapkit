//! An app's routes, each with the lowest user level that may call it.
//!
//! The camera's web server checks who the user is; the app never sees a password. The app is
//! reached through one proxy path per level, all leading to the same local port:
//!
//! ```text
//! /local/<app>/ui/...          the pages
//! /local/<app>/api/view/...    routes for a viewer and above
//! /local/<app>/api/op/...      routes for an operator and above
//! /local/<app>/api/admin/...   routes for an administrator
//! ```
//!
//! A route exists under the path of its own level only, so the path a request came through is
//! the level the camera has verified. The proxy entries of `manifest.json` are written from this
//! table (`App::describe`), so code and manifest cannot drift apart.

use crate::{same_origin, Answer, Request, Response};
use acapkit_json as json;

/// The user levels of AXIS OS, lowest first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Level {
    Viewer,
    Operator,
    Admin,
}

impl Level {
    pub const ALL: [Level; 3] = [Level::Viewer, Level::Operator, Level::Admin];

    /// The word the manifest uses for `access`.
    pub fn access(self) -> &'static str {
        match self {
            Level::Viewer => "viewer",
            Level::Operator => "operator",
            Level::Admin => "admin",
        }
    }

    /// The path part after `api/`.
    pub fn segment(self) -> &'static str {
        match self {
            Level::Viewer => "view",
            Level::Operator => "op",
            Level::Admin => "admin",
        }
    }

    fn of_segment(segment: &str) -> Option<Level> {
        Level::ALL.into_iter().find(|l| l.segment() == segment)
    }
}

/// A handler gets the request and the path parts that matched `*` in the route's path.
pub type Handler = Box<dyn Fn(&Request, &[&str]) -> Answer + Send + Sync>;

struct Route {
    method: &'static str,
    level: Level,
    /// Parts of the path after `api/<level>/`. `*` matches one part, a last `**` matches the rest.
    path: Vec<String>,
    about: String,
    handler: Handler,
}

/// The files of the built pages, as `acapkit-assets` embeds them: (name, gzip-compressed bytes).
pub type Pages = &'static [(&'static str, &'static [u8])];

/// An app: its name, its local port, its pages and its routes.
pub struct App {
    name: String,
    version: String,
    port: u16,
    pages: Option<(Level, Pages)>,
    routes: Vec<Route>,
    dbus: Vec<String>,
    overlay: bool,
    groups: Vec<String>,
    params: Vec<(String, String, String)>,
    data_hub: bool,
    dlpu: bool,
    /// Topic, the apps that may read it.
    data_hub_topics: Vec<(String, Vec<String>)>,
    /// How many requests are answered at once.
    connections: usize,
}

/// `{"error": "<sentence>"}` with a status. The sentence is shown to the user as it is.
pub fn error(status: u16, sentence: &str) -> Answer {
    Answer::Full(Response::json(status, format!("{{\"error\":{}}}", json::string(sentence))))
}

/// `{"ok": true}`: a change that worked and has nothing to tell.
pub fn ok() -> Answer {
    Answer::Full(Response::json(200, "{\"ok\":true}"))
}

/// A JSON document with status 200.
pub fn document(body: impl Into<Vec<u8>>) -> Answer {
    Answer::Full(Response::json(200, body))
}

impl App {
    /// `name` is the app's name in the manifest (`appName`): the part of the address after `/local/`.
    pub fn new(name: &str, version: &str, port: u16) -> App {
        App { name: name.into(), version: version.into(), port, pages: None, routes: Vec::new(), dbus: Vec::new(), overlay: false, groups: Vec::new(), params: Vec::new(), data_hub: false, dlpu: false, data_hub_topics: Vec::new(), connections: crate::MOST_CONNECTIONS }
    }

    /// A D-Bus method of the camera the app calls. The build lists it in the manifest
    /// (`resources.dbus.requiredMethods`); without that the camera refuses the call.
    pub fn dbus(mut self, method: &str) -> App {
        if !self.dbus.iter().any(|m| m == method) {
            self.dbus.push(method.to_string());
        }
        self
    }

    /// A group the app's user on the camera must be in, such as "storage" for the SD card and the
    /// network share. The build writes it into the manifest (`resources.linux.user.groups`).
    pub fn group(mut self, group: &str) -> App {
        if !self.groups.iter().any(|g| g == group) {
            self.groups.push(group.to_string());
        }
        self
    }

    /// Declares a camera parameter of the app with its first value and its type, such as
    /// "string", "int:min=0;max=100", "bool:no,yes" or "enum:1|Low,10|High"
    /// (`acapkit_param::Type` writes them). The build puts it into the manifest (`paramConfig`),
    /// so the device creates it when the app is installed and keeps its value over an update.
    pub fn param(mut self, name: &str, default: &str, kind: &str) -> App {
        assert!(!self.params.iter().any(|(n, _, _)| n == name), "the parameter {name} is declared twice");
        self.params.push((name.to_string(), default.to_string(), kind.to_string()));
        self
    }

    /// The app uses the Device Data Hub (`acapkit-datahub`). The build writes it into the manifest
    /// (`resources.deviceDataHub.enabled`); without that the hub refuses the connection. It needs
    /// AXIS OS 12.11, and the build stops when `minOs` in acap.json is lower.
    pub fn data_hub(mut self) -> App {
        self.data_hub = true;
        self
    }

    /// A topic of the app's own in the Device Data Hub, and the other apps that may read it, by
    /// their app names. The build writes the access list into the manifest: this app may do
    /// everything with the topic, each reader may read it. The name starts with a domain turned
    /// round that is yours, such as `com.example.myapp.state.v1`; `com.axis` and the wildcards `+`
    /// and `#` are refused by the device.
    pub fn data_hub_topic(mut self, topic: &str, readers: &[&str]) -> App {
        assert!(topic.split('.').filter(|s| !s.is_empty()).count() >= 3 && !topic.starts_with("com.axis.") && !topic.contains(['+', '#']), "the topic {topic} needs a name such as com.example.myapp.state.v1");
        assert!(!self.data_hub_topics.iter().any(|(t, _)| t == topic), "the topic {topic} is declared twice");
        self.data_hub = true;
        self.data_hub_topics.push((topic.to_string(), readers.iter().map(|r| r.to_string()).collect()));
        self
    }

    /// The app runs a model on the camera's deep learning processor (`acapkit-larod`). The build
    /// writes it into the manifest (`resources.deepLearningProcessor`, enabled and not required:
    /// the app is installed on a camera without one too, and says so itself).
    pub fn dlpu(mut self) -> App {
        self.dlpu = true;
        self
    }

    /// The app draws overlays into the video. The build writes it into the manifest
    /// (`resources.overlay.enabled`), which every app that opens the overlay library has.
    pub fn overlay(mut self) -> App {
        self.overlay = true;
        self
    }

    /// How many requests the app answers at once (64 unless set). Each is a thread: a page holds
    /// one for every stream of events it listens to and a few for what it reads. One request more
    /// is answered with 503 and a sentence at once. Lower it on a device with little memory, raise
    /// it for an app whose pages are open in many browsers at the same time.
    pub fn connections(mut self, most: usize) -> App {
        assert!(most > 0, "an app must answer at least one request at a time");
        self.connections = most;
        self
    }

    /// The built pages, and the lowest level that may open them.
    pub fn pages(mut self, level: Level, table: Pages) -> App {
        self.pages = Some((level, table));
        self
    }

    /// Adds a route. `path` is what follows `api/<level>/`, for example `events` or `files/*`.
    /// `about` is one sentence for the documentation.
    pub fn route(mut self, method: &'static str, level: Level, path: &str, about: &str, handler: impl Fn(&Request, &[&str]) -> Answer + Send + Sync + 'static) -> App {
        let path: Vec<String> = path.split('/').filter(|p| !p.is_empty()).map(String::from).collect();
        assert!(!path.is_empty(), "a route needs a path");
        assert!(!about.trim().is_empty(), "the route {method} {} needs a sentence that says what it does", path.join("/"));
        self.routes.push(Route { method, level, path, about: about.into(), handler: Box::new(handler) });
        self
    }

    pub fn get(self, level: Level, path: &str, about: &str, handler: impl Fn(&Request, &[&str]) -> Answer + Send + Sync + 'static) -> App {
        self.route("GET", level, path, about, handler)
    }
    pub fn post(self, level: Level, path: &str, about: &str, handler: impl Fn(&Request, &[&str]) -> Answer + Send + Sync + 'static) -> App {
        self.route("POST", level, path, about, handler)
    }
    pub fn put(self, level: Level, path: &str, about: &str, handler: impl Fn(&Request, &[&str]) -> Answer + Send + Sync + 'static) -> App {
        self.route("PUT", level, path, about, handler)
    }
    pub fn delete(self, level: Level, path: &str, about: &str, handler: impl Fn(&Request, &[&str]) -> Answer + Send + Sync + 'static) -> App {
        self.route("DELETE", level, path, about, handler)
    }

    /// Every app answers `GET api/view/info`: its name and version, and what is missing with the
    /// reason (a library that could not be opened, a feature this device does not have).
    pub fn info(self, missing: Vec<(String, String)>) -> App {
        let (name, version) = (self.name.clone(), self.version.clone());
        self.get(Level::Viewer, "info", "The app's name and version, and what is missing on this device with the reason.", move |_, _| {
            let list: Vec<String> = missing.iter().map(|(what, why)| format!("{{\"what\":{},\"why\":{}}}", json::string(what), json::string(why))).collect();
            document(format!("{{\"name\":{},\"version\":{},\"missing\":[{}]}}", json::string(&name), json::string(&version), list.join(",")))
        })
    }

    /// The levels that have at least one route.
    fn levels(&self) -> Vec<Level> {
        Level::ALL.into_iter().filter(|l| self.routes.iter().any(|r| r.level == *l)).collect()
    }

    /// The proxy entries the manifest needs: (apiPath, target, access).
    /// The target has no sub-path: the camera forwards the full path.
    pub fn proxy(&self) -> Vec<(String, String, &'static str)> {
        let target = format!("http://localhost:{}", self.port);
        let mut out = Vec::new();
        if let Some((level, _)) = self.pages {
            out.push(("ui".to_string(), target.clone(), level.access()));
        }
        for level in self.levels() {
            out.push((format!("api/{}", level.segment()), target.clone(), level.access()));
        }
        out
    }

    /// The app as JSON, for the build: the proxy entries for the manifest and every route for the docs.
    pub fn describe(&self) -> String {
        let proxy: Vec<String> = self.proxy().iter().map(|(path, target, access)| format!("{{\"apiPath\":{},\"target\":{},\"access\":{}}}", json::string(path), json::string(target), json::string(access))).collect();
        let routes: Vec<String> = self
            .routes
            .iter()
            .map(|r| format!("{{\"method\":{},\"path\":{},\"level\":{},\"about\":{}}}", json::string(r.method), json::string(&format!("api/{}/{}", r.level.segment(), r.path.join("/"))), json::string(r.level.access()), json::string(&r.about)))
            .collect();
        let params: Vec<String> = self.params.iter().map(|(name, default, kind)| format!("{{\"name\":{},\"default\":{},\"type\":{}}}", json::string(name), json::string(default), json::string(kind))).collect();
        let topics: Vec<String> = self.data_hub_topics.iter().map(|(topic, readers)| format!("{{\"topic\":{},\"readers\":{}}}", json::string(topic), json::strings(readers))).collect();
        format!("{{\"name\":{},\"version\":{},\"port\":{},\"reverseProxy\":[{}],\"dbus\":{},\"overlay\":{},\"groups\":{},\"params\":[{}],\"dataHub\":{},\"dlpu\":{},\"dataHubTopics\":[{}],\"routes\":[{}]}}", json::string(&self.name), json::string(&self.version), self.port, proxy.join(","), json::strings(&self.dbus), self.overlay, json::strings(&self.groups), params.join(","), self.data_hub, self.dlpu, topics.join(","), routes.join(","))
    }

    /// Answers one request. The camera forwards the full path, so `/local/<app>/` is taken off first.
    pub fn handle(&self, request: Request) -> Answer {
        let mount = format!("/local/{}/", self.name);
        let rest = request.path.strip_prefix(&mount).or_else(|| request.path.strip_prefix('/')).unwrap_or(&request.path).to_string();
        let parts: Vec<&str> = rest.split('/').filter(|p| !p.is_empty()).collect();
        match parts.as_slice() {
            ["ui", file @ ..] => match self.pages {
                Some((_, table)) if request.method == "GET" => Answer::Full(crate::pages::file(table, &file.join("/"))),
                Some(_) => error(405, "The pages can only be read"),
                None => error(404, "This app has no pages"),
            },
            ["api", segment, path @ ..] => {
                let Some(level) = Level::of_segment(segment) else { return error(404, "There is no such path") };
                let mut other_method = false;
                for route in self.routes.iter().filter(|r| r.level == level) {
                    let Some(args) = matched(&route.path, path) else { continue };
                    if route.method != request.method {
                        other_method = true;
                        continue;
                    }
                    // A change must come from a page of this camera, not from another site in the user's browser.
                    if request.method != "GET" && !same_origin(&request) {
                        return error(403, "This request did not come from a page of this camera");
                    }
                    return (route.handler)(&request, &args);
                }
                if other_method {
                    error(405, "This path does not take this kind of request")
                } else {
                    error(404, "There is no such path")
                }
            }
            _ => error(404, "There is no such path"),
        }
    }

    /// Runs the app. `--describe` prints the app as JSON and returns; `--addr <ip:port>` listens
    /// elsewhere than `127.0.0.1:<port>`. Returns only on an error or after `--describe`.
    pub fn run(self) -> std::io::Result<()> {
        let args: Vec<String> = std::env::args().collect();
        if args.iter().any(|a| a == "--describe") {
            println!("{}", self.describe());
            return Ok(());
        }
        let addr = args.iter().position(|a| a == "--addr").and_then(|i| args.get(i + 1)).cloned().unwrap_or_else(|| format!("127.0.0.1:{}", self.port));
        eprintln!("{} {} listens on {addr}", self.name, self.version);
        let most = self.connections;
        crate::serve_at_most(&addr, most, move |request| self.handle(request))
    }
}

/// The parts that `*` and `**` matched, or None when the path is another one.
fn matched<'a>(pattern: &[String], path: &[&'a str]) -> Option<Vec<&'a str>> {
    let mut args = Vec::new();
    for (i, want) in pattern.iter().enumerate() {
        if want == "**" && i == pattern.len() - 1 {
            args.extend_from_slice(&path[i.min(path.len())..]);
            return Some(args);
        }
        let have = path.get(i)?;
        if want == "*" {
            args.push(*have);
        } else if want != have {
            return None;
        }
    }
    (path.len() == pattern.len()).then_some(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        static PAGES: Pages = &[("index.html", b"gz")];
        App::new("demo", "1.2.3", 2730)
            .pages(Level::Operator, PAGES)
            .info(vec![("overlay".into(), "libaxoverlay.so.1 could not be opened".into())])
            .get(Level::Operator, "events", "Lists the camera's events.", |_, _| document("{\"events\":[]}"))
            .get(Level::Operator, "files/*", "Reads one file.", |_, args| document(format!("{{\"file\":{}}}", json::string(args[0]))))
            .get(Level::Admin, "tree/**", "Reads a folder.", |_, args| document(format!("{{\"parts\":{}}}", args.len())))
            .dbus("com.example.Method")
            .put(Level::Admin, "config", "Saves the settings.", |r, _| if r.body.is_empty() { error(400, "The settings are missing") } else { ok() })
    }

    fn ask(method: &str, target: &str, headers: &[(&str, &str)], body: &[u8]) -> (u16, String) {
        match app().handle(Request::new(method, target, headers, body)) {
            Answer::Full(r) => (r.status, String::from_utf8_lossy(&r.body).into_owned()),
            Answer::Stream(_) => (200, "stream".into()),
            Answer::File(_) => (200, "file".into()),
            Answer::Pieces(..) => (200, "pieces".into()),
        }
    }

    #[test]
    fn routes_live_under_their_level() {
        assert_eq!(ask("GET", "/local/demo/api/op/events", &[], b""), (200, "{\"events\":[]}".into()));
        // The same route through the viewer's path does not exist: a viewer cannot reach it.
        assert_eq!(ask("GET", "/local/demo/api/view/events", &[], b"").0, 404);
        assert_eq!(ask("GET", "/local/demo/api/admin/events", &[], b"").0, 404);
        assert_eq!(ask("GET", "/local/demo/api/root/events", &[], b"").0, 404);
        assert_eq!(ask("GET", "/local/demo/api/op/files/a.txt", &[], b""), (200, "{\"file\":\"a.txt\"}".into()));
        assert_eq!(ask("GET", "/local/demo/api/op/files/a/b", &[], b"").0, 404);
        assert_eq!(ask("GET", "/local/demo/api/admin/tree/a/b/c", &[], b""), (200, "{\"parts\":3}".into()));
        assert_eq!(ask("GET", "/local/demo/api/admin/tree", &[], b""), (200, "{\"parts\":0}".into()));
    }

    #[test]
    fn info_says_what_is_missing() {
        let (status, body) = ask("GET", "/local/demo/api/view/info?n=1", &[], b"");
        assert_eq!(status, 200);
        assert_eq!(body, "{\"name\":\"demo\",\"version\":\"1.2.3\",\"missing\":[{\"what\":\"overlay\",\"why\":\"libaxoverlay.so.1 could not be opened\"}]}");
    }

    #[test]
    fn a_change_must_come_from_this_camera() {
        let here = [("Origin", "https://cam.example"), ("X-Forwarded-Host", "cam.example")];
        let there = [("Origin", "https://evil.example"), ("X-Forwarded-Host", "cam.example")];
        assert_eq!(ask("PUT", "/local/demo/api/admin/config", &here, b"{}"), (200, "{\"ok\":true}".into()));
        assert_eq!(ask("PUT", "/local/demo/api/admin/config", &there, b"{}").0, 403);
        assert_eq!(ask("PUT", "/local/demo/api/admin/config", &here, b""), (400, "{\"error\":\"The settings are missing\"}".into()));
        assert_eq!(ask("POST", "/local/demo/api/admin/config", &here, b"{}").0, 405);
        assert_eq!(ask("PUT", "/local/demo/api/op/events", &here, b"").0, 405);
    }

    #[test]
    fn pages_are_served_and_only_read() {
        match app().handle(Request::new("GET", "/local/demo/ui/", &[], b"")) {
            Answer::Full(r) => {
                assert_eq!((r.status, r.content_type, r.encoding, r.keep), (200, "text/html; charset=utf-8", Some("gzip"), false));
            }
            _ => panic!("the page is a whole response"),
        }
        assert_eq!(ask("GET", "/local/demo/ui/missing.js", &[], b"").0, 404);
        assert_eq!(ask("POST", "/local/demo/ui/", &[], b"").0, 405);
        assert_eq!(ask("GET", "/local/demo/", &[], b"").0, 404);
    }

    #[test]
    fn the_manifest_comes_from_the_routes() {
        let a = app();
        assert_eq!(
            a.proxy(),
            vec![
                ("ui".to_string(), "http://localhost:2730".to_string(), "operator"),
                ("api/view".to_string(), "http://localhost:2730".to_string(), "viewer"),
                ("api/op".to_string(), "http://localhost:2730".to_string(), "operator"),
                ("api/admin".to_string(), "http://localhost:2730".to_string(), "admin"),
            ]
        );
        let text = a.describe();
        assert!(text.contains("\"dbus\":[\"com.example.Method\"]"), "{text}");
        assert!(text.contains("{\"apiPath\":\"api/op\",\"target\":\"http://localhost:2730\",\"access\":\"operator\"}"), "{text}");
        assert!(text.contains("{\"method\":\"PUT\",\"path\":\"api/admin/config\",\"level\":\"admin\",\"about\":\"Saves the settings.\"}"), "{text}");
    }

    #[test]
    fn a_response_carries_headers_of_the_app() {
        let mut out = Vec::new();
        crate::write(&mut out, &Response::new(200, "application/octet-stream", vec![1, 2, 3]).header("X-Demo-Progress", "20/42").header("X-Demo-Sample", " 8 ")).unwrap();
        let text = String::from_utf8_lossy(&out).into_owned();
        let (head, _) = text.split_once("\r\n\r\n").unwrap();
        assert!(head.contains("\r\nX-Demo-Progress: 20/42\r\nX-Demo-Sample: 8\r\n"), "{head}");
        // The server's own headers are still there, once each.
        assert_eq!(head.matches("Cache-Control: no-store").count(), 1, "{head}");
        assert_eq!(head.matches("Content-Length: 3").count(), 1, "{head}");
    }

    #[test]
    fn a_value_cannot_start_a_header_of_its_own() {
        let mut out = Vec::new();
        crate::write(&mut out, &Response::json(200, "{}").header("X-Demo-Name", "a\r\nSet-Cookie: x=1")).unwrap();
        let head = String::from_utf8(out).unwrap();
        assert!(head.contains("X-Demo-Name: a  Set-Cookie: x=1\r\n"), "{head}");
        assert!(!head.contains("\r\nSet-Cookie"), "{head}");
    }

    #[test]
    #[should_panic(expected = "written by the server itself")]
    fn the_servers_own_headers_cannot_be_set() {
        let _ = Response::json(200, "{}").header("cache-control", "max-age=60");
    }

    #[test]
    #[should_panic(expected = "must be letters, digits")]
    fn a_header_name_is_plain() {
        let _ = Response::json(200, "{}").header("X Demo: y", "1");
    }

    #[test]
    fn nothing_is_cached() {
        let mut out = Vec::new();
        crate::write(&mut out, &Response::json(200, "{}")).unwrap();
        let head = String::from_utf8(out).unwrap();
        assert!(head.contains("Cache-Control: no-store\r\n"), "{head}");
    }
}

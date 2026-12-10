//! The local HTTP server of a camera app, and its routes with user levels (`App`).
//!
//! A very small HTTP/1.1 server. The app only ever talks to the camera's own reverse proxy on
//! localhost, with a handful of routes, so every connection is one request on its own thread
//! and is closed afterwards. Writing it by hand keeps the binary small and lets the live stream
//! (Server-Sent Events) flush every line.

mod app;
pub mod pages;
pub use app::{document, error, ok, App, Handler, Level, Pages};

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

const MAX_HEAD: usize = 16 * 1024;
/// Largest body a request may carry: one piece of an uploaded video file.
pub const MAX_BODY: usize = 4 * 1024 * 1024;

pub struct Request {
    pub method: String,
    /// Path without the query, percent-decoded.
    pub path: String,
    /// The query as it came, without the "?".
    query: String,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    /// A request made by hand, for tests and for calling a handler directly. `target` is the path with its query.
    pub fn new(method: &str, target: &str, headers: &[(&str, &str)], body: &[u8]) -> Request {
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        Request { method: method.into(), path: decode(path), query: query.into(), headers: headers.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect(), body: body.to_vec() }
    }

    /// A query parameter, percent-decoded.
    pub fn param(&self, name: &str) -> Option<String> {
        self.query.split('&').filter_map(|pair| pair.split_once('=')).find(|(key, _)| *key == name).map(|(_, value)| decode(value))
    }

    /// The query as it came, without the "?".
    pub fn query(&self) -> &str {
        &self.query
    }

    /// The user the camera's proxy has verified, when the request came through it.
    pub fn user(&self) -> Option<&str> {
        self.header("X-Remote-User")
    }

    /// The names of the headers the request carried, in their order.
    pub fn header_names(&self) -> impl Iterator<Item = &str> {
        self.headers.iter().map(|(n, _)| n.as_str())
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
    /// "gzip" when the body is compressed.
    pub encoding: Option<&'static str>,
    /// May the browser keep it? Only files whose name changes with their content.
    pub keep: bool,
    /// Headers of the app's own, in the order they were added. Set them with [`Response::header`].
    headers: Vec<(String, String)>,
}

/// The headers the server writes itself. An app cannot set them: what they say follows from the
/// response (its length, its kind) or is a rule of the kit (nothing is cached).
const OWN_HEADERS: [&str; 7] = ["Content-Type", "Content-Length", "Content-Encoding", "Transfer-Encoding", "Cache-Control", "Connection", "X-Content-Type-Options"];

impl Response {
    pub fn new(status: u16, content_type: &'static str, body: impl Into<Vec<u8>>) -> Response {
        Response { status, content_type, body: body.into(), encoding: None, keep: false, headers: Vec::new() }
    }
    pub fn json(status: u16, body: impl Into<Vec<u8>>) -> Response {
        Response::new(status, "application/json", body)
    }
    pub fn text(status: u16, body: &str) -> Response {
        Response::new(status, "text/plain; charset=utf-8", body)
    }

    /// Adds a header of the app's own, for a fact about the answer that does not fit into its
    /// body: how far a piece of work is when the body is a picture or packed numbers, for example.
    /// Name it `X-<App>-<What>`. The page reads it with `response.headers.get(..)`.
    ///
    /// The name is letters, digits and `-`, and none of the headers the server writes itself
    /// (`Content-Type`, `Content-Length`, `Content-Encoding`, `Transfer-Encoding`, `Cache-Control`,
    /// `Connection`, `X-Content-Type-Options`): both are mistakes in the app's code and stop it with
    /// a sentence. A line break or another control character in the value becomes a space, so a
    /// value that came from outside cannot start a header of its own.
    ///
    /// ```
    /// use acapkit_http::Response;
    /// let r = Response::new(200, "application/octet-stream", vec![1, 2, 3]).header("X-Demo-Progress", "20/42");
    /// assert_eq!(r.headers().collect::<Vec<_>>(), [("X-Demo-Progress", "20/42")]);
    /// ```
    pub fn header(mut self, name: &str, value: &str) -> Response {
        assert!(!name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'), "the header name {name:?} must be letters, digits and \"-\"");
        assert!(!OWN_HEADERS.iter().any(|own| own.eq_ignore_ascii_case(name)), "the header {name} is written by the server itself and cannot be set");
        let value: String = value.trim().chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        self.headers.push((name.to_string(), value));
        self
    }

    /// The headers of the app's own, in the order they were added: (name, value).
    pub fn headers(&self) -> impl Iterator<Item = (&str, &str)> {
        self.headers.iter().map(|(n, v)| (n.as_str(), v.as_str()))
    }
}

/// What a handler answers: a whole response, or a stream it writes itself.
pub enum Answer {
    Full(Response),
    /// The handler gets the socket after the response head was sent (Server-Sent Events).
    Stream(Box<dyn FnOnce(&mut TcpStream) + Send>),
    /// A file of the camera's disk, sent as a download piece by piece, so that a large one never
    /// has to fit into memory. It is always sent as bytes to keep (never as a page the browser
    /// would show), whatever its name says: a file a user brought must not run as a page of the camera.
    File(std::path::PathBuf),
}

pub fn serve<H>(addr: &str, handler: H) -> std::io::Result<()>
where
    H: Fn(Request) -> Answer + Send + Sync + 'static,
{
    let listener = TcpListener::bind(addr)?;
    let handler = Arc::new(handler);
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let handler = handler.clone();
        let _ = std::thread::Builder::new().name("http".into()).spawn(move || connection(stream, &*handler));
    }
    Ok(())
}

fn connection(mut stream: TcpStream, handler: &dyn Fn(Request) -> Answer) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_nodelay(true);
    let request = match read(&stream) {
        Ok(r) => r,
        Err(status) => {
            // The same shape as the API's own errors, so the page can show the sentence.
            let text = match status {
                413 => "Too large: a request may carry 4 MB at most",
                411 => "The request must say how long its body is",
                _ => "Bad request",
            };
            if status == 413 {
                // The sender is still sending. An answer before it is done reaches a browser behind
                // the camera's proxy as "502 Bad Gateway", so what comes is taken and thrown away
                // (64 MB at most, and no pause longer than a second).
                let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                let _ = std::io::copy(&mut (&stream).take(64 * 1024 * 1024), &mut std::io::sink());
            }
            let _ = write(&mut stream, &Response::json(status, format!("{{\"error\":{}}}", acapkit_json::string(text))));
            return;
        }
    };
    match handler(request) {
        Answer::Full(response) => {
            let _ = write(&mut stream, &response);
        }
        Answer::Stream(run) => {
            // X-Accel-Buffering and no-transform ask proxies to pass every event on at once.
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store, no-transform\r\nX-Accel-Buffering: no\r\nConnection: close\r\n\r\n";
            // A reader that stops taking data must not hold the stream, and with it the run, forever.
            let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
            if stream.write_all(head.as_bytes()).is_ok() {
                run(&mut stream);
            }
        }
        Answer::File(path) => {
            let opened = std::fs::File::open(&path).and_then(|file| file.metadata().map(|meta| (file, meta)));
            match opened {
                Ok((mut file, meta)) if meta.is_file() => {
                    let head = format!("HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nContent-Disposition: attachment\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n", meta.len());
                    // A reader that stops taking data must not hold the file open forever.
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
                    if stream.write_all(head.as_bytes()).is_ok() {
                        let _ = std::io::copy(&mut file, &mut stream);
                    }
                }
                _ => {
                    let _ = write(&mut stream, &Response::json(404, "{\"error\":\"There is no such file\"}"));
                }
            }
        }
    }
}

fn read(stream: &TcpStream) -> Result<Request, u16> {
    let mut reader = BufReader::new(stream.take((MAX_HEAD + MAX_BODY) as u64));
    let mut line = String::new();
    let mut head = 0;
    let mut next = |reader: &mut BufReader<_>, line: &mut String| -> Result<(), u16> {
        line.clear();
        let n = reader.read_line(line).map_err(|_| 400u16)?;
        head += n;
        if n == 0 || head > MAX_HEAD {
            return Err(400);
        }
        Ok(())
    };
    next(&mut reader, &mut line)?;
    let mut parts = line.split_whitespace();
    let (method, target) = (parts.next().ok_or(400u16)?.to_string(), parts.next().ok_or(400u16)?.to_string());
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let (path, query) = (decode(path), query.to_string());
    let mut headers = Vec::new();
    loop {
        next(&mut reader, &mut line)?;
        let l = line.trim_end();
        if l.is_empty() {
            break;
        }
        let (name, value) = l.split_once(':').ok_or(400u16)?;
        headers.push((name.trim().to_string(), value.trim().to_string()));
    }
    let mut request = Request { method, path, query, headers, body: Vec::new() };
    if request.header("Transfer-Encoding").is_some() {
        return Err(411);
    }
    let length: usize = match request.header("Content-Length") {
        Some(v) => v.parse().map_err(|_| 400u16)?,
        None => 0,
    };
    if length > MAX_BODY {
        return Err(413);
    }
    request.body.resize(length, 0);
    reader.read_exact(&mut request.body).map_err(|_| 400u16)?;
    Ok(request)
}

pub(crate) fn write(stream: &mut impl Write, r: &Response) -> std::io::Result<()> {
    let reason = match r.status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Content Too Large",
        422 => "Unprocessable Content",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        507 => "Insufficient Storage",
        _ => "Error",
    };
    // no-store by default: after an update of the app the browser must not show the old page.
    // Files with a content hash in their name can be kept for good: a new build has new names.
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\n{}{}Cache-Control: {}\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        r.status,
        reason,
        r.content_type,
        r.body.len(),
        r.encoding.map(|e| format!("Content-Encoding: {e}\r\n")).unwrap_or_default(),
        own_headers(r),
        if r.keep { "public, max-age=31536000, immutable" } else { "no-store" }
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(&r.body)?;
    stream.flush()
}

/// The lines of the app's own headers, each ended.
fn own_headers(r: &Response) -> String {
    r.headers.iter().map(|(name, value)| format!("{name}: {value}\r\n")).collect()
}

/// Percent-decoding of a path or a query value: every %XX becomes its byte. Bytes that do not form
/// UTF-8 are replaced.
pub fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A value of a query text ("a=1&b=2"), percent-decoded.
pub fn query_value(query: &str, name: &str) -> Option<String> {
    query.split('&').filter_map(|pair| pair.split_once('=')).find(|(key, _)| *key == name).map(|(_, value)| decode(value))
}

/// A state-changing request from a browser must come from a page of this camera: the Origin
/// header names the host the browser used, which the proxy passes on as X-Forwarded-Host (or
/// Host). A request without Origin is no browser's cross-site request (a script, the camera's own
/// event rules); the camera's web server has checked its login like every other.
pub fn same_origin(request: &Request) -> bool {
    let Some(origin) = request.header("Origin") else { return true };
    let host = origin.split_once("://").map(|(_, h)| h).unwrap_or(origin);
    let named = request.header("X-Forwarded-Host").or(request.header("Host")).unwrap_or("");
    named.split(',').any(|h| h.trim().eq_ignore_ascii_case(host))
}

/// One message of a stream of server-sent events. `event` names it; without a name the page gets it as "message".
pub fn send_event(stream: &mut TcpStream, event: Option<&str>, data: &str) -> std::io::Result<()> {
    let mut text = String::new();
    if let Some(name) = event {
        text.push_str("event: ");
        text.push_str(name);
        text.push('\n');
    }
    for line in data.split('\n') {
        text.push_str("data: ");
        text.push_str(line);
        text.push('\n');
    }
    text.push('\n');
    stream.write_all(text.as_bytes())?;
    stream.flush()
}

//! The local HTTP server of a camera app, and its routes with user levels (`App`).
//!
//! A very small HTTP/1.1 server. The app only ever talks to the camera's own reverse proxy on
//! localhost, with a handful of routes, so every connection is one request on its own thread
//! and is closed afterwards. Writing it by hand keeps the binary small and lets the live stream
//! (Server-Sent Events) flush every line.
//!
//! Only so many requests are answered at once ([`MOST_CONNECTIONS`], or `App::connections`): one
//! more is told at once that the app is busy (503), so a burst of requests cannot take the
//! camera's memory with a thread each.

mod app;
pub mod pages;
pub use app::{document, error, ok, App, Handler, Level, Pages};

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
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
    /// The request came as HTTP/1.0, which knows no body in pieces.
    old: bool,
}

impl Request {
    /// A request made by hand, for tests and for calling a handler directly. `target` is the path with its query.
    pub fn new(method: &str, target: &str, headers: &[(&str, &str)], body: &[u8]) -> Request {
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        Request { method: method.into(), path: decode(path), query: query.into(), headers: headers.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect(), body: body.to_vec(), old: false }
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

/// What a handler answers: a whole response, a body it writes piece by piece, a stream of events,
/// or a file.
pub enum Answer {
    Full(Response),
    /// The handler gets the socket after the response head was sent (Server-Sent Events).
    Stream(Box<dyn FnOnce(&mut TcpStream) + Send>),
    /// A file of the camera's disk, sent as a download piece by piece, so that a large one never
    /// has to fit into memory. It is always sent as bytes to keep (never as a page the browser
    /// would show), whatever its name says: a file a user brought must not run as a page of the camera.
    File(std::path::PathBuf),
    /// A body the handler writes piece by piece, for an answer that is too large to be built in
    /// memory first or whose length is not known when it starts: an export of many rows. Make it
    /// with [`pieces`]. The response gives the status, the kind and the headers of the app's own;
    /// its body is not used.
    Pieces(Response, PiecesRun),
}

/// The work that writes a body piece by piece. See [`pieces`].
pub type PiecesRun = Box<dyn FnOnce(&mut dyn Write) -> std::io::Result<()> + Send>;

/// An answer whose body is written piece by piece (chunked transfer). `run` writes to what it is
/// given, as much and as often as it likes; nothing has to fit into memory at once. About every
/// 16 KB go out as one piece, and `flush()` sends what is there at once.
///
/// When `run` returns an error, or the reader has gone away (then a write fails: return its
/// error), the answer ends without its closing piece, so the reader knows it is not whole.
///
/// ```
/// use std::io::Write;
/// let answer = acapkit_http::pieces("text/csv; charset=utf-8", |out| {
///     writeln!(out, "id,seconds")?;
///     for row in 0..100_000 {
///         writeln!(out, "{row},{}", row * 2)?;
///     }
///     Ok(())
/// });
/// ```
///
/// For a download with a name, or another fact beside the body, give a response of your own:
/// `Answer::Pieces(Response::new(200, "text/csv; charset=utf-8", "").header("Content-Disposition", "attachment; filename=\"tracks.csv\""), Box::new(|out| ..))`.
pub fn pieces(content_type: &'static str, run: impl FnOnce(&mut dyn Write) -> std::io::Result<()> + Send + 'static) -> Answer {
    Answer::Pieces(Response::new(200, content_type, Vec::new()), Box::new(run))
}

/// Writes a body as pieces of a chunked transfer: what is written is gathered and sent as one
/// piece when about 16 KB are there, on `flush`, and at the end.
struct Chunks<W: Write> {
    out: W,
    held: Vec<u8>,
    /// Without the frame of pieces: for a reader that speaks HTTP/1.0, where the end of the
    /// connection ends the body.
    plain: bool,
}

const PIECE: usize = 16 * 1024;

impl<W: Write> Chunks<W> {
    fn new(out: W, plain: bool) -> Chunks<W> {
        Chunks { out, held: Vec::with_capacity(PIECE), plain }
    }

    fn send(&mut self) -> std::io::Result<()> {
        if self.held.is_empty() {
            return Ok(());
        }
        if self.plain {
            self.out.write_all(&self.held)?;
        } else {
            write!(self.out, "{:x}\r\n", self.held.len())?;
            self.out.write_all(&self.held)?;
            self.out.write_all(b"\r\n")?;
        }
        self.held.clear();
        Ok(())
    }

    /// Sends what is left and the piece of length zero that ends the body.
    fn finish(mut self) -> std::io::Result<()> {
        self.send()?;
        if !self.plain {
            self.out.write_all(b"0\r\n\r\n")?;
        }
        self.out.flush()
    }
}

impl<W: Write> Write for Chunks<W> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.held.extend_from_slice(bytes);
        if self.held.len() >= PIECE {
            self.send()?;
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.send()?;
        self.out.flush()
    }
}

/// Writes the head of an answer in pieces, runs the work, and ends the body when the work did.
fn write_pieces(stream: &mut impl Write, head: &Response, old: bool, run: PiecesRun) -> std::io::Result<()> {
    let text = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\n{}{}Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        head.status,
        reason(head.status),
        head.content_type,
        if old { "" } else { "Transfer-Encoding: chunked\r\n" },
        own_headers(head)
    );
    stream.write_all(text.as_bytes())?;
    let mut body = Chunks::new(stream, old);
    run(&mut body)?;
    body.finish()
}

/// How many requests are answered at once unless the app says otherwise. Each is a thread; a page
/// holds one for every stream of events it listens to, and a few for what it reads.
pub const MOST_CONNECTIONS: usize = 64;

/// Listens on `addr` and answers every request with `handler`, [`MOST_CONNECTIONS`] at once.
pub fn serve<H>(addr: &str, handler: H) -> std::io::Result<()>
where
    H: Fn(Request) -> Answer + Send + Sync + 'static,
{
    serve_at_most(addr, MOST_CONNECTIONS, handler)
}

/// Like [`serve`], with at most `most` requests answered at once. One more is answered with 503
/// and a sentence right away, without a thread of its own, so that a burst of requests cannot
/// take the device's memory.
pub fn serve_at_most<H>(addr: &str, most: usize, handler: H) -> std::io::Result<()>
where
    H: Fn(Request) -> Answer + Send + Sync + 'static,
{
    serve_on(TcpListener::bind(addr)?, most, handler)
}

/// Counts one request that is being answered, until it is dropped.
struct Counted(Arc<AtomicUsize>);

impl Drop for Counted {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn serve_on<H>(listener: TcpListener, most: usize, handler: H) -> std::io::Result<()>
where
    H: Fn(Request) -> Answer + Send + Sync + 'static,
{
    let handler = Arc::new(handler);
    let running = Arc::new(AtomicUsize::new(0));
    // The requests that are one too many are told so by one thread, a few waiting at most; what
    // does not fit there is closed without an answer.
    let (busy, told) = std::sync::mpsc::sync_channel::<TcpStream>(16);
    std::thread::Builder::new().name("http-busy".into()).spawn(move || {
        for stream in told {
            tell_busy(stream);
        }
    })?;
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        if running.fetch_add(1, Ordering::SeqCst) >= most.max(1) {
            running.fetch_sub(1, Ordering::SeqCst);
            let _ = busy.try_send(stream);
            continue;
        }
        let counted = Counted(running.clone());
        let handler = handler.clone();
        // When no thread can be made, the closure is dropped and with it the count and the connection.
        let _ = std::thread::Builder::new().name("http".into()).spawn(move || {
            let _counted = counted;
            connection(stream, &*handler)
        });
    }
    Ok(())
}

/// Answers a request that is one too many. The request is read first (for a second at most):
/// an answer before the sender is done reaches a browser behind the camera's proxy as 502.
fn tell_busy(mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
    let _ = read(&stream);
    let _ = write(&mut stream, &Response::json(503, "{\"error\":\"The app is busy with other requests. Try again in a moment.\"}"));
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
    let old = request.old;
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
        Answer::Pieces(head, run) => {
            // A reader that stops taking data must not hold the work, and what it reads from, forever.
            let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
            let _ = write_pieces(&mut stream, &head, old, run);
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
    let old = parts.next() == Some("HTTP/1.0");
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
    let mut request = Request { method, path, query, headers, body: Vec::new(), old };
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

/// The words that follow a status in the first line of an answer.
fn reason(status: u16) -> &'static str {
    match status {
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
    }
}

pub(crate) fn write(stream: &mut impl Write, r: &Response) -> std::io::Result<()> {
    let reason = reason(r.status);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The body of an answer in pieces, put together again, and whether its closing piece came.
    fn joined(mut rest: &[u8]) -> (Vec<u8>, bool) {
        let mut out = Vec::new();
        loop {
            let Some(end) = rest.windows(2).position(|w| w == b"\r\n") else { return (out, false) };
            let size = usize::from_str_radix(std::str::from_utf8(&rest[..end]).unwrap(), 16).unwrap();
            rest = &rest[end + 2..];
            if size == 0 {
                return (out, rest == b"\r\n");
            }
            out.extend_from_slice(&rest[..size]);
            assert_eq!(&rest[size..size + 2], b"\r\n");
            rest = &rest[size + 2..];
        }
    }

    fn split(answer: &[u8]) -> (String, &[u8]) {
        let at = answer.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        (String::from_utf8_lossy(&answer[..at]).into_owned(), &answer[at + 4..])
    }

    #[test]
    fn a_body_in_pieces_arrives_whole() {
        let mut out = Vec::new();
        let head = Response::new(200, "text/csv; charset=utf-8", "").header("Content-Disposition", "attachment; filename=\"rows.csv\"");
        write_pieces(&mut out, &head, false, Box::new(|body| {
            for row in 0..20_000 {
                writeln!(body, "{row},{}", row * 2)?;
            }
            Ok(())
        }))
        .unwrap();
        let (head, rest) = split(&out);
        assert!(head.starts_with("HTTP/1.1 200 OK\r\nContent-Type: text/csv; charset=utf-8\r\nTransfer-Encoding: chunked\r\n"), "{head}");
        assert!(head.contains("Content-Disposition: attachment; filename=\"rows.csv\"") && head.contains("Cache-Control: no-store") && !head.contains("Content-Length"), "{head}");
        let (body, ended) = joined(rest);
        assert!(ended);
        let want: String = (0..20_000).map(|row| format!("{row},{}\n", row * 2)).collect();
        assert_eq!(body, want.as_bytes());
        // Many small writes became few pieces of about 16 KB.
        assert!(rest.len() < want.len() + 200, "{} bytes of frame", rest.len() - want.len());
    }

    #[test]
    fn an_empty_body_and_a_flush_are_right() {
        let mut out = Vec::new();
        write_pieces(&mut out, &Response::new(200, "text/plain; charset=utf-8", ""), false, Box::new(|_| Ok(()))).unwrap();
        assert_eq!(split(&out).1, b"0\r\n\r\n");
        let mut out = Vec::new();
        write_pieces(&mut out, &Response::new(200, "text/plain; charset=utf-8", ""), false, Box::new(|body| {
            body.write_all(b"one")?;
            body.flush()?; // sent at once, as a piece of its own
            body.flush()?; // nothing to send: no empty piece, which would end the body
            body.write_all(b"two")
        }))
        .unwrap();
        assert_eq!(split(&out).1, b"3\r\none\r\n3\r\ntwo\r\n0\r\n\r\n");
    }

    #[test]
    fn work_that_fails_leaves_the_body_open() {
        let mut out = Vec::new();
        let done = write_pieces(&mut out, &Response::new(200, "text/plain; charset=utf-8", ""), false, Box::new(|body| {
            body.write_all(b"half")?;
            body.flush()?;
            Err(std::io::Error::other("the card is gone"))
        }));
        assert!(done.is_err());
        let (body, ended) = joined(split(&out).1);
        assert_eq!((body.as_slice(), ended), (&b"half"[..], false));
    }

    #[test]
    fn an_old_reader_gets_the_body_without_pieces() {
        let mut out = Vec::new();
        write_pieces(&mut out, &Response::new(200, "text/plain; charset=utf-8", ""), true, Box::new(|body| body.write_all(b"plain text"))).unwrap();
        let (head, rest) = split(&out);
        assert!(!head.contains("Transfer-Encoding"), "{head}");
        assert_eq!(rest, b"plain text");
    }

    /// Sends one GET and gives the whole answer back as text.
    fn get(addr: std::net::SocketAddr, path: &str) -> String {
        let mut client = TcpStream::connect(addr).unwrap();
        client.write_all(format!("GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes()).unwrap();
        let mut answer = String::new();
        let _ = client.read_to_string(&mut answer);
        answer
    }

    #[test]
    fn one_request_too_many_is_told_that_the_app_is_busy() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (release, held) = std::sync::mpsc::channel::<()>();
        let held = std::sync::Mutex::new(held);
        let (entered, arrived) = std::sync::mpsc::channel::<()>();
        let entered = std::sync::Mutex::new(entered);
        std::thread::spawn(move || {
            serve_on(listener, 2, move |request| {
                if request.path == "/hold" {
                    entered.lock().unwrap().send(()).unwrap();
                    let _ = held.lock().unwrap().recv();
                }
                Answer::Full(Response::text(200, "done"))
            })
        });
        let first = std::thread::spawn(move || get(addr, "/hold"));
        let second = std::thread::spawn(move || get(addr, "/hold"));
        // Both are inside their handlers now (the second waits for the first to let go of the receiver, which is as good).
        arrived.recv().unwrap();
        while crate::tests::waiting(addr) < 2 {
            std::thread::sleep(Duration::from_millis(10));
        }
        let third = get(addr, "/quick");
        assert!(third.starts_with("HTTP/1.1 503 Service Unavailable"), "{third}");
        assert!(third.ends_with("{\"error\":\"The app is busy with other requests. Try again in a moment.\"}"), "{third}");
        release.send(()).unwrap();
        release.send(()).unwrap();
        assert!(first.join().unwrap().ends_with("done") && second.join().unwrap().ends_with("done"));
        // The two places are free again.
        let mut after = String::new();
        for _ in 0..200 {
            after = get(addr, "/quick");
            if after.starts_with("HTTP/1.1 200") {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(after.ends_with("done"), "{after}");
    }

    /// How many requests the server at `addr` is answering, seen from outside: a quick request is refused when both places are taken.
    fn waiting(addr: std::net::SocketAddr) -> usize {
        if get(addr, "/quick").starts_with("HTTP/1.1 503") { 2 } else { 0 }
    }

    #[test]
    fn a_request_over_a_real_socket_is_answered_in_pieces() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            connection(stream, &|request| {
                let n: usize = request.param("rows").unwrap().parse().unwrap();
                pieces("text/plain; charset=utf-8", move |out| {
                    for row in 0..n {
                        writeln!(out, "row {row}")?;
                    }
                    Ok(())
                })
            });
        });
        let mut client = TcpStream::connect(addr).unwrap();
        client.write_all(b"GET /rows?rows=5000 HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let mut answer = Vec::new();
        client.read_to_end(&mut answer).unwrap();
        let (head, rest) = split(&answer);
        assert!(head.contains("Transfer-Encoding: chunked"), "{head}");
        let (body, ended) = joined(rest);
        assert!(ended);
        assert_eq!(body.split(|b| *b == b'\n').count(), 5001);
    }
}

//! The camera's own HTTP API (VAPIX), called from inside the app.
//!
//! The way is the one of the ACAP Native SDK example "vapix": ask the camera over D-Bus for the
//! credentials of a service account, then call `http://127.0.0.12/...` with them. The credentials
//! are honoured only on that address. The manifest must list the D-Bus method [`DBUS_METHOD`];
//! with `acapkit-http` that is `App::dbus(acapkit_vapix::DBUS_METHOD)`.
//!
//! Nothing is linked: D-Bus goes through `libgio-2.0.so.0`, opened at run time. HTTP is a small
//! client on a TCP socket, one request per connection.
//!
//! The credentials stay in this crate. They never reach an error message or the log.

use acapkit_dl::{libloading, open, symbol};
use acapkit_glib::{glib, take_error, GError};
use std::ffi::{c_char, c_int, c_void, CStr};
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The D-Bus method the app's manifest must list under `resources.dbus.requiredMethods`.
pub const DBUS_METHOD: &str = "com.axis.HTTPConf1.VAPIXServiceAccounts1.GetCredentials";

/// The loopback address on which the camera offers VAPIX to apps.
const ADDRESS: Ipv4Addr = Ipv4Addr::new(127, 0, 0, 12);
const PORT: u16 = 80;
/// The largest answer that is read.
const MAX_ANSWER: usize = 16 * 1024 * 1024;
/// A wait is cut into steps of this length, so a request to stop is noticed.
const STEP: Duration = Duration::from_millis(100);
const SETUP: Duration = Duration::from_secs(3);

const BUS_NAME: &CStr = c"com.axis.HTTPConf1";
const OBJECT_PATH: &CStr = c"/com/axis/HTTPConf1/VAPIXServiceAccounts1";
const INTERFACE: &CStr = c"com.axis.HTTPConf1.VAPIXServiceAccounts1";
const METHOD: &CStr = c"GetCredentials";
const ACCOUNT_ID: &CStr = c"default";
/// GBusType: G_BUS_TYPE_SYSTEM.
const SYSTEM_BUS: c_int = 1;

/// What went wrong, as a word for code and a sentence for people.
#[derive(Debug)]
pub struct Error {
    /// `no-account`, `connection`, `stopped`, `too-large`, `bad-answer`.
    pub code: &'static str,
    pub message: String,
}

fn error(code: &'static str, message: impl Into<String>) -> Error {
    Error { code, message: message.into() }
}

pub struct Response {
    pub status: u16,
    pub content_type: String,
    pub body: Vec<u8>,
}

impl Response {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

type Variant = *mut c_void;
type Connection = *mut c_void;

/// The opened library and the functions looked up in it.
struct Gio {
    bus_get_sync: unsafe extern "C" fn(c_int, *mut c_void, *mut *mut GError) -> Connection,
    #[allow(clippy::type_complexity)]
    call_sync: unsafe extern "C" fn(Connection, *const c_char, *const c_char, *const c_char, *const c_char, Variant, *const c_void, c_int, c_int, *mut c_void, *mut *mut GError) -> Variant,
    object_unref: unsafe extern "C" fn(*mut c_void),
    variant_new_string: unsafe extern "C" fn(*const c_char) -> Variant,
    variant_new_tuple: unsafe extern "C" fn(*const Variant, usize) -> Variant,
    variant_get_type_string: unsafe extern "C" fn(Variant) -> *const c_char,
    variant_get_child_value: unsafe extern "C" fn(Variant, usize) -> Variant,
    variant_get_string: unsafe extern "C" fn(Variant, *mut usize) -> *const c_char,
    variant_unref: unsafe extern "C" fn(Variant),
    _library: libloading::Library,
}

impl Gio {
    fn open() -> Result<Gio, String> {
        glib()?;
        unsafe {
            let library = open("libgio-2.0.so.0")?;
            Ok(Gio {
                bus_get_sync: symbol(&library, "g_bus_get_sync")?,
                call_sync: symbol(&library, "g_dbus_connection_call_sync")?,
                object_unref: symbol(&library, "g_object_unref")?,
                variant_new_string: symbol(&library, "g_variant_new_string")?,
                variant_new_tuple: symbol(&library, "g_variant_new_tuple")?,
                variant_get_type_string: symbol(&library, "g_variant_get_type_string")?,
                variant_get_child_value: symbol(&library, "g_variant_get_child_value")?,
                variant_get_string: symbol(&library, "g_variant_get_string")?,
                variant_unref: symbol(&library, "g_variant_unref")?,
                _library: library,
            })
        }
    }

    /// Asks the camera for the service account and returns the value of the Authorization
    /// header. The error text names the D-Bus method and never holds a part of the answer.
    fn authorization(&self) -> Result<String, String> {
        let answer = unsafe {
            let mut error: *mut GError = std::ptr::null_mut();
            let bus = (self.bus_get_sync)(SYSTEM_BUS, std::ptr::null_mut(), &mut error);
            if bus.is_null() {
                return Err(format!("D-Bus system bus: {}", take_error(error).1));
            }
            // The parameters "(s)": a tuple with the account id. The call takes them over.
            let id = (self.variant_new_string)(ACCOUNT_ID.as_ptr());
            let parameters = (self.variant_new_tuple)(&id, 1);
            let reply = (self.call_sync)(bus, BUS_NAME.as_ptr(), OBJECT_PATH.as_ptr(), INTERFACE.as_ptr(), METHOD.as_ptr(), parameters, std::ptr::null(), 0, SETUP.as_millis() as c_int, std::ptr::null_mut(), &mut error);
            (self.object_unref)(bus);
            if reply.is_null() {
                return Err(format!("{DBUS_METHOD}: {}", take_error(error).1));
            }
            // The answer is copied into Rust and released before anything else happens.
            let mut text = None;
            if CStr::from_ptr((self.variant_get_type_string)(reply)).to_bytes() == b"(s)" {
                let child = (self.variant_get_child_value)(reply, 0);
                text = Some(CStr::from_ptr((self.variant_get_string)(child, std::ptr::null_mut())).to_string_lossy().into_owned());
                (self.variant_unref)(child);
            }
            (self.variant_unref)(reply);
            text
        };
        // "user:pass"
        match answer.as_deref().map(str::trim).and_then(|a| a.split_once(':')) {
            Some((user, pass)) if !user.is_empty() && !pass.is_empty() => Ok(format!("Basic {}", base64(format!("{user}:{pass}").as_bytes()))),
            _ => Err(format!("{DBUS_METHOD}: unexpected answer")),
        }
    }
}

fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { ALPHABET[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { ALPHABET[n as usize & 63] as char } else { '=' });
    }
    out
}

/// The camera's API, ready to be called.
pub struct Vapix {
    gio: Gio,
    /// The value of the Authorization header. The camera replaces the account now and then.
    authorization: Mutex<String>,
    agent: String,
}

impl Vapix {
    /// Opens GIO and asks for the service account once. Fails on a PC, on a device without the
    /// D-Bus method, and when the manifest does not list [`DBUS_METHOD`]: the app then reports
    /// VAPIX as missing with this reason.
    pub fn open(app_name: &str) -> Result<Vapix, String> {
        let gio = Gio::open()?;
        let authorization = gio.authorization()?;
        Ok(Vapix { gio, authorization: Mutex::new(authorization), agent: app_name.to_string() })
    }

    pub fn get(&self, path: &str) -> Result<Response, Error> {
        self.request("GET", path, None, Duration::from_secs(15), &|| false)
    }

    pub fn post(&self, path: &str, content_type: &str, body: &[u8]) -> Result<Response, Error> {
        self.request("POST", path, Some((content_type, body)), Duration::from_secs(15), &|| false)
    }

    /// One request. `path` starts with `/` and holds the query. `stopped` is asked every 100 ms;
    /// when it says yes the request is given up.
    pub fn request(&self, method: &str, path: &str, body: Option<(&str, &[u8])>, timeout: Duration, stopped: &dyn Fn() -> bool) -> Result<Response, Error> {
        if !path.starts_with('/') || path.bytes().any(|b| b <= b' ' || b == 0x7f) {
            return Err(error("bad-answer", "A VAPIX path starts with / and has no spaces"));
        }
        let authorization = self.authorization.lock().unwrap().clone();
        let answer = exchange(method, path, body, &authorization, &self.agent, timeout, stopped)?;
        if answer.status != 401 {
            return Ok(answer);
        }
        // The camera no longer accepts the account: ask for the new one, once.
        let renewed = self.gio.authorization().map_err(|e| error("no-account", format!("The camera gave no VAPIX service account: {e}")))?;
        *self.authorization.lock().unwrap() = renewed.clone();
        exchange(method, path, body, &renewed, &self.agent, timeout, stopped)
    }
}

fn connection(what: &str, e: std::io::Error) -> Error {
    error("connection", format!("VAPIX at {ADDRESS}: {what}: {e}"))
}

fn waiting(e: &std::io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted)
}

fn exchange(method: &str, path: &str, body: Option<(&str, &[u8])>, authorization: &str, agent: &str, timeout: Duration, stopped: &dyn Fn() -> bool) -> Result<Response, Error> {
    let end = Instant::now() + timeout;
    let gone = || error("stopped", "The request was given up before the camera answered");
    let mut stream = TcpStream::connect_timeout(&SocketAddr::from((ADDRESS, PORT)), SETUP.min(timeout)).map_err(|e| connection("no connection", e))?;
    stream.set_read_timeout(Some(STEP)).and_then(|_| stream.set_write_timeout(Some(STEP))).map_err(|e| connection("socket", e))?;
    let _ = stream.set_nodelay(true);

    let mut message = format!("{method} {path} HTTP/1.1\r\nHost: {ADDRESS}\r\nAuthorization: {authorization}\r\nUser-Agent: {agent}\r\nAccept: */*\r\nConnection: close\r\n");
    if let Some((content_type, body)) = body {
        if !content_type.is_empty() {
            message.push_str(&format!("Content-Type: {content_type}\r\n"));
        }
        message.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    message.push_str("\r\n");
    let mut message = message.into_bytes();
    if let Some((_, body)) = body {
        message.extend_from_slice(body);
    }
    let mut sent = 0;
    while sent < message.len() {
        if stopped() || Instant::now() > end {
            return Err(gone());
        }
        match stream.write(&message[sent..]) {
            Ok(0) => return Err(connection("sending", ErrorKind::WriteZero.into())),
            Ok(n) => sent += n,
            Err(e) if waiting(&e) => {}
            Err(e) => return Err(connection("sending", e)),
        }
    }
    // The connection is closed by the camera after the answer, so everything is read to the end.
    let mut raw = Vec::new();
    let mut piece = [0u8; 16 * 1024];
    loop {
        if stopped() || Instant::now() > end {
            return Err(gone());
        }
        match stream.read(&mut piece) {
            Ok(0) => break,
            Ok(n) => {
                raw.extend_from_slice(&piece[..n]);
                if raw.len() > MAX_ANSWER {
                    return Err(error("too-large", "The camera's answer is larger than 16 MB"));
                }
                if complete(&raw) {
                    break;
                }
            }
            Err(e) if waiting(&e) => {}
            // Some servers reset instead of closing once everything is sent.
            Err(e) if e.kind() == ErrorKind::ConnectionReset && !raw.is_empty() => break,
            Err(e) => return Err(connection("reading", e)),
        }
    }
    parse(&raw)
}

fn find(data: &[u8], what: &[u8]) -> Option<usize> {
    data.windows(what.len()).position(|w| w == what)
}

struct Head {
    status: u16,
    content_type: String,
    length: Option<usize>,
    chunked: bool,
    /// Where the body starts.
    at: usize,
}

fn head(raw: &[u8]) -> Option<Result<Head, Error>> {
    let end = find(raw, b"\r\n\r\n")?;
    let text = String::from_utf8_lossy(&raw[..end]);
    let mut lines = text.split("\r\n");
    let status = lines.next().and_then(|l| l.split(' ').nth(1)).and_then(|s| s.parse::<u16>().ok());
    let Some(status) = status else { return Some(Err(error("bad-answer", "The camera's answer does not start like HTTP"))) };
    let mut h = Head { status, content_type: String::new(), length: None, chunked: false, at: end + 4 };
    for line in lines {
        let Some((name, value)) = line.split_once(':') else { continue };
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "content-type" => h.content_type = value.to_string(),
            "content-length" => h.length = value.parse().ok(),
            "transfer-encoding" => h.chunked = value.to_ascii_lowercase().contains("chunked"),
            _ => {}
        }
    }
    Some(Ok(h))
}

/// Is the whole answer here already? Then the close of the connection is not waited for.
fn complete(raw: &[u8]) -> bool {
    match head(raw) {
        Some(Ok(h)) if h.chunked => raw.ends_with(b"0\r\n\r\n"),
        Some(Ok(h)) => h.length.is_some_and(|n| raw.len() >= h.at + n),
        _ => false,
    }
}

fn parse(raw: &[u8]) -> Result<Response, Error> {
    let h = head(raw).ok_or_else(|| error("bad-answer", "The camera closed the connection before it answered"))??;
    let rest = &raw[h.at..];
    let body = if h.chunked {
        let mut out = Vec::new();
        let mut at = 0;
        loop {
            let line_end = find(&rest[at..], b"\r\n").ok_or_else(|| error("bad-answer", "The camera's answer ends in the middle of a piece"))?;
            let size_text = String::from_utf8_lossy(&rest[at..at + line_end]);
            let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16).map_err(|_| error("bad-answer", "A piece of the camera's answer has no size"))?;
            at += line_end + 2;
            if size == 0 {
                break;
            }
            if at + size > rest.len() {
                return Err(error("bad-answer", "The camera's answer ends in the middle of a piece"));
            }
            out.extend_from_slice(&rest[at..at + size]);
            at += size + 2;
        }
        out
    } else {
        match h.length {
            Some(n) if n <= rest.len() => rest[..n].to_vec(),
            Some(_) => return Err(error("bad-answer", "The camera's answer is shorter than it said")),
            None => rest.to_vec(),
        }
    };
    Ok(Response { status: h.status, content_type: h.content_type, body })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_pads() {
        assert_eq!(base64(b"a"), "YQ==");
        assert_eq!(base64(b"ab"), "YWI=");
        assert_eq!(base64(b"abc"), "YWJj");
        assert_eq!(base64(b"user:pass"), "dXNlcjpwYXNz");
    }

    #[test]
    fn an_answer_with_a_length() {
        let raw = b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 5\r\n\r\nhello";
        assert!(complete(raw));
        assert!(!complete(&raw[..raw.len() - 1]));
        let r = parse(raw).unwrap();
        assert_eq!((r.status, r.content_type.as_str(), r.text().as_str()), (200, "text/plain", "hello"));
    }

    #[test]
    fn an_answer_in_pieces() {
        let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6; x=1\r\n world\r\n0\r\n\r\n";
        assert!(complete(raw));
        assert_eq!(parse(raw).unwrap().text(), "hello world");
    }

    #[test]
    fn an_answer_that_ends_with_the_connection() {
        let r = parse(b"HTTP/1.0 401 Unauthorized\r\n\r\nno").unwrap();
        assert_eq!((r.status, r.text().as_str()), (401, "no"));
        assert_eq!(parse(b"garbage").err().unwrap().code, "bad-answer");
    }

    #[test]
    fn on_a_pc_vapix_is_missing_with_a_reason() {
        if cfg!(not(target_arch = "aarch64")) {
            assert!(Vapix::open("test").is_err());
        }
    }
}

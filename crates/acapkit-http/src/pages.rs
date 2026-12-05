//! The built pages, embedded in the binary by `acapkit-assets`.

use crate::Response;

/// A file of the embedded pages. An empty name is `index.html`.
pub fn file(table: &[(&str, &[u8])], name: &str) -> Response {
    let name = if name.is_empty() { "index.html" } else { name };
    let Some((_, bytes)) = table.iter().find(|(n, _)| *n == name) else {
        return Response::text(404, "Not found");
    };
    let kind = match name.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "wasm" => "application/wasm",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    };
    let mut response = Response::new(200, kind, bytes.to_vec());
    // Embedded gzip-compressed. Nothing is kept by the browser: after an update of the app the
    // old page must not show.
    response.encoding = Some("gzip");
    response
}

/// A plain file name, so that it stays inside the folder it is meant for.
pub fn plain_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 100 && !name.starts_with('.') && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

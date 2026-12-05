# Rust

The crates behind the components. Each does one thing, has few dependencies (no async runtime, no serde), and can be used without the others it does not need.

## An app in a few lines

```rust
use acapkit_http::{document, App, Level};

include!(concat!(env!("OUT_DIR"), "/pages.rs")); // the built pages, put into the binary by build.rs

fn main() {
    acapkit_sys::stop::listen(); // the camera asks an app to stop; this hears it
    let app = App::new("myapp", env!("CARGO_PKG_VERSION"), 2740)
        .pages(Level::Viewer, PAGES)
        .get(Level::Viewer, "state", "Says how things stand.", |_, _| document("{\"running\":true}"));
    if let Err(e) = app.run() {
        eprintln!("myapp could not start: {e}");
        std::process::exit(1);
    }
}
```

A route names the lowest user level that may call it. The build asks the app for its route table and writes the camera's manifest from it, so the code and the manifest cannot drift apart. The [guide](../guide/) shows the rest: settings, files, the build.

## How the crates are made

- **The camera's libraries are opened at run time**, never linked. A device that lacks one gets a sentence that says so, and the app goes on without that part.
- **Errors are sentences for the user.** What a crate cannot do, it says in words a page can show.
- **Everything is tested on a PC** where it can be, and measured on a real camera where it cannot. What was measured is written into the [reference](../reference/).
- **No third-party wrappers** around the camera's SDK. The bindings are written from the SDK's headers and say which version.

## The crates

{{crates}}

## The example app

`examples/events` in the repository uses most of the crates together: settings, the user's files in the app's folder and on the SD card, the event list, the log, and two overlays in the video. It is the app the kit is checked with on a real camera.

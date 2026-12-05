//! For an app's `build.rs`: puts the built pages into the binary.
//!
//! ```no_run
//! // build.rs
//! fn main() {
//!     acapkit_assets::embed_pages(&[("PAGES", "ui/dist")]);
//! }
//! ```
//!
//! ```ignore
//! // main.rs
//! include!(concat!(env!("OUT_DIR"), "/pages.rs"));
//! let app = acapkit_http::App::new("demo", "1.0.0", 2730).pages(acapkit_http::Level::Viewer, PAGES);
//! ```
//!
//! With the feature `embed` of the app the files are gzip-compressed and included. Without it
//! the table is empty, so the app builds on a PC without the pages being built first.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn walk(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())).flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, files);
        } else {
            files.push(path);
        }
    }
}

/// The files of one folder as the Rust source of `pub static <name>: &[(&str, &[u8])]`.
/// `packed` is where the compressed copies go. With `include` false the table is empty.
pub fn table(name: &str, folder: &Path, packed: &Path, include: bool) -> String {
    let mut out = format!("pub static {name}: &[(&str, &[u8])] = &[\n");
    if include {
        assert!(folder.join("index.html").exists(), "{} has no index.html: build the pages first", folder.display());
        std::fs::create_dir_all(packed).unwrap();
        let mut files = Vec::new();
        walk(folder, &mut files);
        files.sort();
        for (i, file) in files.iter().enumerate() {
            let target = packed.join(format!("{i}.gz"));
            let mut encoder = flate2::write::GzEncoder::new(std::fs::File::create(&target).unwrap(), flate2::Compression::best());
            std::io::Write::write_all(&mut encoder, &std::fs::read(file).unwrap()).unwrap();
            encoder.finish().unwrap();
            let name = file.strip_prefix(folder).unwrap().to_string_lossy().replace('\\', "/");
            let _ = writeln!(out, "    ({:?}, include_bytes!({:?})),", name, target.canonicalize().unwrap());
        }
    }
    out.push_str("];\n");
    out
}

/// Call from `build.rs`. Each pair is (name of the table, folder of the built pages relative to
/// the app's `Cargo.toml`). Writes `$OUT_DIR/pages.rs`.
pub fn embed_pages(pages: &[(&str, &str)]) {
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set by cargo for build.rs"));
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let include = std::env::var_os("CARGO_FEATURE_EMBED").is_some();
    let mut source = String::new();
    for (name, folder) in pages {
        let dir = root.join(folder);
        source.push_str(&table(name, &dir, &out.join(name.to_lowercase()), include));
        println!("cargo:rerun-if-changed={}", dir.display());
    }
    std::fs::write(out.join("pages.rs"), source).unwrap();
    println!("cargo:rerun-if-changed=build.rs");
}

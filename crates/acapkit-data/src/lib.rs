//! What an app keeps on the camera.
//!
//! [`Folder`] is the app's data folder (`localdata` on a camera): small files, written beside and
//! renamed, so that a power cut leaves the old file or the new one and never half of one.
//!
//! [`Settings`] is what the user sets: fields with a kind, limits and a default. The values are
//! kept in a file, checked on every change, and served to `<ak-params>` by [`routes`].
//!
//! [`Files`] is a folder of files the user brings (clips, pictures), with limits, filled in
//! pieces and served to `<ak-files>` by [`file_routes`].

mod files;
mod settings;

pub use files::{file_routes, file_routes_at, Entry, Files, Limits, PIECE};
pub use settings::{routes, routes_at, Field, Keeper, Settings};

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// A folder of small files.
#[derive(Debug, Clone)]
pub struct Folder {
    path: PathBuf,
}

impl Folder {
    /// The app's own data folder. On a camera the app runs in its folder and `localdata` is the
    /// part that stays when the app is updated.
    pub fn app() -> Result<Folder, String> {
        Folder::open("localdata")
    }

    /// Opens a folder and makes it when it is not there.
    pub fn open(path: impl AsRef<Path>) -> Result<Folder, String> {
        let path = path.as_ref().to_path_buf();
        fs::create_dir_all(&path).map_err(|e| format!("The folder {} could not be made: {e}", path.display()))?;
        Ok(Folder { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The place of a file in the folder. A name that would lead out of the folder is refused.
    fn place(&self, name: &str) -> Result<PathBuf, String> {
        let plain = !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', ':', '\0']);
        if plain {
            Ok(self.path.join(name))
        } else {
            Err(format!("\"{name}\" is not a name for a file in the data folder"))
        }
    }

    /// The text of a file, or `None` when there is no such file.
    pub fn read(&self, name: &str) -> Result<Option<String>, String> {
        match fs::read_to_string(self.place(name)?) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("{name} could not be read: {e}")),
        }
    }

    /// Writes a file so that it is whole or not changed: the text goes into a file beside, that
    /// is brought to the disk, and then takes the name.
    pub fn write(&self, name: &str, text: &str) -> Result<(), String> {
        let place = self.place(name)?;
        let beside = self.path.join(format!("{name}.new"));
        let wrote = (|| {
            let mut file = fs::File::create(&beside)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            fs::rename(&beside, &place)
        })();
        wrote.map_err(|e| {
            let _ = fs::remove_file(&beside);
            format!("{name} could not be written: {e}")
        })
    }

    /// Removes a file. A file that is not there is no error.
    pub fn remove(&self, name: &str) -> Result<(), String> {
        match fs::remove_file(self.place(name)?) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("{name} could not be removed: {e}")),
        }
    }
}

#[cfg(test)]
pub(crate) fn test_folder(word: &str) -> Folder {
    let path = std::env::temp_dir().join(format!("acapkit-data-{word}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    Folder::open(path).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_reads_and_removes() {
        let folder = test_folder("files");
        assert_eq!(folder.read("a.json").unwrap(), None);
        folder.write("a.json", "{\"a\":1}").unwrap();
        folder.write("a.json", "{\"a\":2}").unwrap();
        assert_eq!(folder.read("a.json").unwrap().as_deref(), Some("{\"a\":2}"));
        assert!(!folder.path().join("a.json.new").exists(), "the file beside is gone after the write");
        folder.remove("a.json").unwrap();
        folder.remove("a.json").unwrap();
        assert_eq!(folder.read("a.json").unwrap(), None);
        let _ = fs::remove_dir_all(folder.path());
    }

    #[test]
    fn refuses_names_that_lead_out_of_the_folder() {
        let folder = test_folder("names");
        for name in ["", "..", "../x", "a/b", "a\\b", "c:x"] {
            assert!(folder.write(name, "x").is_err(), "{name}");
            assert!(folder.read(name).is_err(), "{name}");
        }
        let _ = fs::remove_dir_all(folder.path());
    }
}

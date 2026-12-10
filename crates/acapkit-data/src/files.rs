//! Files the user brings: clips, pictures, lists. One flat folder with limits, filled in pieces
//! so that a large file never has to fit into one request or into memory.

use crate::Folder;
use acapkit_http::{document, error, ok, Answer, App, Level, Request};
use acapkit_json as json;
use std::fs;
use std::io::{Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

/// The largest piece one request may bring. The server takes 4 MB per request at most.
pub const PIECE: usize = 2 * 1024 * 1024;

/// How a file that is still being filled is named.
const PART: &str = ".part";

/// What the folder may hold.
#[derive(Debug, Clone)]
pub struct Limits {
    /// The largest file, in bytes.
    pub file: u64,
    /// All files together, in bytes.
    pub total: u64,
    /// The most files.
    pub count: usize,
    /// The endings a name may have, lower case and without the dot: `["mp4", "jpg"]`. Empty: any.
    pub endings: Vec<String>,
    /// Bytes that stay free on the file system the folder is on, for the camera itself or for
    /// other writers on an SD card. 0: the free room is not looked at.
    pub reserve: u64,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits { file: 64 * 1024 * 1024, total: 256 * 1024 * 1024, count: 200, endings: Vec::new(), reserve: 0 }
    }
}

/// One file of the folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    pub size: u64,
    /// When it was last written, in seconds since 1970.
    pub time: u64,
}

type Listener = Box<dyn Fn() + Send + Sync>;
type Source = Box<dyn Fn() -> Result<PathBuf, String> + Send + Sync>;

/// Where the files are.
enum Root {
    Fixed(PathBuf),
    /// Asked before every piece of work: a folder on a storage that comes and goes.
    Asked(Source),
}

/// A folder of the user's files. Share it with `Arc`.
pub struct Files {
    root: Root,
    limits: Limits,
    /// One change at a time: the limits are checked and the file is written under this lock.
    lock: Mutex<()>,
    listeners: Mutex<Vec<Listener>>,
}

/// A failure with the HTTP status that fits it and a sentence for the user.
pub type Refused = (u16, String);

impl Files {
    /// A folder inside the app's data folder, made when it is not there.
    pub fn open(folder: &Folder, name: &str) -> Result<Files, String> {
        Files::at(folder.path().join(name))
    }

    /// Any folder, for example on the SD card.
    pub fn at(path: impl Into<PathBuf>) -> Result<Files, String> {
        let path = path.into();
        fs::create_dir_all(&path).map_err(|e| format!("The folder {} could not be made: {e}", path.display()))?;
        Ok(Files { root: Root::Fixed(path), limits: Limits::default(), lock: Mutex::new(()), listeners: Mutex::new(Vec::new()) })
    }

    /// A folder that is not always there, such as one on the SD card. `source` is asked before
    /// every piece of work and answers the folder, or a sentence for the user that says why there
    /// is none; that sentence is then the answer (status 503).
    ///
    /// ```ignore
    /// let card = Storage::watch(SD_CARD);
    /// let files = Files::following(move || card.folder().map(|folder| folder.join("clips")));
    /// ```
    pub fn following(source: impl Fn() -> Result<PathBuf, String> + Send + Sync + 'static) -> Files {
        Files { root: Root::Asked(Box::new(source)), limits: Limits::default(), lock: Mutex::new(()), listeners: Mutex::new(Vec::new()) }
    }

    /// The folder as it is now.
    fn root(&self) -> Result<PathBuf, Refused> {
        match &self.root {
            Root::Fixed(path) => Ok(path.clone()),
            Root::Asked(source) => {
                let path = source().map_err(|why| (503, why))?;
                fs::create_dir_all(&path).map_err(|e| (500, format!("The folder {} could not be made: {e}", path.display())))?;
                Ok(path)
            }
        }
    }

    /// The bytes that can still be written to the folder's file system, less the reserve. None
    /// when the limits name no reserve, or the device does not say.
    pub fn free(&self) -> Option<u64> {
        if self.limits.reserve == 0 {
            return None;
        }
        let (free, _) = acapkit_sys::space(&self.root().ok()?)?;
        Some(free.saturating_sub(self.limits.reserve))
    }

    pub fn limits(mut self, limits: Limits) -> Files {
        self.limits = limits;
        self
    }

    /// Calls `listener` after a file was added, renamed or removed.
    pub fn on_change(&self, listener: impl Fn() + Send + Sync + 'static) {
        self.listeners.lock().unwrap_or_else(|e| e.into_inner()).push(Box::new(listener));
    }

    fn changed(&self) {
        for listener in self.listeners.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            listener();
        }
    }

    /// Whether a name may be used: letters, digits, space and `. _ - ( )`, 80 characters at most,
    /// no dot at the start, no dot or space at the end, and an ending the limits allow.
    fn check(&self, name: &str) -> Result<(), Refused> {
        let plain = !name.is_empty()
            && name.chars().count() <= 80
            && name.chars().all(|c| c.is_alphanumeric() || " ._-()".contains(c))
            && !name.starts_with('.')
            && !name.ends_with(['.', ' '])
            && !name.ends_with(PART);
        if !plain {
            return Err((400, format!("\"{name}\" cannot be a file's name: use letters, digits, spaces and . _ - ( ), 80 characters at most")));
        }
        if !self.limits.endings.is_empty() {
            let ending = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
            if !self.limits.endings.contains(&ending) {
                return Err((400, format!("Only files ending in {} are taken", self.limits.endings.join(", "))));
            }
        }
        Ok(())
    }

    /// Where a file lies, when the name is allowed and the file is there.
    pub fn path(&self, name: &str) -> Option<PathBuf> {
        self.check(name).ok()?;
        let path = self.root().ok()?.join(name);
        path.is_file().then_some(path)
    }

    /// The finished files, by name.
    pub fn list(&self) -> Result<Vec<Entry>, Refused> {
        let mut out = Vec::new();
        let dir = fs::read_dir(self.root()?).map_err(|e| (500, format!("The files could not be listed: {e}")))?;
        for entry in dir.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            let name = entry.file_name().to_string_lossy().to_string();
            if !meta.is_file() || name.ends_with(PART) {
                continue;
            }
            let time = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
            out.push(Entry { name, size: meta.len(), time });
        }
        out.sort_by_key(|e| e.name.to_lowercase());
        Ok(out)
    }

    /// Takes one piece of a file. `at` is where the piece starts and `size` how large the whole
    /// file is. The first piece (`at` 0) starts the file anew; a piece must start where the last
    /// one ended. With the last piece the file gets its name, replacing one of the same name.
    /// Answers how many bytes of the file are there now.
    pub fn put(&self, name: &str, at: u64, size: u64, piece: &[u8]) -> Result<u64, Refused> {
        self.check(name)?;
        if piece.len() > PIECE {
            return Err((413, format!("A piece may be {} MB at most", PIECE / 1024 / 1024)));
        }
        if size > self.limits.file {
            return Err((413, format!("A file may be {} at most", amount(self.limits.file))));
        }
        if at + piece.len() as u64 > size {
            return Err((400, "The piece reaches past the end of the file".into()));
        }
        let failed = |e: std::io::Error| (if e.kind() == std::io::ErrorKind::StorageFull { 507 } else { 500 }, format!("{name} could not be written: {e}"));
        let done = {
            let _one = self.lock.lock().unwrap_or_else(|e| e.into_inner());
            let root = self.root()?;
            let listed = self.list()?;
            let others: Vec<&Entry> = listed.iter().filter(|e| e.name != name).collect();
            if others.len() >= self.limits.count {
                return Err((413, format!("There may be {} files at most", self.limits.count)));
            }
            if others.iter().map(|e| e.size).sum::<u64>() + size > self.limits.total {
                return Err((413, format!("The files may take {} together at most", amount(self.limits.total))));
            }
            // The whole file must fit before its first piece is taken. One of the same name that
            // it replaces gives its room back.
            if at == 0 {
                if let Some(free) = self.free() {
                    let back = listed.iter().find(|e| e.name == name).map(|e| e.size).unwrap_or(0);
                    if size > free + back {
                        return Err((507, format!("{name} needs {}, and {} are free", amount(size), amount(free + back))));
                    }
                }
            }
            let part = root.join(format!("{name}{PART}"));
            let mut file = if at == 0 { fs::File::create(&part).map_err(failed)? } else { fs::OpenOptions::new().write(true).open(&part).map_err(|_| (409, "This file is not being sent. Start again from its beginning".to_string()))? };
            let have = file.metadata().map_err(failed)?.len();
            if have != at {
                return Err((409, format!("The piece does not follow the last one: {have} bytes are there")));
            }
            file.seek(SeekFrom::Start(at)).map_err(failed)?;
            file.write_all(piece).map_err(failed)?;
            let have = at + piece.len() as u64;
            if have == size {
                file.sync_all().map_err(failed)?;
                drop(file);
                fs::rename(&part, root.join(name)).map_err(failed)?;
            }
            have == size
        };
        if done {
            self.changed();
        }
        Ok(at + piece.len() as u64)
    }

    pub fn remove(&self, name: &str) -> Result<(), Refused> {
        self.check(name)?;
        {
            let _one = self.lock.lock().unwrap_or_else(|e| e.into_inner());
            match fs::remove_file(self.root()?.join(name)) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err((404, format!("There is no file \"{name}\""))),
                Err(e) => return Err((500, format!("{name} could not be removed: {e}"))),
            }
        }
        self.changed();
        Ok(())
    }

    /// Gives a file another name. A file that has the new name already is not replaced.
    pub fn rename(&self, name: &str, to: &str) -> Result<(), Refused> {
        self.check(name)?;
        self.check(to)?;
        {
            let _one = self.lock.lock().unwrap_or_else(|e| e.into_inner());
            let root = self.root()?;
            if !root.join(name).is_file() {
                return Err((404, format!("There is no file \"{name}\"")));
            }
            if root.join(to).exists() {
                return Err((409, format!("There is a file \"{to}\" already")));
            }
            fs::rename(root.join(name), root.join(to)).map_err(|e| (500, format!("{name} could not be renamed: {e}")))?;
        }
        self.changed();
        Ok(())
    }

    /// Removes pieces of files that were never finished. Call it when the app starts.
    pub fn tidy(&self) {
        let Ok(root) = self.root() else { return };
        if let Ok(dir) = fs::read_dir(root) {
            for entry in dir.flatten() {
                if entry.file_name().to_string_lossy().ends_with(PART) {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
    }

    fn to_json(&self) -> Result<String, Refused> {
        let list = self.list()?;
        let used: u64 = list.iter().map(|e| e.size).sum();
        let entries: Vec<String> = list.iter().map(|e| format!("{{\"name\":{},\"size\":{},\"time\":{}}}", json::string(&e.name), e.size, e.time)).collect();
        Ok(format!(
            "{{\"files\":{},\"used\":{used},\"free\":{},\"limits\":{{\"file\":{},\"total\":{},\"count\":{},\"piece\":{PIECE},\"endings\":{}}}}}",
            json::list(&entries),
            self.free().map(|f| f.to_string()).unwrap_or("null".into()),
            self.limits.file,
            self.limits.total,
            self.limits.count,
            json::strings(&self.limits.endings)
        ))
    }
}

/// A number of bytes as a person reads it.
fn amount(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{} GB", json::number(bytes as f64 / 1024.0 / 1024.0 / 1024.0, 1))
    } else {
        format!("{} MB", bytes / 1024 / 1024)
    }
}

fn number(request: &Request, name: &str) -> Result<u64, Refused> {
    request.param(name).and_then(|v| v.parse().ok()).ok_or((400, format!("\"{name}\" is missing or not a number")))
}

fn answer(done: Result<String, Refused>) -> Answer {
    match done {
        Ok(text) => document(text),
        Err((status, why)) => error(status, &why),
    }
}

/// Adds the routes behind `<ak-files>`, under `api/<level>/files`:
/// `GET files` lists, `GET files/<name>` gives a file as a download (both at the level `read`),
/// `PUT files/<name>?at=&size=` takes a piece, `POST files/<name>?to=` renames and
/// `DELETE files/<name>` removes (at the level `write`).
pub fn file_routes(app: App, read: Level, write: Level, files: Arc<Files>) -> App {
    file_routes_at(app, read, write, "files", files)
}

/// The same routes under another word than `files`, for a second folder: with "card" they are
/// `api/<level>/card` and `api/<level>/card/<name>`.
pub fn file_routes_at(app: App, read: Level, write: Level, word: &str, files: Arc<Files>) -> App {
    let all = format!("{word}/*");
    let (word, all) = (word, all.as_str());
    let list = files.clone();
    let listing = move |_: &Request, _: &[&str]| answer(list.to_json());
    let give = files.clone();
    let giving = move |_: &Request, args: &[&str]| match give.path(&args.join("/")) {
        Some(path) => Answer::File(path),
        None => error(404, "There is no such file"),
    };
    let app = app.get(read, word, "Lists the user's files with size and time, what they take together, and the limits.", listing.clone()).get(read, all, "Gives one file as a download.", giving.clone());
    // Who may change may also read at the same address, so that a page needs one address only.
    let app = if read == write { app } else { app.get(write, word, "Lists the user's files, for those who may change them.", listing).get(write, all, "Gives one file as a download.", giving) };
    let put = files.clone();
    let rename = files.clone();
    app.put(write, all, "Takes one piece of a file. Query: at (where the piece starts) and size (of the whole file). Body: the bytes, 2 MB at most.", move |request, args| {
        answer((|| {
            let have = put.put(&args.join("/"), number(request, "at")?, number(request, "size")?, &request.body)?;
            Ok(format!("{{\"have\":{have}}}"))
        })())
    })
    .post(write, all, "Renames a file. Query: to (the new name).", move |request, args| match request.param("to") {
        None => error(400, "The new name is missing"),
        Some(to) => match rename.rename(&args.join("/"), &to) {
            Ok(()) => ok(),
            Err((status, why)) => error(status, &why),
        },
    })
    .delete(write, all, "Removes a file.", move |_, args| match files.remove(&args.join("/")) {
        Ok(()) => ok(),
        Err((status, why)) => error(status, &why),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_folder;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn files(word: &str, limits: Limits) -> Files {
        Files::open(&test_folder(word), "files").unwrap().limits(limits)
    }

    #[test]
    fn a_folder_that_is_not_there_answers_with_its_sentence() {
        use std::sync::atomic::AtomicBool;
        let there = Arc::new(AtomicBool::new(false));
        let asked = there.clone();
        let folder = test_folder("comes and goes").path().join("card");
        let f = Files::following(move || if asked.load(Ordering::Relaxed) { Ok(folder.clone()) } else { Err("No SD card".to_string()) });
        assert_eq!(f.list(), Err((503, "No SD card".to_string())));
        assert_eq!(f.put("a.txt", 0, 1, b"a"), Err((503, "No SD card".to_string())));
        assert_eq!(f.path("a.txt"), None);
        f.tidy();
        there.store(true, Ordering::Relaxed);
        assert_eq!(f.put("a.txt", 0, 1, b"a"), Ok(1));
        assert_eq!(f.list().unwrap().len(), 1);
        there.store(false, Ordering::Relaxed);
        assert_eq!(f.remove("a.txt"), Err((503, "No SD card".to_string())));
    }

    #[test]
    fn a_file_that_does_not_fit_the_free_room_is_refused_before_a_byte_is_kept() {
        // The reserve is more than any disk has: nothing fits, where the device says its room.
        let f = files("no room", Limits { reserve: u64::MAX, ..Limits::default() });
        match f.free() {
            Some(free) => {
                assert_eq!(free, 0);
                assert_eq!(f.put("a.txt", 0, 1, b"a").unwrap_err().0, 507);
                assert!(f.to_json().unwrap().contains("\"free\":0,"));
            }
            // A machine that does not say its room (not a 64-bit Linux) takes the file.
            None => assert_eq!(f.put("a.txt", 0, 1, b"a"), Ok(1)),
        }
        assert!(files("no reserve", Limits::default()).to_json().unwrap().contains("\"free\":null,"));
    }

    #[test]
    fn takes_a_file_in_pieces_and_lists_it_when_whole() {
        let f = files("pieces", Limits::default());
        let heard = Arc::new(AtomicUsize::new(0));
        let count = heard.clone();
        f.on_change(move || {
            count.fetch_add(1, Ordering::Relaxed);
        });
        assert_eq!(f.put("clip one.mp4", 0, 10, b"01234").unwrap(), 5);
        assert!(f.list().unwrap().is_empty(), "a file that is still coming is not listed");
        assert_eq!(f.path("clip one.mp4"), None);
        assert_eq!(heard.load(Ordering::Relaxed), 0);
        assert_eq!(f.put("clip one.mp4", 5, 10, b"56789").unwrap(), 10);
        let list = f.list().unwrap();
        assert_eq!((list[0].name.as_str(), list[0].size), ("clip one.mp4", 10));
        assert_eq!(std::fs::read(f.path("clip one.mp4").unwrap()).unwrap(), b"0123456789");
        assert_eq!(heard.load(Ordering::Relaxed), 1);
        // The same name again replaces the file, and only once the new one is whole.
        f.put("clip one.mp4", 0, 2, b"a").unwrap();
        assert_eq!(std::fs::read(f.path("clip one.mp4").unwrap()).unwrap(), b"0123456789");
        f.put("clip one.mp4", 1, 2, b"b").unwrap();
        assert_eq!(std::fs::read(f.path("clip one.mp4").unwrap()).unwrap(), b"ab");
        assert_eq!(f.put("empty.txt", 0, 0, b"").unwrap(), 0);
        assert_eq!(f.list().unwrap().len(), 2);
    }

    #[test]
    fn refuses_pieces_out_of_order() {
        let f = files("order", Limits::default());
        assert_eq!(f.put("a.bin", 5, 10, b"x").unwrap_err().0, 409, "no beginning");
        f.put("a.bin", 0, 10, b"0123").unwrap();
        assert_eq!(f.put("a.bin", 6, 10, b"x").unwrap_err(), (409, "The piece does not follow the last one: 4 bytes are there".to_string()));
        assert_eq!(f.put("a.bin", 4, 10, b"0123456789").unwrap_err().0, 400, "past the end");
        f.tidy();
        assert_eq!(f.put("a.bin", 4, 10, b"x").unwrap_err().0, 409, "tidy removed the piece");
    }

    #[test]
    fn keeps_to_the_limits() {
        let f = files("limits", Limits { file: 8, total: 12, count: 2, endings: vec!["txt".into()], reserve: 0 });
        assert_eq!(f.put("a.txt", 0, 9, b"x").unwrap_err().0, 413);
        f.put("a.txt", 0, 8, b"12345678").unwrap();
        assert_eq!(f.put("b.txt", 0, 5, b"12345").unwrap_err(), (413, "The files may take 0 MB together at most".to_string()));
        f.put("a.txt", 0, 8, b"abcdefgh").unwrap();
        f.put("b.txt", 0, 4, b"1234").unwrap();
        assert_eq!(f.put("c.txt", 0, 0, b"").unwrap_err(), (413, "There may be 2 files at most".to_string()));
        assert_eq!(f.put("c.exe", 0, 0, b"").unwrap_err(), (400, "Only files ending in txt are taken".to_string()));
    }

    #[test]
    fn refuses_names_that_lead_elsewhere() {
        let f = files("filenames", Limits::default());
        for name in ["", "..", "../x", "a/b", "a\\b", ".hidden", "x.", "x ", "c:x", "a.part", "tab\tname"] {
            assert_eq!(f.put(name, 0, 0, b"").unwrap_err().0, 400, "{name:?}");
            assert_eq!(f.path(name), None);
        }
        assert_eq!(f.put("Größe (1) über_alles-2.jpg", 0, 0, b""), Ok(0), "letters of any language");
    }

    #[test]
    fn renames_and_removes() {
        let f = files("rename", Limits::default());
        f.put("a.txt", 0, 1, b"a").unwrap();
        f.put("b.txt", 0, 1, b"b").unwrap();
        assert_eq!(f.rename("a.txt", "b.txt").unwrap_err(), (409, "There is a file \"b.txt\" already".to_string()));
        assert_eq!(f.rename("zz.txt", "c.txt").unwrap_err().0, 404);
        f.rename("a.txt", "c.txt").unwrap();
        f.remove("b.txt").unwrap();
        assert_eq!(f.remove("b.txt").unwrap_err().0, 404);
        assert_eq!(f.list().unwrap().iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["c.txt"]);
    }

    #[test]
    fn serves_the_routes() {
        let f = Arc::new(files("routes", Limits::default()));
        let app = file_routes(App::new("demo", "1.0.0", 2999), Level::Viewer, Level::Admin, f);
        let ask = |method: &str, target: &str, body: &[u8]| app.handle(Request::new(method, &format!("/local/demo/api/{target}"), &[], body));
        let text = |a: Answer| match a {
            Answer::Full(r) => (r.status, String::from_utf8_lossy(&r.body).to_string()),
            Answer::File(p) => (200, format!("file {}", p.file_name().unwrap().to_string_lossy())),
            Answer::Stream(_) => (200, "stream".into()),
            Answer::Pieces(..) => (200, "pieces".into()),
        };
        assert_eq!(text(ask("PUT", "admin/files/my%20clip.mp4?at=0&size=3", b"abc")), (200, "{\"have\":3}".to_string()));
        assert_eq!(text(ask("PUT", "view/files/x.mp4?at=0&size=3", b"abc")).0, 405, "a viewer cannot write");
        let (status, list) = text(ask("GET", "view/files", b""));
        assert_eq!(status, 200);
        assert!(list.starts_with("{\"files\":[{\"name\":\"my clip.mp4\",\"size\":3,\"time\":"), "{list}");
        assert!(list.contains("\"used\":3,\"free\":null,\"limits\":{\"file\":67108864,\"total\":268435456,\"count\":200,\"piece\":2097152,\"endings\":[]}"), "{list}");
        assert_eq!(text(ask("GET", "view/files/my%20clip.mp4", b"")), (200, "file my clip.mp4".to_string()));
        assert_eq!(text(ask("GET", "admin/files/none.mp4", b"")).0, 404);
        assert_eq!(text(ask("PUT", "admin/files/a.mp4?size=3", b"abc")), (400, "{\"error\":\"\\\"at\\\" is missing or not a number\"}".to_string()));
        assert_eq!(text(ask("POST", "admin/files/my%20clip.mp4?to=clip.mp4", b"")).0, 200);
        assert_eq!(text(ask("DELETE", "admin/files/clip.mp4", b"")).0, 200);
        assert!(text(ask("GET", "admin/files", b"")).1.starts_with("{\"files\":[],"));
    }
}

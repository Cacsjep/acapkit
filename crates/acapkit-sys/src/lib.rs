//! What the system tells about load: CPU time per thread of this process, CPU of the whole device,
//! memory of this process and of the whole device, and temperatures where a file gives one. Linux
//! only; elsewhere empty.
//!
//! [`log`] writes a line to the camera's log with a level, and [`stop`] hears the request to stop.

use std::collections::HashMap;

/// Clock ticks per second of /proc (USER_HZ), 100 on every Linux the cameras run.
const TICKS: f64 = 100.0;

#[derive(Default)]
pub struct Cpu {
    threads: HashMap<u32, (String, u64)>,
    total: u64,
    idle: u64,
}

pub struct Load {
    /// Percent of one core, by thread name (threads of one name are added up).
    pub threads: Vec<(String, f64)>,
    /// Percent of one core, the whole process.
    pub process: f64,
    /// Percent of all cores of the device that were busy.
    pub system: f64,
}

impl Cpu {
    /// The load since the last call, `seconds` ago. The first call only takes the starting point.
    pub fn sample(&mut self, seconds: f64) -> Load {
        let mut now = HashMap::new();
        if let Ok(tasks) = std::fs::read_dir("/proc/self/task") {
            for task in tasks.flatten() {
                let Ok(tid) = task.file_name().to_string_lossy().parse::<u32>() else { continue };
                let Ok(stat) = std::fs::read_to_string(task.path().join("stat")) else { continue };
                // "tid (name) state ..." and the name may hold spaces and brackets: cut at the last ")".
                let (Some(open), Some(close)) = (stat.find('('), stat.rfind(')')) else { continue };
                let fields: Vec<&str> = stat[close + 1..].split_whitespace().collect();
                // After the name: state is field 0, utime is 11, stime is 12.
                let ticks = |i: usize| fields.get(i).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
                now.insert(tid, (stat[open + 1..close].to_string(), ticks(11) + ticks(12)));
            }
        }
        let mut by_name: HashMap<String, f64> = HashMap::new();
        let mut process = 0.0;
        for (tid, (name, ticks)) in &now {
            let before = self.threads.get(tid).map(|(_, t)| *t).unwrap_or(*ticks);
            let percent = ticks.saturating_sub(before) as f64 / TICKS / seconds.max(0.001) * 100.0;
            process += percent;
            *by_name.entry(name.clone()).or_default() += percent;
        }
        self.threads = now;
        let (mut total, mut idle) = (0u64, 0u64);
        if let Ok(stat) = std::fs::read_to_string("/proc/stat") {
            if let Some(line) = stat.lines().next() {
                let values: Vec<u64> = line.split_whitespace().skip(1).filter_map(|v| v.parse().ok()).collect();
                total = values.iter().sum();
                // idle and iowait
                idle = values.get(3).copied().unwrap_or(0) + values.get(4).copied().unwrap_or(0);
            }
        }
        let (d_total, d_idle) = (total.saturating_sub(self.total), idle.saturating_sub(self.idle));
        let system = if self.total == 0 || d_total == 0 { 0.0 } else { (d_total - d_idle.min(d_total)) as f64 / d_total as f64 * 100.0 };
        self.total = total;
        self.idle = idle;
        let mut threads: Vec<(String, f64)> = by_name.into_iter().collect();
        threads.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        Load { threads, process, system }
    }
}

/// Memory this process holds right now (resident set), in megabytes.
pub fn memory_mb() -> f64 {
    let Ok(status) = std::fs::read_to_string("/proc/self/status") else { return 0.0 };
    status
        .lines()
        .find(|l| l.starts_with("VmRSS:"))
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|kb| kb.parse::<f64>().ok())
        .map(|kb| kb / 1024.0)
        .unwrap_or(0.0)
}

/// Memory of the whole device, in megabytes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeviceMemory {
    /// All the memory the device has.
    pub total_mb: f64,
    /// What a program could still take without the device running short: free memory and what
    /// the system can give up at once (its file cache). This is the figure to watch.
    pub available_mb: f64,
}

/// Memory of the whole device (/proc/meminfo): how much it has and how much is still available.
/// For an app that sizes a cache by the device, or stops heavy work before the device runs out:
/// a camera that runs out of memory restarts. None where the system does not tell (not Linux).
pub fn device_memory() -> Option<DeviceMemory> {
    meminfo(&std::fs::read_to_string("/proc/meminfo").ok()?)
}

/// Reads the text of /proc/meminfo. Its lines are "Name:   <number> kB".
fn meminfo(text: &str) -> Option<DeviceMemory> {
    let kb = |name: &str| text.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(':')?.split_whitespace().next()?.parse::<f64>().ok());
    let total = kb("MemTotal")?;
    // A kernel before 3.14 has no MemAvailable; free memory, buffers and the file cache come close.
    let available = kb("MemAvailable").or_else(|| Some(kb("MemFree")? + kb("Buffers").unwrap_or(0.0) + kb("Cached").unwrap_or(0.0)))?;
    Some(DeviceMemory { total_mb: total / 1024.0, available_mb: available.min(total) / 1024.0 })
}

/// Number of processor cores.
pub fn cores() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
}

/// The files that give a temperature in thousandths of a degree, with a name for each.
pub fn temperature_sources() -> Vec<(String, String)> {
    let mut sources = Vec::new();
    for (dir, value, label) in [("/sys/class/thermal", "temp", "type"), ("/sys/class/hwmon", "temp1_input", "name")] {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            let file = path.join(value);
            if read_temperature(&file.to_string_lossy()).is_none() {
                continue;
            }
            let name = std::fs::read_to_string(path.join(label)).map(|s| s.trim().to_string()).unwrap_or_default();
            let short = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            sources.push((if name.is_empty() { short } else { name }, file.to_string_lossy().into_owned()));
        }
    }
    sources
}

pub fn read_temperature(file: &str) -> Option<f64> {
    let value: f64 = std::fs::read_to_string(file).ok()?.trim().parse().ok()?;
    // Thousandths of a degree is the rule; a few drivers give whole degrees.
    let degrees = if value.abs() > 1000.0 { value / 1000.0 } else { value };
    (-50.0..200.0).contains(&degrees).then_some(degrees)
}

/// The hottest readable temperature, in degrees Celsius.
pub fn temperature(sources: &[(String, String)]) -> Option<f64> {
    sources.iter().filter_map(|(_, file)| read_temperature(file)).reduce(f64::max)
}

/// The space of the file system a folder is on: (bytes a program may still write, bytes in all).
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
pub fn space(folder: &std::path::Path) -> Option<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    // struct statvfs of bits/statvfs.h on a 64-bit Linux, where every field up to f_namemax is
    // 64 bits wide. The space after it is larger than the C structure's rest, to be safe.
    #[repr(C)]
    struct StatVfs {
        f_bsize: u64,
        f_frsize: u64,
        f_blocks: u64,
        f_bfree: u64,
        f_bavail: u64,
        f_files: u64,
        f_ffree: u64,
        f_favail: u64,
        f_fsid: u64,
        f_flag: u64,
        f_namemax: u64,
        rest: [u64; 8],
    }
    extern "C" {
        // sys/statvfs.h, part of libc.
        fn statvfs(file: *const std::ffi::c_char, buf: *mut StatVfs) -> std::ffi::c_int;
    }
    let path = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
    let mut s = std::mem::MaybeUninit::<StatVfs>::zeroed();
    if unsafe { statvfs(path.as_ptr(), s.as_mut_ptr()) } != 0 {
        return None;
    }
    let s = unsafe { s.assume_init() };
    Some((s.f_bavail.saturating_mul(s.f_frsize), s.f_blocks.saturating_mul(s.f_frsize)))
}

/// Elsewhere than on a 64-bit Linux the space is not known.
#[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
pub fn space(_folder: &std::path::Path) -> Option<(u64, u64)> {
    None
}

/// Lines for the camera's log, each with a level.
///
/// The camera runs an app as a service and keeps what the app writes to stderr, per app
/// (`systemlog.cgi?appname=<app>`, `<ak-log>`, `node tools/acap.mjs logs`). A line that starts
/// with `<3>` or `<4>` is kept as an error or a warning, and every other line, such as one of
/// `eprintln!`, as information. So a level costs nothing but its mark, and no library is opened.
///
/// Measured on an AXIS P3265-V with AXIS OS 12.11.147: the three lines of the example below come
/// back from the camera's log as `[ INFO ]`, `[ WARNING ]` and `[ ERR ]`. Other devices and AXIS OS
/// versions were not tried.
///
/// Why the level matters: `<ak-log>` shows warnings and errors in their colours and can show them
/// alone. Write an error for what the owner must see after the fact (the app ran out of room, a
/// part could not be opened), a warning for what went wrong and was handled, and information
/// for what merely happened.
///
/// ```
/// acapkit_sys::log::info("the card is ready");
/// acapkit_sys::log::warn("the card is nearly full");
/// acapkit_sys::log::error(&format!("the index could not be written: {}", "No space left on device"));
/// ```
///
/// On a PC (started from a terminal, in a test) the same lines go to stderr with the word
/// `warning:` or `error:` in front, and information as it is.
pub mod log {
    use std::io::Write;

    /// How much a line matters.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Level {
        /// Something happened.
        Info,
        /// Something went wrong and was handled.
        Warn,
        /// Something went wrong and the owner must know.
        Error,
    }

    /// Something happened.
    pub fn info(text: &str) {
        write(Level::Info, text);
    }

    /// Something went wrong and was handled.
    pub fn warn(text: &str) {
        write(Level::Warn, text);
    }

    /// Something went wrong and the owner must know.
    pub fn error(text: &str) {
        write(Level::Error, text);
    }

    /// Writes one message with its level. A message of several lines stays one message.
    pub fn write(level: Level, text: &str) {
        // A service's stderr leads to the system's log, which says so with this variable.
        let service = std::env::var_os("JOURNAL_STREAM").is_some();
        // One write, so that lines of two threads do not run into each other.
        let _ = std::io::stderr().lock().write_all(lines(level, text, service).as_bytes());
    }

    /// The text as it is written: for a service every line with the mark of its level (syslog's
    /// numbers: 3 error, 4 warning, 6 information), elsewhere with a word in front.
    pub(crate) fn lines(level: Level, text: &str, service: bool) -> String {
        let mark = match (service, level) {
            (true, Level::Error) => "<3>",
            (true, Level::Warn) => "<4>",
            (true, Level::Info) => "<6>",
            (false, Level::Error) => "error: ",
            (false, Level::Warn) => "warning: ",
            (false, Level::Info) => "",
        };
        let mut out = String::new();
        for (i, line) in text.trim_end_matches(['\r', '\n']).split('\n').enumerate() {
            // Only the first line of a PC's message carries the word; the log needs the mark on each.
            if service || i == 0 {
                out.push_str(mark);
            }
            out.push_str(line.trim_end_matches('\r'));
            out.push('\n');
        }
        out
    }
}

/// The request to stop. The camera sends SIGTERM when the app is stopped, updated or removed.
pub mod stop {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;
    use std::time::Duration;

    static ASKED: AtomicBool = AtomicBool::new(false);
    /// What parts of the kit do before the app ends, such as giving a storage back.
    static BEFORE: Mutex<Vec<Box<dyn FnOnce() + Send>>> = Mutex::new(Vec::new());

    /// Adds work that [`then`] does before the app's own clean-up, in the order it was added.
    /// For crates of the kit that hold something of the device; an app uses `then`.
    pub fn before(work: impl FnOnce() + Send + 'static) {
        BEFORE.lock().unwrap_or_else(|e| e.into_inner()).push(Box::new(work));
    }

    #[cfg(unix)]
    extern "C" fn on_signal(_signal: i32) {
        ASKED.store(true, Ordering::Relaxed);
    }

    #[cfg(unix)]
    extern "C" {
        // signal.h, part of libc.
        fn signal(signal: i32, handler: extern "C" fn(i32)) -> usize;
    }

    /// Starts listening for SIGTERM and SIGINT. Call once, early in `main`.
    pub fn listen() {
        #[cfg(unix)]
        unsafe {
            signal(15, on_signal);
            signal(2, on_signal);
        }
    }

    /// Has the app been asked to stop? A loop or a wait asks this at least every 100 ms.
    pub fn asked() -> bool {
        ASKED.load(Ordering::Relaxed)
    }

    /// Asks the app to stop, as the signal would.
    pub fn ask() {
        ASKED.store(true, Ordering::Relaxed);
    }

    /// Waits for the request to stop, runs `clean_up` (close overlays, flush files), and ends the process.
    pub fn then(clean_up: impl FnOnce() + Send + 'static) {
        let _ = std::thread::Builder::new().name("stop".into()).spawn(move || {
            while !asked() {
                std::thread::sleep(Duration::from_millis(100));
            }
            let before = std::mem::take(&mut *BEFORE.lock().unwrap_or_else(|e| e.into_inner()));
            for work in before {
                work();
            }
            clean_up();
            std::process::exit(0);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_memory_is_read_from_meminfo() {
        // The first lines of the file, in the shape a camera gives them.
        let text = "MemTotal:        1009544 kB\nMemFree:           61240 kB\nMemAvailable:     498688 kB\nBuffers:           23456 kB\nCached:           401234 kB\nSwapCached:            0 kB\n";
        assert_eq!(meminfo(text), Some(DeviceMemory { total_mb: 1009544.0 / 1024.0, available_mb: 498688.0 / 1024.0 }));
    }

    #[test]
    fn an_old_kernel_without_mem_available_is_estimated() {
        let text = "MemTotal: 1000 kB\nMemFree: 100 kB\nBuffers: 50 kB\nCached: 250 kB\n";
        assert_eq!(meminfo(text), Some(DeviceMemory { total_mb: 1000.0 / 1024.0, available_mb: 400.0 / 1024.0 }));
        // "MemFree" must not be taken for another line that starts with the same letters.
        assert_eq!(meminfo("MemTotal: 1000 kB\nMemFreeish: 7 kB\n"), None);
    }

    #[test]
    fn a_text_that_is_not_meminfo_gives_nothing() {
        assert_eq!(meminfo(""), None);
        assert_eq!(meminfo("MemTotal: many kB\nMemAvailable: 5 kB\n"), None);
        // Never more available than there is.
        assert_eq!(meminfo("MemTotal: 1024 kB\nMemAvailable: 4096 kB\n").map(|m| m.available_mb), Some(1.0));
    }

    #[test]
    fn a_service_marks_every_line_with_its_level() {
        use log::{lines, Level};
        assert_eq!(lines(Level::Error, "the card is gone", true), "<3>the card is gone\n");
        assert_eq!(lines(Level::Warn, "nearly full\n", true), "<4>nearly full\n");
        assert_eq!(lines(Level::Info, "ready", true), "<6>ready\n");
        // A message of several lines: each line carries the mark, or the log would take the rest as information.
        assert_eq!(lines(Level::Error, "could not open\r\nNo such file", true), "<3>could not open\n<3>No such file\n");
        assert_eq!(lines(Level::Info, "", true), "<6>\n");
    }

    #[test]
    fn a_pc_gets_a_word_instead_of_the_mark() {
        use log::{lines, Level};
        assert_eq!(lines(Level::Error, "the card is gone", false), "error: the card is gone\n");
        assert_eq!(lines(Level::Warn, "nearly full", false), "warning: nearly full\n");
        assert_eq!(lines(Level::Info, "ready", false), "ready\n");
        assert_eq!(lines(Level::Warn, "one\ntwo", false), "warning: one\ntwo\n");
    }

    #[test]
    fn this_machine_answers_or_says_nothing() {
        match device_memory() {
            Some(m) => assert!(m.total_mb > 0.0 && m.available_mb >= 0.0 && m.available_mb <= m.total_mb),
            None => assert!(!cfg!(target_os = "linux")),
        }
    }
}

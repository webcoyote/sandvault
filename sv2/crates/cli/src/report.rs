//! What `sv2 migrate` and `sv2 repair` say about a workspace: an overview
//! on the terminal, and everything in a log file.
//!
//! A real workspace holds about a million files, and a list of each one
//! moved, skipped, or copied would bury what needs doing in the terminal.
//! So every list goes whole into the log and only its first few items to
//! the terminal, and long steps show a line of progress on a terminal.
//!
//! The log is in `~/.local/state/sandvault2/logs`, which is the host
//! user's alone; it is made new for each run and never written through a
//! link.

use std::fs::File;
use std::io::{BufWriter, IsTerminal, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

/// Where the logs go, below the home directory.
pub const LOGS: &str = ".local/state/sandvault2/logs";

/// How many items of a list the terminal shows.
pub const SHOWN: usize = 5;

/// How often the line of progress is redrawn.
const TICK: Duration = Duration::from_millis(100);

/// Erase the line the cursor is on, and go to its start.
const ERASE: &str = "\r\x1b[2K";

/// A line of progress on standard error, when it is a terminal.
pub struct Progress {
    terminal: bool,
    /// Whether a line of progress is on the terminal now.
    drawn: bool,
    last: Option<Instant>,
}

impl Progress {
    pub fn new() -> Progress {
        Progress {
            terminal: std::io::stderr().is_terminal(),
            drawn: false,
            last: None,
        }
    }

    /// Draw `text`, at most every `TICK`; it is only made when it is drawn.
    pub fn show(&mut self, text: impl FnOnce() -> String) {
        if !self.terminal || self.last.is_some_and(|t| t.elapsed() < TICK) {
            return;
        }
        self.last = Some(Instant::now());
        eprint!("{ERASE}sv2: {}", text());
        let _ = std::io::stderr().flush();
        self.drawn = true;
    }

    /// Take the line off the terminal.
    pub fn erase(&mut self) {
        if self.drawn {
            eprint!("{ERASE}");
            let _ = std::io::stderr().flush();
            self.drawn = false;
        }
        self.last = None;
    }
}

impl Drop for Progress {
    fn drop(&mut self) {
        self.erase();
    }
}

/// The log of a run, open.
struct Log {
    file: BufWriter<File>,
    path: PathBuf,
    /// The first error writing it; later ones are not looked at.
    error: Option<std::io::Error>,
}

pub struct Report {
    /// `None` when it could not be made: everything is then on the
    /// terminal, lists in their first items only.
    log: Option<Log>,
    progress: Progress,
}

impl Report {
    /// A new log, named for what runs (`migrate-PROFILE`, `repair-PROFILE`)
    /// and when.
    pub fn open(home: &Path, what: &str) -> Result<Report, String> {
        let dir = home.join(LOGS);
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let stamp = now();
        let mut n = 1;
        loop {
            let name = if n == 1 {
                format!("{what}-{stamp}.log")
            } else {
                format!("{what}-{stamp}-{n}.log")
            };
            let path = dir.join(name);
            let opened = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .custom_flags(libc::O_NOFOLLOW)
                .open(&path);
            match opened {
                Ok(f) => {
                    return Ok(Report {
                        log: Some(Log {
                            file: BufWriter::new(f),
                            path,
                            error: None,
                        }),
                        progress: Progress::new(),
                    })
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 100 => n += 1,
                Err(e) => return Err(format!("cannot create {}: {e}", path.display())),
            }
        }
    }

    /// `open`, or when the log cannot be made, a report without one, after
    /// saying why.
    pub fn open_or_terminal(home: Option<&Path>, what: &str) -> Report {
        let opened = match home {
            Some(home) => Report::open(home, what),
            None => Err("cannot find your home directory for the log".to_string()),
        };
        opened.unwrap_or_else(|e| {
            eprintln!("sv2: {e}; only an overview is shown");
            Report {
                log: None,
                progress: Progress::new(),
            }
        })
    }

    /// Where the log is, when there is one.
    pub fn path(&self) -> Option<&Path> {
        self.log.as_ref().map(|l| l.path.as_path())
    }

    /// Into the log only.
    pub fn log(&mut self, line: &str) {
        if let Some(log) = self.log.as_mut().filter(|l| l.error.is_none()) {
            if let Err(e) = writeln!(log.file, "{line}") {
                log.error = Some(e);
            }
        }
    }

    /// On standard output, and into the log.
    pub fn say(&mut self, line: &str) {
        self.erase();
        println!("{line}");
        self.log(line);
    }

    /// On standard error, and into the log: what is not the result, such as
    /// a warning or a step that is starting.
    pub fn note(&mut self, line: &str) {
        self.erase();
        eprintln!("sv2: {line}");
        self.log(line);
    }

    /// A failure that ends the run.
    pub fn fail(&mut self, line: &str) -> ExitCode {
        self.erase();
        self.log(line);
        self.flush();
        crate::fail(line)
    }

    /// `title`, then the items, indented: all of them in the log, the first
    /// few on standard output (or standard error, with `error`). Nothing,
    /// when there are no items.
    pub fn list(&mut self, title: &str, items: &[String], error: bool) {
        if items.is_empty() {
            return;
        }
        self.erase();
        let show = |line: &str| {
            if error {
                eprintln!("{line}");
            } else {
                println!("{line}");
            }
        };
        show(&if error {
            format!("sv2: {title}")
        } else {
            title.to_string()
        });
        self.log(title);
        for (i, item) in items.iter().enumerate() {
            if i < SHOWN {
                show(&format!("    {item}"));
            }
            self.log(&format!("    {item}"));
        }
        if items.len() > SHOWN {
            show(&format!(
                "    ... and {} more{}",
                items.len() - SHOWN,
                if self.log.is_some() {
                    ", listed in the log"
                } else {
                    ""
                }
            ));
        }
    }

    /// A line of progress on the terminal; see `Progress::show`.
    pub fn progress(&mut self, text: impl FnOnce() -> String) {
        self.progress.show(text);
    }

    /// Take the line of progress off the terminal.
    pub fn erase(&mut self) {
        self.progress.erase();
    }

    fn flush(&mut self) {
        if let Some(log) = self.log.as_mut().filter(|l| l.error.is_none()) {
            if let Err(e) = log.file.flush() {
                log.error = Some(e);
            }
        }
    }
}

/// The end of the run, however it ends: says where the log is, or what went
/// wrong with it. Writing the log never fails the run: what it records is
/// done.
impl Drop for Report {
    fn drop(&mut self) {
        self.erase();
        self.flush();
        match &self.log {
            None => {}
            Some(Log {
                path, error: None, ..
            }) => eprintln!("sv2: the details are in {}", path.display()),
            Some(Log {
                path,
                error: Some(e),
                ..
            }) => eprintln!(
                "sv2: the details could not all be written to {}: {e}",
                path.display()
            ),
        }
    }
}

/// `n` and the noun for it: `1 entry`, `2 entries`.
pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", grouped(n as u64), if n == 1 { one } else { many })
}

/// `1234567` as `1,234,567`.
pub fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A line the sandbox wrote, safe for the terminal and the log: control
/// characters are written as escapes.
pub fn escaped(line: &[u8]) -> String {
    let mut out = String::new();
    for c in String::from_utf8_lossy(line).chars() {
        if c.is_control() && c != '\t' {
            out.extend(c.escape_default());
        } else {
            out.push(c);
        }
    }
    out
}

/// The local time as `YYYYMMDD-HHMMSS`.
fn now() -> String {
    // SAFETY: time(NULL) and localtime_r with a zeroed tm are always valid.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        format!(
            "{:04}{:02}{:02}-{:02}{:02}{:02}",
            tm.tm_year + 1900,
            tm.tm_mon + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min,
            tm.tm_sec
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_nouns() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1000), "1,000");
        assert_eq!(grouped(1234567), "1,234,567");
        assert_eq!(count(1, "entry", "entries"), "1 entry");
        assert_eq!(count(0, "entry", "entries"), "0 entries");
        assert_eq!(count(12345, "file", "files"), "12,345 files");
    }

    #[test]
    fn what_the_sandbox_wrote_cannot_steer_the_terminal() {
        assert_eq!(escaped(b"plain\ttext"), "plain\ttext");
        assert_eq!(escaped(b"\x1b[2Jgone\r"), "\\u{1b}[2Jgone\\r");
        assert_eq!(escaped(b"\xffx"), "\u{fffd}x");
    }

    #[test]
    fn the_log_has_every_item_and_is_never_reused() {
        let home = std::env::temp_dir().join(format!("sv2-report-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let mut a = Report::open(&home, "migrate-p").unwrap();
        let b = Report::open(&home, "migrate-p").unwrap();
        assert_ne!(a.path(), b.path());
        let items: Vec<String> = (0..SHOWN + 3).map(|i| format!("item {i}")).collect();
        a.list("a list:", &items, false);
        let path = a.path().unwrap().to_path_buf();
        assert!(
            path.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("migrate-p-"),
            "{path:?}"
        );
        drop(a);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("a list:\n"), "{text}");
        assert!(
            text.contains(&format!("    item {}\n", SHOWN + 2)),
            "{text}"
        );
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{mode:o}");
        drop(b);
        let _ = std::fs::remove_dir_all(&home);
    }
}

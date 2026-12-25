//! What `sv2 audit` read from the log, saved: macOS drops old log entries,
//! and a denial `sv2 audit` saw stays here for `KEEP_SECONDS`.
//!
//! One file a session, `~/.local/state/sandvault2/audit/logs/SESSION.log`,
//! the host user's alone (0600, in a 0700 directory), only ever appended
//! to. Its lines:
//!
//! ```text
//! sv2-audit-log: 1
//! L TIMESTAMP<TAB>MESSAGE   a message read, as the log gave it, escaped
//! M TIMESTAMP<TAB>MACH<TAB>MESSAGE
//!                           the same, with the log's mach time
//! R UNIX                    the log was read up to this time
//! E UNIX                    the session was seen ended at this time
//! S UNIX WHY                recording stopped at this time, and why
//!                           (`Stop`): what came after is not here
//! ```
//!
//! A file never grows past `MAX_FILE`, which is also as much as is read of
//! it. Messages stop at `MAX_FILE - RESERVED`, where an `S UNIX full` line
//! says so; the room left is for that line and the short `R`, `E` and `S`
//! lines after it.
//!
//! The messages are the log's, so they are parsed again, as strictly, each
//! time they are shown; a line of the file that is not one of these is
//! counted, never shown.
//!
//! A message is saved once. `sv2 audit watch` reads it from `log stream`,
//! and `sv2 audit` from `log show`, which gives the same event a time some
//! milliseconds earlier but the same mach time (TASK-0121): so a message
//! with a mach time is the same as another with that mach time and text.

use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use sv2_common::{valid_session_id, Error, Obelus};

use super::parse::{mach_time, valid_timestamp, Event, MAX_MESSAGE};

/// Where the files go, below the home directory.
pub const LOGS: &str = ".local/state/sandvault2/audit/logs";

/// How long saved denials and session records are kept: 30 days.
pub const KEEP_SECONDS: i64 = 30 * 24 * 60 * 60;

const HEADER: &str = "sv2-audit-log: 1";

/// A file never grows past this size, and is not read past it.
pub const MAX_FILE: u64 = 32 * 1024 * 1024;
/// The room kept below `MAX_FILE` for the lines that say what became of
/// the recording (`S`, `E`, `R`) once messages no longer fit.
const RESERVED: u64 = 64 * 1024;
/// Messages are saved up to this size of the file.
const EVENTS_LIMIT: u64 = MAX_FILE - RESERVED;

/// Why recording stopped before its session's end (an `S` line).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The file reached its size limit.
    Full,
    /// `log stream` ended while the session ran.
    Lost,
    /// The recorder was told to stop (SIGTERM, SIGHUP or SIGINT).
    Signal,
    /// The recorder could not save what it read.
    Unsaved,
    /// The recorder ended without saying it was done: written by
    /// `sv2 audit`, which found no recorder left and no end in the file.
    Unfinished,
}

impl Stop {
    const ALL: [Stop; 5] = [
        Stop::Full,
        Stop::Lost,
        Stop::Signal,
        Stop::Unsaved,
        Stop::Unfinished,
    ];

    /// As the file and `--json` have it.
    pub fn word(self) -> &'static str {
        match self {
            Stop::Full => "full",
            Stop::Lost => "lost",
            Stop::Signal => "signal",
            Stop::Unsaved => "unsaved",
            Stop::Unfinished => "unfinished",
        }
    }

    pub fn parse(s: &str) -> Option<Stop> {
        Stop::ALL.into_iter().find(|w| w.word() == s)
    }

    /// Why, as `sv2 audit` says it.
    pub fn text(self) -> &'static str {
        match self {
            Stop::Full => "its saved log reached its size limit (32 MiB)",
            Stop::Lost => "log stream stopped while the session ran",
            Stop::Signal => "the recorder was told to stop",
            Stop::Unsaved => "the recorder could not save what it read",
            Stop::Unfinished => "the recorder ended without finishing",
        }
    }
}

/// What is saved of one session.
#[derive(Debug, Default)]
pub struct Saved {
    pub events: Vec<Event>,
    /// A hash of the identity of each event saved (`Event::id`): what is
    /// kept of each in memory, so that a long session costs little.
    seen: HashSet<u64>,
    /// The log was read for it up to this time.
    pub read_until: Option<i64>,
    /// It was first seen ended at this time.
    pub ended: Option<i64>,
    /// Lines of the file that are not what this module writes.
    pub not_understood: usize,
    /// The file has no more room for messages: nothing more is saved.
    pub full: bool,
    /// Recording stopped at this time, before the session's end, and why.
    pub stopped: Option<(i64, Stop)>,
    /// The file says it is full.
    full_said: bool,
}

/// The hash `Saved::seen` keeps of an event.
fn key(e: &Event) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    e.id().hash(&mut h);
    h.finish()
}

impl Saved {
    /// Whether every message of the session is in it: it ended, and the
    /// log was read after that, with time for the last lines to arrive.
    pub fn complete(&self) -> bool {
        matches!((self.ended, self.read_until), (Some(e), Some(r)) if r >= e + 10)
    }

    fn add(&mut self, e: Event) -> bool {
        if !self.seen.insert(key(&e)) {
            return false;
        }
        self.events.push(e);
        true
    }

    /// How many events it knows the identity of.
    pub fn known(&self) -> usize {
        self.seen.len()
    }

    fn stop(&mut self, at: i64, why: Stop) {
        if self.stopped.is_none() {
            self.stopped = Some((at, why));
        }
        if why == Stop::Full {
            self.full = true;
            self.full_said = true;
        }
    }
}

pub(super) fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 || c == '\u{7f}' => {
                out.push_str(&format!("\\x{:02x}", u32::from(c)));
            }
            c => out.push(c),
        }
    }
    out
}

pub(super) fn unescape(s: &str) -> Option<String> {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            if u32::from(c) < 0x20 || c == '\u{7f}' {
                return None;
            }
            out.push(c);
            continue;
        }
        match it.next()? {
            '\\' => out.push('\\'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'x' => {
                let h: String = [it.next()?, it.next()?].iter().collect();
                let v = u8::from_str_radix(&h, 16).ok()?;
                if v >= 0x20 && v != 0x7f {
                    return None;
                }
                out.push(char::from(v));
            }
            _ => return None,
        }
    }
    Some(out)
}

/// A line of the file, `L ...`, or `M ...` with a mach time.
fn event_line(e: &Event) -> String {
    let (t, m) = (escape(&e.timestamp), escape(&e.message));
    match e.mach {
        Some(mach) => format!("M {t}\t{mach}\t{m}\n"),
        None => format!("L {t}\t{m}\n"),
    }
}

/// What follows `L ` (`with_mach` false) or `M `.
fn read_event(rest: &str, with_mach: bool) -> Option<Event> {
    let (t, rest) = rest.split_once('\t')?;
    let (mach, m) = if with_mach {
        let (n, m) = rest.split_once('\t')?;
        (Some(mach_time(n)?), m)
    } else {
        (None, rest)
    };
    let timestamp = unescape(t)?;
    let message = unescape(m)?;
    (valid_timestamp(&timestamp) && message.len() <= MAX_MESSAGE).then_some(Event {
        timestamp,
        message,
        mach,
    })
}

fn read_stop(rest: &str) -> Option<(i64, Stop)> {
    let (t, why) = rest.split_once(' ')?;
    Some((read_time(t)?, Stop::parse(why)?))
}

fn read_time(rest: &str) -> Option<i64> {
    (!rest.is_empty() && rest.len() <= 12 && rest.bytes().all(|b| b.is_ascii_digit()))
        .then(|| rest.parse().ok())?
}

/// What the text of a file says.
pub fn parse(text: &str) -> Saved {
    let mut saved = Saved::default();
    let mut lines = text.split_inclusive('\n');
    match lines.next() {
        Some(first) if first.trim_end_matches('\n') == HEADER => {}
        Some(_) => saved.not_understood += 1,
        None => return saved,
    }
    for line in lines {
        let Some(line) = line.strip_suffix('\n') else {
            // Cut short as it was written: not a line.
            saved.not_understood += 1;
            continue;
        };
        let ok = match line.split_at_checked(2) {
            Some((kind @ ("L " | "M "), rest)) => read_event(rest, kind == "M ").map(|e| {
                saved.add(e);
            }),
            Some(("R ", rest)) => read_time(rest).map(|t| {
                saved.read_until = Some(saved.read_until.map_or(t, |r| r.max(t)));
            }),
            Some(("E ", rest)) => read_time(rest).map(|t| {
                saved.ended = Some(saved.ended.map_or(t, |e| e.min(t)));
            }),
            Some(("S ", rest)) => read_stop(rest).map(|(t, why)| saved.stop(t, why)),
            _ => None,
        };
        if ok.is_none() {
            saved.not_understood += 1;
        }
    }
    saved
}

/// The directory, made the host user's alone when it is not there.
pub fn dir(home: &Path) -> Result<PathBuf, Error> {
    let dir = home.join(LOGS);
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .map_err(|e| {
            Error::new(
                format!("cannot create {}: {e}", dir.display()),
                Obelus("dusty almanac"),
            )
        })?;
    Ok(dir)
}

fn file(dir: &Path, session: &str) -> Result<PathBuf, Error> {
    if !valid_session_id(session) {
        return Err(Error::new(
            format!("not a session ID: {session}"),
            Obelus("bashful ledger"),
        ));
    }
    Ok(dir.join(format!("{session}.log")))
}

/// What is saved of `session`: nothing when there is no file.
pub fn load(dir: &Path, session: &str) -> Result<Saved, Error> {
    let path = file(dir, session)?;
    let opened = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&path);
    let f = match opened {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Saved::default()),
        Err(e) => {
            return Err(Error::new(
                format!("cannot read {}: {e}", path.display()),
                Obelus("moody scrapbook"),
            ))
        }
    };
    let mut bytes = Vec::new();
    let read = f.take(MAX_FILE).read_to_end(&mut bytes);
    read.map_err(|e| {
        Error::new(
            format!("cannot read {}: {e}", path.display()),
            Obelus("tattered almanac"),
        )
    })?;
    let mut saved = parse(&String::from_utf8_lossy(&bytes));
    saved.full |= u64::try_from(bytes.len()).unwrap_or(u64::MAX) >= EVENTS_LIMIT;
    Ok(saved)
}

/// Add to the file of `session` the events of `new` it does not have yet,
/// then the time the log was read up to and the time the session was seen
/// ended, each when given; and to `saved`, what the file now has. Past the
/// file's room for messages, the events are left out and an `S ... full`
/// line says so, once.
pub fn append(
    dir: &Path,
    session: &str,
    saved: &mut Saved,
    new: &[Event],
    read_until: Option<i64>,
    ended: Option<i64>,
) -> Result<(), Error> {
    write(dir, session, saved, new, read_until, ended, None)
}

/// Add to the file of `session` that recording stopped at `at`, and why,
/// unless it says so already. Only this line: it is written when what
/// went wrong may be that the file cannot be written.
pub fn mark_stopped(
    dir: &Path,
    session: &str,
    saved: &mut Saved,
    at: i64,
    why: Stop,
) -> Result<(), Error> {
    write(dir, session, saved, &[], None, None, Some((at, why)))
}

fn write(
    dir: &Path,
    session: &str,
    saved: &mut Saved,
    new: &[Event],
    read_until: Option<i64>,
    ended: Option<i64>,
    stop: Option<(i64, Stop)>,
) -> Result<(), Error> {
    let path = file(dir, session)?;
    let fresh: Vec<&Event> = new
        .iter()
        .filter(|e| !saved.seen.contains(&key(e)))
        .collect();
    let wants_stop = stop.filter(|_| saved.stopped.is_none());
    let wants_end = ended.filter(|_| saved.ended.is_none());
    if fresh.is_empty() && read_until.is_none() && wants_end.is_none() && wants_stop.is_none() {
        return Ok(());
    }
    let written = (|| -> std::io::Result<()> {
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&path)?;
        let meta = f.metadata()?;
        if !meta.is_file() {
            return Err(std::io::Error::other("not a plain file"));
        }
        let len = meta.len();
        let mut text = String::new();
        if len == 0 {
            text.push_str(&format!("{HEADER}\n"));
        }
        let size = |text: &str| len + u64::try_from(text.len()).unwrap_or(u64::MAX);
        if len >= EVENTS_LIMIT {
            saved.full = true;
        }
        for e in fresh {
            if saved.full {
                break;
            }
            let line = event_line(e);
            if size(&text) + u64::try_from(line.len()).unwrap_or(u64::MAX) > EVENTS_LIMIT {
                saved.full = true;
                break;
            }
            text.push_str(&line);
            saved.add(e.clone());
        }
        // The short lines, in the room kept for them.
        let mut short = Vec::new();
        if saved.full && !saved.full_said {
            let at = super::unix_now();
            short.push(format!("S {at} {}\n", Stop::Full.word()));
            saved.stop(at, Stop::Full);
        }
        if let Some((at, why)) = wants_stop {
            if saved.stopped.is_none() {
                short.push(format!("S {at} {}\n", why.word()));
                saved.stop(at, why);
            }
        }
        if let Some(t) = read_until {
            saved.read_until = Some(saved.read_until.map_or(t, |r| r.max(t)));
            short.push(format!("R {t}\n"));
        }
        if let Some(t) = wants_end {
            saved.ended = Some(t);
            short.push(format!("E {t}\n"));
        }
        for l in short {
            if size(&text) + u64::try_from(l.len()).unwrap_or(u64::MAX) <= MAX_FILE {
                text.push_str(&l);
            }
        }
        if text.is_empty() {
            return Ok(());
        }
        f.write_all(text.as_bytes())
    })();
    written.map_err(|e| {
        Error::new(
            format!("cannot write {}: {e}", path.display()),
            Obelus("leaky inkpot"),
        )
    })
}

/// The sessions there are saved logs of.
pub fn sessions(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let id = name.strip_suffix(".log")?;
            valid_session_id(id).then(|| id.to_string())
        })
        .collect()
}

/// How old a record's temporary file (`.ID.session.tmp`, audit::write) is
/// when it is left over: writing one takes a moment, and the file is gone
/// at once after, unless sv2 was killed then.
const LEFTOVER_SECONDS: i64 = 60 * 60;

/// Remove what is older than `KEEP_SECONDS` at `now`: the session records
/// of sessions that started before then, with their saved logs, and saved
/// logs last written before then; and the temporary files of records left
/// over for `LEFTOVER_SECONDS`. Only plain files of the names this code
/// writes are removed. How many records and saved logs.
pub fn prune(home: &Path, now: i64) -> (usize, usize) {
    let cutoff = now - KEEP_SECONDS;
    let mtime = |p: &Path| -> Option<i64> {
        let m = p.symlink_metadata().ok()?;
        if !m.is_file() {
            return None;
        }
        let t = m
            .modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?;
        i64::try_from(t.as_secs()).ok()
    };
    let logs = home.join(LOGS);
    let (mut records, mut saved) = (0, 0);
    if let Ok(entries) = std::fs::read_dir(home.join(super::SESSIONS)) {
        for e in entries.flatten() {
            let leftover = e
                .file_name()
                .to_str()
                .and_then(|n| n.strip_prefix('.')?.strip_suffix(".session.tmp"))
                .is_some_and(valid_session_id);
            if leftover {
                let path = e.path();
                if mtime(&path).is_some_and(|t| t < now - LEFTOVER_SECONDS) {
                    let _ = std::fs::remove_file(&path);
                }
                continue;
            }
            let Some(id) = e
                .file_name()
                .to_str()
                .and_then(|n| n.strip_suffix(".session"))
                .filter(|id| valid_session_id(id))
                .map(str::to_string)
            else {
                continue;
            };
            let path = e.path();
            let Some(written) = mtime(&path) else {
                continue;
            };
            let started = super::read_record(&path).map_or(written, |r| r.started);
            if started < cutoff && std::fs::remove_file(&path).is_ok() {
                records += 1;
                let log = logs.join(format!("{id}.log"));
                if mtime(&log).is_some() && std::fs::remove_file(&log).is_ok() {
                    saved += 1;
                }
            }
        }
    }
    for id in sessions(&logs) {
        let path = logs.join(format!("{id}.log"));
        if mtime(&path).is_some_and(|t| t < cutoff) && std::fs::remove_file(&path).is_ok() {
            saved += 1;
        }
    }
    (records, saved)
}

/// When the file of `session` was last written: when recording stopped,
/// for a recorder that did not say so.
pub fn written(dir: &Path, session: &str) -> Option<i64> {
    let m = file(dir, session).ok()?.symlink_metadata().ok()?;
    if !m.is_file() {
        return None;
    }
    let t = m
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    i64::try_from(t.as_secs()).ok()
}

/// The folder of the records and saved logs, below the home directory.
pub const AUDIT: &str = ".local/state/sandvault2/audit";
/// A file in it, written when `prune` last ran from a recorder.
const PRUNED: &str = ".pruned";
/// How often a recorder prunes: at most once a day.
const PRUNE_EVERY: i64 = 24 * 60 * 60;

/// `prune`, at most once in `PRUNE_EVERY`: for each session's recorder, so
/// that what is old goes though no one runs sv2 audit. Whether it ran.
pub fn prune_now_and_then(home: &Path, now: i64) -> bool {
    let stamp = home.join(AUDIT).join(PRUNED);
    let last = stamp.symlink_metadata().ok().and_then(|m| {
        let t = m
            .modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?;
        m.is_file().then(|| i64::try_from(t.as_secs()).ok())?
    });
    if last.is_some_and(|t| t + PRUNE_EVERY > now && t <= now) {
        return false;
    }
    // Written first, so that two recorders that start together do not
    // both prune; never through a link.
    let marked = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&stamp)
        .and_then(|mut f| f.write_all(format!("{now}\n").as_bytes()));
    if marked.is_err() {
        return false;
    }
    prune(home, now);
    true
}

/// What `forget` removed and kept.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Forgotten {
    pub records: usize,
    pub logs: usize,
    /// Entries left because they are not plain files of the names sv2
    /// writes (a link, a directory, a file of the user's).
    pub kept: usize,
    /// The audit folder itself was removed.
    pub folder: bool,
}

/// A directory below `home`, when it is one and no link: what removal
/// may read. None when it is not there, or is something else.
fn real_dir(path: &Path) -> Option<&Path> {
    path.symlink_metadata()
        .ok()
        .filter(|m| m.is_dir())
        .map(|_| path)
}

/// Remove the session records and saved logs under `home` of the sessions
/// of the profiles `which` takes (a record's profile, or for a saved log
/// without a record, that of its first tagged message);
/// with `all`, every one, and then the audit folder when nothing else is
/// in it. Only plain files of the names sv2 writes are removed, never
/// through a link: anything else is counted as kept. The invoking user's
/// alone: `home` is theirs.
pub fn forget(home: &Path, which: &dyn Fn(&str) -> bool, all: bool) -> Forgotten {
    let mut f = Forgotten::default();
    let audit = home.join(AUDIT);
    // Every directory on the way is a real one, not a link a removal would
    // follow somewhere else.
    let mut at = home.to_path_buf();
    for part in Path::new(AUDIT).components() {
        at.push(part);
        if real_dir(&at).is_none() {
            return f;
        }
    }
    let plain = |p: &Path| p.symlink_metadata().is_ok_and(|m| m.is_file());
    let mut gone: HashSet<String> = HashSet::new();
    let sessions = audit.join("sessions");
    if let Some(dir) = real_dir(&sessions) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = e.file_name();
            let Some(name) = name.to_str() else {
                f.kept += usize::from(all);
                continue;
            };
            let record = name
                .strip_suffix(".session")
                .filter(|id| valid_session_id(id));
            let temp = name
                .strip_prefix('.')
                .and_then(|n| n.strip_suffix(".session.tmp"))
                .filter(|id| valid_session_id(id));
            let path = e.path();
            let mine = match (record, temp) {
                (Some(_), _) => all || super::read_record(&path).is_some_and(|r| which(&r.profile)),
                (None, Some(_)) => all,
                (None, None) => {
                    f.kept += usize::from(all);
                    false
                }
            };
            if !mine {
                continue;
            }
            if plain(&path) && std::fs::remove_file(&path).is_ok() {
                if let Some(id) = record {
                    f.records += 1;
                    gone.insert(id.to_string());
                }
            } else {
                f.kept += 1;
            }
        }
    }
    let logs = audit.join("logs");
    if let Some(dir) = real_dir(&logs) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = e.file_name();
            let id = name
                .to_str()
                .and_then(|n| n.strip_suffix(".log"))
                .filter(|id| valid_session_id(id));
            let Some(id) = id else {
                f.kept += usize::from(all);
                continue;
            };
            let path = e.path();
            let mine = all
                || gone.contains(id)
                || (!sessions.join(format!("{id}.session")).exists() && {
                    let profile = load(&logs, id).ok().and_then(|s| {
                        s.events
                            .iter()
                            .find_map(|e| super::parse::tagged(&e.message))
                            .map(|t| t.profile)
                    });
                    profile.is_some_and(|p| which(&p))
                });
            if !mine {
                continue;
            }
            if plain(&path) && std::fs::remove_file(&path).is_ok() {
                f.logs += 1;
            } else {
                f.kept += 1;
            }
        }
    }
    if all {
        let stamp = audit.join(PRUNED);
        if plain(&stamp) {
            let _ = std::fs::remove_file(&stamp);
        }
        // Empty directories only: what is left in one is someone's.
        let _ = std::fs::remove_dir(&sessions);
        let _ = std::fs::remove_dir(&logs);
        f.folder = std::fs::remove_dir(&audit).is_ok();
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const SID: &str = "0A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D";

    fn event(n: u32, message: &str) -> Event {
        Event {
            timestamp: format!("2026-12-24 03:30:{n:02}.000000+0000"),
            message: message.to_string(),
            mach: None,
        }
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sv2-audit-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn saves_what_it_read_once_for_the_host_user_alone() {
        let home = temp("store");
        let dir = dir(&home).unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700);
        let mut saved = load(&dir, SID).unwrap();
        assert!(saved.events.is_empty());
        let a = event(1, "Sandbox: cat(1) deny(1) file-read-data /a\\b\tc\nsv2:x");
        let b = event(2, "odd \u{1b} \u{7f} message");
        append(
            &dir,
            SID,
            &mut saved,
            &[a.clone(), b.clone()],
            Some(100),
            None,
        )
        .unwrap();
        assert_eq!(mode(&dir.join(format!("{SID}.log"))), 0o600);
        // Again, with one new: only that one is added.
        let c = event(3, "third");
        append(
            &dir,
            SID,
            &mut saved,
            &[a.clone(), c.clone()],
            Some(200),
            Some(150),
        )
        .unwrap();
        append(&dir, SID, &mut saved, &[], None, Some(300)).unwrap();
        let back = load(&dir, SID).unwrap();
        assert_eq!(back.events, vec![a, b, c]);
        assert_eq!((back.read_until, back.ended), (Some(200), Some(150)));
        assert_eq!(back.not_understood, 0);
        assert!(back.complete());
        let text = std::fs::read_to_string(dir.join(format!("{SID}.log"))).unwrap();
        assert!(text.starts_with("sv2-audit-log: 1\nL "), "{text}");
        assert_eq!(text.lines().count(), 1 + 3 + 2 + 1, "{text}");
        // Not through a link planted in its place.
        let other = "1A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D";
        let target = home.join("target");
        std::os::unix::fs::symlink(&target, dir.join(format!("{other}.log"))).unwrap();
        let mut s = Saved::default();
        assert!(append(&dir, other, &mut s, &[event(1, "x")], None, None).is_err());
        assert!(load(&dir, other).is_err());
        assert!(!target.exists());
        assert!(append(&dir, "../x", &mut s, &[event(1, "x")], None, None).is_err());
        let _ = std::fs::remove_dir_all(&home);
    }

    /// What watch read from the stream and what log show gives of the
    /// same event, some milliseconds apart: saved once (TASK-0121).
    #[test]
    fn one_event_read_twice_is_saved_once() {
        let home = temp("mach");
        let dir = dir(&home).unwrap();
        let message = "Sandbox: ssh(5) deny(1) network-outbound 127.0.0.1:22\nsv2:x";
        let stream = Event {
            timestamp: "2026-12-24 04:56:39.859465+0000".to_string(),
            message: message.to_string(),
            mach: Some(334_548_320_596),
        };
        let show = Event {
            timestamp: "2026-12-24 04:56:39.851444+0000".to_string(),
            ..stream.clone()
        };
        // Another event, with the same text: a second report.
        let again = Event {
            mach: Some(334_548_999_999),
            ..show.clone()
        };
        let mut saved = load(&dir, SID).unwrap();
        append(
            &dir,
            SID,
            &mut saved,
            std::slice::from_ref(&stream),
            None,
            None,
        )
        .unwrap();
        let mut saved = load(&dir, SID).unwrap();
        append(&dir, SID, &mut saved, &[show, again.clone()], None, None).unwrap();
        let back = load(&dir, SID).unwrap();
        assert_eq!(back.events, vec![stream, again]);
        assert_eq!(back.not_understood, 0);
        // A mach time that is not one is not understood.
        let s = parse(&format!("{HEADER}\nM 2026-12-24 03:30:01.000000+0000\tx1\tok\nM 2026-12-24 03:30:01.000000+0000\tok\n"));
        assert_eq!((s.events.len(), s.not_understood), (0, 2));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_line_it_did_not_write_is_counted() {
        let s = parse(&format!(
            "{HEADER}\nL 2026-12-24 03:30:01.000000+0000\tok\nL yesterday\tx\nL 2026-12-24 03:30:01.000000+0000\tbad \\q\nR x\nZ 1\nE 5\nL 2026-12-24 03:30:02.000000+0000\tcut"
        ));
        assert_eq!(s.events.len(), 1);
        assert_eq!(s.not_understood, 5);
        assert_eq!(s.ended, Some(5));
        assert_eq!(parse("something else\n").not_understood, 1);
        assert!(!s.complete());
    }

    #[test]
    fn removes_what_is_older_than_thirty_days() {
        let home = temp("prune");
        let logs = dir(&home).unwrap();
        let sessions = home.join(super::super::SESSIONS);
        std::fs::create_dir_all(&sessions).unwrap();
        let now = super::super::unix_now();
        let old = "0A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D";
        let new = "1A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D";
        let orphan = "2A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D";
        // One of sv2's own sessions is kept as long, and no longer.
        let own = "3A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D";
        let record = |id: &str, started: i64| {
            let kind = if id == own { "unpack home" } else { "shell" };
            std::fs::write(
                sessions.join(format!("{id}.session")),
                format!("sv2-session-record: 1\nsession: {id}\nhost-user: pat\nprofile: work\nkind: {kind}\ncommand: sv2\nstarted: -\nstarted-unix: {started}\ntty: -\ntty-session-leader: -\npid: 1\npolicy: -\npolicy-fingerprint: -\nprofile-version: -\n"),
            )
            .unwrap();
        };
        record(old, now - KEEP_SECONDS - 1);
        record(new, now - 10);
        record(own, now - KEEP_SECONDS - 1);
        for id in [old, new, orphan, own] {
            std::fs::write(logs.join(format!("{id}.log")), HEADER).unwrap();
        }
        // Not a name it writes: left alone.
        std::fs::write(logs.join("notes.txt"), "mine").unwrap();
        // A record's temporary file left over (TASK-0127): it goes once
        // it is an hour old, by when it was written; a link never.
        let tmp = sessions.join(format!(".{new}.session.tmp"));
        std::fs::write(&tmp, "half a record").unwrap();
        let linked = sessions.join(format!(".{orphan}.session.tmp"));
        std::os::unix::fs::symlink(logs.join("notes.txt"), &linked).unwrap();
        assert_eq!(prune(&home, now + 10), (2, 2));
        assert!(tmp.exists());
        assert_eq!(prune(&home, now + LEFTOVER_SECONDS + 10), (0, 0));
        assert!(!tmp.exists());
        assert!(linked.symlink_metadata().is_ok());
        std::fs::remove_file(&linked).unwrap();
        // The rest as it was, for the checks below.
        record(old, now - KEEP_SECONDS - 1);
        record(own, now - KEEP_SECONDS - 1);
        for id in [old, own] {
            std::fs::write(logs.join(format!("{id}.log")), HEADER).unwrap();
        }
        // The orphan log was last written now, so it stays.
        assert_eq!(prune(&home, now), (2, 2));
        for id in [old, own] {
            assert!(!sessions.join(format!("{id}.session")).exists());
            assert!(!logs.join(format!("{id}.log")).exists());
        }
        assert!(sessions.join(format!("{new}.session")).exists());
        assert!(logs.join(format!("{orphan}.log")).exists());
        assert!(logs.join("notes.txt").exists());
        // Thirty days on, the rest goes too, by when it was written.
        assert_eq!(prune(&home, now + KEEP_SECONDS + 1000), (1, 2));
        assert!(logs.join("notes.txt").exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    /// A file at its limit: the messages that do not fit are left out, a
    /// line says when recording stopped and why, the end of the session is
    /// still written, and the file is never larger than what is read.
    #[test]
    fn a_full_file_says_so_and_stays_within_what_is_read() {
        let home = temp("full");
        let dir = dir(&home).unwrap();
        let path = dir.join(format!("{SID}.log"));
        // Nearly full: lines of the file that are not messages.
        let filler = "R 1\n".repeat(usize::try_from(EVENTS_LIMIT / 4).unwrap() - 40);
        std::fs::write(&path, format!("{HEADER}\n{filler}")).unwrap();
        let mut saved = load(&dir, SID).unwrap();
        assert!(!saved.full && saved.stopped.is_none());
        let events: Vec<Event> = (0..5)
            .map(|n| event(n, "a message of some length"))
            .collect();
        append(&dir, SID, &mut saved, &events, None, None).unwrap();
        assert!(saved.full);
        let (at, why) = saved.stopped.unwrap();
        assert_eq!(why, Stop::Full);
        assert!((at - super::super::unix_now()).abs() < 5);
        // Later: no more messages, but the end, once, and no second marker.
        append(&dir, SID, &mut saved, &[event(9, "more")], None, Some(77)).unwrap();
        append(&dir, SID, &mut saved, &[event(10, "more")], None, None).unwrap();
        let back = load(&dir, SID).unwrap();
        assert_eq!(back.events.len(), 2, "what fitted");
        assert_eq!(back.stopped.map(|s| s.1), Some(Stop::Full));
        assert_eq!(back.ended, Some(77));
        assert!(back.full);
        assert_eq!(back.not_understood, 0);
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.matches(" full\n").count(), 1);
        // At the very limit, nothing more: the file is never cut by load.
        let len = std::fs::metadata(&path).unwrap().len();
        assert!(len <= MAX_FILE);
        let pad = "R 1\n".repeat(usize::try_from((MAX_FILE - len) / 4).unwrap());
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(pad.as_bytes())
            .unwrap();
        let mut saved = load(&dir, SID).unwrap();
        append(&dir, SID, &mut saved, &[], Some(123_456), None).unwrap();
        assert!(std::fs::metadata(&path).unwrap().len() <= MAX_FILE);
        assert_eq!(load(&dir, SID).unwrap().not_understood, 0);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_stop_is_said_once_and_read_back() {
        let home = temp("stop");
        let dir = dir(&home).unwrap();
        let mut saved = load(&dir, SID).unwrap();
        mark_stopped(&dir, SID, &mut saved, 1000, Stop::Lost).unwrap();
        mark_stopped(&dir, SID, &mut saved, 2000, Stop::Signal).unwrap();
        let back = load(&dir, SID).unwrap();
        assert_eq!(back.stopped, Some((1000, Stop::Lost)));
        assert!(!back.full);
        for why in Stop::ALL {
            assert_eq!(Stop::parse(why.word()), Some(why));
            let s = parse(&format!("{HEADER}\nS 5 {}\n", why.word()));
            assert_eq!((s.stopped, s.not_understood), (Some((5, why)), 0));
        }
        // What it does not know: not understood, and not a stop.
        for bad in ["S 5 tired", "S x full", "S 5", "S 5 full extra"] {
            let s = parse(&format!("{HEADER}\n{bad}\n"));
            assert_eq!((s.stopped, s.not_understood), (None, 1), "{bad}");
        }
        assert!(written(&dir, SID).is_some());
        let _ = std::fs::remove_dir_all(&home);
    }

    /// What tells events apart is a hash of each, not the events.
    #[test]
    fn what_is_saved_is_known_by_a_hash() {
        let mut s = Saved::default();
        assert!(s.add(event(1, "x")));
        assert!(!s.add(event(1, "x")));
        assert!(s.add(event(2, "x")));
        assert_eq!(s.known(), 2);
    }

    #[test]
    fn prunes_now_and_then() {
        let home = temp("now-and-then");
        dir(&home).unwrap();
        let now = super::super::unix_now();
        assert!(prune_now_and_then(&home, now));
        assert!(!prune_now_and_then(&home, now + 10));
        assert!(prune_now_and_then(&home, now + PRUNE_EVERY + 10));
        // Not through a link planted for the stamp.
        let target = home.join("target");
        std::fs::remove_file(home.join(AUDIT).join(PRUNED)).unwrap();
        std::os::unix::fs::symlink(&target, home.join(AUDIT).join(PRUNED)).unwrap();
        assert!(!prune_now_and_then(&home, now));
        assert!(!target.exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Removal: one profile's records and logs, or all of them and the
    /// folder; only plain files of sv2's names, never through a link.
    #[test]
    fn forgets_a_profile_or_everything_and_nothing_else() {
        let home = temp("forget");
        let logs = dir(&home).unwrap();
        let sessions = home.join(super::super::SESSIONS);
        std::fs::create_dir_all(&sessions).unwrap();
        let (work, other, unrecorded) = (
            "0A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D",
            "1A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D",
            "2A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D",
        );
        let record = |id: &str, profile: &str| {
            std::fs::write(
                sessions.join(format!("{id}.session")),
                format!("sv2-session-record: 1\nsession: {id}\nhost-user: pat\nprofile: {profile}\nkind: shell\ncommand: sv2\nstarted: -\nstarted-unix: 1\ntty: -\ntty-session-leader: -\npid: 1\npolicy: -\npolicy-fingerprint: -\nprofile-version: -\n"),
            )
            .unwrap();
        };
        record(work, "work");
        record(other, "home");
        for id in [work, other] {
            std::fs::write(logs.join(format!("{id}.log")), format!("{HEADER}\n")).unwrap();
        }
        // A saved log with no record, of profile work by its tag.
        std::fs::write(
            logs.join(format!("{unrecorded}.log")),
            format!("{HEADER}\nL 2026-12-24 03:30:01.000000+0000\tSandbox: cat(1) deny(1) file-read-data /x\\nsv2:pat-work-{unrecorded}/unlisted\n"),
        )
        .unwrap();
        // Planted: a link with a log's name, and a file of the user's.
        let outside = home.join("outside");
        std::fs::write(&outside, "keep").unwrap();
        let link = "3A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D";
        std::os::unix::fs::symlink(&outside, logs.join(format!("{link}.log"))).unwrap();
        std::fs::write(logs.join("notes.txt"), "mine").unwrap();

        let f = forget(&home, &|p| p == "work", false);
        assert_eq!((f.records, f.logs, f.folder), (1, 2, false), "{f:?}");
        assert!(!sessions.join(format!("{work}.session")).exists());
        assert!(!logs.join(format!("{work}.log")).exists());
        assert!(!logs.join(format!("{unrecorded}.log")).exists());
        assert!(sessions.join(format!("{other}.session")).exists());
        assert!(logs.join(format!("{other}.log")).exists());

        let f = forget(&home, &|_| true, true);
        assert_eq!((f.records, f.logs), (1, 1), "{f:?}");
        // The link and the user's file are kept, and so the folder.
        assert_eq!(f.kept, 2, "{f:?}");
        assert!(!f.folder);
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "keep");
        assert!(logs.join("notes.txt").exists());
        std::fs::remove_file(logs.join("notes.txt")).unwrap();
        std::fs::remove_file(logs.join(format!("{link}.log"))).unwrap();
        let f = forget(&home, &|_| true, true);
        assert!(f.folder, "{f:?}");
        assert!(!home.join(AUDIT).exists());
        assert!(home.join(".local/state/sandvault2").exists());
        // The audit folder a link: nothing is read through it.
        let elsewhere = home.join("elsewhere");
        std::fs::create_dir_all(elsewhere.join("sessions")).unwrap();
        std::fs::write(
            elsewhere.join("sessions").join(format!("{work}.session")),
            "x",
        )
        .unwrap();
        std::os::unix::fs::symlink(&elsewhere, home.join(AUDIT)).unwrap();
        assert_eq!(forget(&home, &|_| true, true), Forgotten::default());
        assert!(elsewhere
            .join("sessions")
            .join(format!("{work}.session"))
            .exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn escapes_read_back() {
        for s in ["", "a\\b", "\n\r\t", "\u{0}\u{1f}\u{7f}é", "\\x41"] {
            assert_eq!(unescape(&escape(s)).as_deref(), Some(s));
            assert!(!escape(s).contains('\n'));
        }
        for bad in ["\\", "\\q", "\\x4", "\\x41", "a\nb", "\\xzz"] {
            assert_eq!(unescape(bad), None, "{bad:?}");
        }
    }
}

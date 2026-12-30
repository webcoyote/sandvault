//! The record of each session, written before it starts (decision-0002).
//!
//! Every deny of a profile tags its denials in the system log with
//! `sv2:HOSTUSER-PROFILE-SESSIONID/SOURCE` (sv2_common::deny_message). The
//! tag says which session was refused, but not what that session was: so
//! before each session `sv2` makes its ID, which the helper passes on as
//! `SV_SESSION_ID` and in the tag, and writes down what it knows of the
//! session under `~/.local/state/sandvault2/audit/sessions/`, one file a
//! session, the host user's alone (0600). `sv2 audit` reads them back to
//! say which session is which, which belong to the terminal it runs in
//! (the session leader of the terminal), and whether the policy changed
//! since (its fingerprint), which makes the line numbers of the tags stale.
//!
//! A record is lines of `key: value`, a value on one line, control
//! characters escaped. The first line names the format and its version.
//! Nothing in it is a secret beyond what the user typed (the command).

pub mod denials;
mod json;
mod operations;
mod parse;
pub mod recorder;
mod render;
mod show;
mod store;
mod suggest;

pub use show::{duration, run, self_test, Request, DEFAULT_LAST};
pub use store::{Forgotten, AUDIT as AUDIT_DIR};

use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use sv2_common::policy::rendered_policy;
use sv2_common::{
    sandbox_profile_file, stamped_version, valid_session_id, Error, Obelus, SANDBOX_PROFILE_STAMP,
};

/// Where the records go, below the home directory.
pub const SESSIONS: &str = ".local/state/sandvault2/audit/sessions";

/// The first line's key, and the format's version.
pub const RECORD_KEY: &str = "sv2-session-record";
pub const RECORD_VERSION: u32 = 1;
/// The last line of the record of a session without a recorder: it may
/// be there or not, and says why there is none (`NoRecorder`).
const RECORDER_KEY: &str = "recorder";
/// A line for each directory the session may write (`Record::writes`).
const WRITE_KEY: &str = "write";

/// Why a session of the user's has no recorder of its denials.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoRecorder {
    /// `--audit-recorder=off`.
    Off,
    /// The host user is no administrator, and macOS lets only
    /// administrators read the system log.
    NotAdmin,
}

impl NoRecorder {
    /// As the record and `--json` have it.
    pub fn word(self) -> &'static str {
        match self {
            NoRecorder::Off => "off",
            NoRecorder::NotAdmin => "not-admin",
        }
    }

    pub fn parse(s: &str) -> Option<NoRecorder> {
        [NoRecorder::Off, NoRecorder::NotAdmin]
            .into_iter()
            .find(|n| n.word() == s)
    }
}

/// The group whose members macOS lets read the system log (`log stream`
/// says "Must be admin" to anyone else): admin.
pub const ADMIN_GID: u32 = 80;

/// Whether `groups` has the admin group.
fn admin_in(groups: &[u32]) -> bool {
    groups.contains(&ADMIN_GID)
}

/// The groups of the account `name`, whose own group is `gid`, as the
/// directory has them (getgrouplist(3)).
fn groups_of(name: &std::ffi::OsStr, gid: u32) -> Option<Vec<u32>> {
    use std::os::unix::ffi::OsStrExt;
    let name = std::ffi::CString::new(name.as_bytes()).ok()?;
    let base = libc::c_int::try_from(gid).ok()?;
    let mut room: libc::c_int = 64;
    loop {
        let mut buf = vec![0 as libc::c_int; usize::try_from(room).ok()?];
        let mut got = room;
        // SAFETY: name is a C string; buf has room for `got` groups, and
        // getgrouplist writes at most that many and says how many it wrote.
        let r = unsafe { libc::getgrouplist(name.as_ptr(), base, buf.as_mut_ptr(), &mut got) };
        if r == 0 {
            buf.truncate(usize::try_from(got).ok()?);
            return buf.into_iter().map(|g| u32::try_from(g).ok()).collect();
        }
        if room >= 4096 {
            return None;
        }
        room *= 4;
    }
}

/// Whether the host user may read the system log: is an administrator.
/// Asked of the directory, not of this process, whose groups may be fewer.
pub fn can_read_log() -> bool {
    crate::accounts::by_uid(crate::accounts::uid())
        .and_then(|me| groups_of(&me.name, me.gid))
        .is_some_and(|g| admin_in(&g))
}

/// A random (version 4) UUID, in the form `uuidgen` prints: a session's
/// ID, as sv gave its sessions, so a script can tell it runs in one of
/// either.
pub fn new_session_id() -> String {
    let mut b = [0u8; 16];
    // SAFETY: b is valid for b.len() bytes; arc4random_buf cannot fail.
    unsafe { libc::arc4random_buf(b.as_mut_ptr().cast(), b.len()) };
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02X}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// The first word of the kind of each of sv2's own sessions: the work it
/// does in a profile's sandbox for itself, around what the user asked for
/// (unpacking files into the sandbox home and the workspace, the prune
/// before a profile is removed, the clipboard stand-in, git's transport to
/// a repository in the sandbox home, the hand-back of a repair, a deploy key, a GitHub token, the fixes of a migration). They
/// are tagged and recorded as every session is, so that a denial of one is
/// never without its record; `sv2 audit` lists one only when it was
/// refused something, and then as sv2's own.
pub const OWN_KINDS: [&str; 8] = [
    "unpack",
    "prune",
    "clipboard",
    "repo",
    "hand-back",
    "deploy-key",
    "github-token",
    "migrate-fix",
];

/// Whether `kind` (a record's) is that of one of sv2's own sessions. A
/// kind not known here is the user's, so that it is listed, not hidden.
pub fn own_kind(kind: &str) -> bool {
    OWN_KINDS.contains(&kind.split(' ').next().unwrap_or(""))
}

/// What is known of a session before it starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub session: String,
    pub host_user: String,
    pub profile: String,
    /// What the session is for (shell::Kind::label).
    pub kind: String,
    /// The command sv2 was given, its own arguments.
    pub command: String,
    /// Seconds since the epoch.
    pub started: i64,
    /// The terminal sv2 runs in, and the session leader of that terminal:
    /// None when it runs in none.
    pub tty: Option<String>,
    pub tty_session_leader: Option<i32>,
    /// sv2's own: `sudo`, then the helper, are exec'd in its place, so it
    /// is the pid of the session's first process too.
    pub pid: u32,
    /// The policy the profile's sandbox file was rendered from, and the
    /// fingerprint of its kept text (sv2_common::policy::rendered_policy).
    pub policy: Option<(String, u64)>,
    /// The version of the profile's sandbox file.
    pub profile_version: Option<u32>,
    /// The directories of the workspace the session may write
    /// (`SV_WRITE_N`), the whole workspace being one; None in a record of
    /// an sv2 that did not keep them. A line `write: DIR` for each, escaped
    /// as the store escapes a message.
    pub writes: Option<Vec<String>>,
    /// The session started no recorder of its denials, and why
    /// (`--audit-recorder=off`, or no administrator): `sv2 audit` has of it
    /// only what macOS kept. A line of its own, `recorder: off` or
    /// `recorder: not-admin`, written only then: a record of sv2 before it
    /// has none, and neither has a session that had its recorder.
    pub no_recorder: Option<NoRecorder>,
}

impl Record {
    /// What is known now of a session of `profile`, for `kind`.
    pub fn now(session: &str, host_user: &str, profile: &str, kind: &str) -> Record {
        let profile_text = std::fs::read_to_string(sandbox_profile_file(host_user, profile)).ok();
        let (tty, tty_session_leader) = terminal();
        Record {
            session: session.to_string(),
            host_user: host_user.to_string(),
            profile: profile.to_string(),
            kind: kind.to_string(),
            command: command_line(std::env::args_os()),
            started: unix_now(),
            tty,
            tty_session_leader,
            pid: std::process::id(),
            policy: profile_text.as_deref().and_then(rendered_policy),
            profile_version: profile_text
                .as_deref()
                .and_then(|t| stamped_version(t, SANDBOX_PROFILE_STAMP)),
            writes: None,
            no_recorder: None,
        }
    }

    pub fn text(&self) -> String {
        let none = || "-".to_string();
        let fields = [
            (RECORD_KEY, RECORD_VERSION.to_string()),
            ("session", self.session.clone()),
            ("host-user", self.host_user.clone()),
            ("profile", self.profile.clone()),
            ("kind", self.kind.clone()),
            ("command", self.command.clone()),
            ("started", utc(self.started)),
            ("started-unix", self.started.to_string()),
            ("tty", self.tty.clone().unwrap_or_else(none)),
            (
                "tty-session-leader",
                self.tty_session_leader.map_or_else(none, |p| p.to_string()),
            ),
            ("pid", self.pid.to_string()),
            (
                "policy",
                self.policy
                    .as_ref()
                    .map_or_else(none, |(name, _)| name.clone()),
            ),
            (
                "policy-fingerprint",
                self.policy
                    .as_ref()
                    .map_or_else(none, |(_, print)| format!("{print:016x}")),
            ),
            (
                "profile-version",
                self.profile_version.map_or_else(none, |v| v.to_string()),
            ),
        ];
        let mut text: String = fields
            .iter()
            .map(|(k, v)| format!("{k}: {}\n", one_line(v)))
            .collect();
        for d in self.writes.iter().flatten() {
            text.push_str(&format!("{WRITE_KEY}: {}\n", store::escape(d)));
        }
        if let Some(n) = self.no_recorder {
            text.push_str(&format!("{RECORDER_KEY}: {}\n", n.word()));
        }
        text
    }
}

impl Record {
    /// A record read back: exactly the lines `text` writes, in its order.
    /// None for anything else.
    pub fn parse(text: &str) -> Option<Record> {
        let mut lines = text.lines();
        let mut field = |key: &str| -> Option<String> {
            let line = lines.next()?;
            line.strip_prefix(key)?
                .strip_prefix(": ")
                .map(str::to_string)
        };
        let opt = |v: String| (v != "-").then_some(v);
        if field(RECORD_KEY)? != RECORD_VERSION.to_string() {
            return None;
        }
        let session = field("session")?;
        let host_user = field("host-user")?;
        let profile = field("profile")?;
        let kind = field("kind")?;
        let command = field("command")?;
        let _ = field("started")?;
        let started = field("started-unix")?.parse().ok()?;
        let tty = opt(field("tty")?);
        let tty_session_leader = match opt(field("tty-session-leader")?) {
            Some(p) => Some(p.parse().ok()?),
            None => None,
        };
        let pid = field("pid")?.parse().ok()?;
        let policy = opt(field("policy")?);
        let print = opt(field("policy-fingerprint")?);
        let policy = match (policy, print) {
            (Some(name), Some(hex)) if hex.len() == 16 => {
                Some((name, u64::from_str_radix(&hex, 16).ok()?))
            }
            (None, None) => None,
            _ => return None,
        };
        let profile_version = match opt(field("profile-version")?) {
            Some(v) => Some(v.parse().ok()?),
            None => None,
        };
        let mut next = lines.next();
        let mut writes: Vec<String> = Vec::new();
        while let Some(d) = next.and_then(|l| l.strip_prefix(WRITE_KEY)?.strip_prefix(": ")) {
            let d = store::unescape(d)?;
            if !d.starts_with('/') || d.contains('\0') || writes.len() >= sv2_common::MAX_WRITE_DIRS
            {
                return None;
            }
            writes.push(d);
            next = lines.next();
        }
        let no_recorder = match next {
            None => None,
            Some(line) => Some(NoRecorder::parse(
                line.strip_prefix(RECORDER_KEY)?.strip_prefix(": ")?,
            )?),
        };
        if lines.next().is_some()
            || !valid_session_id(&session)
            || !sv2_common::valid_host_user(&host_user)
            || !sv2_common::valid_profile(&profile)
        {
            return None;
        }
        Some(Record {
            session,
            host_user,
            profile,
            kind,
            command,
            started,
            tty,
            tty_session_leader,
            pid,
            policy,
            profile_version,
            writes: (!writes.is_empty()).then_some(writes),
            no_recorder,
        })
    }

    /// Whether the session still runs: its first process (sv2's pid, which
    /// became sudo's) is there, and started before the record was written,
    /// so is not another process that was given the pid since.
    pub fn running(&self) -> bool {
        process_start(self.pid).is_some_and(|s| s <= self.started + 2)
    }

    /// Its kind, when it is one of sv2's own sessions (`own_kind`).
    pub fn own(&self) -> Option<&str> {
        own_kind(&self.kind).then_some(self.kind.as_str())
    }
}

/// The longest record read.
const MAX_RECORD: u64 = 64 * 1024;

/// The record in `path`, a plain file, or None.
pub fn read_record(path: &Path) -> Option<Record> {
    use std::io::Read;
    let f = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .ok()?;
    if !f.metadata().ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    f.take(MAX_RECORD).read_to_string(&mut text).ok()?;
    Record::parse(&text)
}

/// Every record under `home` of `host_user`, the newest first, and how
/// many files there are that are not one.
pub fn records(home: &Path, host_user: &str) -> (Vec<Record>, usize) {
    let mut out = Vec::new();
    let mut bad = 0;
    let Ok(entries) = std::fs::read_dir(home.join(SESSIONS)) else {
        return (out, 0);
    };
    for e in entries.flatten() {
        let name = e.file_name();
        let Some(id) = name.to_str().and_then(|n| n.strip_suffix(".session")) else {
            continue;
        };
        match read_record(&e.path()) {
            Some(r) if r.session == id && r.host_user == host_user => out.push(r),
            _ => bad += 1,
        }
    }
    out.sort_by(|a, b| b.started.cmp(&a.started).then(a.session.cmp(&b.session)));
    (out, bad)
}

/// How many session IDs tab completion offers after `--session`.
pub const COMPLETED_SESSIONS: usize = 10;

/// The IDs of the invoking user's most recent sessions, newest first, at
/// most `max`, for tab completion: none when they cannot be read. sv2's
/// own sessions (`Record::own`) are left out: one comes before most of
/// the user's.
pub fn recent_session_ids(max: usize) -> Vec<String> {
    let Ok((_, user)) = crate::repair::current_user() else {
        return Vec::new();
    };
    let Some(home) = crate::passwd_home() else {
        return Vec::new();
    };
    newest_sessions(&home, &user, max)
}

fn newest_sessions(home: &Path, host_user: &str, max: usize) -> Vec<String> {
    records(home, host_user)
        .0
        .into_iter()
        .filter(|r| r.own().is_none())
        .take(max)
        .map(|r| r.session)
        .collect()
}

/// When process `pid` started, in seconds since the epoch; None when there
/// is none. From the kernel's process table, which any user may read, as
/// `ps` does: the start time is the first field of `struct kinfo_proc`.
fn process_start(pid: u32) -> Option<i64> {
    let pid = libc::c_int::try_from(pid).ok()?;
    let mut mib = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, pid];
    let mut buf = [0u8; 1024];
    let mut size: libc::size_t = buf.len();
    // SAFETY: mib has the 4 names given; buf is valid for size bytes, and
    // the kernel writes at most size bytes and sets size to what it wrote.
    let r = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            4,
            buf.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if r != 0 || size < 8 {
        return None;
    }
    let sec = i64::from_ne_bytes(buf[..8].try_into().ok()?);
    (sec > 0).then_some(sec)
}

/// The terminal this runs in, and its session leader, as a record has them.
pub fn this_terminal() -> (Option<String>, Option<i32>) {
    terminal()
}

/// A value on one line: control characters, a line break among them,
/// written as escapes.
fn one_line(value: &str) -> String {
    crate::report::escaped(value.as_bytes()).replace('\t', "\\t")
}

/// The arguments, each quoted for a shell when it has anything but plain
/// characters, joined with spaces.
fn command_line(args: impl Iterator<Item = std::ffi::OsString>) -> String {
    args.map(|a| {
        let a = a.to_string_lossy().into_owned();
        let plain = !a.is_empty()
            && a.bytes().all(|b| {
                b.is_ascii_alphanumeric()
                    || matches!(
                        b,
                        b'-' | b'_' | b'.' | b'/' | b'=' | b':' | b',' | b'+' | b'@'
                    )
            });
        if plain {
            a
        } else {
            format!("'{}'", a.replace('\'', "'\\''"))
        }
    })
    .collect::<Vec<_>>()
    .join(" ")
}

pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// `YYYY-MM-DDTHH:MM:SSZ`.
pub fn utc(seconds: i64) -> String {
    let t: libc::time_t = seconds;
    // SAFETY: tm is plain integers (and a pointer that may be null), for
    // which all zeroes is a valid value.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are to live locals of the right types.
    if unsafe { libc::gmtime_r(&t, &mut tm) }.is_null() {
        return "-".to_string();
    }
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

/// The terminal of the first of standard input, output and error that is
/// one, and its session leader.
fn terminal() -> (Option<String>, Option<i32>) {
    for fd in [0, 1, 2] {
        // SAFETY: isatty only looks at the descriptor.
        if unsafe { libc::isatty(fd) } != 1 {
            continue;
        }
        let mut buf = [0 as libc::c_char; 128];
        // SAFETY: buf is valid for buf.len() bytes; on success ttyname_r
        // writes a NUL-terminated name into it.
        let name = if unsafe { libc::ttyname_r(fd, buf.as_mut_ptr(), buf.len()) } == 0 {
            // SAFETY: ttyname_r succeeded, so buf holds a C string.
            let c = unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) };
            Some(c.to_string_lossy().into_owned())
        } else {
            None
        };
        // SAFETY: tcgetsid only looks at the descriptor.
        let leader = unsafe { libc::tcgetsid(fd) };
        return (name, (leader > 0).then_some(leader));
    }
    (None, None)
}

/// Write `record` under `home`: a new file named for the session, made
/// beside it and linked into place, never through a symbolic link and
/// never over another.
pub fn write(home: &Path, record: &Record) -> Result<PathBuf, Error> {
    if !valid_session_id(&record.session) {
        return Err(Error::new(
            format!("not a session ID: {}", record.session),
            Obelus("muddled abacus"),
        ));
    }
    let dir = home.join(SESSIONS);
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .map_err(|e| {
            Error::new(
                format!("cannot create {}: {e}", dir.display()),
                Obelus("drowsy ledger"),
            )
        })?;
    let path = dir.join(format!("{}.session", record.session));
    let tmp = dir.join(format!(".{}.session.tmp", record.session));
    let written = (|| -> std::io::Result<()> {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&tmp)?;
        f.write_all(record.text().as_bytes())?;
        f.sync_all()?;
        // A link, not a rename: it never replaces a record already there.
        std::fs::hard_link(&tmp, &path)
    })();
    let _ = std::fs::remove_file(&tmp);
    written.map_err(|e| {
        Error::new(
            format!("cannot write {}: {e}", path.display()),
            Obelus("scribbling heron"),
        )
    })?;
    Ok(path)
}

/// Remove what is kept of the invoking user's sessions of `profile`: their
/// records and saved logs (`sv2 profile remove`). Their recorders are
/// stopped first. Another user's are never touched: each removes their own.
pub fn forget_profile(profile: &str) -> Forgotten {
    if !sv2_common::valid_profile(profile) {
        return Forgotten::default();
    }
    let which = |p: &str| p == profile;
    recorder::stop_recorders(&which);
    crate::passwd_home().map_or_else(Forgotten::default, |home| {
        store::forget(&home, &which, false)
    })
}

/// Remove everything kept of the invoking user's sessions, and the folder
/// it is in (`sv2 uninstall`), after stopping their recorders.
pub fn forget_user() -> Forgotten {
    recorder::stop_recorders(&|_| true);
    crate::passwd_home().map_or_else(Forgotten::default, |home| {
        store::forget(&home, &|_| true, true)
    })
}

/// Said once a run: one session's record is no more missing than the next.
static WARNED: AtomicBool = AtomicBool::new(false);

/// A new session of `profile`, for `kind`: its ID, after its record is
/// written. A record that cannot be written is warned about, once, and the
/// session goes on: it only makes `sv2 audit` say less.
pub fn begin(profile: &str, kind: &str) -> String {
    begin_with(profile, kind, None, &[])
}

/// `begin`, for a session that may have no recorder (`no_recorder`, which
/// its record says) and that may write only `writes` of the workspace (all
/// of it when there are none), which its record keeps for `sv2 policy
/// check --replay`.
pub fn begin_with(
    profile: &str,
    kind: &str,
    no_recorder: Option<NoRecorder>,
    writes: &[String],
) -> String {
    let id = new_session_id();
    let written = (|| {
        let (_, host_user) = crate::repair::current_user()?;
        let home = crate::passwd_home().ok_or_else(|| {
            Error::new(
                "cannot find your home directory",
                Obelus("homesick lantern"),
            )
        })?;
        let writes = if writes.is_empty() {
            vec![sv2_common::workspace_path(&host_user, profile)]
        } else {
            writes.to_vec()
        };
        let record = Record {
            no_recorder,
            writes: Some(writes),
            ..Record::now(&id, &host_user, profile, kind)
        };
        write(&home, &record)
    })();
    if let Err(e) = written {
        if !WARNED.swap(true, Ordering::Relaxed) {
            crate::warn(&e.context(|m| {
                format!(
                    "{m}; the session starts without its record, so sv2 audit will know less of it"
                )
            }));
        }
    }
    id
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn session_ids_are_uuids_and_differ() {
        let (a, b) = (new_session_id(), new_session_id());
        assert_ne!(a, b);
        assert!(valid_session_id(&a), "{a}");
        assert_eq!(&a[14..15], "4", "{a}");
        assert!("89AB".contains(&a[19..20]), "{a}");
    }

    fn record() -> Record {
        Record {
            session: "0A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D".to_string(),
            host_user: "pat".to_string(),
            profile: "work".to_string(),
            kind: "agent claude".to_string(),
            command: command_line(
                ["sv2", "run", "claude", "--", "-p", "it's\nnew"]
                    .iter()
                    .map(std::ffi::OsString::from),
            ),
            started: 1_766_534_400,
            tty: Some("/dev/ttys003".to_string()),
            tty_session_leader: Some(812),
            pid: 4242,
            policy: Some(("sv2/default".to_string(), 0x0123_4567_89ab_cdef)),
            profile_version: Some(33),
            writes: None,
            no_recorder: None,
        }
    }

    #[test]
    fn a_record_is_one_line_a_field() {
        assert_eq!(
            record().text(),
            "sv2-session-record: 1\n\
             session: 0A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D\n\
             host-user: pat\n\
             profile: work\n\
             kind: agent claude\n\
             command: sv2 run claude -- -p 'it'\\''s\\nnew'\n\
             started: 2025-12-24T00:00:00Z\n\
             started-unix: 1766534400\n\
             tty: /dev/ttys003\n\
             tty-session-leader: 812\n\
             pid: 4242\n\
             policy: sv2/default\n\
             policy-fingerprint: 0123456789abcdef\n\
             profile-version: 33\n"
        );
        let none = Record {
            tty: None,
            tty_session_leader: None,
            policy: None,
            profile_version: None,
            ..record()
        };
        let text = none.text();
        for key in [
            "tty",
            "tty-session-leader",
            "policy",
            "policy-fingerprint",
            "profile-version",
        ] {
            assert!(text.contains(&format!("\n{key}: -\n")), "{key}: {text}");
        }
    }

    #[test]
    fn a_record_reads_back_and_nothing_else_does() {
        let r = Record {
            command: "sv2 run claude".to_string(),
            ..record()
        };
        assert_eq!(Record::parse(&r.text()), Some(r.clone()));
        let none = Record {
            tty: None,
            tty_session_leader: None,
            policy: None,
            profile_version: None,
            ..r.clone()
        };
        assert_eq!(Record::parse(&none.text()), Some(none));
        let text = r.text();
        for bad in [
            format!("{text}extra: 1\n"),
            text.replace("pid: 4242\n", ""),
            text.replace("sv2-session-record: 1", "sv2-session-record: 2"),
            text.replace("session: 0A1B", "session: 0a1b"),
            text.replace("profile: work", "profile: Work"),
            text.replace(
                "policy-fingerprint: 0123456789abcdef",
                "policy-fingerprint: -",
            ),
            text.replace("started-unix: 1766534400", "started-unix: soon"),
            text.replace("host-user: pat", "host-user: -pat"),
        ] {
            assert_eq!(Record::parse(&bad), None, "{bad}");
        }
    }

    #[test]
    fn a_record_without_a_recorder_says_so_in_a_line_older_ones_lack() {
        // A session with its recorder: no line, as in a record of before.
        let with = Record {
            command: "sv2 --audit-recorder=on run claude".to_string(),
            ..record()
        };
        assert!(!with.text().contains("\nrecorder:"));
        let off = Record {
            no_recorder: Some(NoRecorder::Off),
            ..with.clone()
        };
        let text = off.text();
        assert_eq!(text, format!("{}recorder: off\n", with.text()));
        assert_eq!(Record::parse(&text), Some(off));
        assert_eq!(Record::parse(&with.text()), Some(with));
        // Only that line, once, last, with that value.
        for bad in [
            text.replace("recorder: off", "recorder: on"),
            text.replace("recorder: off", "recorder: not-admins"),
            text.replace("recorder: off", "recorder: -"),
            text.replace("recorder: off", "recorder:off"),
            text.replace("recorder: off", "recorder: off "),
            format!("{text}recorder: off\n"),
            format!("{text}extra: 1\n"),
            text.replace("recorder: off\n", "recorder: off\nprofile-version: 33\n"),
            text.replace("profile-version: 33\n", ""),
        ] {
            assert_eq!(Record::parse(&bad), None, "{bad}");
        }
    }

    #[test]
    fn a_record_keeps_the_write_dirs_and_why_it_had_no_recorder() {
        let r = Record {
            writes: Some(vec![
                "/Users/sandvault/pat/work/a".to_string(),
                "/Users/sandvault/pat/work/b\nc\\d".to_string(),
            ]),
            no_recorder: Some(NoRecorder::NotAdmin),
            command: "sv2 run claude".to_string(),
            ..record()
        };
        let text = r.text();
        assert!(
            text.ends_with("write: /Users/sandvault/pat/work/a\nwrite: /Users/sandvault/pat/work/b\\nc\\\\d\nrecorder: not-admin\n"),
            "{text}"
        );
        assert_eq!(Record::parse(&text), Some(r.clone()));
        // An older record, without them: none known.
        let old = Record::parse(&record().text()).unwrap();
        assert_eq!((old.writes, old.no_recorder), (None, None));
        for bad in [
            text.replace("write: /Users/sandvault/pat/work/a", "write: relative"),
            text.replace("write: /Users/sandvault/pat/work/a", "write: /a\\q"),
            text.replace("recorder: not-admin\n", "recorder: not-admin\nwrite: /x\n"),
            format!("{text}write: /x\n"),
        ] {
            assert_eq!(Record::parse(&bad), None, "{bad}");
        }
    }

    #[test]
    fn an_administrator_is_one_in_the_admin_group() {
        assert!(admin_in(&[20, 12, 80, 33]));
        assert!(!admin_in(&[20, 12, 61, 79, 81]));
        // The directory's groups of this user have its own.
        let me = crate::accounts::by_uid(crate::accounts::uid()).unwrap();
        let groups = groups_of(&me.name, me.gid).unwrap();
        assert!(groups.contains(&me.gid), "{groups:?}");
        assert_eq!(can_read_log(), admin_in(&groups));
    }

    #[test]
    fn sv2s_own_sessions_are_told_from_the_users() {
        use crate::home::Target;
        use crate::shell::Kind;
        let paths = Vec::new();
        let agent = Kind::Agent {
            name: "claude",
            native: true,
            install_script: "",
            wrapper: "",
            paths: &paths,
        };
        for k in [Kind::Shell, agent] {
            assert!(!own_kind(&k.label()), "{}", k.label());
        }
        for k in [
            Kind::Unpack(Target::Home),
            Kind::Unpack(Target::Workspace),
            Kind::Prune,
            Kind::Clipboard("pbcopy"),
            Kind::Clipboard("pbpaste"),
            Kind::Repo(crate::repo::Service::UploadPack),
        ] {
            assert!(own_kind(&k.label()), "{}", k.label());
        }
        for k in crate::OWN_SESSION_KINDS {
            assert!(own_kind(k), "{k}");
        }
        assert!(own_kind("hand-back"));
        // Only by its first word, whole; anything else is the user's.
        for k in ["", "agent unpack", "unpacked", "shell prune", "browser"] {
            assert!(!own_kind(k), "{k}");
        }
        let r = Record {
            kind: "unpack home".to_string(),
            ..record()
        };
        assert_eq!(r.own(), Some("unpack home"));
        assert_eq!(record().own(), None);
    }

    #[test]
    fn this_process_is_running_and_a_later_record_is_not_its() {
        let mine = Record {
            pid: std::process::id(),
            started: unix_now(),
            ..record()
        };
        assert!(mine.running());
        // The pid, given to a process that started after the session's
        // record was written: another process.
        let older = Record {
            started: unix_now() - 3600 * 24 * 365 * 30,
            ..mine.clone()
        };
        assert!(!older.running());
        assert!(process_start(0x7fff_fff0).is_none());
    }

    #[test]
    fn writes_the_record_for_the_host_user_alone() {
        let home = std::env::temp_dir().join(format!("sv2-audit-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let r = record();
        let path = write(&home, &r).unwrap();
        assert_eq!(
            path,
            home.join(SESSIONS)
                .join("0A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D.session")
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), r.text());
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(&home.join(SESSIONS)), 0o700);
        // Nothing left beside it.
        assert_eq!(std::fs::read_dir(home.join(SESSIONS)).unwrap().count(), 1);
        // The same session twice is refused, not written over.
        assert!(write(&home, &r).is_err());
        // Nor is a link planted in the temporary file's place followed.
        let other = Record {
            session: "1A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D".to_string(),
            ..record()
        };
        let target = home.join("target");
        std::os::unix::fs::symlink(
            &target,
            home.join(SESSIONS)
                .join(".1A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D.session.tmp"),
        )
        .unwrap();
        assert!(write(&home, &other).is_err());
        assert!(!target.exists());
        // Only an ID that could be a session's.
        let bad = Record {
            session: "../x".to_string(),
            ..record()
        };
        assert!(write(&home, &bad).is_err());
        let _ = std::fs::remove_dir_all(&home);
    }

    /// What tab completion offers after --session (TASK-0127).
    #[test]
    fn the_newest_sessions_of_the_user_for_completion() {
        let home = std::env::temp_dir().join(format!("sv2-newest-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let id = |n: u32| format!("{n:08X}-4E5F-4A6B-8C7D-9E0F1A2B3C4D");
        for n in 1..=5 {
            let r = Record {
                session: id(n),
                started: 1_766_534_400 + i64::from(n),
                // The fourth is sv2's own; the fifth another user's.
                kind: if n == 4 { "hand-back" } else { "agent claude" }.to_string(),
                host_user: if n == 5 { "kim" } else { "pat" }.to_string(),
                ..record()
            };
            write(&home, &r).unwrap();
        }
        assert_eq!(newest_sessions(&home, "pat", 10), [id(3), id(2), id(1)]);
        assert_eq!(newest_sessions(&home, "pat", 2), [id(3), id(2)]);
        assert!(newest_sessions(&home.join("none"), "pat", 10).is_empty());
        let _ = std::fs::remove_dir_all(&home);
    }
}

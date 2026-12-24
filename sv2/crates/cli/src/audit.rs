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
        fields
            .iter()
            .map(|(k, v)| format!("{k}: {}\n", one_line(v)))
            .collect()
    }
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

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// `YYYY-MM-DDTHH:MM:SSZ`.
fn utc(seconds: i64) -> String {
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

/// Said once a run: one session's record is no more missing than the next.
static WARNED: AtomicBool = AtomicBool::new(false);

/// A new session of `profile`, for `kind`: its ID, after its record is
/// written. A record that cannot be written is warned about, once, and the
/// session goes on: it only makes `sv2 audit` say less.
pub fn begin(profile: &str, kind: &str) -> String {
    let id = new_session_id();
    let written = (|| {
        let (_, host_user) = crate::repair::current_user()?;
        let home = crate::passwd_home().ok_or_else(|| {
            Error::new(
                "cannot find your home directory",
                Obelus("homesick lantern"),
            )
        })?;
        write(&home, &Record::now(&id, &host_user, profile, kind))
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
}

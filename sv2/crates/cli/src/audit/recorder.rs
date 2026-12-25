//! Each session records its own denials (TASK-0123, decision-0002).
//!
//! On some Macs the Sandbox's denials reach `log stream` but are never
//! kept (one on macOS 27.3.1; a VM on the same version keeps them):
//! `log show` has none of them afterwards, whatever the log configuration
//! of its subsystem. So `sv2 audit`, which read them after
//! the fact, found nothing there. Before `sv2 shell` and `sv2 run` hand
//! over to the sandbox (they exec `sudo` and the helper), sv2 starts a
//! recorder for the session: `log stream` for that session's tag alone,
//! each message saved to the session's file of the store (store.rs), which
//! `sv2 audit` reads. sv2 still execs, so its signals and exit status are
//! the session's as before. `log show` stays a second source where macOS
//! keeps the denials, and an event read twice is saved once (by its mach
//! time).
//!
//! The recorder is `sv2` run again with `ARG`. It forks at once, and the
//! first process exits, so that the recorder is launchd's, never a child
//! that `sudo` would see; it is in a session of its own (no terminal, not
//! in the terminal's process group, so ^C and ^Z there do not reach it),
//! with /dev/null for standard input and error and no other descriptor
//! sv2 had. Before sv2 goes on it says, on a pipe, that `log stream` is
//! following the log: it has seen a denial of its own, a probe (below),
//! come through. sv2 waits for that, `WAIT_READY` at most; when it is not
//! said the session starts all the same, and sv2 says so once.
//!
//! It stops by itself: it waits on sv2's pid, which `sudo` keeps for the
//! whole session, with kqueue; when it exits the recorder reads `DRAIN`
//! more (the log delivers a moment late), stops `log stream`, saves what is
//! left with the time the session ended, and exits. So it outlives its
//! session by `DRAIN` and the moment it takes to stop.
//!
//! The predicate is the sender and the tag, as `sv2 audit` reads the log
//! (show.rs): a predicate on the subsystem alone finds nothing in `log
//! stream`, and one on the process matches nothing.
//!
//! sv2's own short sessions (unpack, prune, the clipboard stand-in, and the
//! others of `OWN_KINDS`) get no recorder: they run while sv2 waits, and a
//! recorder would make each of them slower by the time it takes to start.
//! Their denials are found where macOS keeps them, and by `sv2 audit watch`.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use sv2_common::{
    session_tag, tag_params, valid_profile, valid_session_id, Error, Obelus, LOAD_TEST_SESSION_ID,
    TAG_PREFIX,
};

use super::parse::{clean, denial, log_line, tagged_for, Event, LogLine};
use super::show::{next_line, LOG};
use super::store::{self, Saved, Stop};

/// The first argument of `sv2` that makes it a recorder: `sv2 ARG SESSION
/// PROFILE PID`. Not a command anyone types, and not in the help.
pub const ARG: &str = "__record-session";

/// How long sv2 waits for the recorder to say it follows the log. On the
/// 27.2 VM it takes some 60 ms: `log stream` prints its first line after
/// 25 ms, and the probe denial comes through 35 ms later (TASK-0123).
const WAIT_READY: Duration = Duration::from_secs(5);
/// How long the recorder tries, less than sv2 waits so that it can say why
/// it is late before sv2 stops waiting.
const READY_WITHIN: Duration = Duration::from_secs(4);
/// How often the probe is made again while none has come through.
const PROBE_AGAIN: Duration = Duration::from_secs(1);
/// How long the recorder reads after the session ended. A denial arrived
/// 15 to 30 ms after it was made on the VM; this is for a busy Mac.
pub const DRAIN: Duration = Duration::from_secs(3);
/// What is read is saved at most this long after.
const BATCH: Duration = Duration::from_millis(250);
/// ... or when this many are waiting.
const BATCH_EVENTS: usize = 500;
/// How many lines of `log stream` may wait to be read, each at most
/// `MAX_LOG_LINE`: what bounds what a slow save holds in memory.
const QUEUED_LINES: usize = 256;

/// The file the probe is refused: one every Mac has, readable by all.
pub const PROBE_FILE: &str = "/private/etc/hosts";

/// A profile loaded only to make a probe: its one deny refuses a read of
/// `PROBE_FILE`, with the tag. The tag it is given names the nil session,
/// which `sv2 audit` leaves out.
pub fn probe_profile() -> String {
    format!(
        "(version 1)\n(allow default)\n(deny file-read-data {} (literal \"{PROBE_FILE}\"))\n",
        sv2_common::deny_message("unlisted")
    )
}

/// Make a probe: a read of `PROBE_FILE` under `probe_profile`, tagged for
/// `host_user` and `profile` with the nil session. Its pid, which the
/// denial names.
pub fn probe(host_user: &str, profile: &str) -> Result<u32, Error> {
    let child = Command::new("/usr/bin/sandbox-exec")
        .args(tag_params(host_user, profile, LOAD_TEST_SESSION_ID))
        .arg("-p")
        .arg(probe_profile())
        .args(["/bin/cat", PROBE_FILE])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let mut child = child.map_err(|e| {
        Error::new(
            format!("cannot run sandbox-exec: {e}"),
            Obelus("bashful harpsichord"),
        )
    })?;
    let pid = child.id();
    let status = child.wait().map_err(|e| {
        Error::new(
            format!("cannot run sandbox-exec: {e}"),
            Obelus("sulky tuningfork"),
        )
    })?;
    if status.success() {
        return Err(Error::new(
            "a read the test profile denies was not refused",
            Obelus("lenient turnstile"),
        ));
    }
    Ok(pid)
}

/// The tag of the probes of `profile`, as it is in the log.
pub fn probe_tag(host_user: &str, profile: &str) -> String {
    format!(
        "{TAG_PREFIX}{}/",
        session_tag(host_user, profile, LOAD_TEST_SESSION_ID)
    )
}

/// The predicate of `log stream`: the sender, and one of `tags` in the
/// message. A tag holds none of `"` and `\` (`valid_host_user`,
/// `valid_profile`, `valid_session_id`), which is checked again here.
fn predicate(tags: &[&str]) -> Result<String, Error> {
    let mut any = Vec::new();
    for t in tags {
        if t.is_empty()
            || !t
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._:/-".contains(&b))
        {
            return Err(Error::new(
                format!("cannot follow the log for '{}'", clean(t)),
                Obelus("fussy semaphore"),
            ));
        }
        any.push(format!("eventMessage CONTAINS \"{t}\""));
    }
    Ok(format!("sender == \"Sandbox\" AND ({})", any.join(" OR ")))
}

/// What comes from `log stream`, and from the wait on the session.
enum Msg {
    /// A line, and whether it was no longer than `MAX_LOG_LINE`.
    Line(bool, Vec<u8>),
    /// `log stream` ended, or could not be read.
    End,
    /// The session ended, at this time (seconds since the epoch).
    Ended(i64),
}

/// What `Follow::next` gives.
pub enum Next {
    Event(Event),
    /// A line that is not a message, or one not understood.
    Other,
    /// Nothing came before the time given.
    Timeout,
    /// `log stream` ended: what it said on its standard error.
    End(String),
    /// The session ended at this time.
    Ended(i64),
}

/// Why `Follow::ready` gave up.
pub enum NotReady {
    /// `log stream` ended: nothing will come.
    Stopped(Error),
    /// It runs, and no probe came through in time, or none could be made.
    Late(Error),
}

impl NotReady {
    pub fn error(self) -> Error {
        match self {
            NotReady::Stopped(e) | NotReady::Late(e) => e,
        }
    }
}

/// A running `log stream`, its lines read on a thread of their own.
pub struct Follow {
    child: Child,
    read: mpsc::Receiver<Msg>,
    send: mpsc::SyncSender<Msg>,
    stderr: Option<std::thread::JoinHandle<String>>,
    first: bool,
}

impl Follow {
    /// `log stream` for the Sandbox's messages with one of `tags`; in a
    /// process group of its own with `own_group`, which the recorder kills
    /// when it is told to stop (`on_stop`).
    pub fn start(tags: &[&str], own_group: bool) -> Result<Follow, Error> {
        let failed = |e: String| {
            Error::new(
                format!("cannot follow the system log with {LOG} stream: {e}"),
                Obelus("fidgety periscope"),
            )
        };
        let mut cmd = Command::new(LOG);
        cmd.args(["stream", "--style", "ndjson", "--predicate"])
            .arg(predicate(tags)?)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if own_group {
            cmd.process_group(0);
        }
        let mut child = cmd.spawn().map_err(|e| failed(e.to_string()))?;
        let stderr = child.stderr.take().map(|mut e| {
            std::thread::spawn(move || {
                let mut s = Vec::new();
                let _ = e.by_ref().take(64 * 1024).read_to_end(&mut s);
                String::from_utf8_lossy(&s).into_owned()
            })
        });
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(failed("no output".to_string()));
        };
        let (send, read) = mpsc::sync_channel(QUEUED_LINES);
        let lines = send.clone();
        std::thread::spawn(move || {
            let mut r = std::io::BufReader::new(stdout);
            let mut buf = Vec::new();
            loop {
                let msg = match next_line(&mut r, &mut buf) {
                    Ok(Some(ok)) => Msg::Line(ok, buf.clone()),
                    Ok(None) | Err(_) => Msg::End,
                };
                let end = matches!(msg, Msg::End);
                if lines.send(msg).is_err() || end {
                    return;
                }
            }
        });
        Ok(Follow {
            child,
            read,
            send,
            stderr,
            first: true,
        })
    }

    /// The next line, or what else happened, before `until`.
    pub fn next(&mut self, until: Option<Instant>) -> Next {
        let got = match until {
            Some(t) => match self
                .read
                .recv_timeout(t.saturating_duration_since(Instant::now()))
            {
                Ok(m) => m,
                Err(mpsc::RecvTimeoutError::Timeout) => return Next::Timeout,
                Err(mpsc::RecvTimeoutError::Disconnected) => Msg::End,
            },
            None => self.read.recv().unwrap_or(Msg::End),
        };
        match got {
            Msg::Line(ok, buf) => {
                let first = std::mem::replace(&mut self.first, false);
                match (ok, log_line(&String::from_utf8_lossy(&buf), first)) {
                    (true, LogLine::Event(e)) => Next::Event(e),
                    _ => Next::Other,
                }
            }
            Msg::Ended(t) => Next::Ended(t),
            Msg::End => {
                let _ = self.child.wait();
                let said = self
                    .stderr
                    .take()
                    .and_then(|t| t.join().ok())
                    .unwrap_or_default();
                Next::End(clean(said.trim()))
            }
        }
    }

    /// Wait, `within` at most, for `log stream` to follow the log: for its
    /// first line, then for a probe of `host_user` and `profile` to come
    /// through (one made again each `PROBE_AGAIN`). Each message that comes
    /// meanwhile, but the probes, is given to `other`. The probes' messages
    /// seen, and the pids of the probes made.
    pub fn ready(
        &mut self,
        host_user: &str,
        profile: &str,
        within: Duration,
        other: &mut dyn FnMut(Event),
    ) -> Result<(Vec<Event>, Vec<u32>), NotReady> {
        let deadline = Instant::now() + within;
        let late = |what: &str| {
            NotReady::Late(Error::new(
                format!(
                    "{LOG} stream did not {what} within {} seconds",
                    within.as_secs()
                ),
                Obelus("tardy lamplighter"),
            ))
        };
        let mut pids: Vec<u32> = Vec::new();
        let mut probes = Vec::new();
        let mut next_probe: Option<Instant> = None;
        loop {
            if next_probe.is_some_and(|at| at <= Instant::now()) {
                pids.push(probe(host_user, profile).map_err(NotReady::Late)?);
                next_probe = Some(Instant::now() + PROBE_AGAIN);
            }
            let until = next_probe.map_or(deadline, |p| p.min(deadline));
            match self.next(Some(until)) {
                Next::Event(e)
                    if tagged_for(&e.message, host_user, profile, LOAD_TEST_SESSION_ID) =>
                {
                    let mine = denial(&e.message).is_some_and(|d| pids.contains(&d.pid));
                    probes.push(e);
                    if mine {
                        return Ok((probes, pids));
                    }
                }
                Next::Event(e) => other(e),
                // The first line, whatever it is, says log stream runs.
                Next::Other if next_probe.is_none() => next_probe = Some(Instant::now()),
                Next::Other | Next::Ended(_) => {}
                Next::Timeout if Instant::now() < deadline => {}
                Next::Timeout if next_probe.is_none() => return Err(late("start")),
                Next::Timeout => return Err(late("show a test denial")),
                Next::End(said) => {
                    return Err(NotReady::Stopped(Error::new(
                        format!(
                            "{LOG} stream stopped{}",
                            if said.is_empty() {
                                String::new()
                            } else {
                                format!(": {said}")
                            }
                        ),
                        Obelus("fainting periscope"),
                    )))
                }
            }
        }
    }

    /// Stop `log stream`, and wait for it.
    pub fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    /// Its pid.
    fn pid(&self) -> libc::pid_t {
        libc::pid_t::try_from(self.child.id()).unwrap_or(0)
    }
}

impl Drop for Follow {
    fn drop(&mut self) {
        self.stop();
    }
}

// ---------------------------------------------------------------------------
// In sv2, before it execs
// ---------------------------------------------------------------------------

/// Start the recorder of `session` of `profile`, and wait until it follows
/// the log (`WAIT_READY` at most). Whatever happens, the session starts:
/// what went wrong is said once, as a warning.
pub fn start(profile: &str, session: &str) {
    if let Err(e) = started(profile, session) {
        crate::warn(&e.context(|m| {
            format!("{m}; the session starts, and sv2 audit will know of its denials only what macOS keeps")
        }));
    }
}

fn started(profile: &str, session: &str) -> Result<(), Error> {
    let cannot =
        |e: String, o: Obelus| Error::new(format!("cannot record this session's denials: {e}"), o);
    let exe = std::env::current_exe().map_err(|e| {
        cannot(
            format!("cannot find sv2 itself: {e}"),
            Obelus("absent scrivener"),
        )
    })?;
    let (reader, writer) = std::io::pipe().map_err(|e| {
        cannot(
            format!("cannot make a pipe: {e}"),
            Obelus("kinked hosepipe"),
        )
    })?;
    let mut cmd = Command::new(exe);
    cmd.arg(ARG)
        .arg(session)
        .arg(profile)
        .arg(std::process::id().to_string())
        .env_clear()
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::from(writer))
        .stderr(Stdio::null());
    let spawned = cmd.spawn();
    // The Command holds the pipe's other end: without it, the pipe ends
    // when the recorder's does.
    drop(cmd);
    let mut first = spawned.map_err(|e| {
        cannot(
            format!("cannot start the recorder: {e}"),
            Obelus("stalled phonograph"),
        )
    })?;
    // It forks and exits at once: reaped here, before sv2 execs.
    let _ = first.wait();
    let said = read_line(&OwnedFd::from(reader), WAIT_READY);
    match said.as_deref() {
        Some("ready") => Ok(()),
        Some(line) => match line.split_once(' ') {
            Some(("late", why)) => Err(Error::new(
                format!(
                    "this session's denials are recorded, but its first ones may be missed: {why}"
                ),
                Obelus("drowsy archivist"),
            )),
            Some(("fail", why)) => Err(cannot(why.to_string(), Obelus("mute stenographer"))),
            _ => Err(cannot(
                format!("the recorder said: {}", clean(line)),
                Obelus("garbled telegraph"),
            )),
        },
        None => Err(cannot(
            format!(
                "the recorder said nothing within {} seconds",
                WAIT_READY.as_secs()
            ),
            Obelus("napping sentinel"),
        )),
    }
}

/// The first line on `fd`, without its line break, read within `within`:
/// None when none comes (the other end closed, or the time is up).
fn read_line(fd: &OwnedFd, within: Duration) -> Option<String> {
    let deadline = Instant::now() + within;
    let mut got = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let ms = libc::c_int::try_from(left.as_millis()).unwrap_or(libc::c_int::MAX);
        let mut p = libc::pollfd {
            fd: fd.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: p is one valid pollfd, and 1 says so.
        let n = unsafe { libc::poll(&mut p, 1, ms) };
        if n < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return None;
        }
        if n == 0 {
            return None;
        }
        let mut buf = [0u8; 512];
        // SAFETY: buf is valid for buf.len() bytes, and fd is open.
        let r = unsafe { libc::read(fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
        let Ok(r) = usize::try_from(r) else {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return None;
        };
        if r == 0 {
            return None;
        }
        got.extend_from_slice(&buf[..r]);
        if let Some(end) = got.iter().position(|b| *b == b'\n') {
            return Some(String::from_utf8_lossy(&got[..end]).into_owned());
        }
        if got.len() > 4096 {
            return Some(String::from_utf8_lossy(&got).into_owned());
        }
    }
}

// ---------------------------------------------------------------------------
// The recorder
// ---------------------------------------------------------------------------

/// What the recorder was asked: `SESSION PROFILE PID`.
struct Asked {
    session: String,
    profile: String,
    pid: libc::pid_t,
}

fn asked(args: &[OsString]) -> Option<Asked> {
    let [session, profile, pid] = args else {
        return None;
    };
    let (session, profile, pid) = (session.to_str()?, profile.to_str()?, pid.to_str()?);
    let pid: libc::pid_t = pid.parse().ok()?;
    (valid_session_id(session) && valid_profile(profile) && pid > 1).then(|| Asked {
        session: session.to_string(),
        profile: profile.to_string(),
        pid,
    })
}

/// Say `line` to sv2, on standard output: the pipe sv2 reads, until the
/// recorder is ready.
fn tell(line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{}", clean(line));
    let _ = out.flush();
}

/// `sv2 ARG SESSION PROFILE PID`, with what follows `ARG`.
pub fn main(args: &[OsString]) -> ExitCode {
    let Some(a) = asked(args) else {
        tell("fail the recorder was not given a session, a profile and a pid");
        return ExitCode::from(2);
    };
    // Started by the sv2 of the session, which waits for it: so its pid
    // is that sv2's, and not one given since to another process.
    // SAFETY: getppid cannot fail.
    if unsafe { libc::getppid() } != a.pid {
        tell("fail the recorder was not started by the session's sv2");
        return ExitCode::from(2);
    }
    // SAFETY: no thread has been started in this process, so the child
    // may do anything the parent could.
    match unsafe { libc::fork() } {
        -1 => {
            tell(&format!(
                "fail cannot fork: {}",
                std::io::Error::last_os_error()
            ));
            ExitCode::FAILURE
        }
        // The child is the recorder; this process exits, and sv2 reaps it.
        0 => record(&a),
        _ => ExitCode::SUCCESS,
    }
}

/// Close every descriptor but standard input, output and error: what sv2
/// had open, from whoever started it, is not the recorder's.
fn close_inherited() {
    let fds: Vec<libc::c_int> = match std::fs::read_dir("/dev/fd") {
        Ok(d) => d
            .flatten()
            .filter_map(|e| e.file_name().to_str()?.parse().ok())
            .filter(|fd| *fd > 2)
            .collect(),
        Err(_) => (3..256).collect(),
    };
    for fd in fds {
        // SAFETY: no other thread runs, and nothing here holds a
        // descriptor above 2 (the directory read above is closed).
        unsafe { libc::close(fd) };
    }
}

/// Wait on `pid` with kqueue: the queue, with its exit registered. An
/// error when there is no such process.
fn watch_exit(pid: libc::pid_t) -> std::io::Result<OwnedFd> {
    // SAFETY: kqueue takes nothing.
    let kq = unsafe { libc::kqueue() };
    if kq < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: kq is a new descriptor, owned by nothing else.
    let kq = unsafe { OwnedFd::from_raw_fd(kq) };
    // SAFETY: kevent is plain integers and a pointer that may be null, for
    // which all zeroes is a valid value.
    let mut ev: libc::kevent = unsafe { std::mem::zeroed() };
    ev.ident = usize::try_from(pid).map_err(|_| std::io::Error::other("not a pid"))?;
    ev.filter = libc::EVFILT_PROC;
    ev.flags = libc::EV_ADD | libc::EV_ONESHOT;
    ev.fflags = libc::NOTE_EXIT;
    // SAFETY: ev is one valid change, and no event is asked for.
    let r = unsafe {
        libc::kevent(
            kq.as_raw_fd(),
            &ev,
            1,
            std::ptr::null_mut(),
            0,
            std::ptr::null(),
        )
    };
    if r < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(kq)
}

/// Block until the exit registered on `kq` happens.
fn wait_exit(kq: &OwnedFd) {
    loop {
        // SAFETY: as in watch_exit.
        let mut ev: libc::kevent = unsafe { std::mem::zeroed() };
        // SAFETY: ev is room for one event, and no change is given.
        let r = unsafe {
            libc::kevent(
                kq.as_raw_fd(),
                std::ptr::null(),
                0,
                &mut ev,
                1,
                std::ptr::null(),
            )
        };
        if r > 0
            || (r < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted)
        {
            return;
        }
    }
}

/// Point standard output at /dev/null: sv2 no longer reads it.
fn quiet_stdout() {
    if let Ok(null) = std::fs::OpenOptions::new().write(true).open("/dev/null") {
        // SAFETY: both are open descriptors; dup2 replaces 1 atomically.
        unsafe { libc::dup2(null.as_raw_fd(), 1) };
    }
}

/// The signal that told the recorder to stop, or 0.
static STOP_SIGNAL: AtomicI32 = AtomicI32::new(0);
/// The process group of the recorder's `log stream`, once it runs.
static LOG_GROUP: AtomicI32 = AtomicI32::new(0);

/// SIGTERM, SIGHUP or SIGINT: stop `log stream`, whose group it is, so
/// that it does not outlive the recorder; the recorder then sees it end,
/// says why in the session's file, and exits.
extern "C" fn on_stop(signal: libc::c_int) {
    STOP_SIGNAL.store(signal, Ordering::SeqCst);
    let group = LOG_GROUP.load(Ordering::SeqCst);
    if group > 1 {
        // SAFETY: kill is async-signal-safe, and the group is log stream's.
        unsafe { libc::kill(-group, libc::SIGTERM) };
    }
}

fn catch_stop() {
    let handler: extern "C" fn(libc::c_int) = on_stop;
    for signal in [libc::SIGTERM, libc::SIGHUP, libc::SIGINT] {
        // SAFETY: the handler stores to atomics and calls kill, both safe
        // in a signal handler.
        unsafe { libc::signal(signal, handler as libc::sighandler_t) };
    }
}

/// The recorder itself, in the child.
fn record(a: &Asked) -> ExitCode {
    // In a session of its own: no terminal, and not in its process group.
    // SAFETY: setsid takes nothing; the child of a fork is no process
    // group's leader, so it succeeds.
    unsafe { libc::setsid() };
    // SAFETY: umask cannot fail.
    unsafe { libc::umask(0o077) };
    close_inherited();
    catch_stop();
    let failed = |why: String| {
        tell(&format!("fail {why}"));
        ExitCode::FAILURE
    };
    // The session's first process, which sv2 is now and sudo will be: it
    // waits for this recorder, so it is there.
    let kq = match watch_exit(a.pid) {
        Ok(kq) => kq,
        Err(e) => return failed(format!("cannot wait on sv2's pid {}: {e}", a.pid)),
    };
    let (host_user, home) = match (crate::repair::current_user(), crate::passwd_home()) {
        (Ok((_, u)), Some(h)) => (u, h),
        (Err(e), _) => return failed(e.message().to_string()),
        (_, None) => return failed("cannot find your home directory".to_string()),
    };
    let dir = match store::dir(&home) {
        Ok(d) => d,
        Err(e) => return failed(e.message().to_string()),
    };
    let tag = format!(
        "{TAG_PREFIX}{}/",
        session_tag(&host_user, &a.profile, &a.session)
    );
    let probes = probe_tag(&host_user, &a.profile);
    let mut follow = match Follow::start(&[&tag, &probes], true) {
        Ok(f) => f,
        Err(e) => return failed(e.message().to_string()),
    };
    LOG_GROUP.store(follow.pid(), Ordering::SeqCst);
    // Told to stop before log stream ran: stop it now.
    if STOP_SIGNAL.load(Ordering::SeqCst) != 0 {
        follow.stop();
    }
    let mine = |e: &Event| tagged_for(&e.message, &host_user, &a.profile, &a.session);
    let mut pending: Vec<Event> = Vec::new();
    let mut keep = |e: Event| {
        if mine(&e) {
            pending.push(e);
        }
    };
    match follow.ready(&host_user, &a.profile, READY_WITHIN, &mut keep) {
        Ok(_) => tell("ready"),
        Err(NotReady::Stopped(e)) => return failed(e.message().to_string()),
        // Late, or no probe could be made: it records all the same.
        Err(NotReady::Late(e)) => tell(&format!("late {}", e.message())),
    }
    quiet_stdout();
    let send = follow.send.clone();
    std::thread::spawn(move || {
        wait_exit(&kq);
        let _ = send.send(Msg::Ended(super::unix_now()));
    });
    // What is older than is kept goes, now and then, though no one runs
    // sv2 audit; after the session started, so that it waits for none of it.
    store::prune_now_and_then(&home, super::unix_now());
    let mut saved = store::load(&dir, &a.session).unwrap_or_default();
    let mut ended: Option<(i64, Instant)> = None;
    let mut since = Instant::now();
    // Why it stopped before the session's end, when it did.
    let mut stop: Option<Stop> = None;
    loop {
        let until = match (ended, pending.is_empty()) {
            (Some((_, at)), true) => Some(at + DRAIN),
            (Some((_, at)), false) => Some((at + DRAIN).min(since + BATCH)),
            (None, true) => None,
            (None, false) => Some(since + BATCH),
        };
        let mut done = false;
        match follow.next(until) {
            Next::Event(e) if mine(&e) => {
                if pending.is_empty() {
                    since = Instant::now();
                }
                pending.push(e);
            }
            Next::Event(_) | Next::Other | Next::Timeout => {}
            Next::Ended(t) => {
                if ended.is_none() {
                    ended = Some((t, Instant::now()));
                }
            }
            Next::End(_) => {
                done = true;
                if STOP_SIGNAL.load(Ordering::SeqCst) != 0 {
                    stop = Some(Stop::Signal);
                } else if ended.is_none() {
                    stop = Some(Stop::Lost);
                }
            }
        }
        let due = since.elapsed() >= BATCH || pending.len() >= BATCH_EVENTS;
        if !pending.is_empty() && due && !save(&dir, &a.session, &mut saved, &mut pending, None) {
            stop = Some(Stop::Unsaved);
            done = true;
        }
        if done || ended.is_some_and(|(_, at)| at.elapsed() >= DRAIN) {
            break;
        }
    }
    follow.stop();
    if stop != Some(Stop::Unsaved) {
        // What was read before it stopped.
        while let Ok(m) = follow.read.try_recv() {
            if let Msg::Line(true, buf) = m {
                if let LogLine::Event(e) = log_line(&String::from_utf8_lossy(&buf), false) {
                    if mine(&e) {
                        pending.push(e);
                    }
                }
            }
        }
        if !save(
            &dir,
            &a.session,
            &mut saved,
            &mut pending,
            ended.map(|(t, _)| t),
        ) {
            stop = Some(Stop::Unsaved);
        }
    }
    // A session must not look recorded whole when it was not: said in its
    // file when the file can still be written.
    if let Some(why) = stop {
        let _ = store::mark_stopped(&dir, &a.session, &mut saved, super::unix_now(), why);
    }
    ExitCode::SUCCESS
}

/// Append `pending` to the session's file, and `ended` when given; whether
/// it could. Nothing is said of a failure here (no one would read it): the
/// caller stops, and marks the file when it can. What is saved is not
/// kept in memory but a hash of its identity, so that a long session costs
/// little.
fn save(
    dir: &Path,
    session: &str,
    saved: &mut Saved,
    pending: &mut Vec<Event>,
    ended: Option<i64>,
) -> bool {
    if saved.full {
        pending.clear();
    }
    if pending.is_empty() && ended.is_none() {
        return true;
    }
    let ok = store::append(dir, session, saved, pending, None, ended).is_ok();
    pending.clear();
    saved.events.clear();
    ok
}

// ---------------------------------------------------------------------------
// The recorders running, and stopping them
// ---------------------------------------------------------------------------

/// The recorders in `ps` output (`PID COMMAND` a line): by the last words
/// of each command, `ARG SESSION PROFILE PID`, checked as a recorder
/// checks them. Each one's pid, session and profile.
fn recorders_in(ps: &str) -> Vec<(i32, String, String)> {
    ps.lines()
        .filter_map(|l| {
            let mut words = l.split_whitespace();
            let pid: i32 = words.next()?.parse().ok()?;
            let rest: Vec<&str> = words.collect();
            let [.., arg, session, profile, sv2] = rest.as_slice() else {
                return None;
            };
            let args: Vec<OsString> = [session, profile, sv2].iter().map(OsString::from).collect();
            let a = asked(&args)?;
            (*arg == ARG && pid > 1).then_some((pid, a.session, a.profile))
        })
        .collect()
}

/// This user's recorders running now: pid, session and profile.
fn running_all() -> Vec<(i32, String, String)> {
    let out = Command::new("/bin/ps")
        .args(["-ww", "-x", "-U"])
        .arg(crate::accounts::uid().to_string())
        .args(["-o", "pid=", "-o", "command="])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    match out {
        Ok(o) if o.status.success() => recorders_in(&String::from_utf8_lossy(&o.stdout)),
        _ => Vec::new(),
    }
}

/// This user's recorders running now: pid and session.
pub fn running() -> Vec<(i32, String)> {
    running_all()
        .into_iter()
        .map(|(pid, s, _)| (pid, s))
        .collect()
}

/// Stop this user's recorders of the profiles `which` takes, and wait (a
/// few seconds at most) until they have: each stops its `log stream` and
/// says in its file that it was stopped. How many there were.
pub fn stop_recorders(which: &dyn Fn(&str) -> bool) -> usize {
    let pids: Vec<i32> = running_all()
        .into_iter()
        .filter(|(_, _, p)| which(p))
        .map(|(pid, _, _)| pid)
        .collect();
    for pid in &pids {
        // SAFETY: kill takes plain integers; the process is this user's.
        unsafe { libc::kill(*pid, libc::SIGTERM) };
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    // SAFETY: kill with signal 0 only asks whether the process is there.
    let alive = |pid: &i32| unsafe { libc::kill(*pid, 0) } == 0;
    while pids.iter().any(alive) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    pids.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_predicate_is_the_sender_and_one_of_the_tags() {
        assert_eq!(
            predicate(&["sv2:pat-work-0A1B/", "sv2:pat-work-0000/"]).unwrap(),
            "sender == \"Sandbox\" AND (eventMessage CONTAINS \"sv2:pat-work-0A1B/\" OR eventMessage CONTAINS \"sv2:pat-work-0000/\")"
        );
        for bad in ["", "a\"b", "a\\b", "a b", "a)"] {
            assert!(predicate(&["sv2:x/", bad]).is_err(), "{bad}");
        }
    }

    #[test]
    fn it_is_asked_for_a_session_a_profile_and_a_pid() {
        let os = |v: &[&str]| v.iter().map(OsString::from).collect::<Vec<_>>();
        let sid = "0A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D";
        let a = asked(&os(&[sid, "work", "4242"])).unwrap();
        assert_eq!(
            (a.session.as_str(), a.profile.as_str(), a.pid),
            (sid, "work", 4242)
        );
        for bad in [
            &[sid, "work"][..],
            &[sid, "work", "4242", "x"],
            &["0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d", "work", "4242"],
            &[sid, "Work", "4242"],
            &[sid, "work", "1"],
            &[sid, "work", "-5"],
            &[sid, "work", "x"],
        ] {
            assert!(asked(&os(bad)).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn recorders_are_found_by_the_end_of_their_command() {
        let sid = "0A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D";
        let ps = format!(
            "  812 /opt/homebrew/bin/sv2 __record-session {sid} work 4242\n\
             913 /Users/pat/my tools/sv2 __record-session {sid} home 77\n\
             1000 /usr/bin/log stream --style ndjson\n\
             1001 /bin/sh -c echo __record-session {sid} work\n\
             1002 sv2 __record-session {} work 4242\n\
             1003 sv2 __record-session {sid} Work 4242\n\
             1004 sv2 __record-sessions {sid} work 4242\n\
             x sv2 __record-session {sid} work 4242\n",
            sid.to_lowercase()
        );
        assert_eq!(
            recorders_in(&ps),
            vec![
                (812, sid.to_string(), "work".to_string()),
                (913, sid.to_string(), "home".to_string()),
            ]
        );
    }

    #[test]
    fn a_line_is_read_within_its_time() {
        let (r, mut w) = std::io::pipe().unwrap();
        let r = OwnedFd::from(r);
        w.write_all(b"ready\nmore").unwrap();
        assert_eq!(
            read_line(&r, Duration::from_secs(1)).as_deref(),
            Some("ready")
        );
        // Nothing more within the time: None, not a wait.
        let (r2, w2) = std::io::pipe().unwrap();
        let t = Instant::now();
        assert_eq!(
            read_line(&OwnedFd::from(r2), Duration::from_millis(100)),
            None
        );
        assert!(t.elapsed() < Duration::from_secs(1));
        // The other end closed: None.
        drop(w2);
        let (r3, w3) = std::io::pipe().unwrap();
        drop(w3);
        assert_eq!(read_line(&OwnedFd::from(r3), Duration::from_secs(1)), None);
    }

    #[test]
    fn an_exit_is_seen_and_a_missing_pid_refused() {
        let mut child = Command::new("/bin/sleep").arg("0.2").spawn().unwrap();
        let pid = libc::pid_t::try_from(child.id()).unwrap();
        let kq = watch_exit(pid).unwrap();
        let t = Instant::now();
        // The zombie still counts as there until reaped, so reap on a
        // thread: NOTE_EXIT comes at its exit, before.
        let h = std::thread::spawn(move || child.wait());
        wait_exit(&kq);
        assert!(t.elapsed() < Duration::from_secs(5));
        let _ = h.join();
        assert!(watch_exit(0x7fff_fff0).is_err());
    }
}

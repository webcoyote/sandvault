//! Thin wrappers over the system calls and system tools the helper uses.
//!
//! Every tool is named by absolute path and run with an empty environment
//! from `/`: the caller controls the helper's environment and working
//! directory.

use std::ffi::{CStr, CString, OsStr};
use std::fs::{File, OpenOptions};
use std::io::{self, IsTerminal, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread::sleep;

use std::time::{Duration, Instant};
use sv2_common::said::{self, Block, Value};

use sv2_common::{Error, Obelus};

pub type Res<T> = Result<T, Error>;

pub fn getuid() -> u32 {
    // SAFETY: getuid has no failure mode and touches no memory.
    unsafe { libc::getuid() }
}

/// The caller chooses the helper's signal dispositions. With SIGCHLD ignored
/// no child could be waited for, so every tool run would report failure.
pub fn reset_signals() {
    // SAFETY: restoring a default disposition.
    unsafe { libc::signal(libc::SIGCHLD, libc::SIG_DFL) };
}

/// The signals a terminal sends to suspend a program (^Z, and background
/// reads and writes).
const TERMINAL_STOPS: [libc::c_int; 3] = [libc::SIGTSTP, libc::SIGTTIN, libc::SIGTTOU];

/// The helper is not to be suspended from the keyboard: stopped while it
/// holds the registry lock, it would keep every other user's `sv2` waiting.
/// (SIGSTOP cannot be ignored, but only root can send it to the helper.)
pub fn ignore_terminal_stops() {
    for sig in TERMINAL_STOPS {
        // SAFETY: setting a disposition.
        unsafe { libc::signal(sig, libc::SIG_IGN) };
    }
}

/// An ignored signal stays ignored across `exec`. A session must be able to
/// suspend its own programs, so this is undone just before it starts.
pub fn restore_terminal_stops() {
    for sig in TERMINAL_STOPS {
        // SAFETY: restoring a default disposition.
        unsafe { libc::signal(sig, libc::SIG_DFL) };
    }
}

// ---------------------------------------------------------------------------
// Output
// ---------------------------------------------------------------------------

/// What a verb says, in order: lines of data (`profile-list`) and blocks
/// for `sv2` to draw (`sv2_common::said`).
enum Said {
    Line(String),
    Block(Block),
}

static SAID: Mutex<Vec<Said>> = Mutex::new(Vec::new());

/// Queue a line of data for standard output. Nothing is written while a
/// verb runs: the caller chooses what standard output is, and a pipe that
/// is already full would block the helper for as long as the caller liked,
/// with the registry lock held. `flush_said` writes the lines once the lock
/// is gone.
pub fn say(line: String) {
    SAID.lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(Said::Line(line));
}

/// Queue a block of what the verb did, for `sv2` to draw; as `say`.
pub fn tell(block: Block) {
    SAID.lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(Said::Block(block));
}

/// A field of the block told last; nothing when none was.
pub fn tell_field(key: &str, value: impl Into<Value>) {
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(Said::Block(b)) = said.iter_mut().rev().find(|s| matches!(s, Said::Block(_))) {
        b.push(key, value);
    }
}

/// A line more under the field `key` of the block told last, or that
/// field when the last has another key.
pub fn tell_more(key: &str, value: impl Into<Value>) {
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(Said::Block(b)) = said.iter_mut().rev().find(|s| matches!(s, Said::Block(_))) {
        b.more(key, value);
    }
}

/// Write what `say` and `tell` queued. Call with no lock held. A reader
/// that has gone away is not an error.
pub fn flush_said() {
    let said = std::mem::take(&mut *SAID.lock().unwrap_or_else(|e| e.into_inner()));
    let mut out = io::stdout().lock();
    for s in said {
        let text = match s {
            Said::Line(line) => format!("{line}\n"),
            Said::Block(b) => said::encode(std::slice::from_ref(&b)),
        };
        if out.write_all(text.as_bytes()).is_err() {
            return;
        }
    }
    let _ = out.flush();
}

/// Whether a line of progress is on the terminal now.
static PROGRESS_DRAWN: AtomicBool = AtomicBool::new(false);

/// Back to the start of the line, and the line cleared.
const ERASE: &str = "\r\x1b[2K";

/// Name the step under way on standard error, when it is a terminal, so
/// that a slow one does not look hung. One line, replaced by the next and
/// taken off (`progress_done`) before anything else is written there. No
/// color: sudo passes neither `--color` nor `NO_COLOR` on. In a pipe or a
/// file nothing is written: there the line would only be noise.
pub fn progress(step: &str) {
    let stderr = io::stderr();
    let Some(line) = progress_line(stderr.is_terminal(), columns(stderr.as_raw_fd()), step) else {
        return;
    };
    let mut err = stderr.lock();
    if write!(err, "{line}").and_then(|()| err.flush()).is_ok() {
        PROGRESS_DRAWN.store(true, Ordering::Relaxed);
    }
}

/// Take the line of progress off the terminal, if one is on it.
pub fn progress_done() {
    if PROGRESS_DRAWN.swap(false, Ordering::Relaxed) {
        let mut err = io::stderr().lock();
        let _ = write!(err, "{ERASE}").and_then(|()| err.flush());
    }
}

/// What `progress` writes: nothing when standard error is not a terminal,
/// and on one, `step` cut to the width of the terminal, so that it never
/// wraps onto a line `ERASE` would not clear.
fn progress_line(terminal: bool, columns: Option<usize>, step: &str) -> Option<String> {
    if !terminal {
        return None;
    }
    let width = columns.unwrap_or(80).saturating_sub(1);
    Some(format!(
        "{ERASE}{}",
        step.chars().take(width).collect::<String>()
    ))
}

/// The width of the terminal on `fd`.
fn columns(fd: RawFd) -> Option<usize> {
    // SAFETY: winsize is plain integers, for which all zeroes is valid.
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    // SAFETY: TIOCGWINSZ writes a winsize into the one given.
    let ok = unsafe { libc::ioctl(fd, libc::TIOCGWINSZ, &mut ws) } == 0;
    (ok && ws.ws_col > 0).then_some(usize::from(ws.ws_col))
}

pub fn set_umask() {
    // SAFETY: umask only sets the process file mode creation mask.
    unsafe { libc::umask(0o022) };
}

fn cstring(s: &str) -> Res<CString> {
    CString::new(s).map_err(|_| {
        sv2_common::Error::new("string contains a NUL byte", Obelus("doleful meerkat"))
    })
}

fn os_err(what: &str, obelus: Obelus) -> Error {
    sv2_common::Error::new(format!("{what}: {}", io::Error::last_os_error()), obelus)
}

pub struct Passwd {
    pub name: String,
    pub uid: u32,
    pub gid: u32,
}

/// # Safety
/// `p` must be null or a pointer returned by getpwuid/getpwnam that has not
/// been invalidated by a later call.
unsafe fn copy_passwd(p: *const libc::passwd) -> Option<Passwd> {
    if p.is_null() {
        return None;
    }
    // SAFETY: as this function's contract: `p` points to a live entry, whose
    // name is a NUL-terminated string.
    let p = unsafe { &*p };
    // SAFETY: as above.
    let name = unsafe { CStr::from_ptr(p.pw_name) }
        .to_str()
        .ok()?
        .to_owned();
    Some(Passwd {
        name,
        uid: p.pw_uid,
        gid: p.pw_gid,
    })
}

pub fn passwd_by_uid(uid: u32) -> Option<Passwd> {
    // SAFETY: getpwuid has no preconditions.
    let p = unsafe { libc::getpwuid(uid) };
    // SAFETY: the helper is single-threaded and the result is copied out
    // before any other passwd call.
    unsafe { copy_passwd(p) }
}

pub fn passwd_by_name(name: &str) -> Option<Passwd> {
    let c = CString::new(name).ok()?;
    // SAFETY: `c` is NUL-terminated and outlives the call.
    let p = unsafe { libc::getpwnam(c.as_ptr()) };
    // SAFETY: as passwd_by_uid.
    unsafe { copy_passwd(p) }
}

/// True when `id` is some account's UID or some group's GID.
pub fn id_in_use(id: u32) -> bool {
    // SAFETY: only the null-ness of the result is examined.
    let account = unsafe { libc::getpwuid(id) };
    // SAFETY: as above.
    !account.is_null() || !unsafe { libc::getgrgid(id) }.is_null()
}

/// Run a system tool and capture its output.
pub fn run<I, S>(program: &str, args: I) -> Res<Output>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    Command::new(program)
        .args(args)
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| {
            sv2_common::Error::new(
                format!("cannot run {program}: {e}"),
                Obelus("bashful crankshaft"),
            )
        })
}

/// Run a system tool that may not come back, for at most `limit`. `None`
/// when it had not finished by then: it has been killed and reaped. After
/// `notice_after`, `notice` is called once, to say what is being waited for.
///
/// For tools that print little: the output is read after the tool exits,
/// so one that fills a pipe waits until `limit` and is killed.
pub fn run_timed<I, S>(
    program: &str,
    args: I,
    limit: Duration,
    notice_after: Duration,
    notice: &dyn Fn(),
) -> Res<Option<Output>>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut cmd = Command::new(program);
    cmd.args(args);
    run_command_timed(cmd, program, true, limit, notice_after, notice)
}

/// `run_timed`, as the account `uid`:`gid` and with no supplementary
/// groups, and with nothing to say while it waits.
pub fn run_timed_as<I, S>(
    program: &str,
    args: I,
    uid: u32,
    gid: u32,
    limit: Duration,
) -> Res<Option<Output>>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let cmd = command_as(program, args, uid, gid)?;
    run_command_timed(cmd, program, true, limit, limit, &|| {})
}

/// `run_timed_as`, with the tool's output thrown away: for tools that may
/// print without limit, such as one error line for each file of a tree.
/// The exit status, or `None` when the tool was killed at `limit`.
pub fn run_timed_quiet_as<I, S>(
    program: &str,
    args: I,
    uid: u32,
    gid: u32,
    limit: Duration,
) -> Res<Option<std::process::ExitStatus>>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let cmd = command_as(program, args, uid, gid)?;
    run_command_timed(cmd, program, false, limit, limit, &|| {})
        .map(|out| out.map(|out| out.status))
}

/// `program` with `args`, to run as the account `uid`:`gid`, never root.
fn command_as<I, S>(program: &str, args: I, uid: u32, gid: u32) -> Res<Command>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    use std::os::unix::process::CommandExt;
    if uid == 0 || gid == 0 {
        return Err(sv2_common::Error::new(
            format!("{program} must not run as root here"),
            Obelus("lofty rutabaga"),
        ));
    }
    let mut cmd = Command::new(program);
    // With a UID set and no groups given, std clears the supplementary
    // groups before it sets the GID and UID.
    cmd.args(args).uid(uid).gid(gid);
    Ok(cmd)
}

/// Run `cmd`, its output captured or thrown away, for at most `limit`.
fn run_command_timed(
    mut cmd: Command,
    program: &str,
    capture: bool,
    limit: Duration,
    notice_after: Duration,
    notice: &dyn Fn(),
) -> Res<Option<Output>> {
    let out = || {
        if capture {
            Stdio::piped()
        } else {
            Stdio::null()
        }
    };
    let mut child = cmd
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(out())
        .stderr(out())
        .spawn()
        .map_err(|e| {
            sv2_common::Error::new(
                format!("cannot run {program}: {e}"),
                Obelus("befuddled camshaft"),
            )
        })?;
    let start = Instant::now();
    let mut noticed = false;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {}
            Err(e) => {
                return Err(sv2_common::Error::new(
                    format!("cannot wait for {program}: {e}"),
                    Obelus("startled buttonhook"),
                ))
            }
        }
        let waited = start.elapsed();
        if waited >= limit {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(None);
        }
        if !noticed && waited >= notice_after {
            noticed = true;
            notice();
        }
        sleep(Duration::from_millis(20));
    }
    child.wait_with_output().map(Some).map_err(|e| {
        sv2_common::Error::new(
            format!("cannot read the output of {program}: {e}"),
            Obelus("fastidious alpaca"),
        )
    })
}

/// Run a system tool; a non-zero exit is an error carrying its stderr.
pub fn run_ok<I, S>(program: &str, args: I) -> Res<()>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let args: Vec<std::ffi::OsString> = args.into_iter().map(|a| a.as_ref().to_owned()).collect();
    let out = run(program, &args)?;
    if out.status.success() {
        return Ok(());
    }
    Err(sv2_common::Error::new(
        format!(
            "{program} {} failed ({}): {}",
            args.iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(" "),
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        ),
        Obelus("frazzled hornpipe"),
    ))
}

// ---------------------------------------------------------------------------
// Directories, by handle
// ---------------------------------------------------------------------------

pub struct Stat {
    pub uid: u32,
    pub mode: u32,
    pub is_dir: bool,
    /// The file flags (`chflags`).
    pub flags: u32,
}

pub fn fstat(fd: &OwnedFd) -> Res<Stat> {
    // SAFETY: an all-zero stat is a valid value of the type.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: `st` is a valid out-pointer; fstat fills it on success.
    if unsafe { libc::fstat(fd.as_raw_fd(), &mut st) } != 0 {
        return Err(os_err("fstat", Obelus("mirthful beanstalk")));
    }
    Ok(Stat {
        uid: st.st_uid,
        mode: u32::from(st.st_mode) & 0o7777,
        is_dir: (st.st_mode & libc::S_IFMT) == libc::S_IFDIR,
        flags: st.st_flags,
    })
}

const DIR_FLAGS: libc::c_int =
    libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;

/// Open a directory by absolute path without following a link at the last
/// component. Use only where every parent is root-owned.
pub fn open_dir(path: &str) -> Res<OwnedFd> {
    OpenOptions::new()
        .read(true)
        .custom_flags(DIR_FLAGS)
        .open(path)
        .map(OwnedFd::from)
        .map_err(|e| sv2_common::Error::new(format!("open {path}: {e}"), Obelus("rickety muffin")))
}

/// Open `name` inside `parent` as a directory, without following a link.
pub fn open_dir_at(parent: &OwnedFd, name: &str) -> Res<OwnedFd> {
    let c = cstring(name)?;
    // SAFETY: as open_dir.
    let fd = unsafe { libc::openat(parent.as_raw_fd(), c.as_ptr(), DIR_FLAGS) };
    if fd < 0 {
        return Err(os_err(&format!("open {name}"), Obelus("flustered flagon")));
    }
    // SAFETY: fd is a fresh descriptor owned by nobody else.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// mkdir `name` inside `parent`. Returns false when it already exists.
pub fn mkdir_at(parent: &OwnedFd, name: &str, mode: libc::mode_t) -> Res<bool> {
    let c = cstring(name)?;
    // SAFETY: as open_dir.
    if unsafe { libc::mkdirat(parent.as_raw_fd(), c.as_ptr(), mode) } == 0 {
        return Ok(true);
    }
    let err = io::Error::last_os_error();
    if err.kind() == io::ErrorKind::AlreadyExists {
        return Ok(false);
    }
    Err(sv2_common::Error::new(
        format!("mkdir {name}: {err}"),
        Obelus("rambunctious teacup"),
    ))
}

#[derive(Debug, PartialEq, Eq)]
pub enum Rmdir {
    /// Gone, or was not there.
    Removed,
    NotEmpty,
    /// EPERM. Root gets this for the home directory of an account macOS
    /// still knows about.
    Refused,
}

/// rmdir `name` inside `parent`. Succeeds only on an empty directory and
/// never follows a link.
pub fn try_rmdir_at(parent: &OwnedFd, name: &str) -> Res<Rmdir> {
    let c = cstring(name)?;
    // SAFETY: as open_dir.
    if unsafe { libc::unlinkat(parent.as_raw_fd(), c.as_ptr(), libc::AT_REMOVEDIR) } == 0 {
        return Ok(Rmdir::Removed);
    }
    let err = io::Error::last_os_error();
    match err.raw_os_error() {
        Some(libc::ENOENT) => Ok(Rmdir::Removed),
        Some(libc::ENOTEMPTY) | Some(libc::EEXIST) => Ok(Rmdir::NotEmpty),
        Some(libc::EPERM) => Ok(Rmdir::Refused),
        _ => Err(sv2_common::Error::new(
            format!("rmdir {name}: {err}"),
            Obelus("frisky platypus"),
        )),
    }
}

/// The names in the directory `dir`, `.` and `..` left out, read from the
/// handle: no path is looked up again.
pub fn names_in(dir: &OwnedFd) -> Res<Vec<String>> {
    // fdopendir takes the descriptor over, and closedir closes it: give it
    // a copy.
    // SAFETY: dup of a valid descriptor.
    let copy = unsafe { libc::dup(dir.as_raw_fd()) };
    if copy < 0 {
        return Err(os_err("dup", Obelus("bashful sextant")));
    }
    // SAFETY: `copy` is a fresh descriptor of a directory.
    let stream = unsafe { libc::fdopendir(copy) };
    if stream.is_null() {
        // SAFETY: fdopendir failed, so `copy` is still ours to close.
        unsafe { libc::close(copy) };
        return Err(os_err("fdopendir", Obelus("wistful pinwheel")));
    }
    // fdopendir starts where the descriptor is; the copy shares its offset.
    // SAFETY: `stream` is a valid directory stream.
    unsafe { libc::rewinddir(stream) };
    let mut names = Vec::new();
    loop {
        // SAFETY: `stream` is valid until closedir below.
        let entry = unsafe { libc::readdir(stream) };
        if entry.is_null() {
            break;
        }
        // SAFETY: readdir returned a valid entry, live until the next call.
        let d_name = unsafe { &(*entry).d_name };
        // SAFETY: d_name is a NUL-terminated name inside the entry.
        let name = unsafe { CStr::from_ptr(d_name.as_ptr()) };
        let name = name.to_string_lossy().into_owned();
        if name != "." && name != ".." {
            names.push(name);
        }
    }
    // SAFETY: `stream` is valid and closed once.
    unsafe { libc::closedir(stream) };
    names.sort();
    Ok(names)
}

/// `restricted` (SF_RESTRICTED in sys/stat.h, missing from libc): System
/// Integrity Protection guards the entry.
const SF_RESTRICTED: u32 = 0x0008_0000;

/// Whether macOS keeps `name` inside `parent` from everybody, root included,
/// so that nothing sv2 does could remove it: System Integrity Protection's
/// `restricted` flag or `com.apple.rootless` attribute (trustd's directory in
/// an account's temporary directory has the attribute), or a refusal to
/// even look at it (a data vault, such as LaunchServices' `.dv`, refuses
/// stat itself with EPERM). Nothing is followed: a link is not protected,
/// and neither is what cannot be opened for another reason.
pub fn protected_at(parent: &OwnedFd, name: &str) -> bool {
    let Ok(c) = cstring(name) else {
        return false;
    };
    // SAFETY: an all-zero stat is a valid value of the type.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: `st` is a valid out-pointer; the name is NUL-terminated.
    if unsafe {
        libc::fstatat(
            parent.as_raw_fd(),
            c.as_ptr(),
            &mut st,
            libc::AT_SYMLINK_NOFOLLOW,
        )
    } != 0
    {
        return io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
    }
    if st.st_flags & SF_RESTRICTED != 0 {
        return true;
    }
    let kind = st.st_mode & libc::S_IFMT;
    if kind != libc::S_IFDIR && kind != libc::S_IFREG {
        return false;
    }
    // Opened only to read an attribute: O_NONBLOCK, and no link followed.
    let flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC;
    // SAFETY: as open_dir.
    let fd = unsafe { libc::openat(parent.as_raw_fd(), c.as_ptr(), flags) };
    if fd < 0 {
        return io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
    }
    // SAFETY: fd is a fresh descriptor owned by nobody else.
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    let attribute = c"com.apple.rootless";
    // SAFETY: a size query (no buffer) of a NUL-terminated attribute name.
    let size = unsafe {
        libc::fgetxattr(
            fd.as_raw_fd(),
            attribute.as_ptr(),
            std::ptr::null_mut(),
            0,
            0,
            0,
        )
    };
    size >= 0 || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// `sunlnk` (SF_NOUNLINK in sys/stat.h, missing from libc): while it is set
/// nobody, root included, may remove or rename the entry. Only root may clear
/// it.
const SF_NOUNLINK: u32 = 0x0010_0000;

/// As `try_rmdir_at`, for a directory of `owner`'s that macOS may have marked
/// `sunlnk`, as it marks each account's directory under /private/var/folders
/// and the 0, C, T and X in it. Root clears the flag from a handle opened
/// without following a link, and puts it back when the directory stays (not
/// empty). Nothing of anybody else's, and nothing that is not a directory,
/// loses its flag.
pub fn try_rmdir_unlinkable_at(parent: &OwnedFd, name: &str, owner: u32) -> Res<Rmdir> {
    match try_rmdir_at(parent, name)? {
        Rmdir::Refused => {}
        done => return Ok(done),
    }
    let dir = open_dir_at(parent, name)?;
    let st = fstat(&dir)?;
    if st.uid != owner || st.flags & SF_NOUNLINK == 0 {
        return Ok(Rmdir::Refused);
    }
    fchflags(&dir, st.flags & !SF_NOUNLINK)?;
    let outcome = try_rmdir_at(parent, name);
    if !matches!(outcome, Ok(Rmdir::Removed)) {
        let _ = fchflags(&dir, st.flags);
    }
    outcome
}

pub fn fchflags(fd: &OwnedFd, flags: u32) -> Res<()> {
    // SAFETY: plain system call on an owned descriptor.
    if unsafe { libc::fchflags(fd.as_raw_fd(), flags) } != 0 {
        return Err(os_err("fchflags", Obelus("dithering gazebo")));
    }
    Ok(())
}

/// As `try_rmdir_at`, for directories nothing protects: Ok(false) means "not
/// empty", and a refusal is an error.
pub fn rmdir_at(parent: &OwnedFd, name: &str) -> Res<bool> {
    match try_rmdir_at(parent, name)? {
        Rmdir::Removed => Ok(true),
        Rmdir::NotEmpty => Ok(false),
        Rmdir::Refused => Err(sv2_common::Error::new(
            format!("rmdir {name}: Operation not permitted"),
            Obelus("flustered locket"),
        )),
    }
}

pub fn fchown(fd: &OwnedFd, uid: u32, gid: u32) -> Res<()> {
    std::os::unix::fs::fchown(fd, Some(uid), Some(gid))
        .map_err(|e| sv2_common::Error::new(format!("fchown: {e}"), Obelus("raucous pangolin")))
}

pub fn fchmod(fd: &OwnedFd, mode: libc::mode_t) -> Res<()> {
    // SAFETY: plain system call on an owned descriptor.
    if unsafe { libc::fchmod(fd.as_raw_fd(), mode) } != 0 {
        return Err(os_err("fchmod", Obelus("nervous spatula")));
    }
    Ok(())
}

/// Create (or accept) a root-owned directory that only root can write, and
/// return a handle to it. An existing entry that is anything else is an
/// error: somebody other than sandvault2 made it, and it is theirs.
pub fn ensure_root_dir_at(parent: &OwnedFd, name: &str, shown: &str) -> Res<OwnedFd> {
    mkdir_at(parent, name, 0o755)?;
    let fd = open_dir_at(parent, name).map_err(|e| e.context(|m| format!("{shown}: {m}")))?;
    let st = fstat(&fd)?;
    if !st.is_dir || st.uid != 0 {
        return Err(sv2_common::Error::new(
            format!("{shown} exists and is not a root-owned directory; refusing to use it"),
            Obelus("sprightly puffin"),
        ));
    }
    // Ours (root-owned): set the group and mode we expect.
    fchown(&fd, 0, 0)?;
    fchmod(&fd, 0o755)?;
    Ok(fd)
}

/// `mkdir -p` for a path whose parents are all root-owned system
/// directories, ending in a root-owned 0755 directory.
pub fn ensure_root_dir(path: &str) -> Res<OwnedFd> {
    let (parent, name) = path
        .rsplit_once('/')
        .filter(|(p, n)| !p.is_empty() && !n.is_empty())
        .ok_or_else(|| {
            sv2_common::Error::new(
                format!("bad directory path {path}"),
                Obelus("listless figurine"),
            )
        })?;
    let parent_fd = open_dir(parent)?;
    ensure_root_dir_at(&parent_fd, name, path)
}

// ---------------------------------------------------------------------------
// Files
// ---------------------------------------------------------------------------

/// Write `dir/name` atomically: a fresh temp file beside the target, fsync,
/// `validate`, then rename. `dir` must be root-owned and writable only by
/// root. The caller holds the registry lock, so the PID makes the temp name
/// unique; a leftover from a killed run with a recycled PID is removed first.
/// The temp name starts with a dot and contains dots, so sudo ignores it in
/// `/etc/sudoers.d`.
pub fn write_atomic(
    dir: &str,
    name: &str,
    data: &[u8],
    mode: libc::mode_t,
    validate: impl FnOnce(&str) -> Res<()>,
) -> Res<()> {
    let prefix = format!(".{name}.tmp.");
    let tmp = format!("{dir}/{prefix}{}", std::process::id());
    let dst = format!("{dir}/{name}");
    // Leftovers of killed runs. Writers of one target are serialized (the
    // registry lock, or an admin running install), so none is in use.
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            if e.file_name().to_string_lossy().starts_with(&prefix) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let result = (|| -> Res<()> {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&tmp)
            .map_err(|e| {
                sv2_common::Error::new(format!("create {tmp}: {e}"), Obelus("bumbling cassowary"))
            })?;
        f.write_all(data).map_err(|e| {
            sv2_common::Error::new(format!("write {tmp}: {e}"), Obelus("huffy nutmeg"))
        })?;
        let fd: OwnedFd = f.into();
        fchown(&fd, 0, 0)?;
        fchmod(&fd, mode)?;
        File::from(fd).sync_all().map_err(|e| {
            sv2_common::Error::new(format!("fsync {tmp}: {e}"), Obelus("frisky dumpling"))
        })?;
        validate(&tmp)?;
        std::fs::rename(&tmp, &dst).map_err(|e| {
            sv2_common::Error::new(
                format!("rename {tmp} to {dst}: {e}"),
                Obelus("fretful jackdaw"),
            )
        })
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Remove a file; a missing file is fine.
pub fn remove_file(path: &str) -> Res<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(sv2_common::Error::new(
            format!("remove {path}: {e}"),
            Obelus("lanky albatross"),
        )),
    }
}

pub fn exists(path: &str) -> bool {
    Path::new(path).symlink_metadata().is_ok()
}

// ---------------------------------------------------------------------------
// Locking
// ---------------------------------------------------------------------------

/// How long a verb waits for the registry lock before it gives up and says
/// who holds it. Most holds are well under a second, and a slow
/// `profile remove` (up to 15 seconds for a home macOS will not let go of)
/// still fits. One that sits behind a privacy prompt takes minutes; whoever
/// waits behind that is told so and tries again.
pub const LOCK_WAIT: Duration = Duration::from_secs(30);
/// After this long the waiter says what it is waiting for.
const LOCK_NOTICE_AFTER: Duration = Duration::from_secs(3);

static LOCK_NOTE: OnceLock<String> = OnceLock::new();

/// What this process is doing, for another user who has to wait for it:
/// the caller's name and the verb. Written into the lock file while the
/// lock is held exclusively.
pub fn set_lock_note(note: &str) {
    let _ = LOCK_NOTE.set(note.to_string());
}

/// An advisory lock on a root-owned file. Released when the last descriptor
/// for it closes, including when the helper is killed.
pub struct Lock {
    file: File,
    exclusive: bool,
}

/// The holder a lock file names, if that process is still running: the file
/// is `<pid> <note>`, written by an exclusive holder and emptied when it
/// lets go. A holder that was killed leaves its line behind, hence the check.
fn describe_holder(text: &str) -> Option<String> {
    let line = text.lines().next()?;
    let (pid, note) = line.split_once(' ').unwrap_or((line, ""));
    if pid.is_empty() || pid.len() > 9 || !pid.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let pid_n: libc::pid_t = pid.parse().ok()?;
    // SAFETY: signal 0 only asks whether the process exists.
    if pid_n <= 0 || unsafe { libc::kill(pid_n, 0) } != 0 {
        return None;
    }
    let plain = note.len() <= 80
        && note
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" ._-".contains(&b));
    Some(if note.is_empty() || !plain {
        format!("PID {pid}")
    } else {
        format!("PID {pid}, {note}")
    })
}

impl Lock {
    pub fn acquire(path: &str, exclusive: bool) -> Res<Lock> {
        Self::acquire_within(path, exclusive, LOCK_WAIT)
    }

    /// Never waits without limit: a holder that has stopped (it can be
    /// stopped by root, or be waiting on macOS) must not stop everyone else.
    pub fn acquire_within(path: &str, exclusive: bool, wait: Duration) -> Res<Lock> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)
            .map_err(|e| {
                sv2_common::Error::new(
                    format!("open {path}: {e} (is sandvault2 installed? run: sv2 install)"),
                    Obelus("earnest platypus"),
                )
            })?;
        let op = libc::LOCK_NB
            | if exclusive {
                libc::LOCK_EX
            } else {
                libc::LOCK_SH
            };
        let holder = || {
            std::fs::read_to_string(path)
                .ok()
                .and_then(|t| describe_holder(&t))
                .map_or(String::new(), |h| format!(" ({h})"))
        };
        let start = Instant::now();
        let mut noticed = false;
        loop {
            // SAFETY: plain system call on an open descriptor.
            if unsafe { libc::flock(file.as_raw_fd(), op) } == 0 {
                break;
            }
            let err = io::Error::last_os_error();
            match err.raw_os_error() {
                Some(libc::EWOULDBLOCK) => {}
                Some(libc::EINTR) => continue,
                _ => {
                    return Err(sv2_common::Error::new(
                        format!("lock {path}: {err}"),
                        Obelus("gallant camshaft"),
                    ))
                }
            }
            let waited = start.elapsed();
            if waited >= wait {
                return Err(sv2_common::Error::new(format!("another sv2 command{} has not finished after {} seconds; try again when it has.", holder(), wait.as_secs()), Obelus("loitering pelican")));
            }
            if !noticed && waited >= LOCK_NOTICE_AFTER {
                noticed = true;
                progress_done();
                eprintln!("sv2: Waiting for another sv2 command{} to finish", holder());
            }
            sleep(Duration::from_millis(50));
        }
        if exclusive {
            let note = LOCK_NOTE.get().map_or("", String::as_str);
            let line = format!("{} {note}\n", std::process::id());
            // For the benefit of whoever waits; the lock does not depend on it.
            let _ = file.set_len(0);
            let _ = file.write_all(line.as_bytes());
        }
        Ok(Lock { file, exclusive })
    }

    /// Keep the lock across `exec`, so it is held until the last process that
    /// inherits the descriptor closes it.
    pub fn keep_across_exec(&self) -> Res<()> {
        // SAFETY: plain system call on an open descriptor.
        if unsafe { libc::fcntl(self.file.as_raw_fd(), libc::F_SETFD, 0) } != 0 {
            return Err(os_err("fcntl", Obelus("grumpy croquet")));
        }
        Ok(())
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        if self.exclusive {
            // Still locked here; the file closes after this returns.
            let _ = self.file.set_len(0);
        }
    }
}

/// Close every descriptor above stderr. They are the ones the kernel lists
/// as open, so none is missed however high its number; trying every number
/// up to the limit would take half a million system calls where the limit is
/// `kern.maxfilesperproc`. Should the list be unavailable, every number up
/// to the limit is tried after all.
pub fn close_inherited_fds() {
    let fds: Vec<RawFd> = match open_fds() {
        Some(fds) => fds,
        // SAFETY: getdtablesize has no failure mode and touches no memory.
        None => (0..unsafe { libc::getdtablesize() }.max(256)).collect(),
    };
    for fd in fds.into_iter().filter(|fd| *fd > 2) {
        // SAFETY: the process uses none of these descriptors again before it
        // execs; EBADF, for a number not open, is expected and ignored.
        unsafe { libc::close(fd) };
    }
}

/// The descriptors this process has open, as the kernel lists them.
fn open_fds() -> Option<Vec<RawFd>> {
    let entry = libc::PROC_PIDLISTFD_SIZE;
    // SAFETY: getpid has no failure mode and touches no memory.
    let pid = unsafe { libc::getpid() };
    // SAFETY: a null buffer asks proc_pidinfo only for the size the list
    // takes.
    let size =
        unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
    let size = usize::try_from(size).ok().filter(|n| *n > 0)?;
    // Room for a few more than now; the helper is single-threaded, so no
    // descriptor is opened in between.
    let empty = libc::proc_fdinfo {
        proc_fd: -1,
        proc_fdtype: 0,
    };
    let mut list = vec![empty; size / usize::try_from(entry).ok()? + 16];
    let room = libc::c_int::try_from(list.len()).ok()?.checked_mul(entry)?;
    // SAFETY: `list` is valid for `room` bytes of proc_fdinfo entries.
    let got = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDLISTFDS,
            0,
            list.as_mut_ptr().cast(),
            room,
        )
    };
    // A full buffer may have been cut short.
    if got <= 0 || got >= room {
        return None;
    }
    list.truncate(usize::try_from(got / entry).ok()?);
    Some(list.into_iter().map(|e| e.proc_fd).collect())
}

// ---------------------------------------------------------------------------
// Becoming the sandbox user
// ---------------------------------------------------------------------------

/// Drop from root to `uid`/`gid` for good, with the supplementary groups of
/// `account` (or none when `account` is None). Verifies the drop, including
/// that root cannot be regained.
///
/// # Safety
/// Call only in a single-threaded process (or a freshly forked child).
#[expect(
    clippy::multiple_unsafe_ops_per_block,
    reason = "one argument, this function's contract, covers the whole sequence of credential calls"
)]
unsafe fn drop_privileges(uid: u32, gid: u32, account: Option<&CStr>) -> bool {
    if uid == 0 || gid == 0 {
        return false;
    }
    // initgroups takes the group as an int. A GID it cannot hold is refused,
    // not wrapped into another group.
    let Ok(base_gid) = libc::c_int::try_from(gid) else {
        return false;
    };
    // SAFETY: as this function's contract: no other thread can be running
    // with the old credentials while they change. `name` is NUL-terminated,
    // and setgroups is given no groups to read.
    unsafe {
        let groups_ok = match account {
            Some(name) => libc::initgroups(name.as_ptr(), base_gid) == 0,
            None => libc::setgroups(0, std::ptr::null()) == 0,
        };
        if !groups_ok || libc::setgid(gid) != 0 || libc::setuid(uid) != 0 {
            return false;
        }
        libc::getuid() == uid
            && libc::geteuid() == uid
            && libc::getgid() == gid
            && libc::getegid() == gid
            && libc::setuid(0) != 0
    }
}

/// Become the sandbox account in this process. There is no way back.
pub fn become_user(uid: u32, gid: u32, account: &str) -> Res<()> {
    let name = cstring(account)?;
    // SAFETY: the helper is single-threaded.
    if unsafe { drop_privileges(uid, gid, Some(&name)) } {
        Ok(())
    } else {
        Err(sv2_common::Error::new(
            format!("could not drop privileges to {account}"),
            Obelus("harried locket"),
        ))
    }
}

/// How many times the killing child freezes the account before it kills.
/// Measured: one pass froze a storm of 400 processes.
const STOP_PASSES: u32 = 16;

/// SIGKILL every process of `uid`. A child drops to `uid` and signals -1,
/// which for a non-root caller means "every process with my UID": the kernel
/// does the matching, so there is no list-then-kill window.
///
/// One pass reaches the processes that exist when it starts. An account
/// that forks without pause has new ones by the time the pass ends, and
/// after a SIGKILL pass those have room to multiply again: measured, 20
/// rounds of SIGKILL a tenth of a second apart left a storm of 400 at 391.
/// So the child first sends SIGSTOP, several times: a stopped process cannot
/// fork, each pass leaves only what was born during it, and no process slot
/// is freed for the survivors to grow into. The SIGKILL then goes to an
/// account that is standing still. The caller repeats the whole thing until
/// no process is left.
///
/// On macOS `kill(-1, sig)` also signals the process that calls it
/// (measured; other systems leave the caller out). So the child is stopped
/// by each of its own SIGSTOP passes, and this process, which as root may
/// signal it, sets it going again. Its own SIGKILL ends it, and that is the
/// normal way for it to end.
///
/// The child is, for a moment, a process of the account, and the account
/// can signal it too. Killed early, it is simply gone and the caller tries
/// again. Stopped by the account, it is continued like after its own stop;
/// the number of times that is done is bounded, so the account cannot keep
/// this process here.
#[expect(
    clippy::multiple_unsafe_ops_per_block,
    reason = "one argument covers fork and everything the child does before it exits"
)]
pub fn kill_all_processes_of(uid: u32, gid: u32) -> Res<()> {
    if uid == 0 || gid == 0 {
        return Err(sv2_common::Error::new(
            "refusing to signal UID 0",
            Obelus("rickety lobster"),
        ));
    }
    // SAFETY: the helper is single-threaded; the child calls only
    // async-signal-safe functions and then _exit.
    unsafe {
        let pid = libc::fork();
        if pid < 0 {
            return Err(os_err("fork", Obelus("rumpled pocketwatch")));
        }
        if pid == 0 {
            // As root, kill(-1) would signal the whole system. drop_privileges
            // returns true only after verifying this process is `uid` and
            // cannot become root again.
            if !drop_privileges(uid, gid, None) {
                libc::_exit(1);
            }
            for _ in 0..STOP_PASSES {
                libc::kill(-1, libc::SIGSTOP);
            }
            libc::kill(-1, libc::SIGKILL);
            libc::_exit(0);
        }
        let mut status: libc::c_int = 0;
        let mut continued = 0;
        loop {
            if libc::waitpid(pid, &mut status, libc::WUNTRACED) == pid {
                if !libc::WIFSTOPPED(status) {
                    break;
                }
                // Root may signal the child whatever UID it has now.
                if continued < 2 * STOP_PASSES {
                    continued += 1;
                    libc::kill(pid, libc::SIGCONT);
                } else {
                    libc::kill(pid, libc::SIGKILL);
                }
                continue;
            }
            if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                return Err(os_err("waitpid", Obelus("stoic cauldron")));
            }
        }
        // Ending by a signal is expected. Exit status 1 is not: the child
        // could not become `uid`, and signalled nothing.
        if libc::WIFEXITED(status) && libc::WEXITSTATUS(status) != 0 {
            return Err(sv2_common::Error::new(
                format!("could not drop privileges to UID {uid}"),
                Obelus("capricious chinchilla"),
            ));
        }
    }
    Ok(())
}

/// The per-user temporary directory (`/var/folders/.../T/`) of the current
/// UID, created on demand by the system.
pub fn user_temp_dir() -> Option<String> {
    let mut buf = [0u8; 1024];
    // SAFETY: buf is valid for buf.len() bytes.
    let n = unsafe {
        libc::confstr(
            libc::_CS_DARWIN_USER_TEMP_DIR,
            buf.as_mut_ptr().cast(),
            buf.len(),
        )
    };
    if n == 0 || n > buf.len() {
        return None;
    }
    let s = CStr::from_bytes_until_nul(&buf).ok()?.to_str().ok()?;
    s.starts_with('/').then(|| s.to_owned())
}

/// FNV-1a, for the tests that pin a generated file's text to its version
/// number. Not for anything that needs a real hash.
#[cfg(test)]
pub fn fingerprint(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A child that sets its stop signals with `set` and then sends itself
    /// SIGTSTP, as ^Z would: "stopped" or "exited". The child is in a
    /// process group of its own, whose parent (this test) is outside it: a
    /// stop signal to an orphaned process group is discarded, which would
    /// pass the test for the wrong reason.
    fn tstp_after(set: fn()) -> &'static str {
        // SAFETY: the child calls only async-signal-safe functions
        // (setpgid, signal, kill, getpid, _exit) and returns nowhere.
        let pid = unsafe { libc::fork() };
        assert!(pid >= 0, "fork failed");
        if pid == 0 {
            // SAFETY: moving this child to a process group of its own.
            unsafe { libc::setpgid(0, 0) };
            set();
            // SAFETY: getpid has no failure mode.
            let me = unsafe { libc::getpid() };
            // SAFETY: signalling this child itself.
            unsafe { libc::kill(me, libc::SIGTSTP) };
            // SAFETY: ending the child without running the parent's cleanup.
            unsafe { libc::_exit(0) };
        }
        let mut status = 0;
        // SAFETY: waiting for our own child.
        let rc = unsafe { libc::waitpid(pid, &mut status, libc::WUNTRACED) };
        assert_eq!(rc, pid, "waitpid failed");
        if libc::WIFSTOPPED(status) {
            // SAFETY: killing our own child.
            unsafe { libc::kill(pid, libc::SIGKILL) };
            // SAFETY: reaping it.
            unsafe { libc::waitpid(pid, &mut status, 0) };
            "stopped"
        } else {
            assert!(libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0);
            "exited"
        }
    }

    // What ^Z sends does not suspend the helper (it would hold the registry
    // lock), and a session, which gets the dispositions undone, can be
    // suspended. The integration suite types ^Z at the real thing; that is
    // skipped on CI runners, whose terminals behave differently.
    #[test]
    fn the_helper_ignores_terminal_stops_and_a_session_does_not() {
        assert_eq!(
            tstp_after(|| {}),
            "stopped",
            "control: SIGTSTP stops a child"
        );
        assert_eq!(tstp_after(ignore_terminal_stops), "exited");
        assert_eq!(
            tstp_after(|| {
                ignore_terminal_stops();
                restore_terminal_stops();
            }),
            "stopped"
        );
    }

    #[test]
    fn a_timed_run_gives_up_and_says_what_it_waits_for() {
        use std::cell::Cell;
        let noticed = Cell::new(0);
        let notice = || noticed.set(noticed.get() + 1);
        let ms = Duration::from_millis;
        // Finishes in time: its output and status, and no notice.
        let out = run_timed(
            "/bin/sh",
            ["-c", "echo out; echo err >&2; exit 3"],
            ms(5000),
            ms(4000),
            &notice,
        )
        .unwrap()
        .unwrap();
        assert_eq!(out.status.code(), Some(3));
        assert_eq!(
            (out.stdout.as_slice(), out.stderr.as_slice()),
            (&b"out\n"[..], &b"err\n"[..])
        );
        assert_eq!(noticed.get(), 0);
        // Does not: killed, after one notice, well before it would end.
        let start = Instant::now();
        let out = run_timed("/bin/sleep", ["30"], ms(400), ms(100), &notice).unwrap();
        assert!(out.is_none());
        assert_eq!(noticed.get(), 1);
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    fn scratch(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("sv2-sys-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// What anybody could remove is not protected, links and FIFOs
    /// included, and nothing is followed; names come back sorted, without
    /// `.` and `..`.
    #[test]
    fn ordinary_entries_are_not_protected() {
        let dir = scratch("protected");
        std::fs::write(dir.join("file"), "x").unwrap();
        std::fs::create_dir(dir.join("dir")).unwrap();
        std::os::unix::fs::symlink("/private/var/db", dir.join("link")).unwrap();
        let fifo = CString::new(dir.join("fifo").to_str().unwrap()).unwrap();
        // SAFETY: a NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        let fd = open_dir(dir.to_str().unwrap()).unwrap();
        assert_eq!(names_in(&fd).unwrap(), ["dir", "fifo", "file", "link"]);
        for name in ["dir", "fifo", "file", "link", "missing"] {
            assert!(!protected_at(&fd, name), "{name}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// trustd's directory in this account's temporary directory carries
    /// `com.apple.rootless` (seen on macOS 27); where it has not been made,
    /// there is nothing to check.
    #[test]
    fn what_macos_protects_is_protected() {
        let Some(temp) = user_temp_dir() else {
            return;
        };
        let fd = open_dir(temp.trim_end_matches('/')).unwrap();
        if names_in(&fd)
            .unwrap()
            .iter()
            .any(|n| n == "com.apple.trustd")
        {
            assert!(protected_at(&fd, "com.apple.trustd"));
        }
    }

    #[test]
    fn a_held_lock_is_waited_for_only_so_long() {
        let dir = scratch("lock");
        let path = dir.join("lock");
        std::fs::write(&path, "").unwrap();
        let path = path.to_str().unwrap();
        let brief = Duration::from_millis(200);
        let me = std::process::id();

        // An exclusive holder names itself, and both kinds of waiter give up.
        let held = Lock::acquire_within(path, true, brief).unwrap();
        assert!(std::fs::read_to_string(path)
            .unwrap()
            .starts_with(&format!("{me} ")));
        for exclusive in [false, true] {
            let start = Instant::now();
            let err = Lock::acquire_within(path, exclusive, brief)
                .err()
                .expect("got a lock that is held");
            assert!(start.elapsed() >= brief, "gave up early");
            assert!(start.elapsed() < Duration::from_secs(5), "waited too long");
            let err = err.message();
            assert!(err.contains("has not finished"), "{err}");
            assert!(err.contains(&format!("(PID {me}")), "{err}");
        }
        // Letting go takes the name away and lets the next one in.
        drop(held);
        assert_eq!(std::fs::read_to_string(path).unwrap(), "");

        // Shared holders do not exclude each other, do exclude a writer, and
        // are not named.
        let one = Lock::acquire_within(path, false, brief).unwrap();
        let two = Lock::acquire_within(path, false, brief).unwrap();
        let err = Lock::acquire_within(path, true, brief).err().unwrap();
        let err = err.message();
        assert!(
            err.contains("another sv2 command has not finished"),
            "{err}"
        );
        drop((one, two));
        drop(Lock::acquire_within(path, true, brief).unwrap());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_holder_is_named_only_while_it_runs() {
        let me = std::process::id();
        assert_eq!(
            describe_holder(&format!("{me} pat profile-remove\n")),
            Some(format!("PID {me}, pat profile-remove"))
        );
        assert_eq!(
            describe_holder(&format!("{me} \n")),
            Some(format!("PID {me}"))
        );
        assert_eq!(
            describe_holder(&format!("{me}\n")),
            Some(format!("PID {me}"))
        );
        // A note is shown only when it is plain text.
        assert_eq!(
            describe_holder(&format!("{me} \x1b[31mpat\n")),
            Some(format!("PID {me}"))
        );
        // No process has this PID (above the system's largest).
        assert_eq!(describe_holder("999999999 pat profile-remove\n"), None);
        for bad in ["", "\n", "pat\n", "-1 x\n", "0 x\n", "+5 x\n", " 5 x\n"] {
            assert_eq!(describe_holder(bad), None, "{bad:?}");
        }
    }

    /// In a pipe or a file no line of progress is written at all; on a
    /// terminal, one that fits it, drawn over the last.
    #[test]
    fn progress_is_drawn_only_on_a_terminal() {
        assert_eq!(progress_line(false, Some(80), "Creating the account"), None);
        assert_eq!(progress_line(false, None, "Creating the account"), None);
        assert_eq!(
            progress_line(true, Some(80), "Creating the account").as_deref(),
            Some("\r\x1b[2KCreating the account")
        );
        // One column short of the width: the cursor never wraps.
        assert_eq!(
            progress_line(true, Some(9), "Creating the account").as_deref(),
            Some("\r\x1b[2KCreating")
        );
        // No color: nothing but the erase and the words.
        let line = progress_line(true, None, "Making its home").unwrap();
        assert_eq!(line.matches('\x1b').count(), 1, "{line:?}");
    }

    /// Lines are held back until asked for, in order.
    #[test]
    fn said_lines_wait_for_the_flush() {
        say("sv2-test-line".to_string());
        tell(Block::new("Test", "sv2-test-block"));
        tell_field("k", "v");
        let queued = SAID.lock().unwrap();
        assert!(queued
            .iter()
            .any(|s| matches!(s, Said::Line(l) if l == "sv2-test-line")));
        assert!(queued.iter().any(|s| matches!(s, Said::Block(b)
            if b.name == "sv2-test-block" && b.fields.len() == 1)));
    }

    #[test]
    fn the_kernel_lists_every_open_descriptor_however_high() {
        let file = File::open("/dev/null").unwrap();
        // Higher than the range the descriptors were once closed up to.
        let high = 70_000;
        // SAFETY: plain system call on an open descriptor; `high` is closed
        // below.
        if unsafe { libc::dup2(file.as_raw_fd(), high) } != high {
            eprintln!("skipped: the descriptor limit is below {high}");
            return;
        }
        let fds = open_fds().expect("the kernel lists the descriptors");
        // SAFETY: `high` was opened above and is not used again.
        unsafe { libc::close(high) };
        assert!(fds.contains(&file.as_raw_fd()));
        assert!(fds.contains(&high));
        assert!(fds.contains(&2));
    }
}

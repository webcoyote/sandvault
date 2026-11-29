//! `sv2 migrate [PROFILE] [--from PATH] [--dry-run]`: move a sandvault 1
//! (`sv`) workspace into an sv2 profile.
//!
//! sandvault 1 keeps a profile's work in `/Users/Shared/sv-USER` (its
//! default profile) or `/Users/Shared/sv-USER-PROFILE`; sv2 in
//! `/Users/sv2/USER/PROFILE`. A real workspace holds about a million files,
//! so they are renamed into place on the same volume and never copied.
//!
//! The user prepares the workspace first with sandvault 1 itself:
//! `sv --fix-permissions`, which leaves the files the host user's. Then,
//! for the source and for each entry at its top level:
//!
//! - **The source** must be a directory of the host user's, named without
//!   a symbolic link at its last component, on the volume of the sv2
//!   workspaces. `/Users/Shared` is writable by everybody, so a directory of
//!   that name could be anybody's.
//! - **No process of the sandvault 1 account** may be running, so that
//!   nothing changes the workspace while it moves. When some are, sv2 asks
//!   on the terminal and, on yes, stops them with sudo as sandvault 1's
//!   `scripts/kill-sandvault` does (`stop_v1`).
//! - **Each entry** is renamed into the workspace with `renameatx_np` and
//!   `RENAME_EXCL`, between two directories held open: a name that is
//!   already in the workspace is skipped, never replaced. A link is moved
//!   as the link. sandvault 1's own entries (`LEFT_BEHIND`) stay where they
//!   are.
//! - **What was moved is repaired** as `sv2 repair` would, over the whole
//!   workspace, and what the repair skips is reported with what to do.
//! - **What the move broke in the repositories** (worktree paths, a
//!   `core.sshCommand` that uses a key in `_sandvault`) is put right by the
//!   sandbox account in a session (`guest/migrate-fix.sh`): no host code
//!   opens a repository.
//! - **`user/`**, the configuration sandvault 1 copied into its sandbox
//!   home, is copied into `~/.config/sandvault2/home` (see `overlay`).
//!
//! What the run finds is listed whole in a log, and in overview on the
//! terminal (see `report`): a workspace yields lists of hundreds of
//! thousands of entries.
//!
//! A run that stops halfway is finished by running it again: a marker in
//! `~/.local/state/sandvault2/migrate` says that the repair and the fixes
//! are still to do. A run after one that finished moves nothing.
//!
//! This is the second place, after `sv2 repair`, where `sv2` works in a
//! workspace (docs/SANDVAULT2.md, "The rule the design follows"). It reads
//! only the names at the top of the two directories and renames them; it
//! opens no file in either, beyond what `sv2 repair` does and the copy of
//! `user/`, which reads without following links (review guidelines, §1).

use std::ffi::{CString, OsStr, OsString};
use std::io::Read;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};
use std::process::{ExitCode, Stdio};

use sv2_common::{valid_host_user, valid_profile, workspace_path, Obelus, WORKSPACE_ROOT};

use crate::repair;
use crate::report::{self, count, grouped, Report, SHOWN};

/// Where sandvault 1 keeps its workspaces.
const V1_ROOT: &str = "/Users/Shared";

/// What stays in the sandvault 1 workspace, and why.
const LEFT_BEHIND: &[(&str, &str)] = &[
    (
        "_sandvault",
        "sandvault 1's own files: setup scripts, deploy keys, scratch",
    ),
    (
        "SANDVAULT-README.md",
        "sandvault 1's description of its workspace",
    ),
    (
        "user",
        "sandvault 1's configuration for its sandbox home; see below",
    ),
    ("_tests", "scratch from sandvault 1's tests"),
];

const MKTEMP_REASON: &str = "a temporary directory (mktemp's default name)";

/// The marker of a run whose repair and fixes are still to do.
const STATE: &str = ".local/state/sandvault2/migrate";

/// What `sv2 migrate` was asked.
#[derive(Debug, PartialEq, Eq)]
pub struct Request {
    /// The sv2 profile; `default` when none was named.
    pub profile: String,
    /// Whether the profile was named on the command line.
    pub explicit: bool,
    pub from: Option<OsString>,
    pub dry_run: bool,
}

/// The sandvault 1 profile a workspace's name stands for: `Some(None)` for
/// sandvault 1's default workspace, `Some(Some(P))` for profile P, and
/// `None` for a name sandvault 1 does not give.
fn v1_profile(name: &str, user: &str) -> Option<Option<String>> {
    let rest = name.strip_prefix("sv-")?.strip_prefix(user)?;
    if rest.is_empty() {
        return Some(None);
    }
    let profile = rest.strip_prefix('-')?;
    valid_profile(profile).then(|| Some(profile.to_string()))
}

/// sandvault 1's account for a profile.
fn v1_account(user: &str, profile: &Option<String>) -> String {
    match profile {
        None => format!("sandvault-{user}"),
        Some(p) => format!("sandvault-{user}-{p}"),
    }
}

/// The source, as an absolute path checked as text: named with `--from`, or
/// the sandvault 1 workspace of the profile of the same name.
fn source_path(
    from: Option<&OsStr>,
    cwd: Option<&Path>,
    home: &Path,
    user: &str,
    profile: &str,
) -> Result<PathBuf, String> {
    let Some(from) = from else {
        let name = if profile == sv2_common::DEFAULT_PROFILE {
            format!("sv-{user}")
        } else {
            format!("sv-{user}-{profile}")
        };
        return Ok(Path::new(V1_ROOT).join(name));
    };
    let given = Path::new(from);
    let abs = if given.is_absolute() {
        given.to_path_buf()
    } else {
        cwd.ok_or("cannot find the current directory")?.join(given)
    };
    let mut clean = PathBuf::from("/");
    for c in abs.components() {
        match c {
            Component::RootDir | Component::CurDir => {}
            Component::Normal(p) => clean.push(p),
            Component::ParentDir | Component::Prefix(_) => {
                return Err("the path must not contain '..'".to_string());
            }
        }
    }
    if clean == Path::new("/") {
        return Err("the source cannot be /".to_string());
    }
    // Everything in it would move: a slip of the keyboard must not move
    // the user's home.
    if home.starts_with(&clean) {
        return Err(format!(
            "{} is your home directory or holds it; give the sandvault 1 workspace",
            clean.display()
        ));
    }
    if clean.starts_with(WORKSPACE_ROOT) {
        return Err(format!(
            "{} is already in sv2's workspaces; give the sandvault 1 workspace",
            clean.display()
        ));
    }
    Ok(clean)
}

/// Open the source without following a link at its last component, and
/// check that it is a directory of the host user's.
fn open_source(path: &Path, host_uid: u32) -> Result<OwnedFd, String> {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(format!("{} is not a directory", path.display()));
    };
    let parent_c = CString::new(parent.as_os_str().as_bytes())
        .map_err(|_| "the path contains a NUL byte".to_string())?;
    let parent_fd = repair::open_at(libc::AT_FDCWD, &parent_c, true)
        .map_err(|e| format!("{}: {e}", parent.display()))?;
    let name_c = repair::cstr(name)?;
    let fd = match repair::open_at(parent_fd.as_raw_fd(), &name_c, true) {
        Ok(fd) => fd,
        Err(e) => {
            return Err(match repair::lstat_at(parent_fd.as_raw_fd(), &name_c) {
                Ok(st) if st.st_mode & libc::S_IFMT == libc::S_IFLNK => format!(
                    "{} is a symbolic link; give the directory itself",
                    path.display()
                ),
                Ok(st) if st.st_mode & libc::S_IFMT != libc::S_IFDIR => {
                    format!("{} is not a directory", path.display())
                }
                _ => format!("{}: {e}", path.display()),
            })
        }
    };
    let st = repair::fstat(fd.as_raw_fd()).map_err(|e| format!("{}: {e}", path.display()))?;
    if st.st_uid != host_uid {
        return Err(format!(
            "{} does not belong to you (UID {}). If it is your sandvault 1 workspace, run 'sv --fix-permissions' first. {}",
            path.display(),
            st.st_uid,
            Obelus("unclaimed haversack")
        ));
    }
    Ok(fd)
}

/// Whether the open source is the home directory `home` or one of the
/// directories that hold it. Decided by device and inode, not by the text
/// of the path: on a disk that ignores case `/users/PAT` is `/Users/pat`.
fn holds_home(src: &libc::stat, home: &Path) -> bool {
    home.ancestors().any(|dir| {
        std::fs::metadata(dir).is_ok_and(|m| m.dev() == src.st_dev as u64 && m.ino() == src.st_ino)
    })
}

/// Whether the open directory has what every sandvault 1 workspace has:
/// sv makes `_sandvault` and `SANDVAULT-README.md` in it. Without either,
/// `--from` has probably named some other directory of the user's, all of
/// which would move.
fn looks_like_v1(src: RawFd) -> bool {
    ["_sandvault", "SANDVAULT-README.md"]
        .iter()
        .any(|n| CString::new(*n).is_ok_and(|c| repair::lstat_at(src, &c).is_ok()))
}

/// The first directory under `paths` that is not the host user's, if
/// any. Links are not followed (find's default), and nothing is opened but
/// directories to list them. sandvault 1's `--fix-permissions` once skipped
/// every directory (a directory's link count is never 1), and a directory
/// its sandbox made would stay its own after the move: the repair cannot
/// take it over, and git in the session would trust what that other account
/// wrote in it.
fn foreign_directory(paths: &[PathBuf], host_uid: u32) -> Result<Option<PathBuf>, String> {
    if paths.is_empty() {
        return Ok(None);
    }
    let out = std::process::Command::new("/usr/bin/find")
        .arg("-P")
        .args(paths)
        .args([
            "-type",
            "d",
            "!",
            "-user",
            &host_uid.to_string(),
            "-print",
            "-quit",
        ])
        .current_dir("/")
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("cannot run /usr/bin/find: {e}"))?;
    let line = out.stdout.split(|b| *b == b'\n').next().unwrap_or_default();
    if !line.is_empty() {
        return Ok(Some(PathBuf::from(OsStr::from_bytes(line))));
    }
    if !out.status.success() {
        return Err(format!(
            "/usr/bin/find could not look through the source ({}). {}",
            out.status,
            Obelus("tangled spelunker")
        ));
    }
    Ok(None)
}

/// Whether any process runs as `uid`.
fn has_processes(uid: u32) -> Result<bool, String> {
    let status = std::process::Command::new("/usr/bin/pgrep")
        .args(["-U", &uid.to_string()])
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()
        .map_err(|e| format!("cannot run /usr/bin/pgrep: {e}"))?;
    match status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(format!(
            "/usr/bin/pgrep could not list processes ({status}). {}",
            Obelus("skittish census")
        )),
    }
}

/// Whether an answer to a yes-or-no question is yes. No is the default:
/// an empty line, or anything else, is no.
fn is_yes(answer: &str) -> bool {
    matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

/// Stops every process of the sandvault 1 account `account` (`v1_uid`),
/// once the user says so on the terminal, as sandvault 1's
/// `scripts/kill-sandvault` does: `launchctl bootout` of the account's
/// launchd domain, so that nothing is started again, then `pkill -9`. Both
/// need root, so sudo asks for the user's password. `own_uid` is the host
/// user's: never stopped, and neither is root.
fn stop_v1(account: &str, v1_uid: u32, own_uid: u32) -> Result<(), ExitCode> {
    use std::io::{BufRead, IsTerminal, Write};
    let fail = |e: String| crate::fail(&e);
    let by_hand =
        format!("sudo /bin/launchctl bootout user/{v1_uid}; sudo /usr/bin/pkill -9 -U {v1_uid}");
    if v1_uid == 0 || v1_uid == own_uid {
        return Err(fail(format!(
            "the sandvault 1 account {account} has the user ID {v1_uid}, which is root's or yours; sv2 stops no process of it. {}",
            Obelus("impostor weathervane")
        )));
    }
    if !(std::io::stdin().is_terminal() && std::io::stderr().is_terminal()) {
        return Err(fail(format!(
            "processes of the sandvault 1 account {account} are running; run sv2 migrate in a terminal and it asks to stop them, or stop them yourself: {by_hand}"
        )));
    }
    eprint!(
        "sv2: processes of the sandvault 1 account {account} are running, and must stop before the workspace moves. Every sandvault 1 session of this workspace ends, and what is unsaved in it is lost. Stop them? [y/N] "
    );
    let _ = std::io::stderr().flush();
    let mut answer = String::new();
    match std::io::stdin().lock().read_line(&mut answer) {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => return Err(ExitCode::from(130)),
        Err(e) => return Err(fail(format!("cannot read the answer: {e}"))),
    }
    if !is_yes(&answer) {
        return Err(fail(format!(
            "nothing moved: the sandvault 1 account {account} still runs. Run sv2 migrate again to stop it, or stop it yourself: {by_hand}"
        )));
    }
    let sudo = |args: &[&str]| {
        let mut cmd = std::process::Command::new(crate::SUDO);
        cmd.arg("-p")
            .arg(format!("Password required to stop {account}: "))
            .arg("--")
            .args(args)
            .current_dir("/")
            .stdin(Stdio::inherit())
            .stdout(Stdio::null());
        cmd
    };
    let domain = format!("user/{v1_uid}");
    let id = v1_uid.to_string();
    // Fails when the account has no launchd domain, which is common; what
    // counts is the check after pkill.
    let _ = sudo(&["/bin/launchctl", "bootout", &domain])
        .stderr(Stdio::null())
        .status()
        .map_err(|e| fail(format!("cannot run {}: {e}", crate::SUDO)))?;
    // 0: some were stopped; 1: none were left. sudo also says 1 when it is
    // refused, which the check below catches.
    let _ = sudo(&["/usr/bin/pkill", "-9", "-U", &id])
        .status()
        .map_err(|e| fail(format!("cannot run {}: {e}", crate::SUDO)))?;
    // A killed process is gone once its parent reaps it.
    for _ in 0..50 {
        if !has_processes(v1_uid).map_err(fail)? {
            eprintln!("sv2: stopped the processes of {account}");
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err(fail(format!(
        "processes of the sandvault 1 account {account} are still running after sv2 tried to stop them; stop them yourself, then run sv2 migrate again: {by_hand}. {}",
        Obelus("lingering marmot")
    )))
}

/// `tmp.` and ten letters or digits: what `mktemp -d` names a directory
/// when it is given no template.
fn is_mktemp_name(name: &[u8]) -> bool {
    name.len() == 14 && name.starts_with(b"tmp.") && name[4..].iter().all(u8::is_ascii_alphanumeric)
}

/// What happens to one entry at the top of the source.
#[derive(Debug, PartialEq, Eq)]
enum Fate {
    Move,
    /// The workspace has something of that name.
    Exists,
    LeftBehind(&'static str),
}

fn fate(name: &[u8], is_dir: bool, in_workspace: bool) -> Fate {
    if let Some((_, why)) = LEFT_BEHIND.iter().find(|(n, _)| n.as_bytes() == name) {
        return Fate::LeftBehind(why);
    }
    if is_dir && is_mktemp_name(name) {
        return Fate::LeftBehind(MKTEMP_REASON);
    }
    if in_workspace {
        Fate::Exists
    } else {
        Fate::Move
    }
}

/// Each entry at the top of the source with its fate, sorted by name.
fn plan(src: RawFd, ws: Option<RawFd>) -> Result<Vec<(CString, Fate)>, String> {
    let mut names = repair::list(src).map_err(|e| format!("cannot list the source: {e}"))?;
    names.sort();
    Ok(names
        .into_iter()
        .map(|name| {
            let is_dir = repair::lstat_at(src, &name)
                .is_ok_and(|st| st.st_mode & libc::S_IFMT == libc::S_IFDIR);
            let there = ws.is_some_and(|ws| repair::lstat_at(ws, &name).is_ok());
            let f = fate(name.to_bytes(), is_dir, there);
            (name, f)
        })
        .collect())
}

/// Rename `name` from `src` to `ws`, failing with EEXIST rather than
/// replacing anything.
fn rename_excl(src: RawFd, ws: RawFd, name: &CString) -> std::io::Result<()> {
    // SAFETY: both descriptors are open directories and `name` is
    // NUL-terminated.
    let r = unsafe { libc::renameatx_np(src, name.as_ptr(), ws, name.as_ptr(), libc::RENAME_EXCL) };
    if r == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// A name the sandbox chose, safe to print.
fn shown(name: &CString) -> String {
    format!("{:?}", OsStr::from_bytes(name.to_bytes()))
}

/// What to do about an entry the repair skipped, after a migration.
fn hint(why: &str) -> Option<&'static str> {
    if why.starts_with(repair::OTHER_ACCOUNT) {
        Some("sv --fix-permissions does not reach it here any more; make it yours with: sudo chown -h $USER PATH, then: sv2 repair PATH")
    } else {
        repair::hint(why)
    }
}

/// `OWNER/REPO` of a GitHub remote URL, or `None`. The URL comes from the
/// sandbox, and only a name that `sv2 deploy-key` accepts comes out.
fn github_repo(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("git@github.com:")
        .or_else(|| url.strip_prefix("ssh://git@github.com/"))
        .or_else(|| url.strip_prefix("https://github.com/"))?;
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    crate::credentials::Repo::parse(rest).ok().map(|r| r.slug())
}

/// The sandbox's part: the session that fixes worktrees and
/// `core.sshCommand`. Returns whether it succeeded, and the repositories
/// that used a sandvault 1 deploy key.
///
/// What the session says on standard error goes into the log, escaped and
/// up to a limit (the sandbox chooses how much), with a count on the
/// terminal; when the session fails, its last lines are shown as well.
fn fix_in_session(report: &mut Report, p: &crate::ProfileLine, old: &Path) -> (bool, Vec<String>) {
    use std::io::BufRead;
    const SCRIPT: &str = include_str!("../../../guest/migrate-fix.sh");
    /// More than the session needs to say about any workspace.
    const MAX_SAID: usize = 16 * 1024 * 1024;
    const MAX_LINE: u64 = 64 * 1024;
    let args: Vec<OsString> = vec![
        "/bin/bash".into(),
        "-c".into(),
        SCRIPT.into(),
        "sv2-migrate-fix".into(),
        old.as_os_str().to_owned(),
    ];
    let child = crate::session_command(p, &args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => {
            report.note(&format!("cannot run {}: {e}", crate::SUDO));
            return (false, Vec::new());
        }
    };
    // The sandbox writes this: as much as a list of repositories takes, and
    // the rest is read and dropped, so that the session is not held up. Read
    // beside standard error, so that neither fills while the other is read.
    let stdout = child.stdout.take().map(|mut stdout| {
        std::thread::spawn(move || {
            let mut text = Vec::new();
            let _ = (&mut stdout).take(64 * 1024).read_to_end(&mut text);
            let _ = std::io::copy(&mut stdout, &mut std::io::sink());
            text
        })
    });
    let (mut lines, mut kept, mut dropped) = (0usize, 0usize, 0usize);
    let mut last: std::collections::VecDeque<String> = std::collections::VecDeque::new();
    if let Some(stderr) = child.stderr.take() {
        let mut stderr = std::io::BufReader::new(stderr);
        let mut line = Vec::new();
        loop {
            // A line longer than this is taken in pieces: the sandbox could
            // send one without end.
            line.clear();
            match (&mut stderr).take(MAX_LINE).read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            if kept + line.len() > MAX_SAID {
                dropped += line.len();
                continue;
            }
            kept += line.len();
            lines += 1;
            let line = report::escaped(line.strip_suffix(b"\n").unwrap_or(&line));
            report.log(&format!("session: {line}"));
            report.progress(|| {
                format!(
                    "fixing the repositories: {} from the session",
                    count(lines, "line", "lines")
                )
            });
            if last.len() == SHOWN {
                last.pop_front();
            }
            last.push_back(line);
        }
    }
    let text = stdout.and_then(|t| t.join().ok()).unwrap_or_default();
    let status = match child.wait() {
        Ok(s) => s,
        Err(e) => {
            report.note(&format!("the session did not end cleanly: {e}"));
            return (false, Vec::new());
        }
    };
    report.erase();
    if dropped > 0 {
        report.log(&format!("session: ... and {dropped} more bytes, not kept"));
    }
    if !status.success() {
        let last: Vec<String> = last.into_iter().collect();
        report.list("the session ended with:", &last, true);
        crate::explain_call_failure(status);
    } else if lines > 0 {
        report.say(&format!(
            "the session said {}, which are in the log",
            count(lines, "line", "lines")
        ));
    }
    let mut repos: Vec<String> = String::from_utf8_lossy(&text)
        .lines()
        .filter_map(|l| l.strip_prefix("deploy-key "))
        .filter_map(github_repo)
        .collect();
    repos.sort();
    repos.dedup();
    (status.success(), repos)
}

/// Repair the whole workspace, and report what was skipped and what to do:
/// each path in the log, and on the terminal how many for each reason.
fn repair_workspace(
    report: &mut Report,
    ws: &OwnedFd,
    ws_path: &Path,
    user: &str,
    uid: u32,
    profile: &str,
) -> bool {
    let mut tick =
        |n: u64| report.progress(|| format!("repairing access: {} entries looked at", grouped(n)));
    let stats = repair::repair_with_hand_back(
        ws,
        ws_path,
        &[],
        (uid, user),
        profile,
        repair::What::Everything,
        &mut tick,
    );
    let stats = match stats {
        Ok(s) => s,
        Err(e) => {
            report.note(&format!("the moved files were not repaired: {e}"));
            return false;
        }
    };
    report.say(&format!(
        "repaired {}, already correct {}, skipped {}",
        grouped(stats.repaired),
        grouped(stats.unchanged),
        grouped(stats.skipped.len() as u64)
    ));
    repair::report_skipped(report, &stats, &hint);
    stats.skipped.is_empty()
}

pub fn run(req: &Request) -> ExitCode {
    match migrate(req) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(code) => code,
    }
}

fn migrate(req: &Request) -> Result<bool, ExitCode> {
    let fail = |e: String| crate::fail(&e);
    let (uid, user) = repair::current_user().map_err(fail)?;
    if !valid_host_user(&user) {
        return Err(fail(format!("unsupported user name '{user}'")));
    }
    let profile = req.profile.as_str();
    let home =
        crate::passwd_home().ok_or_else(|| fail("cannot find your home directory".into()))?;
    let cwd = std::env::current_dir().ok();
    let source =
        source_path(req.from.as_deref(), cwd.as_deref(), &home, &user, profile).map_err(fail)?;
    let v1 = source
        .file_name()
        .and_then(OsStr::to_str)
        .and_then(|n| v1_profile(n, &user));
    if v1 == Some(Some(sv2_common::DEFAULT_PROFILE.to_string())) && !req.explicit {
        return Err(fail(format!(
            "{} is the workspace of a sandvault 1 profile named 'default', which is not sandvault 1's default workspace (/Users/Shared/sv-{user}); say which sv2 profile it goes to: sv2 migrate PROFILE --from {}",
            source.display(),
            source.display()
        )));
    }
    let src = open_source(&source, uid).map_err(fail)?;
    let src_st = repair::fstat(src.as_raw_fd()).map_err(|e| fail(e.to_string()))?;
    if holds_home(&src_st, &home) {
        return Err(fail(format!(
            "{} is your home directory or holds it; give the sandvault 1 workspace",
            source.display()
        )));
    }
    if !looks_like_v1(src.as_raw_fd()) {
        return Err(fail(format!(
            "{} does not look like a sandvault 1 workspace: it has neither _sandvault nor SANDVAULT-README.md. Everything in it would move. {}",
            source.display(),
            Obelus("misplaced caravan")
        )));
    }
    // Never copied: the source has to be on the workspaces' volume.
    let root_dev = std::fs::metadata(WORKSPACE_ROOT)
        .map_err(|e| fail(format!("{WORKSPACE_ROOT}: {e} (is sandvault2 installed?)")))?
        .dev();
    if src_st.st_dev as u64 != root_dev as u64 {
        return Err(fail(format!(
            "{} is on another volume than {WORKSPACE_ROOT}. sv2 migrate moves files and never copies them; move the workspace to that volume first",
            source.display()
        )));
    }
    // The path as git and the sandbox see it, for what the move changes.
    let old = source
        .canonicalize()
        .map_err(|e| fail(format!("{}: {e}", source.display())))?;

    // Dropped, however the run ends, it says where the log is.
    let mut report = Report::open(&home, &format!("migrate-{profile}")).map_err(fail)?;
    if let Some(path) = report.path() {
        eprintln!("sv2: the details of this run go to {}", path.display());
    }
    let ws_path = PathBuf::from(workspace_path(&user, profile));
    report.log(&format!(
        "sv2 migrate{}: from {} into the sv2 profile '{profile}' ({})",
        if req.dry_run { " --dry-run" } else { "" },
        old.display(),
        ws_path.display()
    ));
    let report = &mut report;
    let (v1, user) = (v1.as_ref(), user.as_str());
    match v1 {
        Some(v1) => {
            let account = v1_account(user, v1);
            if let Some(v1_uid) = repair::uid_of(&account) {
                if has_processes(v1_uid).map_err(|e| report.fail(&e))? {
                    if req.dry_run {
                        report.note(&format!(
                            "processes of the sandvault 1 account {account} are running; sv2 migrate will ask to stop them"
                        ));
                    } else {
                        stop_v1(&account, v1_uid, uid)?;
                        report.log(&format!("stopped the processes of {account}"));
                    }
                }
            }
        }
        None => report.note(&format!(
            "{} is not named like a sandvault 1 workspace (sv-{user} or sv-{user}-PROFILE), so nothing checks that its sandbox is stopped",
            old.display()
        )),
    }

    let profiles = crate::list_profiles()?;
    let existing = profiles.iter().find(|p| p.name == profile);
    if existing.is_none() && req.dry_run {
        report.say(&format!("would create the sv2 profile '{profile}'"));
    } else if existing.is_none() {
        report.note(&format!("creating the sv2 profile '{profile}'"));
        crate::call("profile-add", &[profile])?;
        repair::after_profile_add(profile);
    }
    let p = if existing.is_some() || !req.dry_run {
        let p = crate::list_profiles()?
            .into_iter()
            .find(|p| p.name == profile)
            .ok_or_else(|| report.fail("the helper did not list the profile it just created"))?;
        if p.state != "active" {
            return Err(report.fail(&format!(
                "profile '{profile}' is {}; finish with: sv2 profile {} {profile}",
                p.state,
                if p.state == "removing" {
                    "remove"
                } else {
                    "add"
                }
            )));
        }
        Some(p)
    } else {
        None
    };
    let ws = match &p {
        Some(_) => Some(repair::open_workspace(user, uid, profile).map_err(|e| report.fail(&e))?),
        None => None,
    };

    let entries =
        plan(src.as_raw_fd(), ws.as_ref().map(AsRawFd::as_raw_fd)).map_err(|e| report.fail(&e))?;
    let (src_shown, ws_shown) = (old.display(), ws_path.display());
    let mut moves = Vec::new();
    let (mut exists, mut left) = (Vec::new(), Vec::new());
    for (name, f) in &entries {
        match f {
            Fate::Move => moves.push(name),
            Fate::Exists => exists.push(shown(name)),
            Fate::LeftBehind(why) => left.push(format!("{} ({why})", shown(name))),
        }
    }
    let names: Vec<String> = moves.iter().map(|n| shown(n)).collect();
    report.list(
        &format!(
            "{} {} from {src_shown} into {ws_shown}:",
            if req.dry_run { "would move" } else { "moving" },
            count(moves.len(), "entry", "entries")
        ),
        &names,
        false,
    );
    report.list(
        &format!(
            "skipped {}: {ws_shown} already has an entry of that name; nothing is replaced:",
            count(exists.len(), "entry", "entries")
        ),
        &exists,
        false,
    );
    report.list(
        &format!(
            "left in {src_shown}: {}",
            count(left.len(), "entry", "entries")
        ),
        &left,
        false,
    );
    let marker = home.join(STATE).join(profile);

    // Before anything moves: every directory that would move is the host
    // user's.
    let move_paths: Vec<PathBuf> = moves
        .iter()
        .map(|n| old.join(OsStr::from_bytes(n.to_bytes())))
        .collect();
    report.progress(|| "checking who owns the directories to move".to_string());
    let foreign = foreign_directory(&move_paths, uid).map_err(|e| report.fail(&e))?;
    report.erase();
    if let Some(dir) = foreign {
        let account = v1.map_or_else(|| "sandvault-USER".to_string(), |v1| v1_account(user, v1));
        let msg = format!(
            "{dir:?} belongs to another account, and so may other directories: sandvault 1's sandbox made them. sv --fix-permissions from before this release leaves directories alone. Make them yours, with sandvault 1's sandbox stopped: sudo find {} -type d -user {account} -exec /usr/sbin/chown -h {user} {{}} + ; then run this again. {}",
            old.display(),
            Obelus("stubborn burrow")
        );
        if !req.dry_run {
            return Err(report.fail(&msg));
        }
        report.note(&msg);
    }

    let mut ok = true;
    if req.dry_run {
        if moves.is_empty() {
            report.say("nothing to move");
        }
    } else if let (Some(p), Some(ws)) = (&p, &ws) {
        if !moves.is_empty() {
            // Before the first rename: a run that stops after it has the
            // rest to finish.
            let write = || -> std::io::Result<()> {
                std::fs::create_dir_all(home.join(STATE))?;
                std::fs::write(&marker, format!("{}\n", old.display()))
            };
            write().map_err(|e| report.fail(&format!("cannot write {}: {e}", marker.display())))?;
        }
        let (mut moved, attempted) = (0, moves.len());
        let (mut appeared, mut failed) = (Vec::new(), Vec::new());
        for (i, name) in moves.into_iter().enumerate() {
            report.progress(|| format!("moving {} of {attempted}", i + 1));
            match rename_excl(src.as_raw_fd(), ws.as_raw_fd(), name) {
                Ok(()) => {
                    moved += 1;
                    report.log(&format!("moved {}", shown(name)));
                }
                Err(e) if e.raw_os_error() == Some(libc::EEXIST) => appeared.push(shown(name)),
                Err(e) => failed.push(format!("{}: {e}", shown(name))),
            }
        }
        report.erase();
        if attempted > 0 {
            report.say(&format!(
                "moved {} from {src_shown} into {ws_shown}",
                count(moved, "entry", "entries")
            ));
        }
        report.list(
            &format!(
                "skipped {}: it appeared in {ws_shown} meanwhile",
                count(appeared.len(), "entry", "entries")
            ),
            &appeared,
            false,
        );
        if !failed.is_empty() {
            report.list(
                &format!(
                    "could not move {}. {}",
                    count(failed.len(), "entry", "entries"),
                    Obelus("reluctant porter")
                ),
                &failed,
                true,
            );
            ok = false;
        }
        if marker.exists() {
            report.say(&format!("repairing access to the files in {ws_shown}"));
            ok &= repair_workspace(report, ws, &ws_path, user, uid, profile);
            report.say(&format!(
                "fixing worktrees and sandvault 1 deploy-key settings, in a session of '{profile}'"
            ));
            let (fixed, repos) = fix_in_session(report, p, &old);
            if !repos.is_empty() {
                report.say(
                    "These repositories used a sandvault 1 deploy key, which was not moved (this list comes from the sandbox):",
                );
                for r in &repos {
                    report.say(&format!("    sv2 deploy-key --profile {profile} {r}"));
                }
                report.say(
                    "Check each against what you expect before running it; add --write for a key that may push.",
                );
            }
            if fixed {
                if let Err(e) = std::fs::remove_file(&marker) {
                    report.note(&format!("cannot remove {}: {e}", marker.display()));
                }
            } else {
                report.note(
                    "the session that fixes the repositories did not finish; run this command again to finish it",
                );
                ok = false;
            }
        } else {
            report.say("nothing to move");
        }
    }

    let overlay_home = home.join(crate::home::SOURCE);
    ok &= overlay::from_v1(report, &src, &old, &overlay_home, v1, req.dry_run);
    if let (false, Some(v1)) = (req.dry_run, v1) {
        report.say(&format!(
            "Not carried over: agent logins (log in again in a session), sandvault 1 deploy keys, and the sandvault 1 sandbox home (/Users/{}). See \"Moving from sv\" in README-SV2.md.",
            v1_account(user, v1)
        ));
    }
    Ok(ok)
}

/// The copy of sandvault 1's `user/` into `~/.config/sandvault2/home`.
///
/// sandvault 1 copied `user/` into its sandbox home at every session; sv2
/// copies `~/.config/sandvault2/home` into the home of every profile. So
/// the one becomes the other, but `user/` could be written by sandvault 1's
/// sandbox, and the overlay goes to every sandbox with links followed: a
/// planted link to `~/.ssh/id_ed25519` would hand over the host's key. So:
///
/// - Only regular files with one link, and directories, are copied. Each
///   is opened without following a link, and checked on the descriptor.
///   Links, files with more names, and anything else are skipped and listed.
/// - `.git` is not copied: in every sandbox home it would make the whole
///   home a work tree of that repository.
/// - Nothing in the overlay is replaced. A file that is there with other
///   contents is listed.
/// - Only sandvault 1's default profile is copied. sandvault 1 had a
///   `user/` for each profile; sv2 has one overlay for all. For another
///   profile what differs is listed and nothing is copied.
mod overlay {
    use super::*;

    /// Deeper than any configuration.
    const MAX_DEPTH: usize = 24;
    /// Larger than any configuration file; and the sandbox chose the size.
    const MAX_SIZE: u64 = 16 * 1024 * 1024;
    pub const GIT_REASON: &str = "a repository's .git: in every sandbox home it would make the whole home a work tree of that repository";

    #[derive(Debug, Default, PartialEq, Eq)]
    pub struct Outcome {
        /// Not in the overlay; copied, or to be.
        pub new: Vec<PathBuf>,
        /// In the overlay with the same contents.
        pub same: u64,
        /// In the overlay with other contents, or not as a file.
        pub conflicts: Vec<(PathBuf, String)>,
        /// Not copied, and why.
        pub skipped: Vec<(PathBuf, String)>,
        /// What could not be read or written.
        pub failed: Vec<(PathBuf, String)>,
    }

    /// Walk the open directory `src`, which corresponds to `dest`. With
    /// `copy`, new files and directories are made in `dest`.
    pub fn walk(src: RawFd, dest: &Path, rel: &Path, depth: usize, copy: bool, out: &mut Outcome) {
        let mut names = match repair::list(src) {
            Ok(n) => n,
            Err(e) => return out.failed.push((rel.to_path_buf(), e.to_string())),
        };
        names.sort();
        for name in names {
            let bytes = name.to_bytes();
            let path = rel.join(OsStr::from_bytes(bytes));
            match std::str::from_utf8(bytes) {
                Ok(s) if !s.contains(['\t', '\n']) => {}
                _ => {
                    out.skipped.push((
                        path,
                        "its name is not UTF-8 or has a tab or a newline, which the overlay cannot hold".into(),
                    ));
                    continue;
                }
            }
            if bytes == b".git" {
                out.skipped.push((path, GIT_REASON.into()));
                continue;
            }
            let st = match repair::lstat_at(src, &name) {
                Ok(st) => st,
                Err(e) => {
                    out.failed.push((path, e.to_string()));
                    continue;
                }
            };
            let target = dest.join(OsStr::from_bytes(bytes));
            match st.st_mode & libc::S_IFMT {
                libc::S_IFDIR => dir(src, &name, &target, &path, depth, copy, out),
                libc::S_IFREG => file(src, &name, &target, path, copy, out),
                libc::S_IFLNK => out.skipped.push((
                    path,
                    "a symbolic link: none is copied from a directory sandvault 1's sandbox could write".into(),
                )),
                _ => out
                    .skipped
                    .push((path, "not a regular file or a directory".into())),
            }
        }
    }

    fn dir(
        src: RawFd,
        name: &CString,
        target: &Path,
        path: &Path,
        depth: usize,
        copy: bool,
        out: &mut Outcome,
    ) {
        if depth >= MAX_DEPTH {
            return out
                .skipped
                .push((path.to_path_buf(), "nested too deeply".into()));
        }
        let fd = match repair::open_at(src, name, true) {
            Ok(fd) => fd,
            Err(e) => return out.failed.push((path.to_path_buf(), e.to_string())),
        };
        // Not followed: a link of the user's there may lead anywhere in the
        // user's home, such as ~/.ssh, and new names would be written there.
        match std::fs::symlink_metadata(target) {
            Ok(m) if m.is_dir() => {}
            Ok(m) if m.is_symlink() => {
                return out.conflicts.push((
                    path.to_path_buf(),
                    "the overlay has a symbolic link of that name, which is not followed".into(),
                ))
            }
            Ok(_) => {
                return out.conflicts.push((
                    path.to_path_buf(),
                    "the overlay has something of that name that is not a directory".into(),
                ))
            }
            Err(_) if copy => {
                let mode =
                    repair::fstat(fd.as_raw_fd()).map_or(0o700, |st| (st.st_mode as u32) & 0o755);
                if let Err(e) = std::fs::DirBuilder::new().mode(mode).create(target) {
                    return out.failed.push((path.to_path_buf(), e.to_string()));
                }
            }
            Err(_) => {}
        }
        walk(fd.as_raw_fd(), target, path, depth + 1, copy, out);
    }

    fn file(
        src: RawFd,
        name: &CString,
        target: &Path,
        path: PathBuf,
        copy: bool,
        out: &mut Outcome,
    ) {
        let fd = match repair::open_at(src, name, false) {
            Ok(fd) => fd,
            Err(e) => return out.failed.push((path, e.to_string())),
        };
        // The name may be something else by now: only the descriptor counts.
        let st = match repair::fstat(fd.as_raw_fd()) {
            Ok(st) => st,
            Err(e) => return out.failed.push((path, e.to_string())),
        };
        if st.st_mode & libc::S_IFMT != libc::S_IFREG {
            return out
                .skipped
                .push((path, "it changed while being examined".into()));
        }
        if st.st_nlink > 1 {
            return out.skipped.push((
                path,
                "it has more than one hard link: its other name could be any file of yours".into(),
            ));
        }
        if st.st_size as u64 > MAX_SIZE {
            return out.skipped.push((
                path,
                "larger than 16 MB, which is no configuration file".into(),
            ));
        }
        // SAFETY: the descriptor is ours, and the File takes it over.
        let mut f = unsafe { std::fs::File::from_raw_fd(fd_into_raw(fd)) };
        let mut data = Vec::new();
        if let Err(e) = (&mut f).take(MAX_SIZE + 1).read_to_end(&mut data) {
            return out.failed.push((path, e.to_string()));
        }
        // It may have grown since it was looked at.
        if data.len() as u64 > MAX_SIZE {
            return out.skipped.push((
                path,
                "larger than 16 MB, which is no configuration file".into(),
            ));
        }
        match std::fs::symlink_metadata(target) {
            Ok(m) if m.is_file() => match std::fs::read(target) {
                Ok(have) if have == data => out.same += 1,
                Ok(_) => out
                    .conflicts
                    .push((path, "the overlay has a different file of that name".into())),
                Err(e) => out.failed.push((path, e.to_string())),
            },
            Ok(_) => out.conflicts.push((
                path,
                "the overlay has something of that name that is not a file".into(),
            )),
            Err(_) if copy => {
                let mode = (st.st_mode as u32) & 0o755;
                let written = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(mode)
                    .open(target)
                    .and_then(|mut t| std::io::Write::write_all(&mut t, &data));
                match written {
                    Ok(()) => out.new.push(path),
                    Err(e) => out.failed.push((path, e.to_string())),
                }
            }
            Err(_) => out.new.push(path),
        }
    }

    fn fd_into_raw(fd: OwnedFd) -> RawFd {
        std::os::fd::IntoRawFd::into_raw_fd(fd)
    }

    /// The copy, or the comparison, for a migration from `src` (the open
    /// sandvault 1 workspace at `old`). `v1` is its sandvault 1 profile.
    /// Returns whether nothing failed.
    pub fn from_v1(
        report: &mut Report,
        src: &OwnedFd,
        old: &Path,
        overlay: &Path,
        v1: Option<&Option<String>>,
        dry_run: bool,
    ) -> bool {
        let user_c = CString::new("user").expect("no NUL");
        let shown_overlay = crate::home::SOURCE_SHOWN;
        let fd = match repair::open_at(src.as_raw_fd(), &user_c, true) {
            Ok(fd) => fd,
            Err(e) if e.raw_os_error() == Some(libc::ENOENT) => return true,
            Err(e) => {
                report.say(&format!("{}/user was not looked at: {e}", old.display()));
                return true;
            }
        };
        let default = matches!(v1, Some(None));
        let copy = default && !dry_run;
        if copy {
            if let Err(e) = std::fs::create_dir_all(overlay) {
                report.note(&format!("cannot create {}: {e}", overlay.display()));
                return false;
            }
        }
        let mut out = Outcome::default();
        walk(fd.as_raw_fd(), overlay, Path::new(""), 0, copy, &mut out);
        let user_dir = old.join("user");
        let why = |items: &[(PathBuf, String)]| -> Vec<String> {
            items
                .iter()
                .map(|(p, why)| format!("{p:?}: {why}"))
                .collect()
        };
        if default {
            let new: Vec<String> = out.new.iter().map(|p| format!("{p:?}")).collect();
            let title = format!(
                "{} {} from {} into {shown_overlay}{}",
                if dry_run { "would copy" } else { "copied" },
                count(out.new.len(), "file", "files"),
                user_dir.display(),
                if out.same > 0 {
                    format!(" ({} already there)", grouped(out.same))
                } else {
                    String::new()
                },
            );
            if new.is_empty() {
                report.say(&title);
            }
            report.list(&format!("{title}:"), &new, false);
            if !out.new.is_empty() {
                report.say(&format!(
                    "sandvault 1's sandbox could write {}: look over what {} (each file is listed in the log) before your next sv2 session, which copies {shown_overlay} into the sandbox home of every profile.",
                    user_dir.display(),
                    if dry_run { "would be copied" } else { "was copied" }
                ));
            }
            report.list(
                &format!(
                    "not copied, because {shown_overlay} has its own: {}",
                    count(out.conflicts.len(), "file", "files")
                ),
                &why(&out.conflicts),
                false,
            );
        } else {
            let mut differs: Vec<String> = out
                .new
                .iter()
                .map(|p| format!("{p:?}: only in {}", user_dir.display()))
                .collect();
            differs.extend(why(&out.conflicts));
            let title = format!(
                "{} was not copied: only sandvault 1's default profile's is, and sv2 has one {shown_overlay} for every profile. How it differs:",
                user_dir.display()
            );
            if differs.is_empty() {
                report.say(&format!("{title} not at all: every file is the same"));
            }
            report.list(&title, &differs, false);
        }
        report.list(
            &format!("left out: {}", count(out.skipped.len(), "entry", "entries")),
            &why(&out.skipped),
            false,
        );
        if !out.failed.is_empty() {
            let failed: Vec<String> = out
                .failed
                .iter()
                .map(|(p, e)| format!("{}/{}: {e}", user_dir.display(), p.display()))
                .collect();
            report.list(
                &format!(
                    "{} could not be read or written:",
                    count(failed.len(), "entry", "entries")
                ),
                &failed,
                true,
            );
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_y_or_yes_stops_sandvault_1() {
        for yes in ["y", "Y", "yes", "YES", " yes\n", "y\n"] {
            assert!(is_yes(yes), "{yes:?}");
        }
        for no in ["", "\n", "n", "no", "yep", "ye", "y es", "sure"] {
            assert!(!is_yes(no), "{no:?}");
        }
    }

    #[test]
    fn workspace_names_of_sandvault_1() {
        assert_eq!(v1_profile("sv-pat", "pat"), Some(None));
        assert_eq!(v1_profile("sv-pat-work", "pat"), Some(Some("work".into())));
        assert_eq!(
            v1_profile("sv-pat-default", "pat"),
            Some(Some("default".into()))
        );
        for other in [
            "sv-patricia",
            "sv-pat-",
            "sv-pat-Work",
            "sv-pat-a-b",
            "pat",
            "sv-bob",
        ] {
            assert_eq!(v1_profile(other, "pat"), None, "{other}");
        }
        assert_eq!(v1_account("pat", &None), "sandvault-pat");
        assert_eq!(
            v1_account("pat", &Some("work".into())),
            "sandvault-pat-work"
        );
    }

    #[test]
    fn the_source_by_default_and_as_given() {
        let src = |from: Option<&str>, profile: &str| {
            source_path(
                from.map(OsStr::new),
                Some(Path::new("/Users/pat")),
                Path::new("/Users/pat"),
                "pat",
                profile,
            )
        };
        assert_eq!(
            src(None, "default"),
            Ok(PathBuf::from("/Users/Shared/sv-pat"))
        );
        assert_eq!(
            src(None, "work"),
            Ok(PathBuf::from("/Users/Shared/sv-pat-work"))
        );
        assert_eq!(
            src(Some("old/./sv-pat"), "x"),
            Ok(PathBuf::from("/Users/pat/old/sv-pat"))
        );
        assert!(src(Some("/Users/Shared/../pat"), "x").is_err());
        assert!(src(Some("/"), "x").is_err());
        assert!(src(Some("/Users/sv2/pat/work"), "x").is_err());
        assert!(src(Some("/Users/sv2"), "x").is_err());
        // The home, or what holds it.
        for home in ["/Users/pat", "/Users/pat/", "/Users", "."] {
            let e = src(Some(home), "x").unwrap_err();
            assert!(e.contains("home directory"), "{home}: {e}");
        }
        assert!(src(Some("/Users/pat/old-sv-pat"), "x").is_ok());
    }

    /// A scratch directory for one test, removed afterwards.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(tag: &str) -> Scratch {
            let p = std::env::temp_dir().join(format!("sv2-migrate-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Scratch(p.canonicalize().unwrap())
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn me() -> u32 {
        // SAFETY: getuid cannot fail.
        unsafe { libc::getuid() }
    }

    #[test]
    fn the_source_must_be_a_directory_of_yours() {
        let s = Scratch::new("source");
        let dir = s.0.join("sv-pat");
        std::fs::create_dir(&dir).unwrap();
        assert!(open_source(&dir, me()).is_ok());

        std::os::unix::fs::symlink(&dir, s.0.join("link")).unwrap();
        let e = open_source(&s.0.join("link"), me()).unwrap_err();
        assert!(e.contains("symbolic link"), "{e}");

        std::fs::write(s.0.join("file"), "").unwrap();
        let e = open_source(&s.0.join("file"), me()).unwrap_err();
        assert!(e.contains("not a directory"), "{e}");

        let e = open_source(&s.0.join("missing"), me()).unwrap_err();
        assert!(e.contains("missing"), "{e}");

        // Root's, as a directory someone else made in /Users/Shared would
        // be someone else's.
        let e = open_source(Path::new("/usr"), me()).unwrap_err();
        assert!(e.contains("does not belong to you"), "{e}");
    }

    #[test]
    fn the_home_and_what_holds_it_are_known_by_identity() {
        let s = Scratch::new("home");
        let home = s.0.join("Users/pat");
        std::fs::create_dir_all(&home).unwrap();
        let st = |p: &Path| repair::fstat(open_source(p, me()).unwrap().as_raw_fd()).unwrap();
        assert!(holds_home(&st(&home), &home));
        assert!(holds_home(&st(&s.0.join("Users")), &home));
        // By another name: a link to it.
        std::os::unix::fs::symlink(&home, s.0.join("alias")).unwrap();
        let other = std::fs::canonicalize(s.0.join("alias")).unwrap();
        assert!(holds_home(&st(&other), &home));
        let inside = home.join("old-sv-pat");
        std::fs::create_dir(&inside).unwrap();
        assert!(!holds_home(&st(&inside), &home));
    }

    #[test]
    fn only_a_directory_shaped_like_a_sandvault_1_workspace_moves() {
        let s = Scratch::new("shape");
        let fd = open_source(&s.0, me()).unwrap();
        assert!(!looks_like_v1(fd.as_raw_fd()));
        std::fs::write(s.0.join("SANDVAULT-README.md"), "").unwrap();
        assert!(looks_like_v1(fd.as_raw_fd()));
    }

    #[test]
    fn a_directory_of_another_account_is_found() {
        let s = Scratch::new("foreign");
        let mine = s.0.join("repo/.git");
        std::fs::create_dir_all(&mine).unwrap();
        assert_eq!(foreign_directory(&[s.0.join("repo")], me()), Ok(None));
        assert_eq!(foreign_directory(&[], me()), Ok(None));
        // Under another UID everything here is someone else's.
        let other = me() + 1;
        assert_eq!(
            foreign_directory(&[s.0.join("repo")], other),
            Ok(Some(s.0.join("repo")))
        );
        // A link to a directory is not followed.
        std::os::unix::fs::symlink("/usr", s.0.join("link")).unwrap();
        assert_eq!(foreign_directory(&[s.0.join("link")], me()), Ok(None));
        // Root's, as one the sandbox could not have made is: found.
        assert_eq!(
            foreign_directory(&[PathBuf::from("/usr/share/man")], me()),
            Ok(Some(PathBuf::from("/usr/share/man")))
        );
    }

    #[test]
    fn sandvault_1s_own_entries_stay() {
        for name in ["_sandvault", "SANDVAULT-README.md", "user", "_tests"] {
            assert!(
                matches!(fate(name.as_bytes(), true, false), Fate::LeftBehind(_)),
                "{name}"
            );
            assert!(matches!(
                fate(name.as_bytes(), false, true),
                Fate::LeftBehind(_)
            ));
        }
        assert_eq!(
            fate(b"tmp.AbC123xYz0", true, false),
            Fate::LeftBehind(MKTEMP_REASON)
        );
        // Only a directory of that shape, and only that shape.
        assert_eq!(fate(b"tmp.AbC123xYz0", false, false), Fate::Move);
        for name in [
            "tmp.short",
            "tmp.AbC123xYz0x",
            "tmp.AbC123-Yz0",
            "Tmp.AbC123xYz0",
        ] {
            assert_eq!(fate(name.as_bytes(), true, false), Fate::Move, "{name}");
        }
        assert_eq!(fate(b"repos", true, false), Fate::Move);
        assert_eq!(fate(b"repos", true, true), Fate::Exists);
        assert_eq!(fate(b"_sandvault2", true, false), Fate::Move);
    }

    #[test]
    fn entries_move_without_replacing_anything() {
        let s = Scratch::new("move");
        let (src, ws) = (s.0.join("src"), s.0.join("ws"));
        for d in [&src, &ws] {
            std::fs::create_dir(d).unwrap();
        }
        std::fs::write(src.join("a"), "a").unwrap();
        std::fs::write(src.join("both"), "from v1").unwrap();
        std::fs::write(ws.join("both"), "already here").unwrap();
        std::os::unix::fs::symlink("/etc/passwd", src.join("link")).unwrap();
        std::fs::create_dir(src.join("_sandvault")).unwrap();
        let open = |p: &Path| open_source(p, me()).unwrap();
        let (sfd, wfd) = (open(&src), open(&ws));
        let entries = plan(sfd.as_raw_fd(), Some(wfd.as_raw_fd())).unwrap();
        let fates: Vec<(String, &Fate)> = entries
            .iter()
            .map(|(n, f)| (n.to_str().unwrap().to_string(), f))
            .collect();
        assert_eq!(
            fates,
            [
                ("_sandvault".into(), &Fate::LeftBehind(LEFT_BEHIND[0].1)),
                ("a".into(), &Fate::Move),
                ("both".into(), &Fate::Exists),
                ("link".into(), &Fate::Move),
            ]
        );
        for (name, f) in &entries {
            if *f == Fate::Move {
                rename_excl(sfd.as_raw_fd(), wfd.as_raw_fd(), name).unwrap();
            }
        }
        // The link moved as a link; nothing was replaced.
        assert!(ws.join("link").symlink_metadata().unwrap().is_symlink());
        assert_eq!(
            std::fs::read_to_string(ws.join("both")).unwrap(),
            "already here"
        );
        assert_eq!(
            std::fs::read_to_string(src.join("both")).unwrap(),
            "from v1"
        );
        let both = CString::new("both").unwrap();
        let e = rename_excl(sfd.as_raw_fd(), wfd.as_raw_fd(), &both).unwrap_err();
        assert_eq!(e.raw_os_error(), Some(libc::EEXIST));
        // Again: nothing more to move.
        let again = plan(sfd.as_raw_fd(), Some(wfd.as_raw_fd())).unwrap();
        assert!(again.iter().all(|(_, f)| *f != Fate::Move), "{again:?}");
    }

    #[test]
    fn a_remote_becomes_a_repository_name_or_nothing() {
        for url in [
            "git@github.com:owner/repo.git",
            "ssh://git@github.com/owner/repo.git",
            "https://github.com/owner/repo",
            "https://github.com/owner/repo.git/",
        ] {
            assert_eq!(github_repo(url), Some("owner/repo".into()), "{url}");
        }
        for url in [
            "",
            "git@gitlab.com:owner/repo.git",
            "git@github.com:owner/repo;rm -rf ~",
            "git@github.com:owner/sub/repo",
            "git@github.com:-owner/repo",
            "https://github.com.evil.example/owner/repo",
        ] {
            assert_eq!(github_repo(url), None, "{url}");
        }
    }

    #[test]
    fn what_the_repair_skips_comes_with_what_to_do() {
        assert!(hint(repair::HARD_LINKED).is_some());
        assert!(hint(&format!("{} (UID 601)", repair::OTHER_ACCOUNT)).is_some());
        assert!(hint("it is on another volume").is_none());
    }

    /// A v1 `user/` and an overlay, side by side.
    fn overlay_fixture(s: &Scratch) -> (PathBuf, PathBuf) {
        let (user, dest) = (s.0.join("user"), s.0.join("overlay"));
        std::fs::create_dir_all(user.join(".config/tool")).unwrap();
        std::fs::create_dir_all(user.join(".git")).unwrap();
        std::fs::create_dir_all(user.join(".config/tool/.git")).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(user.join(".zshrc"), "zshrc").unwrap();
        std::fs::write(user.join(".zprofile"), "zprofile").unwrap();
        std::fs::write(user.join(".config/tool/conf"), "conf").unwrap();
        std::fs::write(user.join(".git/HEAD"), "ref").unwrap();
        // Planted: links to the host's files, and a second name for one.
        let secret = s.0.join("secret");
        std::fs::write(&secret, "private key").unwrap();
        std::os::unix::fs::symlink(&secret, user.join("id_ed25519")).unwrap();
        std::os::unix::fs::symlink(&s.0, user.join("up")).unwrap();
        std::fs::hard_link(&secret, user.join("hard")).unwrap();
        // The user's own link in the overlay, to a directory of theirs: it
        // is not followed, and nothing is written where it leads.
        std::fs::create_dir_all(user.join(".ssh")).unwrap();
        std::fs::write(user.join(".ssh/rc"), "planted").unwrap();
        std::fs::create_dir_all(s.0.join("real-ssh")).unwrap();
        std::os::unix::fs::symlink(s.0.join("real-ssh"), dest.join(".ssh")).unwrap();
        // Already in the overlay: one the same, one different.
        std::fs::write(dest.join(".zshrc"), "zshrc").unwrap();
        std::fs::write(user.join(".gitconfig"), "v1's").unwrap();
        std::fs::write(dest.join(".gitconfig"), "mine").unwrap();
        (user, dest)
    }

    fn walked(user: &Path, dest: &Path, copy: bool) -> overlay::Outcome {
        let fd = open_source(user, me()).unwrap();
        let mut out = overlay::Outcome::default();
        overlay::walk(fd.as_raw_fd(), dest, Path::new(""), 0, copy, &mut out);
        out
    }

    fn names(items: &[(PathBuf, String)]) -> Vec<String> {
        items.iter().map(|(p, _)| p.display().to_string()).collect()
    }

    #[test]
    fn the_overlay_gets_files_and_directories_and_nothing_else() {
        let s = Scratch::new("overlay");
        let (user, dest) = overlay_fixture(&s);
        let looked = walked(&user, &dest, false);
        assert!(!dest.join(".zprofile").exists(), "a look copies nothing");

        let out = walked(&user, &dest, true);
        assert_eq!(out.new, looked.new);
        assert_eq!(
            out.new,
            [".config/tool/conf", ".zprofile"].map(PathBuf::from)
        );
        assert_eq!(out.same, 1);
        assert_eq!(names(&out.conflicts), [".gitconfig", ".ssh"]);
        assert!(!s.0.join("real-ssh/rc").exists());
        assert_eq!(
            names(&out.skipped),
            [".config/tool/.git", ".git", "hard", "id_ed25519", "up"]
        );
        assert!(out.skipped[1].1.contains("work tree"), "{:?}", out.skipped);
        assert!(out.failed.is_empty(), "{:?}", out.failed);
        assert_eq!(
            std::fs::read_to_string(dest.join(".zprofile")).unwrap(),
            "zprofile"
        );
        assert_eq!(
            std::fs::read_to_string(dest.join(".config/tool/conf")).unwrap(),
            "conf"
        );
        assert_eq!(
            std::fs::read_to_string(dest.join(".gitconfig")).unwrap(),
            "mine"
        );
        for planted in ["id_ed25519", "up", "hard", ".git"] {
            assert!(dest.join(planted).symlink_metadata().is_err(), "{planted}");
        }

        // Again: all there, nothing new, nothing replaced.
        let again = walked(&user, &dest, true);
        assert!(again.new.is_empty(), "{:?}", again.new);
        assert_eq!(again.same, 3);
    }

    #[test]
    fn modes_lose_write_for_others_and_set_id_bits() {
        use std::os::unix::fs::PermissionsExt;
        let s = Scratch::new("modes");
        let (user, dest) = (s.0.join("user"), s.0.join("overlay"));
        std::fs::create_dir_all(user.join("bin")).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(user.join("bin/tool"), "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(
            user.join("bin/tool"),
            std::fs::Permissions::from_mode(0o6777),
        )
        .unwrap();
        walked(&user, &dest, true);
        // Whatever the umask takes away besides.
        let mode = std::fs::metadata(dest.join("bin/tool")).unwrap().mode() & 0o7777;
        assert_eq!(mode & 0o7022, 0, "{mode:o}");
        assert_eq!(mode & 0o100, 0o100, "{mode:o}");
    }
}

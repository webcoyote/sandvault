//! `sv2 profile migrate [PROFILE] [--from PATH] [--dry-run]`: move a sandvault 1
//! (`sv`) workspace into an sv2 profile.
//!
//! sandvault 1 keeps a profile's work in `/Users/Shared/sv-USER` (its
//! default profile) or `/Users/Shared/sv-USER-PROFILE`; sv2 in
//! `/Users/sandvault/USER/PROFILE`. A real workspace holds about a million files,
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
//! - **What was moved is repaired** as `sv2 profile repair` would, over the whole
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
//! This is the second place, after `sv2 profile repair`, where `sv2` works in a
//! workspace (docs/SANDVAULT2.md, "The rule the design follows"). It reads
//! only the names at the top of the two directories and renames them; it
//! opens no file in either, beyond what `sv2 profile repair` does and the copy of
//! `user/`, which reads without following links (review guidelines, §1).

use std::ffi::{CString, OsStr, OsString};
use std::io::Read;
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};
use std::process::{ExitCode, Stdio};
use std::time::Instant;

use sv2_common::Error;
use sv2_common::{valid_host_user, valid_profile, workspace_path, Obelus, WORKSPACE_ROOT};

use crate::report::{
    self, count, grouped, some_of, Item, Look, Mark, Report, Stream, Text, LAST_LINES,
};
use crate::{accounts, repair};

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

/// What `sv2 profile migrate` was asked.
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

/// What every sandvault 1 account's name starts with.
const V1_ACCOUNT_PREFIX: &str = "sandvault-";

/// sandvault 1's account for a profile.
fn v1_account(user: &str, profile: &Option<String>) -> String {
    match profile {
        None => format!("{V1_ACCOUNT_PREFIX}{user}"),
        Some(p) => format!("{V1_ACCOUNT_PREFIX}{user}-{p}"),
    }
}

/// What a sandvault 1 workspace of `user` is called, for a message that
/// refuses something else given with `--from`.
fn v1_example(user: &str) -> String {
    format!(
        "A sandvault 1 workspace is {V1_ROOT}/sv-{user}, or {V1_ROOT}/sv-{user}-PROFILE for a profile: give that with --from."
    )
}

/// The source, as an absolute path checked as text: named with `--from`, or
/// the sandvault 1 workspace of the profile of the same name.
fn source_path(
    from: Option<&OsStr>,
    cwd: Option<&Path>,
    home: &Path,
    user: &str,
    profile: &str,
) -> Result<PathBuf, Error> {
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
        cwd.ok_or_else(|| {
            Error::new(
                "cannot find the current directory",
                Obelus("timid umbrella"),
            )
        })?
        .join(given)
    };
    let mut clean = PathBuf::from("/");
    for c in abs.components() {
        match c {
            Component::RootDir | Component::CurDir => {}
            Component::Normal(p) => clean.push(p),
            Component::ParentDir | Component::Prefix(_) => {
                return Err(Error::new(
                    "the path must not contain '..'",
                    Obelus("sluggish chinchilla"),
                ));
            }
        }
    }
    if clean == Path::new("/") {
        return Err(Error::new(
            "the source cannot be /",
            Obelus("gleeful armadillo"),
        ));
    }
    // Everything in it would move: a slip of the keyboard must not move
    // the user's home.
    if home.starts_with(&clean) {
        return Err(Error::new(
            format!(
                "{} is your home directory or holds it, not a sandvault 1 workspace. {}",
                clean.display(),
                v1_example(user)
            ),
            Obelus("crestfallen albatross"),
        ));
    }
    // A sandvault 1 sandbox home, /Users/sandvault-USER[-PROFILE], or a
    // place in it: an easy slip, since the account is what `sv` names. It
    // is not the host user's, and what moves is the workspace, whose name
    // follows from the account's.
    let mut parts = clean.components().skip(1);
    if let (Some(Component::Normal(users)), Some(Component::Normal(account))) =
        (parts.next(), parts.next())
    {
        if let Some(rest) = account
            .to_str()
            .filter(|_| users == "Users")
            .and_then(|a| a.strip_prefix(V1_ACCOUNT_PREFIX))
        {
            let workspace = Path::new(V1_ROOT).join(format!("sv-{rest}"));
            let account = format!("{V1_ACCOUNT_PREFIX}{rest}");
            return Err(Error::new(
                format!(
                    "{} is the home of the sandvault 1 sandbox account {account}, not a workspace. Its workspace is {}: give that with --from.",
                    clean.display(),
                    workspace.display()
                ),
                Obelus("wayward rucksack"),
            ));
        }
    }
    if clean.starts_with(WORKSPACE_ROOT) {
        return Err(Error::new(
            format!(
                "{} is where sv2 keeps its own workspaces, not a sandvault 1 workspace. {}",
                clean.display(),
                v1_example(user)
            ),
            Obelus("hesitant clarinet"),
        ));
    }
    Ok(clean)
}

/// Open the source without following a link at its last component, and
/// check that it is a directory of the host user's.
fn open_source(path: &Path, host_uid: u32) -> Result<OwnedFd, Error> {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(Error::new(
            format!("{} is not a directory", path.display()),
            Obelus("mirthful mongoose"),
        ));
    };
    let parent_c = CString::new(parent.as_os_str().as_bytes())
        .map_err(|_| Error::new("the path contains a NUL byte", Obelus("sassy marionette")))?;
    let parent_fd = repair::open_at(libc::AT_FDCWD, &parent_c, true).map_err(|e| {
        Error::new(
            format!("{}: {e}", parent.display()),
            Obelus("lackadaisical jackdaw"),
        )
    })?;
    let name_c = repair::cstr(name)?;
    let fd = match repair::open_at(parent_fd.as_raw_fd(), &name_c, true) {
        Ok(fd) => fd,
        Err(e) => {
            return Err(match repair::lstat_at(parent_fd.as_raw_fd(), &name_c) {
                Ok(st) if st.st_mode & libc::S_IFMT == libc::S_IFLNK => Error::new(
                    format!(
                        "{} is a symbolic link; give the directory itself.",
                        path.display()
                    ),
                    Obelus("clumsy dumpling"),
                ),
                Ok(st) if st.st_mode & libc::S_IFMT != libc::S_IFDIR => Error::new(
                    format!("{} is not a directory", path.display()),
                    Obelus("woebegone canoe"),
                ),
                _ => Error::new(format!("{}: {e}", path.display()), Obelus("rumpled flagon")),
            })
        }
    };
    let st = repair::fstat(fd.as_raw_fd())
        .map_err(|e| Error::new(format!("{}: {e}", path.display()), Obelus("timid bellows")))?;
    if st.st_uid != host_uid {
        return Err(Error::new(format!("{} does not belong to you (UID {}). If it is your sandvault 1 workspace, run 'sv --fix-permissions' first.", path.display(), st.st_uid), Obelus("unclaimed haversack")));
    }
    Ok(fd)
}

/// Whether the open source is the home directory `home` or one of the
/// directories that hold it. Decided by device and inode, not by the text
/// of the path: on a disk that ignores case `/users/PAT` is `/Users/pat`.
fn holds_home(src: &libc::stat, home: &Path) -> bool {
    home.ancestors().any(|dir| {
        std::fs::metadata(dir).is_ok_and(|m| m.dev() == dev_of(src) && m.ino() == src.st_ino)
    })
}

/// The device of `st` as `MetadataExt::dev` gives it, so that the two can be
/// compared: std widens the signed `dev_t` with the same `as`.
#[expect(
    clippy::cast_sign_loss,
    reason = "must match std's own widening of dev_t, sign and all"
)]
fn dev_of(st: &libc::stat) -> u64 {
    st.st_dev as u64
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

/// The directories under `paths` that are not the host user's: the first
/// and how many. Links are not followed (find's default), and nothing is
/// opened but directories to list them. sandvault 1's `--fix-permissions`
/// once skipped every directory (a directory's link count is never 1), and
/// a directory its sandbox made would stay its own after the move: the
/// repair cannot take it over, and git in the session would trust what that
/// other account wrote in it.
///
/// `also` is an account whose directories do not count: sandvault 1's
/// sandbox account, whose entries the repair takes over.
fn foreign_directories(
    paths: &[PathBuf],
    host_uid: u32,
    also: Option<u32>,
) -> Result<Option<(PathBuf, usize)>, Error> {
    use std::io::BufRead;
    use std::os::unix::ffi::OsStringExt;
    if paths.is_empty() {
        return Ok(None);
    }
    let mut test = vec![
        "-type".to_string(),
        "d".into(),
        "!".into(),
        "-user".into(),
        host_uid.to_string(),
    ];
    if let Some(also) = also {
        test.extend(["!".to_string(), "-user".into(), also.to_string()]);
    }
    test.push("-print0".into());
    let mut child = std::process::Command::new("/usr/bin/find")
        .arg("-P")
        .args(paths)
        .args(&test)
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| {
            Error::new(
                format!("cannot run /usr/bin/find: {e}"),
                Obelus("hapless hornpipe"),
            )
        })?;
    let (mut first, mut n) = (None, 0);
    if let Some(out) = child.stdout.take() {
        for found in std::io::BufReader::new(out).split(0) {
            let Ok(found) = found else { break };
            if found.is_empty() {
                continue;
            }
            n += 1;
            if first.is_none() {
                first = Some(PathBuf::from(OsString::from_vec(found)));
            }
        }
    }
    let status = child.wait().map_err(|e| {
        Error::new(
            format!("/usr/bin/find did not end cleanly: {e}"),
            Obelus("bewildered croquet"),
        )
    })?;
    if let Some(first) = first {
        return Ok(Some((first, n)));
    }
    if !status.success() {
        return Err(Error::new(
            format!("/usr/bin/find could not look through the source ({status})."),
            Obelus("tangled spelunker"),
        ));
    }
    Ok(None)
}

/// Whether any process runs as `uid`.
fn has_processes(uid: u32) -> Result<bool, Error> {
    let status = std::process::Command::new("/usr/bin/pgrep")
        .args(["-U", &uid.to_string()])
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()
        .map_err(|e| {
            Error::new(
                format!("cannot run /usr/bin/pgrep: {e}"),
                Obelus("quizzical aardvark"),
            )
        })?;
    match status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(Error::new(
            format!("/usr/bin/pgrep could not list processes ({status})."),
            Obelus("skittish census"),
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
    let fail = |e: Error| crate::fail(&e);
    let by_hand =
        format!("sudo /bin/launchctl bootout user/{v1_uid}; sudo /usr/bin/pkill -9 -U {v1_uid}");
    if v1_uid == 0 || v1_uid == own_uid {
        return Err(fail(Error::new(format!("the sandvault 1 account {account} has the user ID {v1_uid}, which is root's or yours; sv2 stops no process of it."), Obelus("impostor weathervane"))));
    }
    if !(std::io::stdin().is_terminal() && std::io::stderr().is_terminal()) {
        return Err(fail(Error::new(format!("processes of the sandvault 1 account {account} are running; run sv2 profile migrate in a terminal and it asks to stop them, or stop them yourself: {by_hand}"), Obelus("nervous bagpipe"))));
    }
    eprint!(
        "sv2: processes of the sandvault 1 account {account} are running, and must stop before the workspace moves. Every sandvault 1 session of this workspace ends, and what is unsaved in it is lost. Stop them? [y/N] "
    );
    let _ = std::io::stderr().flush();
    let mut answer = String::new();
    match std::io::stdin().lock().read_line(&mut answer) {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => return Err(ExitCode::from(130)),
        Err(e) => {
            return Err(fail(Error::new(
                format!("cannot read the answer: {e}"),
                Obelus("unruly dirigible"),
            )))
        }
    }
    if !is_yes(&answer) {
        return Err(fail(Error::new(format!("nothing moved: the sandvault 1 account {account} still runs. Run sv2 profile migrate again to stop it, or stop it yourself: {by_hand}"), Obelus("obstinate umbrella"))));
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
        .map_err(|e| {
            fail(Error::new(
                format!("cannot run {}: {e}", crate::SUDO),
                Obelus("huffy rutabaga"),
            ))
        })?;
    // 0: some were stopped; 1: none were left. sudo also says 1 when it is
    // refused, which the check below catches.
    let _ = sudo(&["/usr/bin/pkill", "-9", "-U", &id])
        .status()
        .map_err(|e| {
            fail(Error::new(
                format!("cannot run {}: {e}", crate::SUDO),
                Obelus("bumbling caravel"),
            ))
        })?;
    // A killed process is gone once its parent reaps it.
    for _ in 0..50 {
        if !has_processes(v1_uid).map_err(fail)? {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err(fail(Error::new(format!("processes of the sandvault 1 account {account} are still running after sv2 tried to stop them; stop them yourself, then run sv2 profile migrate again: {by_hand}."), Obelus("lingering marmot"))))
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

/// Each entry at the top of the source, whether it is a directory, and its
/// fate, sorted by name.
fn plan(src: RawFd, ws: Option<RawFd>) -> Result<Vec<(CString, bool, Fate)>, Error> {
    let mut names = repair::list(src).map_err(|e| e.context(|m| format!("the source: {m}")))?;
    names.sort();
    Ok(names
        .into_iter()
        .map(|name| {
            let is_dir = repair::lstat_at(src, &name)
                .is_ok_and(|st| st.st_mode & libc::S_IFMT == libc::S_IFDIR);
            let there = ws.is_some_and(|ws| repair::lstat_at(ws, &name).is_ok());
            let f = fate(name.to_bytes(), is_dir, there);
            (name, is_dir, f)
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

/// A name at the top of the source, as the user is shown it. The sandbox
/// chose it, so control characters are escaped; a directory ends in `/`.
fn shown(name: &CString, is_dir: bool) -> String {
    let mut s = report::escaped(name.to_bytes());
    if is_dir {
        s.push('/');
    }
    s
}

/// `path` below `root`, as the user is shown it.
fn below(path: &Path, root: &Path) -> String {
    report::escaped(
        path.strip_prefix(root)
            .unwrap_or(path)
            .as_os_str()
            .as_bytes(),
    )
}

/// `OWNER/REPO` of a GitHub remote URL, or `None`. The URL comes from the
/// sandbox, and only a name that `sv2 github key` accepts comes out.
fn github_repo(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("git@github.com:")
        .or_else(|| url.strip_prefix("ssh://git@github.com/"))
        .or_else(|| url.strip_prefix("https://github.com/"))?;
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    crate::credentials::Repo::parse(rest).ok().map(|r| r.slug())
}

/// Whether the volume of the open workspace can clone files: APFS can. On
/// another, the session copies nothing, as `cp -c` would copy in full.
fn clones(ws: &OwnedFd) -> bool {
    // SAFETY: an all-zero statfs is a valid value of the type.
    let mut st: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: `st` is written by fstatfs for an open descriptor.
    if unsafe { libc::fstatfs(ws.as_raw_fd(), &mut st) } != 0 {
        return false;
    }
    // SAFETY: f_fstypename is NUL-terminated.
    let name = unsafe { std::ffi::CStr::from_ptr(st.f_fstypename.as_ptr()) };
    name.to_bytes() == b"apfs"
}

/// Repair the entries the walk left for having more than one name, which
/// have one now (those it reported, and those it only logged, `shared`): the session gave one name of each a clone of its own, and
/// the other name was left the only name of the old file, still of whoever
/// owned it. Each is repaired as the walk would have, through its own walk
/// down from the workspace (no link is followed on the way), and what that
/// finds takes the entry's place in `stats`. Which entries those are is
/// decided by a look at each name (`lstat`, which opens nothing); the
/// repair itself, as always, decides on the open file.
fn repair_cloned(
    report: &mut Report,
    ws: &OwnedFd,
    ws_path: &Path,
    owners: repair::Owners,
    stats: &mut repair::Stats,
) {
    let one_name =
        |path: &Path| std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.nlink() == 1);
    let (mut now_one, still): (Vec<_>, Vec<_>) = std::mem::take(&mut stats.skipped)
        .into_iter()
        .partition(|(path, why)| *why == repair::Skip::HardLinked && one_name(path));
    stats.skipped = still;
    let (shared_one, shared_still): (Vec<_>, Vec<_>) = std::mem::take(&mut stats.shared)
        .into_iter()
        .partition(|path| one_name(path));
    stats.shared = shared_still;
    now_one.extend(
        shared_one
            .into_iter()
            .map(|path| (path, repair::Skip::HardLinked)),
    );
    let total = now_one.len();
    for (i, (path, _)) in now_one.into_iter().enumerate() {
        report.progress(|| {
            format!(
                "Repairing the files cloned  {} of {}",
                grouped(i as u64 + 1),
                grouped(total as u64)
            )
        });
        let rel: Vec<OsString> = path
            .strip_prefix(ws_path)
            .unwrap_or(&path)
            .components()
            .map(|c| c.as_os_str().to_owned())
            .collect();
        match repair::repair_in(
            ws,
            ws_path,
            &rel,
            owners,
            repair::What::Everything,
            &mut |_| {},
        ) {
            Ok(again) => {
                stats.repaired += again.repaired;
                stats.unchanged += again.unchanged;
                stats.shared.extend(again.shared);
                stats.skipped.extend(again.skipped);
            }
            Err(e) => stats.skipped.push((path, repair::Skip::Other(e.shown()))),
        }
    }
    report.erase();
}

/// The line of progress for a line `progress PHASE N` from the session, or
/// `None` for any other. The sandbox wrote it: only a phase known here and
/// a number make it, so nothing else it writes reaches that line.
fn session_progress(line: &[u8]) -> Option<(&'static str, String)> {
    let number = |s: &str| -> Option<String> {
        if s.is_empty() || s.len() > 12 || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Some(grouped(s.parse().ok()?))
    };
    let rest = std::str::from_utf8(line).ok()?.strip_prefix("progress ")?;
    let mut words = rest.split(' ');
    let (phase, n, dirs) = (
        words.next()?,
        number(words.next()?)?,
        number(words.next()?)?,
    );
    if words.next().is_some() {
        return None;
    }
    let dirs = format!(
        "{dirs} {}",
        if dirs == "1" {
            "directory"
        } else {
            "directories"
        }
    );
    match phase {
        "clone" => Some((
            "clone",
            format!(
                "[3/4] Cloning hard links  {n} {}, {dirs}",
                if n == "1" { "file" } else { "files" }
            ),
        )),
        "repo" => Some((
            "repo",
            format!("[4/4] Fixing repositories  {n} found, {dirs}"),
        )),
        _ => None,
    }
}

/// What the session that fixes the repositories did.
#[derive(Debug, Default)]
struct Fixed {
    /// Whether it ran to the end.
    ok: bool,
    worktrees: usize,
    /// Files with more than one name given files of their own.
    cloned: u64,
    /// `core.sshCommand` values removed.
    removed: usize,
    /// The repositories those were in, as `OWNER/REPO`.
    repos: Vec<String>,
    /// Its last lines on standard error, for when it failed.
    last: Vec<String>,
}

/// The sandbox's part: the session that fixes worktrees and
/// `core.sshCommand`.
///
/// What the session says on standard error goes into the log, escaped and
/// up to a limit (the sandbox chooses how much); its last lines are kept
/// for when it fails. What it says on standard output is counted, and only
/// GitHub repository names are taken from it.
fn fix_in_session(report: &mut Report, p: &crate::ProfileLine, old: &Path, clone: bool) -> Fixed {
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
        if clone { "clone" } else { "no-clone" }.into(),
    ];
    let child = crate::session_command(p, &args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => {
            return Fixed {
                last: vec![format!("cannot run {}: {e}", crate::SUDO)],
                ..Fixed::default()
            }
        }
    };
    // As much as the counts and a list of repositories take, and the rest
    // is read and dropped, so that the session is not held up. Read beside
    // standard error, so that neither fills while the other is read.
    let stdout = child.stdout.take().map(|mut stdout| {
        std::thread::spawn(move || {
            let mut text = Vec::new();
            let _ = (&mut stdout).take(1024 * 1024).read_to_end(&mut text);
            let _ = std::io::copy(&mut stdout, &mut std::io::sink());
            text
        })
    });
    let (mut kept, mut dropped) = (0usize, 0usize);
    // The phase of the session under way, its last line of progress, and
    // when it began.
    let mut phase: Option<(&'static str, String, Instant)> = None;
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
            let line = line.strip_suffix(b"\n").unwrap_or(&line);
            if let Some((name, text)) = session_progress(line) {
                // A new phase: the one before is done, and its last line
                // stays.
                match &mut phase {
                    Some((was, last, _)) if *was == name => *last = text.clone(),
                    _ => {
                        if let Some((_, last, since)) = phase.take() {
                            report.finish(&last, since);
                        }
                        phase = Some((name, text.clone(), Instant::now()));
                    }
                }
                report.progress(|| text);
                continue;
            }
            let line = report::escaped(line);
            report.log(&format!("session: {line}"));
            if last.len() == LAST_LINES {
                last.pop_front();
            }
            last.push_back(line);
        }
    }
    let last_phase = phase.as_ref().map(|(name, _, _)| *name);
    if let Some((_, last, since)) = phase.take() {
        report.finish(&last, since);
    }
    // The phases it did not reach: the session ended first.
    let reached = |name: &str| match last_phase {
        Some("repo") => true,
        Some("clone") => name == "clone",
        _ => false,
    };
    if clone && !reached("clone") {
        report.done("[3/4] Cloning hard links  not done: the session ended first");
    }
    if !reached("repo") {
        report.done("[4/4] Fixing repositories  not done: the session ended first");
    }
    let text = stdout.and_then(|t| t.join().ok()).unwrap_or_default();
    let status = child.wait();
    report.erase();
    if dropped > 0 {
        report.log(&format!("session: ... and {dropped} more bytes, not kept"));
    }
    let ok = match status {
        Ok(status) if status.success() => true,
        Ok(status) => {
            crate::explain_call_failure(status);
            false
        }
        Err(e) => {
            last.push_back(format!("the session did not end cleanly: {e}"));
            false
        }
    };
    let text = String::from_utf8_lossy(&text);
    let urls: Vec<&str> = text
        .lines()
        .filter_map(|l| l.strip_prefix("deploy-key "))
        .collect();
    let mut repos: Vec<String> = urls.iter().filter_map(|u| github_repo(u)).collect();
    repos.sort();
    repos.dedup();
    Fixed {
        ok,
        worktrees: text.lines().filter(|l| *l == "worktree").count(),
        cloned: text
            .lines()
            .find_map(|l| l.strip_prefix("cloned ")?.parse().ok())
            .unwrap_or(0),
        removed: urls.len(),
        repos,
        last: last.into_iter().collect(),
    }
}

pub fn run(req: &Request) -> ExitCode {
    match migrate(req) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(code) => code,
    }
}

/// The entries at the top of the source, as the user is shown them.
#[derive(Default)]
struct Entries<'a> {
    /// To move, with whether each is a directory.
    moves: Vec<(&'a CString, bool)>,
    /// Not moved: the workspace has the name.
    exists: Vec<String>,
    /// sandvault 1's, left where they are.
    left: Vec<String>,
}

fn migrate(req: &Request) -> Result<bool, ExitCode> {
    let fail = |e: Error| Report::terminal(Stream::Out).fail(&e);
    let (uid, user) = repair::current_user().map_err(fail)?;
    if !valid_host_user(&user) {
        return Err(fail(Error::new(
            format!("unsupported user name '{user}'"),
            Obelus("squeamish inkwell"),
        )));
    }
    let profile = req.profile.as_str();
    let home = crate::passwd_home().ok_or_else(|| {
        fail(Error::new(
            "cannot find your home directory",
            Obelus("solemn figurine"),
        ))
    })?;
    let cwd = std::env::current_dir().ok();
    let source =
        source_path(req.from.as_deref(), cwd.as_deref(), &home, &user, profile).map_err(fail)?;
    let v1 = source
        .file_name()
        .and_then(OsStr::to_str)
        .and_then(|n| v1_profile(n, &user));
    if v1 == Some(Some(sv2_common::DEFAULT_PROFILE.to_string())) && !req.explicit {
        return Err(fail(Error::new(format!("{} is the workspace of a sandvault 1 profile named 'default', which is not sandvault 1's default workspace (/Users/Shared/sv-{user}); say which sv2 profile it goes to: sv2 profile migrate PROFILE --from {}", source.display(), source.display()), Obelus("nervous gramophone"))));
    }
    let src = open_source(&source, uid).map_err(fail)?;
    let src_st = repair::fstat(src.as_raw_fd()).map_err(|e| {
        fail(Error::new(
            format!("{}: {e}", source.display()),
            Obelus("earnest scallop"),
        ))
    })?;
    if holds_home(&src_st, &home) {
        return Err(fail(Error::new(
            format!(
                "{} is your home directory or holds it, not a sandvault 1 workspace. {}",
                source.display(),
                v1_example(&user)
            ),
            Obelus("unruly snorkel"),
        )));
    }
    if !looks_like_v1(src.as_raw_fd()) {
        return Err(fail(Error::new(format!("{} does not look like a sandvault 1 workspace: it has neither _sandvault nor SANDVAULT-README.md, and everything in it would move.", source.display()), Obelus("misplaced caravan"))));
    }
    // Never copied: the source has to be on the workspaces' volume.
    let root_dev = std::fs::metadata(WORKSPACE_ROOT)
        .map_err(|e| {
            fail(Error::new(
                format!("{WORKSPACE_ROOT}: {e} (is sandvault2 installed?)"),
                Obelus("quizzical dirigible"),
            ))
        })?
        .dev();
    if dev_of(&src_st) != root_dev {
        return Err(fail(Error::new(format!("{} is on another volume than {WORKSPACE_ROOT}. sv2 profile migrate moves files and never copies them; move the workspace to that volume first.", source.display()), Obelus("raucous hourglass"))));
    }
    // The path as git and the sandbox see it, for what the move changes.
    let old = source.canonicalize().map_err(|e| {
        fail(Error::new(
            format!("{}: {e}", source.display()),
            Obelus("bumbling marionette"),
        ))
    })?;

    // Dropped, however the run ends, it says where the log is.
    let mut report =
        Report::open(&home, &format!("migrate-{profile}"), Stream::Out).map_err(fail)?;
    let report = &mut report;
    let ws_path = PathBuf::from(workspace_path(&user, profile));
    let arrow = report.arrow();
    report.header(
        Text::new()
            .bold(if req.dry_run {
                "sv2 profile migrate --dry-run"
            } else {
                "sv2 profile migrate"
            })
            .plain("  ")
            .path(old.display().to_string())
            .plain(format!(" {arrow} profile "))
            .bold(profile),
    );
    report.log(&format!("into {}", ws_path.display()));
    let (v1, user) = (v1.as_ref(), user.as_str());
    // sandvault 1's sandbox account: what it still owns is taken over by
    // the repair, as the sv2 sandbox's is. Never root, never the host user.
    let v1_uid = v1
        .and_then(|v1| accounts::by_name(&v1_account(user, v1)).map(|a| a.uid))
        .filter(|u| *u != 0 && *u != uid);

    let mut stopped = None;
    match v1 {
        Some(v1) => {
            let account = v1_account(user, v1);
            if let Some(v1_uid) = accounts::by_name(&account).map(|a| a.uid) {
                if has_processes(v1_uid).map_err(|e| report.fail(&e))? {
                    if req.dry_run {
                        report.attention(Item::new(format!(
                            "Processes of {account} are running. sv2 profile migrate will offer to stop them, which ends any open sandvault 1 session."
                        )));
                    } else {
                        report.erase();
                        stop_v1(&account, v1_uid, uid)?;
                        stopped = Some(account);
                    }
                }
            }
        }
        None => report.attention(Item::new(format!(
            "{} is not named like a sandvault 1 workspace (sv-{user} or sv-{user}-PROFILE), so sv2 did not check that its sandbox is stopped.",
            old.display()
        ))),
    }
    // What the sandvault 1 account left in /private/var/tmp is in the way
    // of the sv2 sandbox (vartmp.rs). Said, not removed: it is not the
    // host user's. A directory that cannot be read is nothing to report.
    if let (Some(v1), Some(v1_uid)) = (v1, v1_uid) {
        let left = crate::vartmp::owners(Path::new(crate::vartmp::DIR))
            .ok()
            .and_then(|owners| owners.get(&v1_uid).copied());
        if let Some(n) = left {
            report.attention(var_tmp_item(&v1_account(user, v1), v1_uid, n));
        }
    }

    let profiles = crate::list_profiles()?;
    let existing = profiles.iter().any(|p| p.name == profile);
    if !existing && !req.dry_run {
        let blocks = crate::call("profile-add", &[profile])?;
        let block = crate::first_block(blocks, "Add workspace", profile);
        repair::after_profile_add(profile).say_with(block);
    }
    let p = if existing || !req.dry_run {
        let p = crate::list_profiles()?
            .into_iter()
            .find(|p| p.name == profile)
            .ok_or_else(|| {
                report.fail(&Error::new(
                    "the helper did not list the profile it just created",
                    Obelus("lanky lamppost"),
                ))
            })?;
        if p.state != "active" {
            return Err(report.fail(&Error::new(
                format!(
                    "profile '{profile}' is {}; finish with: sv2 profile {} {profile}",
                    p.state,
                    if p.state == "removing" {
                        "remove"
                    } else {
                        "add"
                    }
                ),
                Obelus("meandering lamppost"),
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

    let planned =
        plan(src.as_raw_fd(), ws.as_ref().map(AsRawFd::as_raw_fd)).map_err(|e| report.fail(&e))?;
    let mut entries = Entries::default();
    for (name, is_dir, f) in &planned {
        let name_shown = shown(name, *is_dir);
        match f {
            Fate::Move => {
                report.log(&format!("to move: {name_shown}"));
                entries.moves.push((name, *is_dir));
            }
            Fate::Exists => {
                report.log(&format!("already in sv2, not moved: {name_shown}"));
                entries.exists.push(name_shown);
            }
            Fate::LeftBehind(why) => {
                report.log(&format!("left in sandvault 1: {name_shown} ({why})"));
                entries.left.push(name_shown);
            }
        }
    }
    if !entries.exists.is_empty() {
        report.attention(
            Item::new(
                Text::new()
                    .bold(grouped(entries.exists.len() as u64))
                    .plain(format!(
                        " {} not moved, because sv2 already has entries of the same names:",
                        if entries.exists.len() == 1 {
                            "entry was"
                        } else {
                            "entries were"
                        }
                    )),
            )
            .text(Text::new().path(some_of(&entries.exists)))
            .text(
                "Nothing was replaced. Move or rename them yourself, then run sv2 profile migrate again.",
            ),
        );
    }
    let marker = home.join(STATE).join(profile);

    // Before anything moves: every directory that would move is the host
    // user's.
    let move_paths: Vec<PathBuf> = entries
        .moves
        .iter()
        .map(|(n, _)| old.join(OsStr::from_bytes(n.to_bytes())))
        .collect();
    report.progress(|| "Checking owners".to_string());
    let foreign = foreign_directories(&move_paths, uid, v1_uid).map_err(|e| report.fail(&e))?;
    report.erase();
    if let Some((first, n)) = foreign {
        let these = count(n, "directory does", "directories do");
        let what_to_do = Item::new(
            "They belong to neither you nor sandvault 1's sandbox, whose files sv2 takes over. For example",
        )
        .path(below(&first, &old))
        .text("Make them yours, then run sv2 profile migrate again:")
        .command(&[
            &format!("sudo find {} -type d ! -user {user} \\", old.display()),
            &format!("-exec /usr/sbin/chown -h {user} {{}} +"),
        ]);
        if !req.dry_run {
            return Err(report.fatal(
                Text::new()
                    .add(
                        Look::Bad,
                        format!("stopped before moving anything: {these} not belong to you or sandvault 1's sandbox"),
                    )
                    .obelus(Obelus("stubborn burrow")),
                Some(what_to_do),
            ));
        }
        report.attention(
            what_to_do.before(
                Text::new()
                    .bold(these)
                    .plain(" not belong to you, so a real run would stop before moving anything."),
            ),
        );
    }

    let overlay_home = home.join(crate::home::SOURCE);
    let default = matches!(v1, Some(None));
    let copied = overlay::from_v1(&src, &overlay_home, default && !req.dry_run);
    if req.dry_run {
        dry_run(
            report,
            &entries,
            existing,
            profile,
            &ws_path,
            marker.exists(),
        );
        settings_preview(report, &copied, default);
        report.items("Before you run it", false);
        return Ok(true);
    }
    let (Some(p), Some(ws)) = (&p, &ws) else {
        return Err(report.fail(&Error::new(
            "the workspace was not opened",
            Obelus("clumsy bumblebee"),
        )));
    };
    // The lines of progress of the steps first, as each finishes; then
    // what came of them.
    report.hold();

    let mut ok = true;
    if let Some(account) = &stopped {
        report.step(
            Mark::Done,
            "Stop",
            Text::from(format!("Stopped the processes of {account}")),
            &[],
        );
    }
    if !existing {
        report.step(
            Mark::Done,
            "Profile",
            Text::new().plain("Created the sv2 profile ").bold(profile),
            &[],
        );
    }

    // Move.
    let mut details = Vec::new();
    if !entries.exists.is_empty() {
        details.push(Text::new().dim(format!(
            "{} not moved: sv2 already has {}",
            grouped(entries.exists.len() as u64),
            some_of(&entries.exists)
        )));
    }
    let moved = if entries.moves.is_empty() {
        let text = if marker.exists() {
            "Nothing left to move; finishing the run before this one."
        } else {
            "Nothing left to move."
        };
        report.done("[1/4] Moving  nothing to move");
        report.step(Mark::Done, "Move", Text::from(text), &details);
        0
    } else {
        // Before the first rename: a run that stops after it has the rest
        // to finish.
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(home.join(STATE))?;
            std::fs::write(&marker, format!("{}\n", old.display()))
        };
        write().map_err(|e| {
            report.fail(&Error::new(
                format!("cannot write {}: {e}", marker.display()),
                Obelus("harried pretzel"),
            ))
        })?;
        let total = entries.moves.len();
        let moving = Instant::now();
        let (mut moved, mut appeared, mut failed) = (0, Vec::new(), Vec::new());
        for (i, (name, is_dir)) in entries.moves.iter().enumerate() {
            report.progress(|| {
                format!(
                    "[1/4] Moving  {} of {}",
                    grouped(i as u64 + 1),
                    grouped(total as u64)
                )
            });
            let name_shown = shown(name, *is_dir);
            match rename_excl(src.as_raw_fd(), ws.as_raw_fd(), name) {
                Ok(()) => {
                    moved += 1;
                    report.log(&format!("moved: {name_shown}"));
                }
                Err(e) if e.raw_os_error() == Some(libc::EEXIST) => {
                    report.log(&format!(
                        "appeared in sv2 meanwhile, not moved: {name_shown}"
                    ));
                    appeared.push(name_shown);
                }
                Err(e) => {
                    report.log(&format!("could not move {name_shown}: {e}"));
                    failed.push(format!("{name_shown}: {e}"));
                }
            }
        }
        report.finish(
            &format!(
                "[1/4] Moving  {} of {}",
                grouped(total as u64),
                grouped(total as u64)
            ),
            moving,
        );
        let into = |n: usize| {
            Text::new()
                .bold(grouped(n as u64))
                .plain(if n == 1 {
                    " entry moved into "
                } else {
                    " entries moved into "
                })
                .path(ws_path.display().to_string())
        };
        if !appeared.is_empty() {
            details.push(Text::new().dim(format!(
                "{} appeared in sv2 meanwhile and were not moved: {}",
                grouped(appeared.len() as u64),
                some_of(&appeared)
            )));
        }
        if failed.is_empty() {
            report.step(Mark::Done, "Move", into(moved), &details);
        } else {
            ok = false;
            let mut lines = vec![Text::new().dim(into(moved).to_plain())];
            lines.extend(
                failed
                    .iter()
                    .take(LAST_LINES)
                    .map(|f| Text::new().dim(f.as_str())),
            );
            lines.extend(details);
            report.step(
                Mark::Failed,
                "Move",
                Text::new()
                    .add(Look::BadBold, "Error:")
                    .add(
                        Look::Bad,
                        format!(
                            " could not move {} of {total}",
                            count(failed.len(), "entry", "entries")
                        ),
                    )
                    .obelus(Obelus("reluctant porter")),
                &lines,
            );
        }
        moved
    };

    if marker.exists() {
        // Repair.
        let since = Instant::now();
        let mut tick = |pass: repair::Pass| {
            repair::show_pass(report.progress_line(), "[2/4] Repairing", pass, since)
        };
        let stats = repair::repair_with_hand_back(
            ws,
            &ws_path,
            &[],
            repair::Host {
                uid,
                user,
                profile,
                adopt: v1_uid,
            },
            repair::What::Everything,
            &mut tick,
        );
        match &stats {
            Ok(st) => report.finish(
                &format!(
                    "[2/4] Repairing  {} files",
                    grouped(
                        st.repaired
                            + st.unchanged
                            + st.shared.len() as u64
                            + st.skipped.len() as u64
                    )
                ),
                since,
            ),
            Err(_) => report.finish("[2/4] Repairing  stopped", since),
        }

        // Fix the repositories, and give the files the repair left for
        // having more than one name files of their own: that is the
        // sandbox's to do, and only clones take no space.
        let clone = clones(ws);
        if !clone {
            report.done("[3/4] Cloning hard links  skipped: this volume cannot clone");
        }
        report.progress_now(if clone {
            "[3/4] Starting a session"
        } else {
            "[4/4] Starting a session"
        });
        let fixed = fix_in_session(report, p, &old, clone);
        match stats {
            Ok(mut stats) => {
                if fixed.cloned > 0 {
                    let owners = repair::Owners {
                        host: uid,
                        sandbox: accounts::by_name(&sv2_common::account_name(user, profile))
                            .map(|a| a.uid),
                        adopt: v1_uid,
                    };
                    repair_cloned(report, ws, &ws_path, owners, &mut stats);
                }
                let cloned = match fixed.cloned {
                    0 => Vec::new(),
                    1 => vec![Text::new().dim("1 hard-linked file given a file of its own")],
                    n => vec![Text::new().dim(format!(
                        "{} hard-linked files given files of their own",
                        grouped(n)
                    ))],
                };
                repair::step(report, &stats, "Repair", &cloned);
                repair::attention_for_skipped(report, &stats, &ws_path, user);
                let linked = stats
                    .skipped
                    .iter()
                    .any(|(_, why)| *why == repair::Skip::HardLinked);
                if linked && !clone {
                    report.attention(Item::new(
                        "sv2 did not give the files with a second hard link files of their own: this volume cannot clone files, and copies of them could take a lot of space.",
                    ));
                }
                ok &= stats.skipped.is_empty();
            }
            Err(e) => {
                ok = false;
                report.step(
                    Mark::Failed,
                    "Repair",
                    Text::new()
                        .add(Look::Bad, "The moved files were not repaired: ")
                        .failure(&e),
                    &[],
                );
            }
        }
        if fixed.ok {
            let mut did = Vec::new();
            if fixed.worktrees > 0 {
                did.push(format!(
                    "{} updated",
                    count(fixed.worktrees, "worktree", "worktrees")
                ));
            }
            if fixed.removed > 0 {
                did.push(format!(
                    "{} removed",
                    count(fixed.removed, "deploy-key setting", "deploy-key settings")
                ));
            }
            let text = if did.is_empty() {
                "Nothing needed fixing.".to_string()
            } else {
                did.join(", ")
            };
            report.step(Mark::Done, "Fix repos", Text::from(text), &[]);
            if let Err(e) = std::fs::remove_file(&marker) {
                report.attention(Item::new(format!(
                    "sv2 could not remove {} ({e}); until you do, every sv2 profile migrate repairs the whole workspace again.",
                    marker.display()
                )));
            }
        } else {
            ok = false;
            let last: Vec<Text> = fixed
                .last
                .iter()
                .map(|l| Text::new().dim(l.as_str()))
                .collect();
            report.step(
                Mark::Failed,
                "Fix repos",
                Text::new().add(
                    Look::Bad,
                    "The session in the sandbox did not finish; run sv2 profile migrate again to finish it.",
                ),
                &last,
            );
        }
        if !fixed.repos.is_empty() {
            let commands: Vec<String> = fixed
                .repos
                .iter()
                .map(|r| format!("sv2 github key --profile {profile} {r}"))
                .collect();
            let mut item = Item::new(
                "These repositories used a sandvault 1 deploy key, which stays behind. Make new ones:",
            )
            .text(Text::new().dim(
                "(This list comes from the sandbox: check it first. Add --write for a key that may push.)",
            ));
            for c in &commands {
                item = item.command(&[c]);
            }
            report.attention(item);
        }
    } else {
        // Every step has its line, done or not.
        for step in [
            "[2/4] Repairing",
            "[3/4] Cloning hard links",
            "[4/4] Fixing repositories",
        ] {
            report.done(&format!("{step}  not needed: nothing was moved"));
        }
    }

    ok &= settings(report, &copied, default);
    if !entries.left.is_empty() {
        report.blank();
        report.para(Text::new().dim(format!(
            "sandvault 1's own files stay in {}: {}.",
            old.display(),
            some_of(&entries.left)
        )));
    }
    report.items("Needs your attention", true);
    if let (true, Some(v1)) = (moved > 0, v1) {
        report.blank();
        report.para(Text::new().dim(format!(
            "Not carried over: agent logins (log in again), sandvault 1 deploy keys, and the sandvault 1 home /Users/{}.",
            v1_account(user, v1)
        )));
    }
    report.release();
    Ok(ok)
}

/// What to do about the `n` entries the sandvault 1 account `account`
/// (`v1_uid`) has in /private/var/tmp.
fn var_tmp_item(account: &str, v1_uid: u32, n: usize) -> Item {
    Item::new(format!(
        "{} in {} {} to {account}. A service of an sv2 sandbox that needs a directory of the same name cannot use it: in the iOS simulator, logging fails with OSLogErrorDomain Code=6. Remove what {account} left there once no sandvault 1 session is open:",
        count(n, "service directory", "service directories"),
        crate::vartmp::DIR,
        if n == 1 { "belongs" } else { "belong" },
    ))
    .command(&[&crate::vartmp::remove_command(false, &[v1_uid])])
}

/// What a dry run shows: what a real one would do.
fn dry_run(
    report: &mut Report,
    entries: &Entries,
    existing: bool,
    profile: &str,
    ws_path: &Path,
    resuming: bool,
) {
    report.para(
        Text::new()
            .bold("Nothing was changed.")
            .plain(" A real run would:"),
    );
    report.blank();
    if !existing {
        report.row(
            "Create",
            Text::new().plain("the sv2 profile ").bold(profile),
            &[],
        );
    }
    let n = entries.moves.len();
    if n == 0 {
        report.row(
            "Move",
            Text::from("nothing: there is nothing left to move"),
            &[],
        );
    } else {
        let names: Vec<String> = entries.moves.iter().map(|(n, d)| shown(n, *d)).collect();
        report.row(
            "Move",
            Text::new()
                .bold(grouped(n as u64))
                .plain(if n == 1 {
                    " entry into "
                } else {
                    " entries into "
                })
                .path(ws_path.display().to_string()),
            &[Text::new().dim(some_of(&names))],
        );
    }
    if !entries.exists.is_empty() {
        report.row(
            "Skip",
            Text::new()
                .bold(grouped(entries.exists.len() as u64))
                .plain(if entries.exists.len() == 1 {
                    " entry sv2 already has: "
                } else {
                    " entries sv2 already has: "
                })
                .path(some_of(&entries.exists)),
            &[],
        );
    }
    if !entries.left.is_empty() {
        report.row(
            "Leave",
            Text::new()
                .bold(grouped(entries.left.len() as u64))
                .plain(" sandvault 1 files where they are"),
            &[Text::new().dim(some_of(&entries.left))],
        );
    }
    if n > 0 || resuming {
        report.row("Repair", Text::from("access to everything moved"), &[]);
        report.row(
            "Fix",
            Text::from("worktree paths and deploy-key settings, in a session"),
            &[],
        );
    }
}

/// The names in `items`, a few of them, grouped by why each is there, as
/// detail lines: `.git, a/.git  repositories`.
fn by_reason<T: Ord + Copy>(
    items: &[(PathBuf, T)],
    short: impl Fn(T, usize) -> &'static str,
) -> Vec<Text> {
    let mut groups: std::collections::BTreeMap<T, Vec<String>> = Default::default();
    for (p, why) in items {
        groups
            .entry(*why)
            .or_default()
            .push(report::escaped(p.as_os_str().as_bytes()));
    }
    let rows: Vec<(String, &str)> = groups
        .into_iter()
        .map(|(why, names)| (some_of(&names), short(why, names.len())))
        .collect();
    let wide = rows
        .iter()
        .map(|(n, _)| n.chars().count())
        .max()
        .unwrap_or(0);
    rows.into_iter()
        .map(|(names, why)| {
            let pad = wide - names.chars().count() + 2;
            Text::new().path(names).plain(" ".repeat(pad)).dim(why)
        })
        .collect()
}

/// Into the log: every file of the copy, and why each other was not.
fn log_copy(report: &mut Report, out: &overlay::Outcome, verb: &str) {
    for p in &out.new {
        report.log(&format!("{verb}: {}", p.display()));
    }
    for (p, why) in &out.conflicts {
        report.log(&format!(
            "not copied, yours differs: {}: {why}",
            p.display()
        ));
    }
    for (p, why) in &out.skipped {
        report.log(&format!("never copied: {}: {}", p.display(), why.why()));
    }
    for (p, e) in &out.failed {
        report.log(&format!("could not copy {}: {e}", p.display()));
    }
}

/// Files in `user/` that differ from the overlay's, which are not copied.
fn conflicts_item(report: &mut Report, out: &overlay::Outcome) {
    if out.conflicts.is_empty() {
        return;
    }
    let names: Vec<String> = out
        .conflicts
        .iter()
        .map(|(p, _)| report::escaped(p.as_os_str().as_bytes()))
        .collect();
    report.attention(
        Item::new(Text::new().bold(grouped(names.len() as u64)).plain(format!(
            " {} in sandvault 1's user/ {} from yours in {}, so {} not copied:",
            if names.len() == 1 { "file" } else { "files" },
            if names.len() == 1 {
                "differs"
            } else {
                "differ"
            },
            crate::home::SOURCE_SHOWN,
            if names.len() == 1 {
                "it was"
            } else {
                "they were"
            },
        )))
        .text(Text::new().path(some_of(&names)))
        .text("Compare them if you want sandvault 1's version."),
    );
}

/// The step of the copy of `user/`; returns whether nothing failed.
fn settings(
    report: &mut Report,
    copied: &Result<Option<overlay::Outcome>, Error>,
    default: bool,
) -> bool {
    let shown_overlay = crate::home::SOURCE_SHOWN;
    let out = match copied {
        Ok(None) => return true,
        Ok(Some(out)) => out,
        Err(e) => {
            report.step(Mark::Failed, "Settings", Text::new().failure(e), &[]);
            return false;
        }
    };
    if !default {
        log_copy(report, out, "only in sandvault 1's user/");
        let differ = out.new.len() + out.conflicts.len();
        let detail = match differ {
            0 => "Every file is the same as yours.".to_string(),
            1 => "1 of its files differs from yours; it's in the log.".to_string(),
            n => format!(
                "{} of its files differ from yours; they're listed in the log.",
                grouped(n as u64)
            ),
        };
        report.step(
            Mark::Info,
            "Settings",
            Text::from(format!(
                "user/ was not copied: sv2 has one {shown_overlay} for every profile, and only sandvault 1's default profile's user/ goes there."
            )),
            &[Text::new().dim(detail)],
        );
        return true;
    }
    log_copy(report, out, "copied");
    let new = out.new.len();
    let ok = out.failed.is_empty();
    if !ok {
        let mut lines = vec![Text::new().dim(format!("{} copied", count(new, "file", "files")))];
        lines.extend(
            out.failed
                .iter()
                .take(LAST_LINES)
                .map(|(p, e)| Text::new().dim(format!("{}: {e}", p.display()))),
        );
        report.step(
            Mark::Failed,
            "Settings",
            Text::new().add(
                Look::Bad,
                format!(
                    "Could not copy {} from user/ into {shown_overlay}",
                    count(out.failed.len(), "file", "files")
                ),
            ),
            &lines,
        );
    } else if new > 0 {
        let details: Vec<Text> = if out.same > 0 {
            vec![Text::new().dim(format!("{} were already there", grouped(out.same)))]
        } else {
            Vec::new()
        };
        report.step(
            Mark::Done,
            "Settings",
            Text::new()
                .bold(grouped(new as u64))
                .plain(if new == 1 {
                    " file copied into "
                } else {
                    " files copied into "
                })
                .path(shown_overlay),
            &details,
        );
        let mut item = Item::new(
            Text::new()
                .plain("Look over the ")
                .bold(grouped(new as u64))
                .plain(" copied settings files before your next session. Every sv2 profile gets them, and sandvault 1's sandbox could change them."),
        );
        if report.has_log() {
            item = item.text(Text::new().dim("They're listed in the log."));
        }
        report.attention(item);
    } else if out.same > 0 {
        report.step(
            Mark::Done,
            "Settings",
            Text::new()
                .plain("All ")
                .bold(grouped(out.same))
                .plain(" files from user/ are already in ")
                .path(shown_overlay)
                .plain("."),
            &[],
        );
    } else {
        report.step(
            Mark::Done,
            "Settings",
            Text::from("user/ has no files to copy."),
            &[],
        );
    }
    conflicts_item(report, out);
    if !out.skipped.is_empty() {
        report.step(
            Mark::Info,
            "Skipped",
            Text::from(format!(
                "{} in user/ {} never copied to sv2:",
                count(out.skipped.len(), "item", "items"),
                if out.skipped.len() == 1 { "is" } else { "are" }
            )),
            &by_reason(&out.skipped, overlay::Left::short),
        );
    }
    ok
}

/// What a dry run says about the copy of `user/`.
fn settings_preview(
    report: &mut Report,
    copied: &Result<Option<overlay::Outcome>, Error>,
    default: bool,
) {
    let shown_overlay = crate::home::SOURCE_SHOWN;
    let out = match copied {
        Ok(None) => return,
        Ok(Some(out)) => out,
        Err(e) => {
            report.attention(Item::new(Text::new().failure(e)));
            return;
        }
    };
    log_copy(
        report,
        out,
        if default {
            "would copy"
        } else {
            "only in sandvault 1's user/"
        },
    );
    if !default {
        report.row(
            "Copy",
            Text::from("nothing: only sandvault 1's default profile's user/ is copied"),
            &[],
        );
        return;
    }
    let mut details = Vec::new();
    if out.same > 0 {
        details.push(Text::new().dim(format!("{} are already there", grouped(out.same))));
    }
    if !out.skipped.is_empty() {
        details.push(Text::new().dim(format!(
            "{} never copied, such as {}",
            count(out.skipped.len(), "item is", "items are"),
            report::escaped(out.skipped[0].0.as_os_str().as_bytes())
        )));
    }
    let new = out.new.len();
    report.row(
        "Copy",
        Text::new()
            .bold(grouped(new as u64))
            .plain(if new == 1 {
                " settings file into "
            } else {
                " settings files into "
            })
            .path(shown_overlay),
        &details,
    );
    conflicts_item(report, out);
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

    /// Why something in `user/` is never copied.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub enum Left {
        Git,
        Link,
        HardLinked,
        TooBig,
        Name,
        Nested,
        Special,
        Changed,
    }

    impl Left {
        /// The whole reason, for the log.
        pub fn why(self) -> &'static str {
            match self {
                Left::Git => "a repository's .git; would make every sandbox home a work tree of that repository",
                Left::Link => "symbolic link; never copied from a directory sandvault 1's sandbox could write",
                Left::HardLinked => "multiple hard links; the other name could be any file of yours",
                Left::TooBig => "larger than 16 MB; too large for a configuration file",
                Left::Name => "name not UTF-8, or has a tab or newline; the overlay cannot hold it",
                Left::Nested => "nested too deeply",
                Left::Special => "not a regular file or directory",
                Left::Changed => "changed while being examined",
            }
        }

        /// What `n` of them are, in a word or two.
        pub fn short(self, n: usize) -> &'static str {
            let one = n == 1;
            match self {
                Left::Git if one => "repository",
                Left::Git => "repositories",
                Left::Link if one => "symbolic link",
                Left::Link => "symbolic links",
                Left::HardLinked => "multiple hard links",
                Left::TooBig => "over 16 MB",
                Left::Name if one => "unusual name",
                Left::Name => "unusual names",
                Left::Nested => "nested too deeply",
                Left::Special if one => "not a file",
                Left::Special => "not files",
                Left::Changed => "changed meanwhile",
            }
        }
    }

    #[derive(Debug, Default, PartialEq, Eq)]
    pub struct Outcome {
        /// Not in the overlay; copied, or to be.
        pub new: Vec<PathBuf>,
        /// In the overlay with the same contents.
        pub same: u64,
        /// In the overlay with other contents, or not as a file.
        pub conflicts: Vec<(PathBuf, String)>,
        /// Never copied, and why.
        pub skipped: Vec<(PathBuf, Left)>,
        /// What could not be read or written.
        pub failed: Vec<(PathBuf, String)>,
    }

    /// Walk the open directory `src`, which corresponds to `dest`. With
    /// `copy`, new files and directories are made in `dest`.
    pub fn walk(src: RawFd, dest: &Path, rel: &Path, depth: usize, copy: bool, out: &mut Outcome) {
        let mut names = match repair::list(src) {
            Ok(n) => n,
            Err(e) => return out.failed.push((rel.to_path_buf(), e.shown())),
        };
        names.sort();
        for name in names {
            let bytes = name.to_bytes();
            let path = rel.join(OsStr::from_bytes(bytes));
            match std::str::from_utf8(bytes) {
                Ok(s) if !s.contains(['\t', '\n']) => {}
                _ => {
                    out.skipped.push((path, Left::Name));
                    continue;
                }
            }
            if bytes == b".git" {
                out.skipped.push((path, Left::Git));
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
                libc::S_IFLNK => out.skipped.push((path, Left::Link)),
                _ => out.skipped.push((path, Left::Special)),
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
            return out.skipped.push((path.to_path_buf(), Left::Nested));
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
            return out.skipped.push((path, Left::Changed));
        }
        if st.st_nlink > 1 {
            return out.skipped.push((path, Left::HardLinked));
        }
        if !u64::try_from(st.st_size).is_ok_and(|size| size <= MAX_SIZE) {
            return out.skipped.push((path, Left::TooBig));
        }
        let mut f = std::fs::File::from(fd);
        let mut data = Vec::new();
        if let Err(e) = (&mut f).take(MAX_SIZE + 1).read_to_end(&mut data) {
            return out.failed.push((path, e.to_string()));
        }
        // It may have grown since it was looked at.
        if data.len() as u64 > MAX_SIZE {
            return out.skipped.push((path, Left::TooBig));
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

    /// The copy (with `copy`) or the comparison of `user/` in the open
    /// sandvault 1 workspace `src` with `overlay`. `None` when there is no
    /// `user/`.
    pub fn from_v1(src: &OwnedFd, overlay: &Path, copy: bool) -> Result<Option<Outcome>, Error> {
        let user_c = CString::new("user").expect("no NUL");
        let fd = match repair::open_at(src.as_raw_fd(), &user_c, true) {
            Ok(fd) => fd,
            Err(e) if e.raw_os_error() == Some(libc::ENOENT) => return Ok(None),
            Err(e) => {
                return Err(Error::new(
                    format!("user/ was not looked at: {e}"),
                    Obelus("unflappable mandolin"),
                ))
            }
        };
        if copy {
            std::fs::create_dir_all(overlay).map_err(|e| {
                Error::new(
                    format!("cannot create {}: {e}", overlay.display()),
                    Obelus("sleepy badger"),
                )
            })?;
        }
        let mut out = Outcome::default();
        walk(fd.as_raw_fd(), overlay, Path::new(""), 0, copy, &mut out);
        Ok(Some(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_sandvault_1_left_in_var_tmp_has_its_command() {
        let one = format!("{:?}", var_tmp_item("sandvault-pat", 503, 1));
        assert!(
            one.contains("1 service directory in /private/var/tmp belongs to sandvault-pat. "),
            "{one}"
        );
        assert!(
            one.contains("sudo /usr/bin/find /private/var/tmp -mindepth 1 -maxdepth 1 -user 503 -exec /bin/rm -rf -- {} +"),
            "{one}"
        );
        let many = format!("{:?}", var_tmp_item("sandvault-pat", 503, 12));
        assert!(
            many.contains("12 service directories in /private/var/tmp belong to sandvault-pat. "),
            "{many}"
        );
    }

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
        assert!(src(Some("/Users/sandvault/pat/work"), "x").is_err());
        assert!(src(Some("/Users/sandvault"), "x").is_err());
        // The home, or what holds it.
        for home in ["/Users/pat", "/Users/pat/", "/Users", "."] {
            let e = src(Some(home), "x").unwrap_err();
            assert!(e.message().contains("home directory"), "{home}: {e:?}");
            assert!(
                e.message().ends_with("A sandvault 1 workspace is /Users/Shared/sv-pat, or /Users/Shared/sv-pat-PROFILE for a profile: give that with --from."),
                "{home}: {e:?}"
            );
        }
        assert!(src(Some("/Users/pat/old-sv-pat"), "x").is_ok());
        // A sandvault 1 sandbox home, or a place in it: the message names
        // the workspace that belongs to it.
        for (given, account, workspace) in [
            (
                "/Users/sandvault-pat",
                "sandvault-pat",
                "/Users/Shared/sv-pat",
            ),
            (
                "/Users/sandvault-pat-foo/",
                "sandvault-pat-foo",
                "/Users/Shared/sv-pat-foo",
            ),
            (
                "/Users/sandvault-pat-foo/code",
                "sandvault-pat-foo",
                "/Users/Shared/sv-pat-foo",
            ),
        ] {
            let e = src(Some(given), "x").unwrap_err();
            assert!(
                e.message().contains(&format!(
                    "is the home of the sandvault 1 sandbox account {account}, not a workspace. Its workspace is {workspace}: give that with --from."
                )),
                "{given}: {e:?}"
            );
        }
        // Not one: sv2's own workspaces, and a name that only looks alike.
        let e = src(Some("/Users/sandvault"), "x").unwrap_err();
        assert_eq!(
            e.message(),
            "/Users/sandvault is where sv2 keeps its own workspaces, not a sandvault 1 workspace. A sandvault 1 workspace is /Users/Shared/sv-pat, or /Users/Shared/sv-pat-PROFILE for a profile: give that with --from."
        );
        assert!(src(Some("/Users/pat/sandvault-pat"), "x").is_ok());
        assert!(src(Some("/Volumes/Users/sandvault-pat"), "x").is_ok());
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
        crate::accounts::uid()
    }

    #[test]
    fn the_source_must_be_a_directory_of_yours() {
        let s = Scratch::new("source");
        let dir = s.0.join("sv-pat");
        std::fs::create_dir(&dir).unwrap();
        assert!(open_source(&dir, me()).is_ok());

        std::os::unix::fs::symlink(&dir, s.0.join("link")).unwrap();
        let e = open_source(&s.0.join("link"), me()).unwrap_err();
        assert!(e.message().contains("symbolic link"), "{e:?}");

        std::fs::write(s.0.join("file"), "").unwrap();
        let e = open_source(&s.0.join("file"), me()).unwrap_err();
        assert!(e.message().contains("not a directory"), "{e:?}");

        let e = open_source(&s.0.join("missing"), me()).unwrap_err();
        assert!(e.message().contains("missing"), "{e:?}");

        // Root's, as a directory someone else made in /Users/Shared would
        // be someone else's.
        let e = open_source(Path::new("/usr"), me()).unwrap_err();
        assert!(e.message().contains("does not belong to you"), "{e:?}");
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
        assert_eq!(
            foreign_directories(&[s.0.join("repo")], me(), None),
            Ok(None)
        );
        assert_eq!(foreign_directories(&[], me(), None), Ok(None));
        // Under another UID everything here is someone else's: the first,
        // and how many.
        let other = me() + 1;
        assert_eq!(
            foreign_directories(&[s.0.join("repo")], other, None),
            Ok(Some((s.0.join("repo"), 2)))
        );
        // Nor when they are the account whose entries the repair takes over.
        assert_eq!(
            foreign_directories(&[s.0.join("repo")], other, Some(me())),
            Ok(None)
        );
        // A link to a directory is not followed.
        std::os::unix::fs::symlink("/usr", s.0.join("link")).unwrap();
        assert_eq!(
            foreign_directories(&[s.0.join("link")], me(), None),
            Ok(None)
        );
        // Root's, as one the sandbox could not have made is: found.
        let found = foreign_directories(&[PathBuf::from("/usr/share/man")], me(), None).unwrap();
        assert!(
            found
                .as_ref()
                .is_some_and(|(first, n)| first == Path::new("/usr/share/man") && *n > 1),
            "{found:?}"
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
            .map(|(n, _, f)| (n.to_str().unwrap().to_string(), f))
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
        for (name, _, f) in &entries {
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
        assert!(again.iter().all(|(_, _, f)| *f != Fate::Move), "{again:?}");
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
    fn only_a_known_phase_and_a_number_make_progress() {
        assert_eq!(
            session_progress(b"progress clone 45000 120000")
                .map(|(_, t)| t)
                .as_deref(),
            Some("[3/4] Cloning hard links  45,000 files, 120,000 directories")
        );
        assert_eq!(
            session_progress(b"progress repo 12 98000")
                .map(|(_, t)| t)
                .as_deref(),
            Some("[4/4] Fixing repositories  12 found, 98,000 directories")
        );
        assert_eq!(
            session_progress(b"progress clone 1 1")
                .map(|(_, t)| t)
                .as_deref(),
            Some("[3/4] Cloning hard links  1 file, 1 directory")
        );
        for other in [
            &b"progress clone"[..],
            b"progress clone 1",
            b"progress clone 1 ",
            b"progress clone 12x 1",
            b"progress clone -1 1",
            b"progress clone 1 2 3",
            b"progress clone 9999999999999 1",
            b"progress \x1b[2J 1",
            b"progress other 1",
            b"sv2: migrate: something",
            b"Progress clone 1",
        ] {
            assert_eq!(session_progress(other), None, "{other:?}");
        }
    }

    #[test]
    fn names_are_shown_safely_and_directories_end_in_a_slash() {
        let name = CString::new("evil\x1b[2Jname").unwrap();
        assert_eq!(shown(&name, false), "evil\\u{1b}[2Jname");
        assert_eq!(shown(&CString::new("repo").unwrap(), true), "repo/");
        assert_eq!(
            below(Path::new("/old/sv-pat/repo/x"), Path::new("/old/sv-pat")),
            "repo/x"
        );
    }

    #[test]
    fn what_is_never_copied_is_listed_by_reason() {
        use overlay::Left;
        let items = vec![
            (PathBuf::from(".git"), Left::Git),
            (PathBuf::from("hook"), Left::Link),
            (PathBuf::from("a/.git"), Left::Git),
        ];
        let lines: Vec<String> = by_reason(&items, Left::short)
            .iter()
            .map(Text::to_plain)
            .collect();
        assert_eq!(
            lines,
            [".git, a/.git  repositories", "hook          symbolic link"]
        );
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

    fn names<T>(items: &[(PathBuf, T)]) -> Vec<String> {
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
        assert_eq!(out.skipped[1].1, overlay::Left::Git, "{:?}", out.skipped);
        assert!(out.skipped[1].1.why().contains("work tree"));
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

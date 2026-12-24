//! `sv2 profile repair PATH`: give PATH, and everything below it, the access a file
//! created in the workspace gets by inheritance.
//!
//! Files moved into a workspace keep the permissions they had, and files kept
//! across `profile remove` and `profile add` name the old sandbox account.
//! Either way one of the two users cannot open them.
//!
//! This is the one place `sv2` works inside a workspace, which the sandbox
//! can write at any moment, so it is held to review-guidelines §1:
//!
//! - It runs as the host user. Nothing here is root.
//! - PATH is checked as text (no `..`, inside the caller's own workspace) and
//!   then opened one component at a time, never following a link.
//! - Every entry is opened without following links and is examined and
//!   changed through that descriptor, never by path. A name the sandbox swaps
//!   after the check is not the object that gets changed.
//! - Only regular files and directories are touched. Links are left alone,
//!   and a FIFO cannot block the walk (`O_NONBLOCK`, then the type is checked
//!   again on the descriptor).
//! - A file with more than one hard link is never changed: its other name
//!   may be outside the workspace. One that the host user and the sandbox
//!   account can both read as it is (`both_can_read`) is only logged; the
//!   rest are reported.
//! - An entry that belongs to some other account is skipped. Entries owned by
//!   the host user, by this profile's sandbox account, or by an account that
//!   no longer exists (a removed sandbox) are repaired.
//!
//! Two things are put right:
//!
//! - **Ownership.** An entry of the sandbox account, or of a removed one,
//!   becomes the host user's. No root is needed: the inherited ACL entry
//!   gives the host user the right to take ownership. Set-user-ID and
//!   set-group-ID bits are cleared first, so no file that runs as the host
//!   user comes out of this. Other mode bits are left as they are.
//! - **The ACL.** It becomes the one the kernel would have inherited from the
//!   workspace directory, computed from that directory's own ACL. The helper
//!   writes that ACL, and the sandbox cannot change it.
//!
//! One kind of entry the host user cannot put right: what the sandbox
//! account owns and has no ACL on (moved in from the sandbox home, or the
//! ACL removed). The host user may neither open it nor take it over. When
//! the walk meets such entries, the sandbox account is asked to hand them
//! back (`hand_back`: a command run in a session of the profile), and those
//! entries, and what is below them, are walked once more: the walk does not
//! go into an entry it skips, so nothing else needs it. The helper hands
//! back too, before it deletes the account in `profile remove`.
//!
//! The same walk runs by itself after `sv2 profile add` (both steps, so a
//! kept workspace works with the new account) and after `sv2 profile remove`
//! (ownership only: what is kept is then simply the host user's files).

use std::ffi::{c_char, c_int, c_void, CStr, CString, OsStr, OsString};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::Instant;

use sv2_common::Error;
use sv2_common::{account_name, valid_host_user, valid_profile, Obelus, WORKSPACE_ROOT};

use crate::accounts;
use crate::report::{
    count, escaped, grouped, walking, Item, Look, Mark, Progress, Report, Stream, Text,
};
use crate::said::{Block, Value};

/// Directories nested deeper than this below PATH are reported, not entered:
/// each level holds a descriptor open.
const MAX_DEPTH: usize = 64;

/// Why the repair left an entry as it was.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Skip {
    /// A file with more than one name: the other may be outside the
    /// workspace.
    HardLinked,
    /// An entry of an account that is neither the host user's nor the
    /// sandbox's.
    OtherAccount(u32),
    Other(String),
}

impl std::fmt::Display for Skip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Skip::HardLinked => {
                f.write_str("multiple hard links; may also exist outside the workspace")
            }
            Skip::OtherAccount(uid) => write!(f, "owned by another account (UID {uid})"),
            Skip::Other(why) => f.write_str(why),
        }
    }
}

/// Directories that hold what package managers and builds make, where
/// skipped entries tend to gather: the summary says so.
const GATHER: &[&str] = &[
    "node_modules",
    ".git",
    "target",
    ".venv",
    "venv",
    "__pycache__",
    ".cache",
    "Pods",
    "vendor",
    "build",
    "dist",
];

const ACL_HEADER: &str = "!#acl 1";
/// `ACL_TYPE_EXTENDED` from `<sys/acl.h>`.
const ACL_TYPE_EXTENDED: c_int = 0x100;

extern "C" {
    fn acl_get_fd_np(fd: c_int, acl_type: c_int) -> *mut c_void;
    fn acl_set_fd_np(fd: c_int, acl: *mut c_void, acl_type: c_int) -> c_int;
    fn acl_from_text(buf: *const c_char) -> *mut c_void;
    fn acl_to_text(acl: *mut c_void, len: *mut isize) -> *mut c_char;
    fn acl_free(obj: *mut c_void) -> c_int;
    fn acl_size(acl: *mut c_void) -> isize;
    fn acl_copy_ext_native(buf: *mut c_void, acl: *mut c_void, size: isize) -> isize;
}

/// The ACL of the file or directory at `path`, without following a link at
/// the last component; `None` when it has none. `Acl::text` has it as text.
pub(crate) fn acl_of(path: &Path) -> io::Result<Option<Acl>> {
    let fd = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    Acl::of_fd(fd.as_raw_fd())
}

/// An ACL from the system library, freed on drop.
pub(crate) struct Acl(*mut c_void);

impl Drop for Acl {
    fn drop(&mut self) {
        // SAFETY: the pointer came from acl_from_text or acl_get_fd_np and is
        // freed exactly once.
        unsafe { acl_free(self.0) };
    }
}

impl Acl {
    fn from_text(text: &str) -> Result<Acl, Error> {
        let c = CString::new(text)
            .map_err(|_| Error::new("ACL text contains a NUL byte", Obelus("zealous macaroon")))?;
        // SAFETY: `c` is a valid NUL-terminated string for the call.
        let p = unsafe { acl_from_text(c.as_ptr()) };
        if p.is_null() {
            return Err(Error::new(
                format!("the system rejected an ACL: {}", io::Error::last_os_error()),
                Obelus("whimsical anvil"),
            ));
        }
        Ok(Acl(p))
    }

    /// The ACL on an open file; `None` when it has none.
    fn of_fd(fd: RawFd) -> io::Result<Option<Acl>> {
        // SAFETY: `fd` is an open descriptor owned by the caller.
        let p = unsafe { acl_get_fd_np(fd, ACL_TYPE_EXTENDED) };
        if !p.is_null() {
            return Ok(Some(Acl(p)));
        }
        let e = io::Error::last_os_error();
        if e.raw_os_error() == Some(libc::ENOENT) {
            Ok(None)
        } else {
            Err(e)
        }
    }

    pub(crate) fn text(&self) -> Result<String, Error> {
        // SAFETY: self.0 is a live ACL.
        let p = unsafe { acl_to_text(self.0, std::ptr::null_mut()) };
        if p.is_null() {
            return Err(Error::new(
                format!("cannot read an ACL: {}", io::Error::last_os_error()),
                Obelus("smug wheelbarrow"),
            ));
        }
        // SAFETY: acl_to_text returned a NUL-terminated string, freed only
        // after it is copied.
        let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
        // SAFETY: freed once, with acl_free, as the API requires.
        unsafe { acl_free(p.cast()) };
        Ok(s)
    }

    /// The ACL in the system's binary form: per entry an account's UUID,
    /// flags and rights. Two ACLs are compared in this form. As text each
    /// entry carries the account's name, which the system looks up for
    /// every ACL it prints.
    fn bytes(&self) -> Result<Vec<u8>, Error> {
        let failed = |o: Obelus| {
            Error::new(
                format!("cannot read an ACL: {}", io::Error::last_os_error()),
                o,
            )
        };
        // SAFETY: self.0 is a live ACL.
        let size = unsafe { acl_size(self.0) };
        let Ok(len) = usize::try_from(size) else {
            return Err(failed(Obelus("persnickety croquet")));
        };
        let mut buf = vec![0u8; len];
        // SAFETY: self.0 is a live ACL, and the buffer is as large as
        // acl_size says the copy needs.
        let n = unsafe { acl_copy_ext_native(buf.as_mut_ptr().cast(), self.0, size) };
        let Ok(n) = usize::try_from(n) else {
            return Err(failed(Obelus("frisky clarinet")));
        };
        buf.truncate(n);
        Ok(buf)
    }

    fn set_on(&self, fd: RawFd) -> io::Result<()> {
        // SAFETY: `fd` is an open descriptor and self.0 a live ACL.
        if unsafe { acl_set_fd_np(fd, self.0, ACL_TYPE_EXTENDED) } == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

/// The ACL a new child inherits from a directory whose ACL is `parent`, in
/// the text form of `acl_to_text`:
///
/// ```text
/// !#acl 1
/// user:<uuid>:<name>:<id>:allow,file_inherit,directory_inherit:read,write
/// ```
///
/// This follows the kernel. A file takes the entries marked `file_inherit`,
/// a directory those marked `directory_inherit`. The copy is marked
/// `inherited`; a directory keeps the inherit flags so its own children
/// inherit in turn (unless `limit_inherit`), and loses `only_inherit` so the
/// entry applies to it.
///
/// The result has only the header line when nothing is inheritable.
pub fn inherited_acl_text(parent: &str, is_dir: bool) -> Result<String, Error> {
    const KNOWN_FLAGS: &[&str] = &[
        "inherited",
        "file_inherit",
        "directory_inherit",
        "limit_inherit",
        "only_inherit",
    ];
    let mut lines = parent.lines();
    if lines.next() != Some(ACL_HEADER) {
        return Err(Error::new(
            "unexpected ACL format",
            Obelus("restless cauldron"),
        ));
    }
    let mut out = format!("{ACL_HEADER}\n");
    for line in lines.filter(|l| !l.is_empty()) {
        let bad = |o: Obelus| Error::new(format!("unexpected ACL entry: {line}"), o);
        let fields: Vec<&str> = line.split(':').collect();
        let [kind, uuid, name, id, tag_flags, rights] = fields.as_slice() else {
            return Err(bad(Obelus("dapper pangolin")));
        };
        let mut tf = tag_flags.split(',');
        let tag = tf.next().filter(|t| matches!(*t, "allow" | "deny"));
        let tag = tag.ok_or_else(|| bad(Obelus("reclusive badger")))?;
        let flags: Vec<&str> = tf.collect();
        if flags.iter().any(|f| !KNOWN_FLAGS.contains(f)) {
            return Err(bad(Obelus("sullen griffin")));
        }
        let wanted = if is_dir {
            "directory_inherit"
        } else {
            "file_inherit"
        };
        if !flags.contains(&wanted) {
            continue;
        }
        let mut new_flags = vec![tag, "inherited"];
        if is_dir && !flags.contains(&"limit_inherit") {
            for keep in ["file_inherit", "directory_inherit"] {
                if flags.contains(&keep) {
                    new_flags.push(keep);
                }
            }
        }
        out.push_str(&format!(
            "{kind}:{uuid}:{name}:{id}:{}:{rights}\n",
            new_flags.join(",")
        ));
    }
    Ok(out)
}

/// What `repair PATH` names: a profile of the caller's, and a path below
/// that profile's workspace (empty for the workspace itself).
#[derive(Debug, PartialEq, Eq)]
pub struct Target {
    pub profile: String,
    pub rel: Vec<OsString>,
}

/// Decide, from the text of the path alone, whether it is inside one of the
/// caller's workspaces. Nothing is opened and no link is resolved here; the
/// components are opened one at a time, without following links, later.
pub fn resolve(arg: &OsStr, cwd: Option<&Path>, host_user: &str) -> Result<Target, Error> {
    let arg_path = Path::new(arg);
    let abs: PathBuf = if arg_path.is_absolute() {
        arg_path.to_path_buf()
    } else {
        cwd.ok_or_else(|| {
            Error::new(
                "cannot find the current directory",
                Obelus("obstinate unicycle"),
            )
        })?
        .join(arg_path)
    };
    let mut parts: Vec<&OsStr> = Vec::new();
    for c in abs.components() {
        match c {
            Component::RootDir | Component::CurDir => {}
            Component::Normal(p) => parts.push(p),
            Component::ParentDir => {
                return Err(Error::new(
                    "the path must not contain '..'",
                    Obelus("startled tortoise"),
                ));
            }
            Component::Prefix(_) => {
                return Err(Error::new("unsupported path", Obelus("dithering dormouse")))
            }
        }
    }
    let outside = |o: Obelus| {
        Error::new(
            format!(
                "{} is not inside one of your workspaces ({WORKSPACE_ROOT}/{host_user}/PROFILE)",
                abs.display()
            ),
            o,
        )
    };
    let root_parts: Vec<&OsStr> = Path::new(WORKSPACE_ROOT)
        .components()
        .filter_map(|c| match c {
            Component::Normal(p) => Some(p),
            _ => None,
        })
        .collect();
    let n = root_parts.len();
    if parts.len() < n + 2 || parts[..n] != root_parts[..] || parts[n] != OsStr::new(host_user) {
        return Err(outside(Obelus("whimsical gondola")));
    }
    let profile = parts[n + 1]
        .to_str()
        .filter(|p| valid_profile(p))
        .ok_or_else(|| outside(Obelus("nonchalant hedgehog")))?;
    Ok(Target {
        profile: profile.to_string(),
        rel: parts[n + 2..].iter().map(|p| (*p).to_owned()).collect(),
    })
}

#[derive(Debug, Default)]
pub struct Stats {
    pub repaired: u64,
    pub unchanged: u64,
    /// Path and reason for everything that was not repaired.
    pub skipped: Vec<(PathBuf, Skip)>,
    /// Files with more than one hard link, left as they are, that the host
    /// user and the sandbox account can both read already: logged, not
    /// reported. `migrate` repairs each again once its clone leaves it one
    /// name.
    pub shared: Vec<PathBuf>,
    /// The skipped that belong to the sandbox account and refused the host
    /// user. Only that account can open them; see `hand_back`. The walk
    /// did not go into them.
    pub held: Vec<Held>,
}

/// An entry the sandbox account holds, as the walk met it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub path: PathBuf,
    /// How deep below what was repaired it is, for `MAX_DEPTH`.
    depth: usize,
}

/// Told how many entries the walk has looked at so far, after each one.
pub(crate) type OnEntry<'a> = &'a mut dyn FnMut(u64);

/// Where a repair with a hand-back is, for its line of progress.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pass {
    /// The walk, and how many entries it has looked at.
    First(u64),
    /// The sandbox account hands back what it holds; this can take as long
    /// as a walk, and says nothing while it runs.
    /// And how many entries it holds.
    HandBack(usize),
    /// The walk of what it held, after the hand-back.
    Again(u64),
}

struct Walk<'a> {
    host_uid: u32,
    /// The host user's primary group, which every entry is given. Access
    /// comes from the ACLs, which name the two accounts; the group is only
    /// made the same everywhere, as new entries get it from the workspace
    /// directory. `None` when the account has none to be found.
    host_gid: Option<u32>,
    sandbox_uid: Option<u32>,
    /// Another account whose entries are taken over as the sandbox's are:
    /// sandvault 1's sandbox account, in `sv2 profile migrate`.
    adopt_uid: Option<u32>,
    dev: libc::dev_t,
    /// `None`: ownership only, ACLs are left alone.
    models: Option<Models>,
    stats: Stats,
    progress: OnEntry<'a>,
    seen: u64,
}

/// The ACLs to write, with their binary form for comparison.
struct Models {
    file_acl: Acl,
    file_bytes: Vec<u8>,
    dir_acl: Acl,
    dir_bytes: Vec<u8>,
}

impl Models {
    /// From the ACL of the open workspace directory `root`.
    fn from_root(root: RawFd, root_path: &Path) -> Result<Models, Error> {
        let root_acl = Acl::of_fd(root)
            .map_err(|e| {
                Error::new(
                    format!("cannot read the ACL of {}: {e}", root_path.display()),
                    Obelus("fastidious cuttlefish"),
                )
            })?
            .map(|a| a.text())
            .transpose()?
            .unwrap_or_else(|| format!("{ACL_HEADER}\n"));
        let file_model = inherited_acl_text(&root_acl, false)?;
        let dir_model = inherited_acl_text(&root_acl, true)?;
        let header_only = format!("{ACL_HEADER}\n");
        if file_model == header_only || dir_model == header_only {
            return Err(Error::new(
                format!("{} has no inheritable ACL to copy", root_path.display()),
                Obelus("contrite chandelier"),
            ));
        }
        let file_acl = Acl::from_text(&file_model)?;
        let dir_acl = Acl::from_text(&dir_model)?;
        Ok(Models {
            file_bytes: file_acl.bytes()?,
            file_acl,
            dir_bytes: dir_acl.bytes()?,
            dir_acl,
        })
    }
}

/// What a walk changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum What {
    /// Ownership and ACLs.
    Everything,
    /// Ownership only. Needs nothing from the workspace directory's ACL.
    OwnershipOnly,
}

pub(crate) fn cstr(name: &OsStr) -> Result<CString, Error> {
    CString::new(name.as_bytes())
        .map_err(|_| Error::new("name contains a NUL byte", Obelus("raucous wheelbarrow")))
}

pub(crate) fn fstat(fd: RawFd) -> io::Result<libc::stat> {
    // SAFETY: stat is plain integers, for which all zeroes is valid.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: `st` is a valid out-pointer; it is read only on success.
    if unsafe { libc::fstat(fd, &mut st) } == 0 {
        Ok(st)
    } else {
        Err(io::Error::last_os_error())
    }
}

pub(crate) fn lstat_at(dir: RawFd, name: &CStr) -> io::Result<libc::stat> {
    // SAFETY: stat is plain integers, for which all zeroes is valid.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: `name` is NUL-terminated and `st` a valid out-pointer.
    if unsafe { libc::fstatat(dir, name.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW) } == 0 {
        Ok(st)
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Open `name` in `dir` without following a link in the last component.
/// `O_NONBLOCK` so that a FIFO planted under the name returns at once.
pub(crate) fn open_at(dir: RawFd, name: &CStr, directory: bool) -> io::Result<OwnedFd> {
    let mut flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC;
    if directory {
        flags |= libc::O_DIRECTORY;
    }
    // SAFETY: `name` is NUL-terminated.
    let fd = unsafe { libc::openat(dir, name.as_ptr(), flags) };
    if fd < 0 {
        Err(io::Error::last_os_error())
    } else {
        // SAFETY: a non-negative result is a new descriptor that nothing
        // else owns.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }
}

fn open_dir_path(path: &str) -> io::Result<OwnedFd> {
    let c = CString::new(path).map_err(|_| io::Error::from_raw_os_error(libc::EINVAL))?;
    open_at(libc::AT_FDCWD, &c, true)
}

/// The names in an open directory, without `.` and `..`.
pub(crate) fn list(dir: RawFd) -> Result<Vec<CString>, Error> {
    // SAFETY: plain system call on a descriptor the caller holds open.
    let dup = unsafe { libc::fcntl(dir, libc::F_DUPFD_CLOEXEC, 0) };
    if dup < 0 {
        return Err(Error::new(
            format!("cannot read the directory: {}", io::Error::last_os_error()),
            Obelus("drowsy bobbin"),
        ));
    }
    // SAFETY: on success fdopendir takes ownership of the duplicate, which
    // closedir releases below; on failure it is still ours to close.
    let d = unsafe { libc::fdopendir(dup) };
    if d.is_null() {
        let e = io::Error::last_os_error();
        // SAFETY: as above: fdopendir did not take it.
        unsafe { libc::close(dup) };
        return Err(Error::new(
            format!("cannot read the directory: {e}"),
            Obelus("wobbly bandicoot"),
        ));
    }
    // The duplicate shares its offset with `dir`.
    // SAFETY: `d` is an open stream.
    unsafe { libc::rewinddir(d) };
    // SAFETY: `d` is an open stream.
    let names = unsafe { read_names(d) };
    // SAFETY: `d` is open, and closed only here.
    unsafe { libc::closedir(d) };
    names
}

/// The names the directory stream `d` gives, without `.` and `..`, to its
/// end. A read that fails partway is an error, not a shorter list: a caller
/// that took it for the whole directory would report as done what it never
/// saw.
///
/// # Safety
/// `d` must be an open directory stream.
unsafe fn read_names(d: *mut libc::DIR) -> Result<Vec<CString>, Error> {
    let mut names = Vec::new();
    loop {
        // readdir gives NULL both at the end and on an error; only errno
        // tells them apart.
        // SAFETY: __error has no preconditions.
        let errno = unsafe { libc::__error() };
        // SAFETY: it points to this thread's errno.
        unsafe { *errno = 0 };
        // SAFETY: `d` is an open stream, as this function's contract.
        let ent = unsafe { libc::readdir(d) };
        if ent.is_null() {
            let e = io::Error::last_os_error();
            return match e.raw_os_error() {
                None | Some(0) => Ok(names),
                Some(_) => Err(Error::new(
                    format!("reading it stopped after {} entries: {e}", names.len()),
                    Obelus("nervous hedgehog"),
                )),
            };
        }
        // SAFETY: a non-null result points at an entry valid until the next
        // readdir.
        let ent = unsafe { &*ent };
        // SAFETY: d_name is a NUL-terminated string, copied before the next
        // readdir.
        let name = unsafe { CStr::from_ptr(ent.d_name.as_ptr()) };
        if name.to_bytes() != b"." && name.to_bytes() != b".." {
            names.push(name.to_owned());
        }
    }
}

/// Clear the set-user-ID and set-group-ID bits of the open file, if it has
/// either.
fn clear_set_id(fd: RawFd) -> Result<(), Error> {
    const SET_ID: libc::mode_t = libc::S_ISUID | libc::S_ISGID;
    let st = fstat(fd)
        .map_err(|e| Error::new(format!("cannot stat: {e}"), Obelus("solemn macaroon")))?;
    if st.st_mode & SET_ID == 0 {
        return Ok(());
    }
    // SAFETY: `fd` is an open descriptor.
    if unsafe { libc::fchmod(fd, st.st_mode & 0o7777 & !SET_ID) } != 0 {
        return Err(Error::new(
            format!("cannot clear set-ID bits: {}", io::Error::last_os_error()),
            Obelus("bumbling ukulele"),
        ));
    }
    Ok(())
}

/// Whether the host user and the sandbox account can both read the file
/// whose `stat` is `st` and whose ACL is `acl` (in `acl_to_text` form;
/// empty when it has none), as it is. Errs toward "no", which reports the
/// file: any deny entry, no sandbox account, or rights that may come only
/// through a group other than everyone count as none.
fn both_can_read(st: &libc::stat, acl: &str, host: u32, sandbox: Option<u32>) -> bool {
    let Some(sandbox) = sandbox else {
        return false;
    };
    // `kind:UUID:name:id:verdict[,flags]:rights`; the first line is a header.
    let mut readers: Vec<(&str, &str, &str)> = Vec::new();
    for line in acl.lines().filter(|l| !l.starts_with('!')) {
        let f: Vec<&str> = line.split(':').collect();
        let [kind, _uuid, name, id, verdict, rights] = f.as_slice() else {
            return false;
        };
        match verdict.split(',').next() {
            Some("allow") => {}
            _ => return false,
        }
        if rights.split(',').any(|r| r == "read") {
            readers.push((kind, name, id));
        }
    }
    let can_read = |uid: u32| {
        let by_acl = readers.iter().any(|(kind, name, id)| {
            (*kind == "user" && *id == uid.to_string().as_str())
                || (*kind == "group" && *name == "everyone")
        });
        // The owner has the owner's bits; anyone else the group's or the
        // other's, as their groups decide: both, to be sure.
        let by_mode = if st.st_uid == uid {
            st.st_mode & 0o400 != 0
        } else {
            st.st_mode & 0o044 == 0o044
        };
        by_acl || by_mode
    };
    can_read(host) && can_read(sandbox)
}

impl Walk<'_> {
    fn skip(&mut self, path: &Path, why: impl Into<String>) {
        self.skip_as(path, Skip::Other(why.into()));
    }

    fn skip_as(&mut self, path: &Path, why: Skip) {
        self.stats.skipped.push((path.to_path_buf(), why));
    }

    /// Skip an entry of `owner`, `depth` deep, that the host user was
    /// refused.
    fn skip_refused(&mut self, path: &Path, owner: u32, depth: usize, why: impl Into<String>) {
        if Some(owner) == self.sandbox_uid {
            self.stats.held.push(Held {
                path: path.to_path_buf(),
                depth,
            });
        }
        self.skip(path, why);
    }

    /// Repair the entry `name` in the open directory `dir`, and what is
    /// below it. `path` is only for messages.
    fn entry(&mut self, dir: RawFd, name: &CStr, path: &Path, depth: usize) {
        self.seen += 1;
        (self.progress)(self.seen);
        let st = match lstat_at(dir, name) {
            Ok(st) => st,
            Err(e) => return self.skip(path, e.to_string()),
        };
        let is_dir = match st.st_mode & libc::S_IFMT {
            // Access to a link is decided by what it points to.
            libc::S_IFLNK => return,
            libc::S_IFDIR => true,
            libc::S_IFREG => false,
            _ => return self.skip(path, "not a regular file or directory"),
        };
        let fd = match open_at(dir, name, is_dir) {
            Ok(fd) => fd,
            Err(e) => {
                return self.skip_refused(path, st.st_uid, depth, format!("cannot open: {e}"))
            }
        };
        // From here on, only the descriptor: the name may already be
        // something else.
        let st = match fstat(fd.as_raw_fd()) {
            Ok(st) => st,
            Err(e) => return self.skip(path, e.to_string()),
        };
        let kind = st.st_mode & libc::S_IFMT;
        if kind != (if is_dir { libc::S_IFDIR } else { libc::S_IFREG }) {
            return self.skip(path, "changed while being examined");
        }
        if st.st_dev != self.dev {
            return self.skip(path, "on another volume");
        }
        if !is_dir && st.st_nlink > 1 {
            // Never changed; only looked at, through the descriptor.
            let acl = match Acl::of_fd(fd.as_raw_fd()) {
                Ok(Some(acl)) => acl.text().ok(),
                Ok(None) => Some(String::new()),
                Err(_) => None,
            };
            let readable =
                acl.is_some_and(|acl| both_can_read(&st, &acl, self.host_uid, self.sandbox_uid));
            if readable {
                self.stats.shared.push(path.to_path_buf());
                return;
            }
            return self.skip_as(path, Skip::HardLinked);
        }
        let owner = st.st_uid;
        if owner != self.host_uid
            && Some(owner) != self.sandbox_uid
            && Some(owner) != self.adopt_uid
            && accounts::by_uid(owner).is_some()
        {
            return self.skip_as(path, Skip::OtherAccount(owner));
        }

        let mut changed = false;
        if owner != self.host_uid {
            if let Err(why) = self.take_ownership(fd.as_raw_fd(), &st) {
                return self.skip_refused(path, owner, depth, why.shown());
            }
            changed = true;
        }
        if let Some(gid) = self.host_gid.filter(|g| *g != st.st_gid) {
            if let Err(why) = self.take_group(fd.as_raw_fd(), gid) {
                return self.skip(path, why.shown());
            }
            changed = true;
        }
        // Before the ACL: the sandbox is never given a set-ID file, even
        // for a moment. Writing one would let it choose what runs with the
        // rights of the owner (the host user) or the group; nothing in a
        // workspace needs those bits. Directories keep theirs: on macOS
        // they mean nothing there.
        if self.models.is_some() && !is_dir {
            if let Err(why) = clear_set_id(fd.as_raw_fd()) {
                return self.skip(path, why.shown());
            }
            if fstat(fd.as_raw_fd()).is_ok_and(|now| now.st_mode != st.st_mode) {
                changed = true;
            }
        }
        if let Some(models) = &self.models {
            let current = match Acl::of_fd(fd.as_raw_fd()) {
                Ok(Some(acl)) => match acl.bytes() {
                    Ok(b) => b,
                    Err(e) => return self.skip(path, e.shown()),
                },
                Ok(None) => Vec::new(),
                Err(e) => return self.skip(path, format!("cannot read ACL: {e}")),
            };
            let (acl, wanted) = if is_dir {
                (&models.dir_acl, &models.dir_bytes)
            } else {
                (&models.file_acl, &models.file_bytes)
            };
            if current != *wanted {
                if let Err(e) = acl.set_on(fd.as_raw_fd()) {
                    return self.skip(path, format!("cannot change ACL: {e}"));
                }
                changed = true;
            }
        }
        if changed {
            self.stats.repaired += 1;
        } else {
            self.stats.unchanged += 1;
        }

        if is_dir {
            if depth >= MAX_DEPTH {
                return self.skip(
                    path,
                    "nested too deeply; run sv2 profile repair on it directly",
                );
            }
            self.children(fd.as_raw_fd(), path, depth + 1);
        }
    }

    /// Make the open entry the host user's.
    ///
    /// A set-ID file that became the host user's would run as the host user,
    /// so those bits are cleared before the change. Its present owner can
    /// set them again in the moment between, so they are cleared after it as
    /// well; from then on nobody but the host user can set them (the kernel
    /// lets only the owner, whatever the ACL says).
    fn take_ownership(&self, fd: RawFd, st: &libc::stat) -> Result<(), Error> {
        const SET_ID: libc::mode_t = libc::S_ISUID | libc::S_ISGID;
        // `o` is the caller's obelus: the two calls fail for different reasons.
        let clear_set_id = |mode: libc::mode_t, o: Obelus| -> Result<(), Error> {
            if mode & SET_ID == 0 {
                return Ok(());
            }
            // SAFETY: `fd` is an open descriptor.
            if unsafe { libc::fchmod(fd, mode & 0o7777 & !SET_ID) } == 0 {
                Ok(())
            } else {
                Err(Error::new(
                    format!("cannot clear set-ID bits: {}", io::Error::last_os_error()),
                    o,
                ))
            }
        };
        clear_set_id(st.st_mode, Obelus("unruly blunderbuss"))?;
        // SAFETY: `fd` is an open descriptor; a GID of -1 leaves the group.
        if unsafe { libc::fchown(fd, self.host_uid, libc::gid_t::MAX) } != 0 {
            return Err(Error::new(
                format!("cannot take ownership: {}", io::Error::last_os_error()),
                Obelus("reclusive lamppost"),
            ));
        }
        clear_set_id(
            fstat(fd)
                .map_err(|e| {
                    Error::new(format!("cannot stat: {e}"), Obelus("restless lighthouse"))
                })?
                .st_mode,
            Obelus("gregarious ukulele"),
        )?;
        let now = fstat(fd)
            .map_err(|e| Error::new(format!("cannot stat: {e}"), Obelus("befuddled thimble")))?;
        if now.st_uid != self.host_uid || now.st_mode & SET_ID != 0 {
            return Err(Error::new(
                "not an ordinary file of yours afterwards",
                Obelus("forlorn thimble"),
            ));
        }
        Ok(())
    }

    /// Give the open entry, which is the host user's by now, the group
    /// `gid`. A set-group-ID file would then run with that group's rights,
    /// so the bit is cleared first; as the owner the host user may, and
    /// nobody else can set it again.
    fn take_group(&self, fd: RawFd, gid: u32) -> Result<(), Error> {
        let st = fstat(fd)
            .map_err(|e| Error::new(format!("cannot stat: {e}"), Obelus("clumsy foghorn")))?;
        if st.st_mode & libc::S_ISGID != 0 && st.st_mode & libc::S_IFMT != libc::S_IFDIR {
            // SAFETY: `fd` is an open descriptor.
            if unsafe { libc::fchmod(fd, st.st_mode & 0o7777 & !libc::S_ISGID) } != 0 {
                return Err(Error::new(
                    format!(
                        "cannot clear set-group-ID bit: {}",
                        io::Error::last_os_error()
                    ),
                    Obelus("bewildered mandolin"),
                ));
            }
        }
        // SAFETY: `fd` is an open descriptor; a UID of -1 leaves the owner.
        if unsafe { libc::fchown(fd, libc::uid_t::MAX, gid) } != 0 {
            return Err(Error::new(
                format!("cannot change group: {}", io::Error::last_os_error()),
                Obelus("fretful foghorn"),
            ));
        }
        Ok(())
    }

    fn children(&mut self, dir: RawFd, path: &Path, depth: usize) {
        let names = match list(dir) {
            Ok(n) => n,
            Err(e) => return self.skip(path, e.shown()),
        };
        for name in names {
            let child = path.join(OsStr::from_bytes(name.to_bytes()));
            self.entry(dir, &name, &child, depth);
        }
    }
}

/// The accounts a repair deals with: the host user, whose entries become
/// theirs, and the accounts whose entries are taken over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owners {
    pub host: u32,
    /// The profile's sandbox account.
    pub sandbox: Option<u32>,
    /// Another account whose entries are taken over as well, where the
    /// kernel allows it: sandvault 1's sandbox account, in `sv2 profile migrate`.
    /// Any other account's entries are left alone.
    pub adopt: Option<u32>,
}

/// Repair `rel` below the open workspace directory `root` (everything in the
/// workspace when `rel` is empty). The workspace directory itself is never
/// changed: its ACL is the helper's, and is the model for everything else.
pub fn repair_in(
    root: &OwnedFd,
    root_path: &Path,
    rel: &[OsString],
    owners: Owners,
    what: What,
    progress: OnEntry<'_>,
) -> Result<Stats, Error> {
    let mut walk = Walk::new(root, root_path, owners, what, progress)?;
    walk.target(root, root_path, rel, 0)?;
    Ok(walk.stats)
}

/// Repair, again, each entry in `held` and what is below it: what the first
/// walk skipped, once the sandbox account has handed it back. One that
/// cannot be reached now (gone, or a link in its place) is skipped.
fn repair_held(
    root: &OwnedFd,
    root_path: &Path,
    held: &[Held],
    owners: Owners,
    what: What,
    progress: OnEntry<'_>,
) -> Result<Stats, Error> {
    let mut walk = Walk::new(root, root_path, owners, what, progress)?;
    for h in held {
        // Below `root_path` always, as the walk made it; were it not, it
        // must still be counted.
        let rel: Vec<OsString> = h
            .path
            .strip_prefix(root_path)
            .map(|r| r.iter().map(OsStr::to_os_string).collect())
            .unwrap_or_default();
        if rel.is_empty() {
            walk.skip(&h.path, "not below the workspace");
            continue;
        }
        if let Err(e) = walk.target(root, root_path, &rel, h.depth) {
            walk.skip(&h.path, e.shown());
        }
    }
    Ok(walk.stats)
}

impl<'a> Walk<'a> {
    fn new(
        root: &OwnedFd,
        root_path: &Path,
        owners: Owners,
        what: What,
        progress: OnEntry<'a>,
    ) -> Result<Walk<'a>, Error> {
        let Owners {
            host: host_uid,
            sandbox: sandbox_uid,
            adopt: adopt_uid,
        } = owners;
        let models = match what {
            What::Everything => Some(Models::from_root(root.as_raw_fd(), root_path)?),
            What::OwnershipOnly => None,
        };
        let dev = fstat(root.as_raw_fd())
            .map_err(|e| {
                Error::new(
                    format!("{}: {e}", root_path.display()),
                    Obelus("reclusive dormouse"),
                )
            })?
            .st_dev;
        Ok(Walk {
            host_uid,
            host_gid: accounts::by_uid(host_uid).map(|a| a.gid),
            sandbox_uid,
            adopt_uid,
            dev,
            models,
            stats: Stats::default(),
            progress,
            seen: 0,
        })
    }

    /// Repair `rel` below `root` (everything in it when `rel` is empty);
    /// `rel` is `depth` deep below what is repaired.
    fn target(
        &mut self,
        root: &OwnedFd,
        root_path: &Path,
        rel: &[OsString],
        depth: usize,
    ) -> Result<(), Error> {
        let Some((last, parents)) = rel.split_last() else {
            self.children(root.as_raw_fd(), root_path, depth);
            return Ok(());
        };
        // Down to the parent of the target, one component at a time. A link
        // anywhere on the way is an error, not something to follow.
        let mut path = root_path.to_path_buf();
        let mut held: Option<OwnedFd> = None;
        for comp in parents {
            path.push(comp);
            let dir = held.as_ref().map_or(root.as_raw_fd(), |fd| fd.as_raw_fd());
            let name = cstr(comp)?;
            // Not followed either way; the look is only to say why. On macOS the
            // open reports a link as "not a directory".
            let next = open_at(dir, &name, true).map_err(|e| match lstat_at(dir, &name) {
                Ok(st) if st.st_mode & libc::S_IFMT == libc::S_IFLNK => Error::new(
                    format!("{} is a symbolic link", path.display()),
                    Obelus("plucky kettle"),
                ),
                _ => Error::new(
                    format!("{}: {e}", path.display()),
                    Obelus("petulant bellows"),
                ),
            })?;
            held = Some(next);
        }
        path.push(last);
        let dir = held.as_ref().map_or(root.as_raw_fd(), |fd| fd.as_raw_fd());
        let name = cstr(last)?;
        match lstat_at(dir, &name) {
            Err(e) => {
                return Err(Error::new(
                    format!("{}: {e}", path.display()),
                    Obelus("doleful radish"),
                ))
            }
            Ok(st) if st.st_mode & libc::S_IFMT == libc::S_IFLNK => {
                return Err(Error::new(
                    format!("{} is a symbolic link", path.display()),
                    Obelus("rumpled unicycle"),
                ));
            }
            Ok(_) => {}
        }
        self.entry(dir, &name, &path, depth);
        Ok(())
    }
}

/// Open `<WORKSPACE_ROOT>/<user>/<profile>`. The two directories above the
/// workspace must be root's and not writable by anyone else: then nobody but
/// root can have put a different directory under the workspace's name.
pub(crate) fn open_workspace(
    host_user: &str,
    host_uid: u32,
    profile: &str,
) -> Result<OwnedFd, Error> {
    // The caller's two obelus: for a directory it cannot stat, and for
    // one that is not root's.
    let root_only = |fd: &OwnedFd, path: &str, stat: Obelus, owner: Obelus| {
        let st = fstat(fd.as_raw_fd()).map_err(|e| Error::new(format!("{path}: {e}"), stat))?;
        if st.st_uid != 0 || st.st_mode & 0o022 != 0 {
            return Err(Error::new(
                format!("{path} is not a root-owned, protected directory"),
                owner,
            ));
        }
        Ok::<(), Error>(())
    };
    let not_installed = |e: io::Error| {
        Error::new(
            format!("{WORKSPACE_ROOT}: {e} (is sandvault2 installed?)"),
            Obelus("testy alpaca"),
        )
    };
    let top = open_dir_path(WORKSPACE_ROOT).map_err(not_installed)?;
    root_only(
        &top,
        WORKSPACE_ROOT,
        Obelus("mirthful seahorse"),
        Obelus("worried umbrella"),
    )?;

    let user_path = format!("{WORKSPACE_ROOT}/{host_user}");
    let no_profile = |o: Obelus| {
        Error::new(
            format!(
                "no workspace for profile '{profile}'; create it with: sv2 profile add {profile}"
            ),
            o,
        )
    };
    let user_dir = open_at(top.as_raw_fd(), &cstr(OsStr::new(host_user))?, true)
        .map_err(|_| no_profile(Obelus("frisky colander")))?;
    root_only(
        &user_dir,
        &user_path,
        Obelus("tardy ferret"),
        Obelus("befuddled cobbler"),
    )?;

    let ws_path = format!("{user_path}/{profile}");
    let ws = open_at(user_dir.as_raw_fd(), &cstr(OsStr::new(profile))?, true)
        .map_err(|_| no_profile(Obelus("sullen dormouse")))?;
    let st = fstat(ws.as_raw_fd())
        .map_err(|e| Error::new(format!("{ws_path}: {e}"), Obelus("unruly squid")))?;
    if st.st_uid != host_uid {
        return Err(Error::new(
            format!("{ws_path} does not belong to you"),
            Obelus("blithe pretzel"),
        ));
    }
    Ok(ws)
}

pub(crate) fn current_user() -> Result<(u32, String), Error> {
    let uid = accounts::uid();
    let me = accounts::by_uid(uid)
        .ok_or_else(|| Error::new(format!("no account for UID {uid}"), Obelus("hasty gumdrop")))?;
    let name = me.name.into_string().map_err(|_| {
        Error::new(
            "your user name is not valid UTF-8",
            Obelus("sleepy mandolin"),
        )
    })?;
    Ok((uid, name))
}

/// Have the sandbox account let the host user at what it owns in the
/// workspace: an entry it owns that has no ACL is closed to the host user,
/// and only its owner can change that. The command runs in a session of the
/// profile, as the sandbox user under its sandbox, like anything else the
/// host wants done on the sandbox's side.
///
/// It says nothing and its result is not looked at: the walk that follows
/// reports what is still closed.
fn hand_back(host_user: &str, profile: &str, sandbox_uid: u32) {
    let argv =
        sv2_common::hand_back_argv(host_user, profile, sandbox_uid, sv2_common::FileFlags::Keep);
    let status = crate::launch_command(profile, crate::HAND_BACK_SESSION)
        .arg("--")
        .args(&argv)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    // Says so when the helper is out of date or the user may not call it.
    if let Ok(status) = status {
        if !status.success() {
            crate::explain_call_failure(status);
        }
    }
}

/// The host user, for a repair with a hand-back.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Host<'a> {
    pub uid: u32,
    pub user: &'a str,
    /// The profile, whose sandbox account hands back what it holds.
    pub profile: &'a str,
    /// See `Owners::adopt`.
    pub adopt: Option<u32>,
}

/// `repair_in`, and once more after the sandbox account of `profile` has
/// handed back whatever the first walk found closed.
pub(crate) fn repair_with_hand_back(
    root: &OwnedFd,
    root_path: &Path,
    rel: &[OsString],
    host: Host<'_>,
    what: What,
    progress: &mut dyn FnMut(Pass),
) -> Result<Stats, Error> {
    let Host {
        uid: host_uid,
        user: host_user,
        profile,
        adopt,
    } = host;
    let sandbox_uid = accounts::by_name(&account_name(host_user, profile)).map(|a| a.uid);
    let owners = Owners {
        host: host_uid,
        sandbox: sandbox_uid,
        adopt,
    };
    let first = repair_in(root, root_path, rel, owners, what, &mut |n| {
        progress(Pass::First(n))
    })?;
    let Some(uid) = sandbox_uid.filter(|_| !first.held.is_empty()) else {
        return Ok(first);
    };
    progress(Pass::HandBack(first.held.len()));
    hand_back(host_user, profile, uid);
    let second = repair_held(root, root_path, &first.held, owners, what, &mut |n| {
        progress(Pass::Again(n))
    })?;
    Ok(merge(first, second))
}

/// The stats of a repair whose held entries (`first.held`) were walked once
/// more (`second`). The first walk went into none of them, so nothing is
/// counted twice: each held entry, skipped in `first`, is counted as
/// `second` found it.
fn merge(mut first: Stats, second: Stats) -> Stats {
    let held: std::collections::HashSet<&Path> =
        first.held.iter().map(|h| h.path.as_path()).collect();
    let mut skipped: Vec<(PathBuf, Skip)> = std::mem::take(&mut first.skipped)
        .into_iter()
        .filter(|(p, _)| !held.contains(p.as_path()))
        .collect();
    skipped.extend(second.skipped);
    let mut shared = first.shared;
    shared.extend(second.shared);
    Stats {
        repaired: first.repaired + second.repaired,
        unchanged: first.unchanged + second.unchanged,
        shared,
        skipped,
        held: second.held,
    }
}

/// `sv2 profile repair PATH`. Returns whether everything under PATH is now right.
pub fn run(arg: &OsStr) -> Result<bool, Error> {
    let (host_uid, host_user) = current_user()?;
    if !valid_host_user(&host_user) {
        return Err(Error::new(
            format!("unsupported user name '{host_user}'"),
            Obelus("prim chinchilla"),
        ));
    }
    let cwd = std::env::current_dir().ok();
    let target = resolve(arg, cwd.as_deref(), &host_user)?;
    let ws = open_workspace(&host_user, host_uid, &target.profile)?;
    let ws_path = PathBuf::from(format!("{WORKSPACE_ROOT}/{host_user}/{}", target.profile));
    let sandbox_uid = accounts::by_name(&account_name(&host_user, &target.profile)).map(|a| a.uid);
    if sandbox_uid.is_none() {
        return Err(Error::new(
            format!(
                "profile '{}' has no sandbox account; create it with: sv2 profile add {}",
                target.profile, target.profile
            ),
            Obelus("quizzical gherkin"),
        ));
    }
    let mut progress = Progress::new();
    let since = Instant::now();
    let stats = repair_with_hand_back(
        &ws,
        &ws_path,
        &target.rel,
        Host {
            uid: host_uid,
            user: &host_user,
            profile: &target.profile,
            adopt: None,
        },
        What::Everything,
        &mut |pass| show_pass(&mut progress, "Repairing", pass, since),
    )?;
    drop(progress);
    // A log only for a run with something in it to read.
    let mut report = if stats.skipped.is_empty() && stats.shared.is_empty() {
        Report::terminal(Stream::Out)
    } else {
        let home = crate::passwd_home();
        Report::open_or_terminal(
            home.as_deref(),
            &format!("repair-{}", target.profile),
            Stream::Out,
        )
    };
    let shown: PathBuf = target.rel.iter().fold(ws_path.clone(), |p, c| p.join(c));
    report.header("Repair profile", &target.profile, "");
    report.row(
        "path",
        Text::new().path(escaped(shown.as_os_str().as_bytes())),
        &[],
    );
    step(&mut report, &stats, "Repair", &[]);
    attention_for_skipped(&mut report, &stats, &ws_path, &host_user);
    report.items("Needs your attention", true);
    Ok(stats.skipped.is_empty())
}

/// The line of progress for `pass` of a repair called `what`. A change of
/// pass is drawn at once.
pub(crate) fn show_pass(progress: &mut Progress, what: &str, pass: Pass, since: Instant) {
    match pass {
        Pass::First(n) => progress.show(|| walking(what, n, since)),
        Pass::HandBack(n) => progress.now(&format!(
            "{what}  asking the sandbox to unlock {}",
            count(n, "entry it holds", "entries it holds")
        )),
        // Without a rate: the time since `since` includes the first walk.
        Pass::Again(1) => progress.now(&format!("{what}  what the sandbox unlocked  1 file")),
        Pass::Again(n) => {
            progress.show(|| format!("{what}  what the sandbox unlocked  {} files", grouped(n)))
        }
    }
}

/// The step line of a repair: how many entries were looked at, and what
/// became of them; `also`, below it, is what else came of it.
pub(crate) fn step(report: &mut Report, stats: &Stats, label: &str, also: &[Text]) {
    let skipped = stats.skipped.len();
    let shared = stats.shared.len() as u64;
    let checked = stats.repaired + stats.unchanged + shared + skipped as u64;
    let checked = Text::new().bold(grouped(checked)).plain(if checked == 1 {
        " entry checked"
    } else {
        " entries checked"
    });
    let counts = format!(
        "{} repaired, {} already right",
        grouped(stats.repaired),
        grouped(stats.unchanged)
    );
    // Nothing to do about them, so in the background.
    let shared = if shared > 0 {
        format!(
            ", {} hard-linked {} left alone (you and the sandbox can read {})",
            grouped(shared),
            if shared == 1 { "file" } else { "files" },
            if shared == 1 { "it" } else { "them" },
        )
    } else {
        String::new()
    };
    if skipped == 0 {
        report.step(
            Mark::Done,
            label,
            checked.plain(": ").plain(counts).dim(shared),
            also,
        );
    } else {
        let mut details = vec![Text::new().dim(counts + &shared)];
        details.extend_from_slice(also);
        report.step(
            Mark::Warn,
            label,
            checked
                .plain("; ")
                .add(Look::WarnBold, grouped(skipped as u64))
                .add(Look::Warn, " could not be repaired"),
            &details,
        );
    }
}

/// `path` below `root`, as the user is shown it. The sandbox chose the
/// names: control characters are escaped.
fn below(path: &Path, root: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    escaped(rel.as_os_str().as_bytes())
}

/// The kind of directory of `GATHER` that `path` (below `root`) is in, and
/// the path of that directory.
fn place_of(path: &Path, root: &Path) -> Option<(&'static str, PathBuf)> {
    let rel = path.strip_prefix(root).unwrap_or(path);
    let mut place = PathBuf::new();
    for c in rel.components() {
        place.push(c);
        if let Some(name) = GATHER.iter().find(|g| c.as_os_str() == **g) {
            return Some((name, place));
        }
    }
    None
}

/// Where most of `paths` (below `root`) are, when most are in one kind of
/// directory of `GATHER`: how many of them, its name, and how many such
/// directories hold them.
fn gathered(paths: &[&PathBuf], root: &Path) -> Option<(&'static str, &'static str, usize)> {
    let mut found: std::collections::BTreeMap<
        &'static str,
        (usize, std::collections::BTreeSet<PathBuf>),
    > = Default::default();
    for (name, place) in paths.iter().filter_map(|p| place_of(p, root)) {
        let entry = found.entry(name).or_default();
        entry.0 += 1;
        entry.1.insert(place);
    }
    let (name, (n, places)) = found.into_iter().max_by_key(|(_, (n, _))| *n)?;
    let how = if n == paths.len() {
        "All"
    } else if n * 10 >= paths.len() * 9 {
        "Almost all"
    } else if n * 2 > paths.len() {
        "Most"
    } else {
        return None;
    };
    Some((how, name, places.len()))
}

/// What to do about files with a second hard link in directories of the
/// kind `name`, which a build or a package manager makes: make them again,
/// rather than copy each one.
fn remake(name: &str) -> String {
    match name {
        "node_modules" => "Delete those node_modules/ and install them again from an sv2 session: the sandbox then has files of its own.".to_string(),
        "target" => "They're build output: delete those target/ directories (or run cargo clean) and build again from an sv2 session.".to_string(),
        ".git" => "In each of those repositories, run git repack -a -d from an sv2 session: it writes the objects again, as files of their own.".to_string(),
        ".venv" | "venv" => format!("Delete those {name}/ environments and make them again from an sv2 session."),
        "Pods" | "vendor" => format!("Delete those {name}/ directories and install them again from an sv2 session."),
        _ => format!("They're build output or caches: delete those {name}/ directories, and build again from an sv2 session."),
    }
}

/// What the repair skipped: each entry in the log, and for each reason an
/// item of what to do, with how many, where most of them are, and one of
/// them from there; and one of the rest, when they need something else.
pub(crate) fn attention_for_skipped(report: &mut Report, stats: &Stats, root: &Path, user: &str) {
    for path in &stats.shared {
        report.log(&format!(
            "left alone {}: multiple hard links; readable by you and the sandbox",
            below(path, root)
        ));
    }
    for (path, why) in &stats.skipped {
        report.log(&format!("skipped {}: {why}", below(path, root)));
    }
    let mut by_reason: std::collections::BTreeMap<&Skip, Vec<&PathBuf>> = Default::default();
    for (path, why) in &stats.skipped {
        by_reason.entry(why).or_default().push(path);
    }
    let mut reasons: Vec<(&Skip, Vec<&PathBuf>)> = by_reason.into_iter().collect();
    // The commonest first; a stable sort keeps the rest in order.
    reasons.sort_by_key(|(_, paths)| std::cmp::Reverse(paths.len()));
    for (why, paths) in reasons {
        let n = paths.len();
        let place = gathered(&paths, root);
        // Those in the place named, and the rest.
        let (inside, outside): (Vec<&PathBuf>, Vec<&PathBuf>) = match place {
            Some((_, name, _)) => paths
                .iter()
                .partition(|p| place_of(p, root).is_some_and(|(n, _)| n == name)),
            None => (Vec::new(), paths.clone()),
        };
        let many = |one: &str, more: &str| {
            Text::new()
                .bold(grouped(n as u64))
                .plain(format!(" {}", if n == 1 { one } else { more }))
        };
        let them = if n == 1 { "it" } else { "them" };
        // One is shown as it is; of more, one from where most of them are,
        // and one of the rest.
        let examples = |item: Item| -> Item {
            if n == 1 {
                return item.path(below(paths[0], root));
            }
            let mut item = item;
            if let (Some((how, name, k)), Some(first)) = (place, inside.first()) {
                let at = if k == 1 {
                    format!("{name}/")
                } else {
                    format!("{} {name}/ directories", grouped(k as u64))
                };
                item = item
                    .text(format!("{how} are in {at}, for example"))
                    .path(below(first, root));
            }
            item
        };
        let rest = |item: Item| -> Item {
            match outside.first() {
                Some(first) if place.is_some() && outside.len() == 1 => item
                    .text("The other one is elsewhere:")
                    .path(below(first, root)),
                Some(first) if place.is_some() => item
                    .text(format!(
                        "The other {} are elsewhere, for example",
                        grouped(outside.len() as u64)
                    ))
                    .path(below(first, root)),
                Some(first) if n > 1 => item.text("For example").path(below(first, root)),
                _ => item,
            }
        };
        let item = match why {
            Skip::HardLinked => {
                let mut item = examples(Item::new(many("file has", "files have").plain(format!(
                    " a second hard link, so sv2 left {them} alone: the other name may be outside the workspace."
                ))));
                if let Some((_, name, _)) = place.filter(|_| !inside.is_empty() && n > 1) {
                    item = item.text(remake(name));
                }
                if !outside.is_empty() {
                    item = rest(item)
                        .text(if outside.len() == 1 {
                            "In an sv2 session, give it a file of its own: a clone, which takes no space and gets the workspace's access."
                        } else {
                            "In an sv2 session, give each a file of its own: a clone, which takes no space and gets the workspace's access."
                        })
                        .command(&["cp -c -p FILE FILE.new && mv FILE.new FILE"]);
                }
                item
            }
            Skip::OtherAccount(uid) => {
                let account = accounts::by_uid(*uid)
                    .map(|a| a.name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| format!("UID {uid}"));
                rest(examples(Item::new(
                    many("entry belongs", "entries belong").plain(format!(
                        " to {account}, not to you or the sandbox, so sv2 left {them} alone."
                    )),
                )))
                .text(if n == 1 {
                    "Make it yours, then repair it:"
                } else {
                    "Make each yours, then repair it:"
                })
                .command(&[&format!(
                    "sudo chown -h {user} PATH && sv2 profile repair PATH"
                )])
            }
            Skip::Other(reason) => rest(examples(Item::new(
                many("entry was", "entries were").plain(format!(
                    " left as {}: {reason}.",
                    if n == 1 { "it is" } else { "they are" }
                )),
            ))),
        };
        let item = if n > 1 && report.has_log() {
            item.text(Text::new().dim("Every one is listed in the log."))
        } else {
            item
        };
        report.attention(item);
    }
}

/// The walk `sv2` runs by itself over a whole workspace, after the helper
/// has added or removed the profile. Reports on stderr, and only when there
/// was something to do: stdout may belong to a session.
///
/// A problem here does not undo the add or remove, so it is reported and
/// not returned. What it did is returned, as the `permissions` field of
/// what the command says, with what to say after it of the files it
/// skipped.
fn automatic(profile: &str, what: What) -> Automatic {
    let result = (|| -> Result<Option<(PathBuf, Stats, String)>, Error> {
        let (host_uid, host_user) = current_user()?;
        if !valid_host_user(&host_user) || !valid_profile(profile) {
            return Ok(None);
        }
        let ws_path = PathBuf::from(format!("{WORKSPACE_ROOT}/{host_user}/{profile}"));
        // A look at the name only. An empty workspace is removed with its
        // profile, so there is often nothing here.
        if std::fs::symlink_metadata(&ws_path).is_err() {
            return Ok(None);
        }
        let ws = open_workspace(&host_user, host_uid, profile)?;
        let mut progress = Progress::new();
        let since = Instant::now();
        let stats = repair_with_hand_back(
            &ws,
            &ws_path,
            &[],
            Host {
                uid: host_uid,
                user: &host_user,
                profile,
                adopt: None,
            },
            what,
            &mut |pass| show_pass(&mut progress, "Checking kept files", pass, since),
        )?;
        Ok(Some((ws_path, stats, host_user)))
    })();
    match result {
        Ok(None) => Automatic::default(),
        Ok(Some((ws_path, stats, host_user))) => {
            let permissions = (stats.repaired > 0 || !stats.skipped.is_empty())
                .then(|| permissions(&stats, what));
            let profile = profile.to_string();
            let skipped = (!stats.skipped.is_empty()).then(|| {
                Box::new(move || {
                    let home = crate::passwd_home();
                    let mut report = Report::open_or_terminal(
                        home.as_deref(),
                        &format!("repair-{profile}"),
                        Stream::Err,
                    );
                    attention_for_skipped(&mut report, &stats, &ws_path, &host_user);
                    report.items("Needs your attention", true);
                }) as Box<dyn FnOnce()>
            });
            Automatic {
                permissions,
                skipped,
            }
        }
        Err(e) => {
            crate::warn(
                &e.context(|m| format!("could not check the kept files in the workspace: {m}")),
            );
            Automatic::default()
        }
    }
}

/// What `automatic` did.
#[derive(Default)]
#[must_use = "say what was done with say_with"]
pub struct Automatic {
    /// The `permissions` field of what the command says; none when there
    /// was nothing to do.
    pub permissions: Option<Value>,
    /// Says what needs the user's attention of the files that were
    /// skipped; call it after the command's block.
    pub skipped: Option<Box<dyn FnOnce()>>,
}

impl Automatic {
    /// Add the `permissions` field to `block`, say it, then say what was
    /// skipped.
    pub fn say_with(self, mut block: Block) {
        if let Some(p) = self.permissions {
            block.push("permissions", p);
        }
        crate::said::say(&block);
        if let Some(skipped) = self.skipped {
            skipped();
        }
    }
}

/// `N files/dirs fixed, M skipped`, or `returned to you` when the sandbox
/// account is gone.
fn permissions(stats: &Stats, what: What) -> Value {
    let did = match what {
        What::Everything => " files/dirs fixed, ",
        What::OwnershipOnly => " files/dirs returned to you, ",
    };
    Value::new()
        .count(grouped(stats.repaired))
        .plain(did)
        .count(grouped(stats.skipped.len() as u64))
        .plain(" skipped")
}

/// After `profile add`: files kept from an earlier profile of this name
/// become the host user's and get ACLs for the new sandbox account.
pub fn after_profile_add(profile: &str) -> Automatic {
    automatic(profile, What::Everything)
}

/// After `profile remove`: what the removed sandbox account owned in the
/// kept workspace becomes the host user's. ACLs are left; the account they
/// name is gone and its UID is never used again.
pub fn after_profile_remove(profile: &str) -> Automatic {
    automatic(profile, What::OwnershipOnly)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, MetadataExt};
    use std::process::Command;

    const ROOT_ACL: &str = "!#acl 1\n\
        user:AAAA:pat:501:allow,file_inherit,directory_inherit,only_inherit:read,write\n\
        user:AAAA:pat:501:allow,directory_inherit,only_inherit:read,write,execute\n\
        user:BBBB:sv2-pat-work:602:allow:read,execute\n";

    #[test]
    fn inheritance_for_files_and_directories() {
        assert_eq!(
            inherited_acl_text(ROOT_ACL, false).unwrap(),
            "!#acl 1\nuser:AAAA:pat:501:allow,inherited:read,write\n"
        );
        let dir = inherited_acl_text(ROOT_ACL, true).unwrap();
        assert_eq!(
            dir,
            "!#acl 1\n\
             user:AAAA:pat:501:allow,inherited,file_inherit,directory_inherit:read,write\n\
             user:AAAA:pat:501:allow,inherited,directory_inherit:read,write,execute\n"
        );
        // One level down nothing changes any more: a directory's children
        // get what it got.
        assert_eq!(inherited_acl_text(&dir, true).unwrap(), dir);
        assert_eq!(
            inherited_acl_text(&dir, false).unwrap(),
            inherited_acl_text(ROOT_ACL, false).unwrap()
        );
    }

    #[test]
    fn limit_inherit_stops_at_the_child() {
        let acl = "!#acl 1\nuser:A:pat:501:deny,directory_inherit,limit_inherit:write\n";
        assert_eq!(
            inherited_acl_text(acl, true).unwrap(),
            "!#acl 1\nuser:A:pat:501:deny,inherited:write\n"
        );
        assert_eq!(inherited_acl_text(acl, false).unwrap(), "!#acl 1\n");
    }

    #[test]
    fn unreadable_acl_text_is_an_error() {
        for bad in [
            "",
            "user:A:pat:501:allow:read\n",
            "!#acl 2\n",
            "!#acl 1\nuser:A:pat:501:allow\n",
            "!#acl 1\nuser:A:pat:501:permit,file_inherit:read\n",
            "!#acl 1\nuser:A:pat:501:allow,file_inherit,surprise:read\n",
            "!#acl 1\nuser:A:pat:501:allow,file_inherit:read:extra\n",
        ] {
            assert!(inherited_acl_text(bad, false).is_err(), "{bad:?}");
        }
    }

    fn os(v: &[&str]) -> Vec<OsString> {
        v.iter().map(OsString::from).collect()
    }

    #[test]
    fn paths_inside_the_callers_workspaces() {
        let r = |arg: &str, cwd: &str| resolve(OsStr::new(arg), Some(Path::new(cwd)), "pat");
        let t = |profile: &str, rel: &[&str]| {
            Ok(Target {
                profile: profile.into(),
                rel: os(rel),
            })
        };
        assert_eq!(r("/Users/sandvault/pat/work", "/"), t("work", &[]));
        assert_eq!(r("/Users/sandvault/pat/work/", "/"), t("work", &[]));
        assert_eq!(
            r("/Users/sandvault/pat/work/a/b c", "/"),
            t("work", &["a", "b c"])
        );
        assert_eq!(r(".", "/Users/sandvault/pat/work/a"), t("work", &["a"]));
        assert_eq!(
            r("b/./c", "/Users/sandvault/pat/work/a"),
            t("work", &["a", "b", "c"])
        );
        assert_eq!(r("work/x", "/Users/sandvault/pat"), t("work", &["x"]));
    }

    #[test]
    fn paths_outside_are_refused() {
        let r = |arg: &str, cwd: &str| resolve(OsStr::new(arg), Some(Path::new(cwd)), "pat");
        for (arg, cwd) in [
            ("/", "/"),
            ("/Users/pat", "/"),
            ("/Users/sandvault", "/"),
            ("/Users/sandvault/pat", "/"),
            ("/Users/sandvault/sam/work", "/"),
            ("/Users/sandvault/patricia/work", "/"),
            ("/Users/sandvault/pat/Not-A-Profile", "/"),
            ("/Users/sandvaultx/pat/work", "/"),
            // sandvault 1's sandbox home shares the root's first letters,
            // not its path; neither does an sv2 sandbox home.
            ("/Users/sandvault-pat", "/"),
            ("/Users/sandvault-pat/pat/work", "/"),
            ("/Users/sv2-pat-work", "/"),
            ("/Users/sv2-pat-work/pat/work", "/"),
            (".", "/Users/pat"),
            ("x", "/tmp"),
            // No lexical "..": what it means depends on links.
            ("/Users/sandvault/pat/work/../work", "/"),
            ("..", "/Users/sandvault/pat/work/a"),
            ("a/../../../../../etc", "/Users/sandvault/pat/work"),
        ] {
            assert!(r(arg, cwd).is_err(), "{arg:?} in {cwd:?}");
        }
        assert!(resolve(OsStr::new("x"), None, "pat").is_err());
    }

    // The tests below run the real walk on a scratch tree owned by whoever
    // runs the tests. `chmod +a` gives the scratch root an inheritable ACL,
    // standing in for the one the helper writes on a workspace.

    struct Scratch {
        dir: PathBuf,
        root: PathBuf,
        uid: u32,
    }

    impl Scratch {
        fn new(tag: &str) -> Scratch {
            let dir = std::env::temp_dir().join(format!("sv2-repair-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let root = dir.join("ws");
            std::fs::create_dir_all(&root).unwrap();
            let (uid, user) = current_user().unwrap();
            for ace in [
                "allow read,write,append,delete,readattr,writeattr,file_inherit,directory_inherit,only_inherit",
                "allow list,add_file,search,add_subdirectory,delete_child,delete,readattr,directory_inherit,only_inherit",
            ] {
                let ok = Command::new("/bin/chmod")
                    .arg("+a")
                    .arg(format!("user:{user} {ace}"))
                    .arg(&root)
                    .status()
                    .unwrap()
                    .success();
                assert!(ok, "chmod +a failed");
            }
            Scratch { dir, root, uid }
        }

        fn owners(&self) -> Owners {
            Owners {
                host: self.uid,
                sandbox: None,
                adopt: None,
            }
        }

        fn repair(&self, rel: &[&str]) -> Result<Stats, Error> {
            let fd = open_dir_path(self.root.to_str().unwrap()).unwrap();
            repair_in(
                &fd,
                &self.root,
                &os(rel),
                self.owners(),
                What::Everything,
                &mut |_| {},
            )
        }

        fn ownership_only(&self) -> Result<Stats, Error> {
            let fd = open_dir_path(self.root.to_str().unwrap()).unwrap();
            repair_in(
                &fd,
                &self.root,
                &[],
                self.owners(),
                What::OwnershipOnly,
                &mut |_| {},
            )
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// The ACL of a path that is not a link, as text; empty when none.
    fn acl_of(path: &Path) -> String {
        let c = CString::new(path.as_os_str().as_bytes()).unwrap();
        let is_dir = path.is_dir();
        let fd = open_at(libc::AT_FDCWD, &c, is_dir).unwrap();
        match Acl::of_fd(fd.as_raw_fd()).unwrap() {
            Some(a) => a.text().unwrap(),
            None => String::new(),
        }
    }

    /// Moved-in entries end up with exactly the ACL the kernel gives to
    /// entries created in place.
    #[test]
    fn repaired_entries_match_inherited_ones() {
        let s = Scratch::new("match");
        // Created inside: the kernel applies inheritance.
        std::fs::write(s.root.join("born-file"), "x").unwrap();
        std::fs::create_dir_all(s.root.join("born-dir/sub")).unwrap();
        std::fs::write(s.root.join("born-dir/sub/file"), "x").unwrap();
        let file_acl = acl_of(&s.root.join("born-file"));
        let dir_acl = acl_of(&s.root.join("born-dir"));
        assert!(file_acl.contains("inherited"), "{file_acl}");
        assert_eq!(acl_of(&s.root.join("born-dir/sub")), dir_acl);
        assert_eq!(acl_of(&s.root.join("born-dir/sub/file")), file_acl);

        // Created outside and moved in: no ACL at all.
        std::fs::create_dir_all(s.dir.join("outside/deep/er")).unwrap();
        std::fs::write(s.dir.join("outside/deep/er/file"), "x").unwrap();
        std::fs::write(s.dir.join("outside/top"), "x").unwrap();
        std::fs::rename(s.dir.join("outside"), s.root.join("moved")).unwrap();
        assert_eq!(acl_of(&s.root.join("moved")), "");
        assert_eq!(acl_of(&s.root.join("moved/top")), "");

        let before_root = acl_of(&s.root);
        let stats = s.repair(&[]).unwrap();
        assert!(stats.skipped.is_empty(), "{:?}", stats.skipped);
        // moved, moved/top, moved/deep, moved/deep/er, moved/deep/er/file
        assert_eq!(stats.repaired, 5);
        // born-file, born-dir, born-dir/sub, born-dir/sub/file
        assert_eq!(stats.unchanged, 4);
        assert_eq!(acl_of(&s.root.join("moved")), dir_acl);
        assert_eq!(acl_of(&s.root.join("moved/deep/er")), dir_acl);
        assert_eq!(acl_of(&s.root.join("moved/top")), file_acl);
        assert_eq!(acl_of(&s.root.join("moved/deep/er/file")), file_acl);
        // The workspace directory itself is the model and is not touched.
        assert_eq!(acl_of(&s.root), before_root);

        // A second run finds nothing to do.
        let stats = s.repair(&[]).unwrap();
        assert_eq!((stats.repaired, stats.unchanged), (0, 9));
    }

    #[test]
    fn a_path_limits_the_repair() {
        let s = Scratch::new("limit");
        for d in ["a", "b"] {
            std::fs::create_dir_all(s.dir.join(d)).unwrap();
            std::fs::write(s.dir.join(d).join("f"), "x").unwrap();
            std::fs::rename(s.dir.join(d), s.root.join(d)).unwrap();
        }
        let stats = s.repair(&["a", "f"]).unwrap();
        assert_eq!((stats.repaired, stats.unchanged), (1, 0));
        assert_ne!(acl_of(&s.root.join("a/f")), "");
        // Not the directory on the way there, and not the sibling.
        assert_eq!(acl_of(&s.root.join("a")), "");
        assert_eq!(acl_of(&s.root.join("b/f")), "");
        assert!(s.repair(&["missing"]).is_err());
    }

    /// The attack: a link in the workspace pointing at something of the
    /// host's outside it. Nothing outside may change.
    #[test]
    fn links_are_not_followed() {
        let s = Scratch::new("links");
        let victim_dir = s.dir.join("victim");
        std::fs::create_dir_all(&victim_dir).unwrap();
        let victim_file = victim_dir.join("secret");
        std::fs::write(&victim_file, "x").unwrap();
        symlink(&victim_file, s.root.join("file-link")).unwrap();
        symlink(&victim_dir, s.root.join("dir-link")).unwrap();
        std::fs::create_dir(s.dir.join("d")).unwrap();
        std::fs::rename(s.dir.join("d"), s.root.join("d")).unwrap();
        symlink(&victim_dir, s.root.join("d/inner-link")).unwrap();

        let stats = s.repair(&[]).unwrap();
        assert!(stats.skipped.is_empty(), "{:?}", stats.skipped);
        assert_eq!(stats.repaired, 1, "only the directory d");
        assert_eq!(acl_of(&victim_file), "");
        assert_eq!(acl_of(&victim_dir), "");

        // Named directly, or as a directory on the way: an error.
        for rel in [
            &["file-link"][..],
            &["dir-link"][..],
            &["dir-link", "secret"][..],
            &["d", "inner-link", "secret"][..],
        ] {
            let err = s.repair(rel).unwrap_err();
            assert!(err.message().contains("symbolic link"), "{rel:?}: {err:?}");
        }
        assert_eq!(acl_of(&victim_file), "");
        assert_eq!(acl_of(&victim_dir), "");
    }

    /// The attack: a second name, inside the workspace, for a file of the
    /// host's that lives outside it.
    #[test]
    fn hard_linked_files_left_alone_are_counted_and_logged() {
        let root = Path::new("/ws");
        let mut stats = Stats {
            repaired: 1,
            unchanged: 2,
            ..Stats::default()
        };
        stats.shared.push(root.join("app/target/a.rmeta"));
        stats.shared.push(root.join("app/target/b.rmeta"));
        let home = std::env::temp_dir().join(format!("sv2-shared-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let mut report = Report::open(&home, "repair-t", Stream::Out).unwrap();
        let log = crate::report::path_of(&report, &home).unwrap();
        step(&mut report, &stats, "Repair", &[]);
        attention_for_skipped(&mut report, &stats, root, "pat");
        report.items("Needs your attention", true);
        drop(report);
        let text = std::fs::read_to_string(&log).unwrap();
        let _ = std::fs::remove_dir_all(&home);
        // The log is wrapped as the terminal is, when stdout is one.
        let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            words.contains(
                "5 entries checked: 1 repaired, 2 already right, 2 hard-linked files left alone (you and the sandbox can read them)"
            ),
            "{text}"
        );
        assert!(
            text.contains("left alone app/target/b.rmeta: multiple hard links; readable by you and the sandbox"),
            "{text}"
        );
        assert!(!text.contains("Needs your attention"), "{text}");
    }

    #[test]
    fn skipped_entries_are_summed_up_by_reason_and_place() {
        let root = Path::new("/ws");
        let mut stats = Stats::default();
        for i in 0..19 {
            let project = if i < 10 { "app" } else { "web" };
            stats.skipped.push((
                root.join(format!("{project}/node_modules/.pnpm/f{i}.js")),
                Skip::HardLinked,
            ));
        }
        stats
            .skipped
            .push((root.join("notes/linked.txt"), Skip::HardLinked));
        stats.skipped.push((root.join("x"), Skip::OtherAccount(0)));
        let paths: Vec<&PathBuf> = stats.skipped.iter().take(20).map(|(p, _)| p).collect();
        assert_eq!(
            gathered(&paths, root),
            Some(("Almost all", "node_modules", 2))
        );
        assert_eq!(
            gathered(&paths[..19], root),
            Some(("All", "node_modules", 2))
        );
        assert_eq!(gathered(&paths[18..], root), None);

        let home = std::env::temp_dir().join(format!("sv2-skips-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let mut report = Report::open(&home, "repair-t", Stream::Out).unwrap();
        let log = crate::report::path_of(&report, &home).unwrap();
        attention_for_skipped(&mut report, &stats, root, "pat");
        report.items("Needs your attention", true);
        drop(report);
        let text = std::fs::read_to_string(&log).unwrap();
        let _ = std::fs::remove_dir_all(&home);
        // Every one in the log, below the workspace.
        assert!(
            text.contains("skipped app/node_modules/.pnpm/f0.js: multiple hard links"),
            "{text}"
        );
        // The commonest first, with where they are, one of them, and what
        // to do; then the next.
        let first = text
            .find("1. 20 files have a second hard link")
            .expect(&text);
        let second = text.find("2. 1 entry belongs to root").expect(&text);
        assert!(first < second, "{text}");
        assert!(
            text.contains("Almost all are in 2 node_modules/ directories, for example"),
            "{text}"
        );
        assert!(text.contains("Delete those node_modules/"), "{text}");
        // The example of where most are is one of those; the one elsewhere
        // has its own, with what to do about it.
        assert!(
            text.contains("for example\n       app/node_modules/.pnpm/f0.js\n"),
            "{text}"
        );
        assert!(
            text.contains("The other one is elsewhere:\n       notes/linked.txt\n"),
            "{text}"
        );
        assert!(
            text.contains("$ cp -c -p FILE FILE.new && mv FILE.new FILE"),
            "{text}"
        );
        assert!(
            text.contains("$ sudo chown -h pat PATH && sv2 profile repair PATH"),
            "{text}"
        );
    }

    /// As a real workspace had it: the first file skipped is not where
    /// almost all of them are, and those are build output.
    #[test]
    fn the_example_comes_from_where_most_of_them_are() {
        let root = Path::new("/ws");
        let mut stats = Stats::default();
        stats
            .skipped
            .push((root.join("notes/kobo/server.md"), Skip::HardLinked));
        for i in 0..60 {
            stats.skipped.push((
                root.join(format!("rust/p{}/target/debug/deps/f{i}", i % 6)),
                Skip::HardLinked,
            ));
        }
        let home = std::env::temp_dir().join(format!("sv2-target-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let mut report = Report::open(&home, "repair-t", Stream::Out).unwrap();
        let log = crate::report::path_of(&report, &home).unwrap();
        attention_for_skipped(&mut report, &stats, root, "pat");
        report.items("Needs your attention", true);
        drop(report);
        let text = std::fs::read_to_string(&log).unwrap();
        let _ = std::fs::remove_dir_all(&home);
        assert!(
            text.contains("Almost all are in 6 target/ directories, for example\n       rust/p0/target/debug/deps/f0\n"),
            "{text}"
        );
        assert!(
            text.contains("delete those target/ directories (or run cargo clean)"),
            "{text}"
        );
        assert!(
            text.contains("The other one is elsewhere:\n       notes/kobo/server.md\n"),
            "{text}"
        );
        assert!(
            text.contains("In an sv2 session, give it a file of its own"),
            "{text}"
        );
    }

    #[test]
    fn hard_linked_files_are_skipped() {
        let s = Scratch::new("hardlink");
        let victim = s.dir.join("victim");
        std::fs::write(&victim, "x").unwrap();
        std::fs::hard_link(&victim, s.root.join("alias")).unwrap();
        assert_eq!(std::fs::metadata(&victim).unwrap().nlink(), 2);

        let stats = s.repair(&[]).unwrap();
        assert_eq!((stats.repaired, stats.unchanged), (0, 0));
        assert_eq!(stats.skipped.len(), 1);
        assert!(
            stats.skipped[0].1 == Skip::HardLinked,
            "{:?}",
            stats.skipped
        );
        assert_eq!(acl_of(&victim), "");
    }

    #[test]
    fn a_hard_linked_file_both_can_read_is_logged_not_reported_and_never_changed() {
        let s = Scratch::new("shared");
        let fd = open_dir_path(s.root.to_str().unwrap()).unwrap();
        // A sandbox account that is not this user: what it may read comes
        // from the mode and the ACL alone.
        let owners = Owners {
            sandbox: Some(4_242_424),
            ..s.owners()
        };
        for (mode, shared) in [(0o644, true), (0o600, false)] {
            let victim = s.dir.join(format!("victim-{mode:o}"));
            std::fs::write(&victim, "x").unwrap();
            chmod(&victim, mode);
            let alias = s.root.join(format!("alias-{mode:o}"));
            std::fs::hard_link(&victim, &alias).unwrap();
            let stats = repair_in(
                &fd,
                &s.root,
                &os(&[alias.file_name().unwrap().to_str().unwrap()]),
                owners,
                What::Everything,
                &mut |_| {},
            )
            .unwrap();
            assert_eq!((stats.repaired, stats.unchanged), (0, 0), "{mode:o}");
            if shared {
                assert_eq!(stats.shared, std::slice::from_ref(&alias), "{mode:o}");
                assert!(stats.skipped.is_empty(), "{mode:o}: {stats:?}");
            } else {
                assert!(stats.shared.is_empty(), "{mode:o}");
                assert_eq!(stats.skipped, [(alias.clone(), Skip::HardLinked)]);
            }
            // Either way, nothing about it changed.
            assert_eq!(acl_of(&victim), "", "{mode:o}");
            let m = std::fs::metadata(&victim).unwrap();
            assert_eq!(m.mode() & 0o7777, mode, "{mode:o}");
        }
    }

    #[test]
    fn who_can_read_a_file_as_it_is() {
        const HOST: u32 = 501;
        const SANDBOX: u32 = 1304;
        let stat = |uid: u32, mode: libc::mode_t| {
            // SAFETY: stat is plain integers, for which all zeroes is valid.
            let mut st: libc::stat = unsafe { std::mem::zeroed() };
            st.st_uid = uid;
            st.st_mode = libc::S_IFREG | mode;
            st
        };
        let host = "user:AAAA:pat:501:allow:read,readattr,writesecurity,chown";
        let both = "!#acl 1\n\
            user:AAAA:pat:501:allow,inherited:read,write,delete\n\
            user:BBBB:sv2-pat-default:1304:allow,inherited:read,write,delete\n";
        let yes = |st: &libc::stat, acl: &str| both_can_read(st, acl, HOST, Some(SANDBOX));
        // Built in the session: the sandbox's, with the inherited ACL.
        assert!(yes(&stat(SANDBOX, 0o600), both));
        // pnpm's, from the host: no ACL, readable by everyone.
        assert!(yes(&stat(HOST, 0o755), ""));
        assert!(yes(&stat(HOST, 0o644), ""));
        // Closed to everyone else.
        assert!(!yes(&stat(HOST, 0o600), ""));
        // The sandbox's, and nothing for the host user...
        assert!(!yes(
            &stat(SANDBOX, 0o600),
            "user:BBBB:sv2-pat-default:1304:allow:read"
        ));
        // ...until the hand-back's entry.
        assert!(yes(
            &stat(SANDBOX, 0o600),
            &format!("user:BBBB:sv2-pat-default:1304:allow:read\n{host}")
        ));
        // An entry for an account that no longer exists has no name or id.
        assert!(yes(
            &stat(1199, 0o644),
            &format!("!#acl 1\n{host}\nuser:EEEE:::allow,inherited:read,write\n")
        ));
        // Readable by other but not group: the sandbox's groups decide.
        assert!(!yes(&stat(HOST, 0o604), ""));
        // Everyone, by the ACL.
        assert!(yes(&stat(HOST, 0o600), "group:CCCC:everyone:12:allow:read"));
        // Any deny entry, a line that does not parse, or no sandbox
        // account: reported.
        assert!(!yes(
            &stat(HOST, 0o644),
            "user:BBBB:sv2-pat-default:1304:deny:write"
        ));
        assert!(!yes(&stat(HOST, 0o644), "user:BBBB:odd"));
        assert!(!both_can_read(&stat(HOST, 0o644), "", HOST, None));
        // A right that only starts like "read" is not it.
        assert!(!yes(
            &stat(HOST, 0o600),
            "group:CCCC:everyone:12:allow:readattr"
        ));
    }

    /// A FIFO would block an ordinary open until someone writes to it.
    #[test]
    fn special_files_are_skipped_without_blocking() {
        let s = Scratch::new("fifo");
        let fifo = s.root.join("fifo");
        let c = CString::new(fifo.as_os_str().as_bytes()).unwrap();
        // SAFETY: `c` is a C string that outlives the call.
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        let stats = s.repair(&[]).unwrap();
        assert_eq!(stats.skipped.len(), 1);
        assert!(stats.skipped[0]
            .1
            .to_string()
            .contains("not a regular file"));
        // The descriptor-level check, for a name swapped after the first
        // look: opening the FIFO returns at once and is not a regular file.
        let fd = open_at(libc::AT_FDCWD, &c, false).unwrap();
        let st = fstat(fd.as_raw_fd()).unwrap();
        assert_eq!(st.st_mode & libc::S_IFMT, libc::S_IFIFO);
    }

    /// The pass after `profile remove`: ACLs are not its business, so it
    /// neither writes them nor needs the workspace directory to have one.
    /// Mode bits of `path`, as the test sets them.
    fn chmod(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn only_what_the_sandbox_held_is_walked_again() {
        let s = Scratch::new("held");
        std::fs::create_dir_all(s.root.join("open/sub")).unwrap();
        std::fs::write(s.root.join("open/f"), "x").unwrap();
        // Moved in, so without the inherited ACL; then closed, as the
        // sandbox account holds what it has closed to the host user (here
        // the account is this user, which the kernel refuses all the same).
        std::fs::create_dir_all(s.dir.join("locked/inner")).unwrap();
        std::fs::write(s.dir.join("locked/inner/g"), "x").unwrap();
        std::fs::rename(s.dir.join("locked"), s.root.join("open/locked")).unwrap();
        std::fs::write(s.dir.join("closed"), "x").unwrap();
        std::fs::rename(s.dir.join("closed"), s.root.join("closed")).unwrap();
        chmod(&s.root.join("open/locked"), 0o000);
        chmod(&s.root.join("closed"), 0o000);

        let owners = Owners {
            sandbox: Some(s.uid),
            ..s.owners()
        };
        let fd = open_dir_path(s.root.to_str().unwrap()).unwrap();
        let first = repair_in(&fd, &s.root, &[], owners, What::Everything, &mut |_| {}).unwrap();
        let mut held: Vec<(PathBuf, usize)> = first
            .held
            .iter()
            .map(|h| (h.path.clone(), h.depth))
            .collect();
        held.sort();
        assert_eq!(
            held,
            [(s.root.join("closed"), 0), (s.root.join("open/locked"), 1)]
        );
        assert_eq!(
            (first.repaired + first.unchanged, first.skipped.len()),
            (3, 2),
            "open, open/sub, open/f; the two held: {first:?}"
        );

        // The hand-back, as the sandbox account does it.
        chmod(&s.root.join("open/locked"), 0o755);
        chmod(&s.root.join("closed"), 0o644);
        let mut seen = 0;
        let second = repair_held(
            &fd,
            &s.root,
            &first.held,
            owners,
            What::Everything,
            &mut |n| seen = n,
        )
        .unwrap();
        assert_eq!(seen, 4, "locked, inner, g and closed; nothing else");
        let stats = merge(first, second);
        assert!(stats.skipped.is_empty(), "{stats:?}");
        assert!(stats.held.is_empty(), "{stats:?}");
        assert_eq!(stats.repaired + stats.unchanged, 7, "{stats:?}");
        assert_eq!(
            acl_of(&s.root.join("open/locked/inner/g")),
            acl_of(&s.root.join("open/f"))
        );
        assert_eq!(
            acl_of(&s.root.join("open/locked/inner")),
            acl_of(&s.root.join("open/sub"))
        );
    }

    #[test]
    fn a_held_entry_gone_by_the_second_walk_is_still_counted() {
        let s = Scratch::new("gone");
        // Moved in: one made here would inherit an ACL that opens it.
        std::fs::write(s.dir.join("closed"), "x").unwrap();
        std::fs::rename(s.dir.join("closed"), s.root.join("closed")).unwrap();
        chmod(&s.root.join("closed"), 0o000);
        let owners = Owners {
            sandbox: Some(s.uid),
            ..s.owners()
        };
        let fd = open_dir_path(s.root.to_str().unwrap()).unwrap();
        let first = repair_in(&fd, &s.root, &[], owners, What::Everything, &mut |_| {}).unwrap();
        assert_eq!(first.held.len(), 1);
        std::fs::remove_file(s.root.join("closed")).unwrap();
        let second = repair_held(
            &fd,
            &s.root,
            &first.held,
            owners,
            What::Everything,
            &mut |_| {},
        )
        .unwrap();
        let stats = merge(first, second);
        assert_eq!(stats.skipped.len(), 1, "{stats:?}");
        assert_eq!(stats.skipped[0].0, s.root.join("closed"));
    }

    #[test]
    fn ownership_only_leaves_acls_alone() {
        let s = Scratch::new("owner");
        std::fs::create_dir(s.dir.join("d")).unwrap();
        std::fs::write(s.dir.join("d/f"), "x").unwrap();
        std::fs::rename(s.dir.join("d"), s.root.join("moved")).unwrap();
        let stats = s.ownership_only().unwrap();
        // Already this user's, so nothing to take.
        assert_eq!((stats.repaired, stats.unchanged), (0, 2));
        assert!(stats.skipped.is_empty());
        assert_eq!(acl_of(&s.root.join("moved")), "");
        assert_eq!(acl_of(&s.root.join("moved/f")), "");

        let ok = Command::new("/bin/chmod")
            .arg("-N")
            .arg(&s.root)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        assert!(s.ownership_only().is_ok());
        assert!(s.repair(&[]).is_err());
    }

    /// A group of the current user's other than its primary one, if any.
    fn another_group() -> Option<u32> {
        let primary = accounts::by_uid(accounts::uid())?.gid;
        let mut groups = [0 as libc::gid_t; 64];
        let room = libc::c_int::try_from(groups.len()).unwrap();
        // SAFETY: getgroups writes at most the given number of IDs.
        let n = unsafe { libc::getgroups(room, groups.as_mut_ptr()) };
        groups[..usize::try_from(n).unwrap_or(0)]
            .iter()
            .copied()
            .find(|g| *g != primary)
    }

    #[test]
    fn a_directory_that_cannot_be_read_to_the_end_is_an_error() {
        let s = Scratch::new("readdir");
        let dir = s.dir.join("r");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("f"), "x").unwrap();
        let c = CString::new(dir.as_os_str().as_bytes()).unwrap();
        let null = std::fs::File::open("/dev/null").unwrap();
        // SAFETY: `c` is NUL-terminated.
        let d = unsafe { libc::opendir(c.as_ptr()) };
        assert!(!d.is_null());
        // SAFETY: `d` is an open stream.
        let fd = unsafe { libc::dirfd(d) };
        // The stream's descriptor is replaced by one that is not a
        // directory, so its first read fails.
        // SAFETY: both descriptors are open; the stream owns `fd`.
        assert_eq!(unsafe { libc::dup2(null.as_raw_fd(), fd) }, fd);
        // SAFETY: `d` is an open stream.
        let names = unsafe { read_names(d) };
        // SAFETY: closes the stream, and the descriptor it owns, once.
        unsafe { libc::closedir(d) };
        let err = names.expect_err("a failed read is not the end of the directory");
        assert!(
            err.message()
                .starts_with("reading it stopped after 0 entries: "),
            "{}",
            err.shown()
        );
        // And a directory that reads to its end is listed whole.
        let fd = open_dir_path(dir.to_str().unwrap()).unwrap();
        let names = list(fd.as_raw_fd()).unwrap();
        assert_eq!(names, vec![CString::new("f").unwrap()]);
    }

    #[test]
    fn every_entry_gets_the_host_users_primary_group() {
        use std::os::unix::fs::PermissionsExt;
        let Some(other) = another_group() else {
            eprintln!("skipped: the user is in no group but its primary one");
            return;
        };
        let primary = accounts::by_uid(accounts::uid()).unwrap().gid;
        let s = Scratch::new("group");
        std::fs::create_dir(s.dir.join("d")).unwrap();
        std::fs::write(s.dir.join("d/f"), "x").unwrap();
        std::fs::write(s.dir.join("d/sgid"), "#!/bin/sh\n").unwrap();
        for p in ["d", "d/f", "d/sgid"] {
            std::os::unix::fs::chown(s.dir.join(p), None, Some(other)).unwrap();
        }
        std::fs::set_permissions(
            s.dir.join("d/sgid"),
            std::fs::Permissions::from_mode(0o2755),
        )
        .unwrap();
        // Not where set-ID bits cannot be set (inside a sandbox).
        let sgid = std::fs::metadata(s.dir.join("d/sgid")).unwrap().mode() & 0o2000 != 0;
        if !sgid {
            eprintln!("not checked: set-ID bits cannot be set here");
        }
        std::fs::rename(s.dir.join("d"), s.root.join("moved")).unwrap();
        let stats = s.ownership_only().unwrap();
        assert!(stats.skipped.is_empty(), "{:?}", stats.skipped);
        assert_eq!(stats.repaired, 3);
        for p in ["moved", "moved/f", "moved/sgid"] {
            assert_eq!(
                std::fs::metadata(s.root.join(p)).unwrap().gid(),
                primary,
                "{p}"
            );
        }
        // A program of that group would run with the new group's rights.
        let mode = std::fs::metadata(s.root.join("moved/sgid")).unwrap().mode();
        assert_eq!(mode & 0o7777, 0o755, "{mode:o}");
        // Again: nothing to change.
        let again = s.ownership_only().unwrap();
        assert_eq!((again.repaired, again.unchanged), (0, 3));
    }

    /// A set-ID program of the host user's that the sandbox could write
    /// would run what the sandbox chose with the host user's rights.
    #[test]
    fn files_the_sandbox_gets_lose_their_set_id_bits() {
        use std::os::unix::fs::PermissionsExt;
        let s = Scratch::new("setid");
        std::fs::create_dir(s.dir.join("d")).unwrap();
        std::fs::write(s.dir.join("d/tool"), "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(
            s.dir.join("d/tool"),
            std::fs::Permissions::from_mode(0o6755),
        )
        .unwrap();
        // A sandboxed process may not set set-ID bits at all (measured), so
        // this runs only outside one, as scripts/tests-sv2 runs it.
        let set = std::fs::metadata(s.dir.join("d/tool")).unwrap().mode() & 0o7777;
        if set != 0o6755 {
            eprintln!("skipped: set-ID bits cannot be set here ({set:o}); run outside a sandbox");
            return;
        }
        std::fs::rename(s.dir.join("d"), s.root.join("moved")).unwrap();
        let stats = s.repair(&[]).unwrap();
        assert!(stats.skipped.is_empty(), "{:?}", stats.skipped);
        let mode = std::fs::metadata(s.root.join("moved/tool")).unwrap().mode() & 0o7777;
        assert_eq!(mode, 0o755, "{mode:o}");
        // The rest of the mode is the file's own: still executable.
        let again = s.repair(&[]).unwrap();
        assert_eq!(again.repaired, 0, "{again:?}");
    }

    #[test]
    fn a_root_without_inheritable_entries_is_an_error() {
        let s = Scratch::new("noacl");
        let ok = Command::new("/bin/chmod")
            .arg("-N")
            .arg(&s.root)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        std::fs::write(s.root.join("f"), "x").unwrap();
        let err = s.repair(&[]).unwrap_err();
        assert!(err.message().contains("no inheritable ACL"), "{err:?}");
        assert_eq!(acl_of(&s.root.join("f")), "");
    }
}

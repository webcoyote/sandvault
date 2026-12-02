//! The account and group databases, and the IDs this process runs as.
//!
//! Lookups go through the reentrant `_r` calls. Each fills a buffer of its
//! own, so no other lookup, on this thread or another, can overwrite an entry
//! while it is read, and everything is copied out before it is returned.

use std::ffi::{c_char, c_int, CStr, CString, OsString};
use std::mem::MaybeUninit;
use std::os::unix::ffi::OsStringExt;

/// The largest buffer a lookup is given. An entry that needs more is taken
/// to be missing.
const MAX_BUF: usize = 1 << 20;

/// The real UID of this process.
pub(crate) fn uid() -> u32 {
    // SAFETY: getuid has no failure mode and touches no memory.
    unsafe { libc::getuid() }
}

/// The effective UID of this process.
pub(crate) fn euid() -> u32 {
    // SAFETY: geteuid has no failure mode and touches no memory.
    unsafe { libc::geteuid() }
}

/// An entry of the account database.
pub(crate) struct Account {
    pub(crate) name: OsString,
    pub(crate) uid: u32,
    pub(crate) gid: u32,
    /// Empty when the entry has none.
    pub(crate) home: OsString,
}

/// The account `uid`.
pub(crate) fn by_uid(uid: u32) -> Option<Account> {
    // SAFETY: called only by lookup, with an entry, a buffer of `len` bytes
    // and an out-pointer, all valid for the call.
    let call =
        |pw: *mut libc::passwd, buf: *mut c_char, len: usize, out: *mut *mut libc::passwd| unsafe {
            libc::getpwuid_r(uid, pw, buf, len, out)
        };
    // SAFETY: lookup gives it only an entry a successful call filled in,
    // while that call's buffer is alive.
    let copy = |pw: &libc::passwd| unsafe { account(pw) };
    // SAFETY: `call` is getpwuid_r, and `copy` reads only what it fills in.
    unsafe { lookup(call, copy) }
}

/// The account named `name`.
pub(crate) fn by_name(name: &str) -> Option<Account> {
    let c = CString::new(name).ok()?;
    // SAFETY: as by_uid; `c` is NUL-terminated and outlives the lookup.
    let call =
        |pw: *mut libc::passwd, buf: *mut c_char, len: usize, out: *mut *mut libc::passwd| unsafe {
            libc::getpwnam_r(c.as_ptr(), pw, buf, len, out)
        };
    // SAFETY: as by_uid.
    let copy = |pw: &libc::passwd| unsafe { account(pw) };
    // SAFETY: `call` is getpwnam_r, and `copy` reads only what it fills in.
    unsafe { lookup(call, copy) }
}

/// The name of the group `gid`.
pub(crate) fn group_name(gid: u32) -> Option<OsString> {
    // SAFETY: as by_uid.
    let call = |gr: *mut libc::group, buf: *mut c_char, len: usize, out: *mut *mut libc::group| unsafe {
        libc::getgrgid_r(gid, gr, buf, len, out)
    };
    // SAFETY: the name of an entry a successful call filled in is null or
    // NUL-terminated, in the live buffer.
    let copy = |gr: &libc::group| unsafe { owned(gr.gr_name) };
    // SAFETY: `call` is getgrgid_r, which behaves as getpwuid_r does, and
    // `copy` reads only the name it fills in.
    unsafe { lookup(call, copy) }
}

/// Run `call`, a reentrant database lookup, with a buffer as large as it
/// needs, and give what it found to `copy`.
///
/// # Safety
/// `call` must behave as `getpwuid_r` does: fill in the entry, with strings
/// in the buffer, and point its last argument at the entry on success.
/// `copy` may read only what such a call fills in.
unsafe fn lookup<E, T>(
    mut call: impl FnMut(*mut E, *mut c_char, usize, *mut *mut E) -> c_int,
    copy: impl FnOnce(&E) -> T,
) -> Option<T> {
    let mut len = 1024;
    loop {
        let mut buf = vec![0 as c_char; len];
        let mut entry = MaybeUninit::<E>::uninit();
        let mut found: *mut E = std::ptr::null_mut();
        match call(entry.as_mut_ptr(), buf.as_mut_ptr(), buf.len(), &mut found) {
            libc::ERANGE if len < MAX_BUF => len *= 2,
            libc::EINTR => {}
            0 if !found.is_null() => {
                // SAFETY: on success `found` points at the entry, filled in,
                // and its strings are in `buf`, which outlives `copy`.
                return Some(copy(unsafe { &*found }));
            }
            // Not found, or the lookup failed: both are "no such entry" to
            // every caller, as they were with getpwuid.
            _ => return None,
        }
    }
}

/// # Safety
/// `pw` must have been filled in by a successful lookup whose buffer is
/// still alive.
unsafe fn account(pw: &libc::passwd) -> Account {
    Account {
        // SAFETY: the strings of such an entry are null or NUL-terminated,
        // in the live buffer.
        name: unsafe { owned(pw.pw_name) },
        uid: pw.pw_uid,
        gid: pw.pw_gid,
        // SAFETY: as the name.
        home: unsafe { owned(pw.pw_dir) },
    }
}

/// A copy of the C string at `p`; empty when `p` is null.
///
/// # Safety
/// `p` must be null or point to a NUL-terminated string valid for the call.
unsafe fn owned(p: *const c_char) -> OsString {
    if p.is_null() {
        return OsString::new();
    }
    // SAFETY: as this function's contract.
    OsString::from_vec(unsafe { CStr::from_ptr(p) }.to_bytes().to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_current_user_is_found_by_uid_and_by_name() {
        let me = by_uid(uid()).expect("an account for this process's UID");
        assert_eq!(me.uid, uid());
        assert!(!me.name.is_empty());
        let again = by_name(me.name.to_str().unwrap()).expect("found by name");
        assert_eq!((again.uid, again.gid), (me.uid, me.gid));
        assert_eq!(again.home, me.home);
        assert!(group_name(me.gid).is_some());
    }

    #[test]
    fn root_is_uid_0() {
        let root = by_name("root").expect("root exists");
        assert_eq!((root.uid, root.gid), (0, 0));
        assert_eq!(by_uid(0).unwrap().name, "root");
        assert_eq!(group_name(0).unwrap(), "wheel");
    }

    #[test]
    fn missing_entries_are_none() {
        assert!(by_name("sv2-no-such-account-xyzzy").is_none());
        assert!(by_name("bad\0name").is_none());
        // Not u32::MAX - 1: that is nobody's UID (-2) on macOS.
        assert!(by_uid(3_000_000_000).is_none());
        assert!(group_name(3_000_000_000).is_none());
    }
}

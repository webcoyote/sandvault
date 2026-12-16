//! What other accounts left in `/private/var/tmp`.
//!
//! A service that launchd starts has no TMPDIR and keeps its files in
//! `/var/tmp/com.apple.SERVICE`, a name that is the same for every account.
//! The directory belongs to the account that made it first (mode 700), and
//! no other account can use it afterwards. So what a sandvault 1 account,
//! or an account that was since deleted, left there is in the way of an
//! sv2 sandbox: the iOS simulator's services fail inside the simulator with
//! `OSLogErrorDomain Code=6` (errno 13). Reported by Paul Smith after a
//! migration (TASK-0069).
//!
//! Only a name that is the same for every account can be in the way. Two
//! kinds of entry there are named for one device or one login and never
//! meet another account's: `com.apple.CoreSimulator.SimDevice.UUID` and
//! `com.apple.launchd.RANDOM`. Measured on 2026-12-14 (macOS 26.7.3): of
//! 679 entries, 220 belonged to deleted accounts and every one of those was
//! of these two kinds. They are left out (`shared_name`).
//!
//! `sv2 profile migrate` and `sv2 doctor` say so, with the command that removes the
//! entries. Neither removes anything: the entries are not the host user's,
//! and the command needs sudo.
//!
//! Only the names at the top of the directory are read, and each entry's
//! owner without following a link; nothing in it is opened. The command
//! names owners, never entries, so no name that another account chose is
//! shown or pasted into a shell.

use std::collections::BTreeMap;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

/// Where the entries are, as the kernel names it (`/var` is a link).
pub const DIR: &str = "/private/var/tmp";

/// The prefix of every sandvault 1 account's name.
const V1_PREFIX: &str = "sandvault-";

/// Whether `name` is one every account's services would use: a
/// `com.apple.` name that is not made for one device (it ends in a UUID)
/// or one login (`com.apple.launchd.RANDOM`).
fn shared_name(name: &[u8]) -> bool {
    let Some(rest) = name.strip_prefix(b"com.apple.") else {
        return false;
    };
    !rest.starts_with(b"launchd.") && !ends_in_uuid(rest)
}

/// Whether `name` ends in a UUID as macOS writes one: 8-4-4-4-12
/// hexadecimal digits.
fn ends_in_uuid(name: &[u8]) -> bool {
    let Some(at) = name.len().checked_sub(36) else {
        return false;
    };
    name[at..].iter().enumerate().all(|(i, c)| match i {
        8 | 13 | 18 | 23 => *c == b'-',
        _ => c.is_ascii_hexdigit(),
    })
}

/// How many entries at the top of `dir` with a name every account shares
/// (`shared_name`) each user ID owns. An entry that goes away while the
/// directory is read is not counted.
pub fn owners(dir: &Path) -> std::io::Result<BTreeMap<u32, usize>> {
    let mut found = BTreeMap::new();
    for entry in std::fs::read_dir(dir)? {
        let Ok(entry) = entry else { continue };
        if !shared_name(entry.file_name().as_bytes()) {
            continue;
        }
        // Of the entry itself: DirEntry::metadata does not follow a link.
        if let Ok(meta) = entry.metadata() {
            *found.entry(meta.uid()).or_insert(0) += 1;
        }
    }
    Ok(found)
}

/// The entries that are in an sv2 sandbox's way, by whose they are.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Leftovers {
    /// Entries of user IDs that no account has.
    pub gone: usize,
    /// Entries of sandvault 1 accounts: the account's name, its user ID and
    /// how many.
    pub v1: Vec<(String, u32, usize)>,
}

impl Leftovers {
    pub fn is_empty(&self) -> bool {
        self.gone == 0 && self.v1.is_empty()
    }
}

/// Sorts what `owners` found: `name_of` gives the name of a user ID's
/// account, or None when no account has it.
pub fn leftovers(
    owners: &BTreeMap<u32, usize>,
    name_of: &dyn Fn(u32) -> Option<String>,
) -> Leftovers {
    let mut out = Leftovers::default();
    for (&uid, &n) in owners {
        match name_of(uid) {
            None => out.gone += n,
            Some(name) if name.starts_with(V1_PREFIX) => out.v1.push((name, uid, n)),
            Some(_) => {}
        }
    }
    out
}

/// The command that removes the entries at the top of `/private/var/tmp`
/// that belong to no account (`gone`) or to one of `uids`: all of them,
/// those named for one device or login too, which nothing uses once their
/// account is gone or stopped. It names user IDs only. rm does not follow
/// a link it is given.
pub fn remove_command(gone: bool, uids: &[u32]) -> String {
    let mut whose: Vec<String> = Vec::new();
    if gone {
        whose.push("-nouser".to_string());
    }
    whose.extend(uids.iter().map(|u| format!("-user {u}")));
    let whose = match whose.as_slice() {
        [one] => one.clone(),
        many => format!("\\( {} \\)", many.join(" -o ")),
    };
    format!("sudo /usr/bin/find {DIR} -mindepth 1 -maxdepth 1 {whose} -exec /bin/rm -rf -- {{}} +")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_are_counted_by_owner_without_following_links() {
        let dir = std::env::temp_dir().join(format!("sv2-vartmp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("com.apple.service/com.apple.inside")).unwrap();
        std::fs::write(dir.join("com.apple.file"), "").unwrap();
        // A link to root's directory: counted as the link, which is ours.
        std::os::unix::fs::symlink("/", dir.join("com.apple.link")).unwrap();
        // Not names every account shares: not counted.
        for name in [
            "com.apple.launchd.zzBlgBwCpY",
            "com.apple.CoreSimulator.SimDevice.00FCBB47-DB37-49D3-B46B-5B2999710682",
            "siriBC",
        ] {
            std::fs::create_dir_all(dir.join(name)).unwrap();
        }
        let found = owners(&dir).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        // Three at the top, all this user's; what is inside is not counted.
        assert_eq!(found, BTreeMap::from([(crate::accounts::uid(), 3)]));
        assert!(owners(Path::new("/nonexistent/sv2-vartmp")).is_err());
    }

    #[test]
    fn a_shared_name_is_a_service_name_not_one_for_a_device_or_a_login() {
        for name in [
            "com.apple.MTLCompilerService",
            "com.apple.fitcored",
            "com.apple.CoreSimulator.SimDevice",
            // Not a UUID: a digit short, or a letter that is not one.
            "com.apple.CoreSimulator.SimDevice.00FCBB47-DB37-49D3-B46B-5B299971068",
            "com.apple.CoreSimulator.SimDevice.00FCBB47-DB37-49D3-B46B-5B299971068Z",
        ] {
            assert!(shared_name(name.as_bytes()), "{name}");
        }
        for name in [
            "com.apple.launchd.zzBlgBwCpY",
            "com.apple.CoreSimulator.SimDevice.00FCBB47-DB37-49D3-B46B-5B2999710682",
            "com.apple.x.00fcbb47-db37-49d3-b46b-5b2999710682",
            "SoftwareUpdateCore",
            "aud",
            "com.apple",
            "",
        ] {
            assert!(!shared_name(name.as_bytes()), "{name}");
        }
    }

    #[test]
    fn only_deleted_and_sandvault_1_accounts_are_leftovers() {
        let owners = BTreeMap::from([(0, 4), (501, 9), (503, 2), (504, 1), (1094, 3), (1102, 5)]);
        let name_of = |uid: u32| match uid {
            0 => Some("root".to_string()),
            501 => Some("pat".to_string()),
            503 => Some("sandvault-pat".to_string()),
            504 => Some("sv2-pat-default".to_string()),
            _ => None,
        };
        let found = leftovers(&owners, &name_of);
        assert_eq!(
            found,
            Leftovers {
                gone: 8,
                v1: vec![("sandvault-pat".to_string(), 503, 2)],
            }
        );
        assert!(!found.is_empty());
        // Nothing of an account that exists and is not sandvault 1's.
        let none = leftovers(&BTreeMap::from([(0, 4), (501, 9), (504, 1)]), &name_of);
        assert!(none.is_empty());
    }

    #[test]
    fn the_command_names_owners_and_no_entry() {
        assert_eq!(
            remove_command(false, &[503]),
            "sudo /usr/bin/find /private/var/tmp -mindepth 1 -maxdepth 1 -user 503 -exec /bin/rm -rf -- {} +"
        );
        assert_eq!(
            remove_command(true, &[]),
            "sudo /usr/bin/find /private/var/tmp -mindepth 1 -maxdepth 1 -nouser -exec /bin/rm -rf -- {} +"
        );
        assert_eq!(
            remove_command(true, &[503, 507]),
            "sudo /usr/bin/find /private/var/tmp -mindepth 1 -maxdepth 1 \\( -nouser -o -user 503 -o -user 507 \\) -exec /bin/rm -rf -- {} +"
        );
    }
}

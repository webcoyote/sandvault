//! Copies the user's own files into a sandbox home and a workspace.
//!
//! What is in `~/.config/sandvault2/home` (shell startup files, a
//! `.gitconfig`, anything else) is copied into the home of a profile's
//! sandbox account, and what is in `~/.config/sandvault2/root` into the
//! profile's workspace (`/Users/sandvault/USER/PROFILE`), when a session
//! starts, if it has changed since it was last copied there. The two are
//! [`Target`]s, copied the same way, one after the other.
//!
//! - **Who writes.** The host user reads its own directory with `tar` and
//!   pipes the archive to a short session, in which the sandbox account
//!   unpacks it into its own home or its workspace, under the sandbox
//!   profile. `sv2` writes nothing in either (review guidelines, section 1).
//! - **What is copied.** Everything in the directory, with symbolic links
//!   followed, so that a link to a file kept elsewhere arrives as the file.
//!   A file of the same name in the destination is replaced. Nothing is
//!   deleted there while the profile lasts: what is removed from the
//!   directory stays where it was copied to.
//! - **When.** A listing of the directory (names, kinds, modes, sizes,
//!   times) is kept for each profile in `~/.local/state/sandvault2/home`
//!   (or `.../root`),
//!   beside the ID of the account it was copied to. A session copies only
//!   when the listing or the account differs. So a change made inside the
//!   sandbox to a copied file lasts until the user's own copy changes.
//! - **Whatever is put there, every sandbox of this user gets,** and an
//!   agent can send it anywhere. It is no place for a secret.
//!
//! - **What goes again.** `sv2 profile remove` keeps a workspace that has
//!   anything in it, and these copies would keep every one. So before a
//!   profile is removed its sandbox account is sent the archive of
//!   `~/.config/sandvault2/root` once more, and deletes from the workspace
//!   each file that is still the same as the user's, and each of the
//!   user's directories that is then empty ([`prune`]). What was changed in
//!   the sandbox, and everything else, stays. The same division as for the
//!   copy: `sv2` reads its own directory and opens nothing in the
//!   workspace.
//!
//! A copy that fails is reported and does not stop the session. With
//! `SV_NO_SYNC` set to anything in sv2's environment nothing is
//! copied, to the home or the workspace, and nothing is deleted from the
//! workspace: the tests run sessions that must not be given the
//! configuration of whoever runs them.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

use sv2_common::Error;
use sv2_common::Obelus;

const TAR: &str = "/usr/bin/tar";
/// Set, to anything but nothing: copy nothing.
const DISABLE: &str = "SV_NO_SYNC";
/// Under the user's home: the directory copied into sandbox homes.
pub(crate) const SOURCE: &str = ".config/sandvault2/home";

/// Where a directory of the user's is copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// `~/.config/sandvault2/home`, into the sandbox home.
    Home,
    /// `~/.config/sandvault2/root`, into the profile's workspace.
    Workspace,
}

impl Target {
    /// In the order a session copies them.
    pub const ALL: [Target; 2] = [Target::Home, Target::Workspace];

    /// The directory, under the user's home.
    fn source(self) -> &'static str {
        match self {
            Target::Home => SOURCE,
            Target::Workspace => ".config/sandvault2/root",
        }
    }

    /// Where the stamps are kept, under the user's home.
    fn state(self) -> &'static str {
        match self {
            Target::Home => ".local/state/sandvault2/home",
            Target::Workspace => ".local/state/sandvault2/root",
        }
    }

    /// The directory as the user would write it.
    pub fn shown(self) -> &'static str {
        match self {
            Target::Home => "~/.config/sandvault2/home",
            Target::Workspace => "~/.config/sandvault2/root",
        }
    }

    /// What it is copied into, for messages.
    pub fn place(self) -> &'static str {
        match self {
            Target::Home => "sandbox home",
            Target::Workspace => "workspace",
        }
    }

    /// The launcher's word for it (`unpack WORD`).
    pub fn word(self) -> &'static str {
        match self {
            Target::Home => "home",
            Target::Workspace => "workspace",
        }
    }
}
/// Deeper than any configuration; a link that leads back up ends here. Under
/// the 32 links the kernel follows in one path, so that this is what is said.
const MAX_DEPTH: usize = 24;

/// Lines of `PATH<tab>KIND MODE SIZE MTIME`, sorted, for everything below
/// `dir`. Links are followed, as `tar -L` follows them.
fn listing(dir: &Path) -> Result<String, Error> {
    fn walk(dir: &Path, prefix: &str, depth: usize, out: &mut Vec<String>) -> Result<(), Error> {
        if depth > MAX_DEPTH {
            return Err(Error::new(format!("{} is more than {MAX_DEPTH} directories deep; does a link in it lead back to it?", dir.display()), Obelus("dithering pelican")));
        }
        let at =
            |o: Obelus| move |e: std::io::Error| Error::new(format!("{}: {e}", dir.display()), o);
        for entry in std::fs::read_dir(dir).map_err(at(Obelus("bumbling teacup")))? {
            let name = entry.map_err(at(Obelus("tipsy bandicoot")))?.file_name();
            let Some(name) = name.to_str() else {
                return Err(Error::new(
                    format!("{} has an entry whose name is not UTF-8", dir.display()),
                    Obelus("lumbering turnip"),
                ));
            };
            if name.contains(['\t', '\n']) {
                return Err(Error::new(
                    format!(
                        "{} has an entry with a tab or a newline in its name",
                        dir.display()
                    ),
                    Obelus("solemn muffin"),
                ));
            }
            let path = dir.join(name);
            let rel = format!("{prefix}{name}");
            let meta = std::fs::metadata(&path).map_err(|e| {
                Error::new(
                    format!("{}: {e}", path.display()),
                    Obelus("nervous doorknob"),
                )
            })?;
            let kind = if meta.is_dir() {
                'd'
            } else if meta.is_file() {
                'f'
            } else {
                return Err(Error::new(
                    format!("{} is neither a file nor a directory", path.display()),
                    Obelus("grumpy bandicoot"),
                ));
            };
            out.push(format!(
                "{rel}\t{kind} {:o} {} {}.{:09}",
                meta.mode() & 0o7777,
                if meta.is_dir() { 0 } else { meta.size() },
                meta.mtime(),
                meta.mtime_nsec()
            ));
            if meta.is_dir() {
                walk(&path, &format!("{rel}/"), depth + 1, out)?;
            }
        }
        Ok(())
    }
    let mut lines = Vec::new();
    walk(dir, "", 0, &mut lines)?;
    lines.sort();
    Ok(lines.iter().map(|l| format!("{l}\n")).collect())
}

/// The names directly in `dir`, as `./NAME`: what `tar` is asked to pack.
/// Not `.` itself, whose mode would become the sandbox home's.
fn top_level(listing: &str) -> Vec<String> {
    listing
        .lines()
        .filter_map(|l| l.split('\t').next())
        .filter(|path| !path.contains('/'))
        .map(|name| format!("./{name}"))
        .collect()
}

/// What the stamp of a profile holds after a copy.
fn stamp_text(sandbox_uid: u32, listing: &str) -> String {
    format!("sandbox-uid {sandbox_uid}\n{listing}")
}

/// The user's directory, resolved, if there is one. It has to be in the
/// user's own home, where no sandbox can write: what is in it goes to every
/// profile, so one sandbox must not be able to fill it for the others.
fn source(home: &Path, target: Target) -> Result<Option<PathBuf>, Error> {
    let dir = home.join(target.source());
    if dir.symlink_metadata().is_err() {
        return Ok(None);
    }
    let resolved = dir.canonicalize().map_err(|e| {
        Error::new(
            format!("{}: {e}", dir.display()),
            Obelus("mournful seahorse"),
        )
    })?;
    let home_resolved = home.canonicalize().map_err(|e| {
        Error::new(
            format!("{}: {e}", home.display()),
            Obelus("twitchy hedgehog"),
        )
    })?;
    if !resolved.starts_with(home_resolved) {
        return Err(Error::new(format!("{} leads to {}, which is not in your home directory; keep the files themselves in your home.", dir.display(), resolved.display()), Obelus("wandering teapot")));
    }
    if !resolved.is_dir() {
        return Err(Error::new(
            format!("{} is not a directory", dir.display()),
            Obelus("languid anvil"),
        ));
    }
    Ok(Some(resolved))
}

/// Pack `names` of `dir` and pipe the archive to `session`, a session of the
/// sandbox account. `refused` words a session that did not succeed.
/// Give `session` an archive of `names` in `dir`. With `keep`, what the
/// session prints is returned; without, it goes to standard error.
fn send(
    dir: &Path,
    names: &[String],
    mut session: Command,
    keep: bool,
    refused: &dyn Fn(ExitStatus) -> Error,
) -> Result<String, Error> {
    // From `/`, and told not to add what only macOS understands.
    let mut tar = Command::new(TAR)
        .args(["-c", "-f", "-", "-L"])
        .args(["--no-mac-metadata", "--no-xattrs", "--no-acls", "-C"])
        .arg(dir)
        .args(names)
        .env("COPYFILE_DISABLE", "1")
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| {
            Error::new(
                format!("cannot run {TAR}: {e}"),
                Obelus("whimsical clarinet"),
            )
        })?;
    let archive = tar
        .stdout
        .take()
        .ok_or_else(|| Error::new("tar has no output", Obelus("mellow okapi")))?;
    // The session's standard output is not this step's to write to.
    let received = if keep {
        session
            .stdin(Stdio::from(archive))
            .stdout(Stdio::piped())
            .output()
            .map(|o| (o.status, String::from_utf8_lossy(&o.stdout).into_owned()))
    } else {
        session
            .stdin(Stdio::from(archive))
            .stdout(Stdio::from(std::io::stderr()))
            .status()
            .map(|s| (s, String::new()))
    };
    let packed = tar.wait();
    let (received, said) = match received {
        Ok((r, said)) => (Ok(r), said),
        Err(e) => (Err(e), String::new()),
    };
    match (packed, received) {
        (Ok(p), Ok(r)) if p.success() && r.success() => Ok(said),
        (Ok(p), Ok(r)) if r.success() => Err(Error::new(
            format!("tar could not read {} ({p})", dir.display()),
            Obelus("lofty pretzel"),
        )),
        (Ok(_), Ok(r)) => Err(refused(r)),
        (Err(e), _) | (_, Err(e)) => Err(Error::new(
            format!("cannot run {TAR} or the session: {e}"),
            Obelus("prim okapi"),
        )),
    }
}

fn copy(dir: &Path, names: &[String], target: Target, unpack: Command) -> Result<(), Error> {
    send(dir, names, unpack, false, &|status| {
        Error::new(
            format!(
                "the sandbox could not unpack it into its {} ({status}).",
                target.place()
            ),
            Obelus("stubborn satchel"),
        )
    })
    .map(|_| ())
}

/// How a profile's sandbox home or workspace stands against the user's
/// directory.
#[derive(Debug, PartialEq, Eq)]
pub enum State {
    /// There is no directory.
    Absent,
    /// There is one, with nothing in it.
    Empty,
    /// What is in it has been copied to this account.
    Current,
    /// It changed since, or was never copied here: the next session copies.
    Pending,
}

/// A copy that is due: what to pack, and what to record afterwards.
struct Due {
    dir: PathBuf,
    names: Vec<String>,
    stamp: PathBuf,
    wanted: String,
}

fn examine(
    home: &Path,
    target: Target,
    profile: &str,
    sandbox_home: &Path,
) -> Result<(State, Option<Due>), Error> {
    let Some(dir) = source(home, target)? else {
        return Ok((State::Absent, None));
    };
    let listing = listing(&dir)?;
    let names = top_level(&listing);
    if names.is_empty() {
        return Ok((State::Empty, None));
    }
    // Only the sandbox home's owner is asked for, by path: nothing in a
    // sandbox home is opened. A profile made again has a new ID, and gets
    // a copy in its workspace too, which may have been kept.
    let uid = std::fs::metadata(sandbox_home)
        .map_err(|e| {
            Error::new(
                format!("{}: {e}", sandbox_home.display()),
                Obelus("frisky dirigible"),
            )
        })?
        .uid();
    let wanted = stamp_text(uid, &listing);
    let stamp = home.join(target.state()).join(profile);
    if std::fs::read_to_string(&stamp).is_ok_and(|have| have == wanted) {
        return Ok((State::Current, None));
    }
    let due = Due {
        dir,
        names,
        stamp,
        wanted,
    };
    Ok((State::Pending, Some(due)))
}

fn sync_from(
    home: &Path,
    target: Target,
    profile: &str,
    sandbox_home: &Path,
    unpack: &dyn Fn(Target) -> Command,
) -> Result<bool, Error> {
    let (_, Some(due)) = examine(home, target, profile, sandbox_home)? else {
        return Ok(false);
    };
    copy(&due.dir, &due.names, target, unpack(target))?;
    // After the copy: a stamp that could not be written means another copy
    // next time, never a copy that is skipped.
    let write = || -> std::io::Result<()> {
        if let Some(parent) = due.stamp.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&due.stamp, &due.wanted)
    };
    if let Err(e) = write() {
        crate::warn(&Error::new(
            format!("cannot write {}: {e}", due.stamp.display()),
            Obelus("listless gherkin"),
        ));
    }
    Ok(true)
}

/// For `sv2 doctor`: how `profile` stands, without copying anything. An
/// error is a directory that cannot be copied as it is.
pub fn state(target: Target, profile: &str, account: &str) -> Result<State, Error> {
    let home = crate::passwd_home()
        .ok_or_else(|| Error::new("cannot find your home directory", Obelus("gallant locket")))?;
    let sandbox_home = PathBuf::from(sv2_common::home_path(account));
    examine(&home, target, profile, &sandbox_home).map(|(state, _)| state)
}

/// The home directory as the user would write it.
pub const SOURCE_SHOWN: &str = "~/.config/sandvault2/home";

/// Whether the environment says to copy nothing.
pub fn disabled() -> bool {
    std::env::var_os(DISABLE).is_some_and(|v| !v.is_empty())
}

/// Bring the sandbox home and the workspace of `profile` up to date with
/// the user's directories. `unpack` builds the session that unpacks an
/// archive from its standard input into the target. Never fails the
/// caller: a session starts either way, and one target's failure does not
/// keep the other from being copied.
pub fn sync(profile: &str, account: &str, unpack: &dyn Fn(Target) -> Command) {
    if !sv2_common::valid_profile(profile) || disabled() {
        return;
    }
    let Some(home) = crate::passwd_home() else {
        return;
    };
    let sandbox_home = PathBuf::from(sv2_common::home_path(account));
    for target in Target::ALL {
        let place = target.place();
        match sync_from(&home, target, profile, &sandbox_home, unpack) {
            Ok(false) => {}
            Ok(true) => crate::said::say(
                &crate::said::Block::new("Copy files into profile", profile)
                    .field("from", crate::said::Value::new().path(target.shown()))
                    .field("to", place),
            ),
            Err(e) => {
                crate::warn(&e.context(|m| {
                    format!("{} was not copied into the {place}: {m}", target.shown())
                }))
            }
        }
    }
}

fn prune_from(
    home: &Path,
    profile: &str,
    session: &dyn Fn() -> Option<Command>,
) -> Result<u64, Error> {
    let target = Target::Workspace;
    let Some(dir) = source(home, target)? else {
        return Ok(0);
    };
    let names = top_level(&listing(&dir)?);
    if names.is_empty() {
        return Ok(0);
    }
    let Some(session) = session() else {
        return Ok(0);
    };
    // Before anything is deleted: if the profile is not removed after all,
    // its next session copies the directory again.
    match std::fs::remove_file(home.join(target.state()).join(profile)) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            return Err(Error::new(
                format!("cannot forget that it was copied there ({e})."),
                Obelus("indelible marmot"),
            ))
        }
    }
    let said = send(&dir, &names, session, true, &|status| {
        Error::new(
            format!(
                "the sandbox could not compare it with its {} ({status}).",
                target.place()
            ),
            Obelus("squinting abacus"),
        )
    })?;
    Ok(pruned(&said))
}

/// How many files the launcher's `prune` says it deleted: its one line
/// `pruned N`. It is the sandbox's word, so a number and nothing else.
fn pruned(said: &str) -> u64 {
    said.lines()
        .filter_map(|l| l.strip_prefix("pruned "))
        .filter_map(|n| n.parse().ok())
        .next_back()
        .unwrap_or(0)
}

/// Before `profile` is removed: have its sandbox account delete from the
/// workspace what is still the same as in `~/.config/sandvault2/root`, so
/// that a workspace with nothing else in it is empty, and is removed with
/// the profile. `session` builds the session that is given the archive, or
/// nothing when the profile has none to give; it is asked only when there
/// is an archive to send. Never fails the caller: a profile is removed
/// either way, with a workspace that keeps the copies. How many files were
/// deleted, for what `profile remove` says.
pub fn prune(profile: &str, session: &dyn Fn() -> Option<Command>) -> u64 {
    if !sv2_common::valid_profile(profile) || disabled() {
        return 0;
    }
    let Some(home) = crate::passwd_home() else {
        return 0;
    };
    match prune_from(&home, profile, session) {
        Ok(n) => n,
        Err(e) => {
            let target = Target::Workspace;
            crate::warn(&e.context(|m| {
                format!(
                    "the copies of {} were not deleted from the {} of profile '{profile}': {m}",
                    target.shown(),
                    target.place()
                )
            }));
            0
        }
    }
}

/// Forget what was copied to a profile that has been removed.
pub fn forget_profile(profile: &str) {
    if !sv2_common::valid_profile(profile) {
        return;
    }
    if let Some(home) = crate::passwd_home() {
        for target in Target::ALL {
            let _ = std::fs::remove_file(home.join(target.state()).join(profile));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A home of its own for one test, removed afterwards.
    struct Fixture {
        root: PathBuf,
    }

    impl Fixture {
        fn new(name: &str) -> Fixture {
            let root =
                std::env::temp_dir().join(format!("sv2-home-test-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            for dir in [
                "host/.config/sandvault2/home",
                "host/.config/sandvault2/root",
                "sandbox",
                "workspace",
            ] {
                std::fs::create_dir_all(root.join(dir)).unwrap();
            }
            Fixture {
                root: root.canonicalize().unwrap(),
            }
        }
        fn host(&self) -> PathBuf {
            self.root.join("host")
        }
        fn source(&self) -> PathBuf {
            self.host().join(SOURCE)
        }
        fn sandbox(&self) -> PathBuf {
            self.root.join("sandbox")
        }
        fn workspace(&self) -> PathBuf {
            self.root.join("workspace")
        }
        /// Stands in for the session: tar, unpacking into the stand-in for
        /// the sandbox home or the workspace, as the launcher does.
        fn unpack(&self) -> impl Fn(Target) -> Command + '_ {
            move |target| {
                let mut cmd = Command::new(TAR);
                cmd.args(["-x", "-f", "-", "-C"]).arg(match target {
                    Target::Home => self.sandbox(),
                    Target::Workspace => self.workspace(),
                });
                cmd
            }
        }
        fn state_of(&self, target: Target) -> Result<State, Error> {
            examine(&self.host(), target, "work", &self.sandbox()).map(|(state, _)| state)
        }
        fn sync_of(&self, target: Target) -> Result<bool, Error> {
            sync_from(
                &self.host(),
                target,
                "work",
                &self.sandbox(),
                &self.unpack(),
            )
        }
        /// The real launcher as the current user, with the stand-in for
        /// the workspace as its SV_WORKSPACE.
        fn prune(&self) -> Result<u64, Error> {
            prune_from(&self.host(), "work", &|| {
                let v = crate::shell::argv(
                    &[],
                    self.workspace().as_os_str(),
                    &crate::shell::Kind::Prune,
                    &[],
                );
                let mut cmd = Command::new(&v[0]);
                cmd.args(&v[1..])
                    .env_clear()
                    .env("HOME", self.sandbox())
                    .env("TMPDIR", &self.root)
                    .env("SV_WORKSPACE", self.workspace());
                Some(cmd)
            })
        }
        fn state(&self) -> Result<State, Error> {
            self.state_of(Target::Home)
        }
        fn sync(&self) -> Result<bool, Error> {
            self.sync_of(Target::Home)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn nothing_to_copy_is_not_an_error() {
        let f = Fixture::new("empty");
        assert_eq!(f.sync(), Ok(false));
        assert_eq!(f.state(), Ok(State::Empty));
        std::fs::remove_dir_all(f.source()).unwrap();
        assert_eq!(f.sync(), Ok(false));
        assert_eq!(f.state(), Ok(State::Absent));
        assert!(!f.host().join(Target::Home.state()).exists());
    }

    #[test]
    fn copies_once_and_again_only_after_a_change() {
        let f = Fixture::new("change");
        std::fs::write(f.source().join(".zshrc"), "one\n").unwrap();
        std::fs::create_dir_all(f.source().join(".config/tool")).unwrap();
        std::fs::write(f.source().join(".config/tool/conf"), "deep\n").unwrap();
        assert_eq!(f.state(), Ok(State::Pending));
        assert_eq!(f.sync(), Ok(true));
        assert_eq!(f.state(), Ok(State::Current));
        let read = |name: &str| std::fs::read_to_string(f.sandbox().join(name)).unwrap();
        assert_eq!(read(".zshrc"), "one\n");
        assert_eq!(read(".config/tool/conf"), "deep\n");

        // Unchanged: nothing runs, and what the sandbox made of the file
        // stays.
        std::fs::write(f.sandbox().join(".zshrc"), "the sandbox's\n").unwrap();
        assert_eq!(f.sync(), Ok(false));
        assert_eq!(read(".zshrc"), "the sandbox's\n");

        // Changed, even with the same size: copied again, over the other.
        std::fs::write(f.source().join(".zshrc"), "two\n").unwrap();
        assert_eq!(f.state(), Ok(State::Pending));
        assert_eq!(f.sync(), Ok(true));
        assert_eq!(read(".zshrc"), "two\n");
        assert_eq!(f.sync(), Ok(false));
    }

    #[test]
    fn nothing_is_deleted_and_the_home_keeps_its_mode() {
        let f = Fixture::new("keep");
        std::fs::set_permissions(f.sandbox(), std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::set_permissions(f.source(), std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(f.sandbox().join("mine"), "kept\n").unwrap();
        std::fs::write(f.source().join("a"), "a\n").unwrap();
        std::fs::write(f.source().join("b"), "b\n").unwrap();
        assert_eq!(f.sync(), Ok(true));
        std::fs::remove_file(f.source().join("b")).unwrap();
        assert_eq!(f.sync(), Ok(true));
        for name in ["mine", "a", "b"] {
            assert!(f.sandbox().join(name).exists(), "{name}");
        }
        let mode = std::fs::metadata(f.sandbox()).unwrap().mode() & 0o777;
        assert_eq!(mode, 0o700, "{mode:o}");
    }

    #[test]
    fn a_link_arrives_as_the_file_it_points_to() {
        let f = Fixture::new("link");
        let elsewhere = f.host().join("dotfiles");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("gitconfig"), "[user]\n").unwrap();
        std::os::unix::fs::symlink(elsewhere.join("gitconfig"), f.source().join(".gitconfig"))
            .unwrap();
        assert_eq!(f.sync(), Ok(true));
        let copied = f.sandbox().join(".gitconfig");
        assert!(copied.symlink_metadata().unwrap().is_file());
        assert_eq!(std::fs::read_to_string(&copied).unwrap(), "[user]\n");
        // A change to what the link points to is a change.
        std::fs::write(elsewhere.join("gitconfig"), "[user]\nname = x\n").unwrap();
        assert_eq!(f.sync(), Ok(true));
    }

    #[test]
    fn a_new_account_of_the_same_name_gets_a_copy() {
        assert_ne!(
            stamp_text(601, "a\tf 644 1 1.0\n"),
            stamp_text(602, "a\tf 644 1 1.0\n")
        );
    }

    #[test]
    fn a_failed_copy_is_tried_again() {
        let f = Fixture::new("failed");
        std::fs::write(f.source().join("a"), "a\n").unwrap();
        let failing = |_| Command::new("/usr/bin/false");
        let r = sync_from(&f.host(), Target::Home, "work", &f.sandbox(), &failing);
        assert!(r.is_err(), "{r:?}");
        assert_eq!(f.sync(), Ok(true));
    }

    #[test]
    fn what_cannot_be_copied_is_refused() {
        let f = Fixture::new("refused");
        // A link that leads nowhere.
        std::os::unix::fs::symlink("/nonexistent/sv2", f.source().join("dangling")).unwrap();
        assert!(f.sync().unwrap_err().message().contains("dangling"));
        std::fs::remove_file(f.source().join("dangling")).unwrap();
        // A link that leads back up.
        std::os::unix::fs::symlink(f.source(), f.source().join("loop")).unwrap();
        assert!(f.sync().unwrap_err().message().contains("deep"));
        assert!(std::fs::read_dir(f.sandbox()).unwrap().next().is_none());
    }

    #[test]
    fn the_directory_has_to_be_in_the_users_home() {
        let f = Fixture::new("outside");
        let outside = f.root.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("planted"), "x\n").unwrap();
        std::fs::remove_dir(f.source()).unwrap();
        std::os::unix::fs::symlink(&outside, f.source()).unwrap();
        let err = f.sync().unwrap_err();
        assert!(
            err.message().contains("not in your home directory"),
            "{err:?}"
        );
        assert!(!f.sandbox().join("planted").exists());
    }

    #[test]
    fn the_root_directory_goes_to_the_workspace_on_its_own() {
        let f = Fixture::new("root");
        let root = f.host().join(Target::Workspace.source());
        std::fs::write(root.join("AGENTS.md"), "rules\n").unwrap();
        std::fs::create_dir_all(root.join(".claude")).unwrap();
        std::fs::write(root.join(".claude/settings.json"), "{}\n").unwrap();
        std::fs::write(f.source().join(".zshrc"), "z\n").unwrap();

        assert_eq!(f.state_of(Target::Workspace), Ok(State::Pending));
        assert_eq!(f.sync_of(Target::Workspace), Ok(true));
        let ws = |name: &str| std::fs::read_to_string(f.workspace().join(name)).unwrap();
        assert_eq!(ws("AGENTS.md"), "rules\n");
        assert_eq!(ws(".claude/settings.json"), "{}\n");
        // Neither directory's files go to the other's place, and each has
        // a stamp of its own.
        assert!(!f.workspace().join(".zshrc").exists());
        assert!(!f.sandbox().join("AGENTS.md").exists());
        assert_eq!(f.state_of(Target::Workspace), Ok(State::Current));
        assert_eq!(f.state(), Ok(State::Pending));
        assert_eq!(f.sync(), Ok(true));
        assert!(!f.workspace().join(".zshrc").exists());
        assert_eq!(f.sync_of(Target::Workspace), Ok(false));

        // The workspace keeps its own mode, as the home does.
        let mode = |p: &Path| std::fs::metadata(p).unwrap().mode() & 0o777;
        std::fs::set_permissions(f.workspace(), std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(root.join("AGENTS.md"), "more rules\n").unwrap();
        assert_eq!(f.sync_of(Target::Workspace), Ok(true));
        assert_eq!(ws("AGENTS.md"), "more rules\n");
        assert_eq!(mode(&f.workspace()), 0o700);
    }

    #[test]
    fn before_a_profile_is_removed_its_unchanged_copies_go() {
        let f = Fixture::new("prune");
        let root = f.host().join(Target::Workspace.source());
        std::fs::write(root.join("AGENTS.md"), "rules\n").unwrap();
        std::fs::write(root.join("notes"), "one\n").unwrap();
        std::fs::create_dir_all(root.join(".claude")).unwrap();
        std::fs::write(root.join(".claude/settings.json"), "{}\n").unwrap();
        // A link is followed, for the copy and for the comparison.
        let elsewhere = f.host().join("dotfiles");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("linked"), "kept elsewhere\n").unwrap();
        std::os::unix::fs::symlink(elsewhere.join("linked"), root.join("linked")).unwrap();
        assert_eq!(f.sync_of(Target::Workspace), Ok(true));
        // The home's files are not the workspace's affair.
        std::fs::write(f.source().join(".zshrc"), "z\n").unwrap();
        assert_eq!(f.sync(), Ok(true));
        std::fs::write(f.workspace().join(".zshrc"), "z\n").unwrap();

        // What the sandbox changed and what it made stay.
        std::fs::write(f.workspace().join("notes"), "two\n").unwrap();
        std::fs::write(f.workspace().join("mine"), "kept\n").unwrap();
        assert!(f.prune().unwrap() > 0);
        let left = |dir: &Path| {
            let mut names: Vec<_> = std::fs::read_dir(dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        };
        assert_eq!(left(&f.workspace()), [".zshrc", "mine", "notes"]);
        assert_eq!(
            std::fs::read_to_string(f.workspace().join("notes")).unwrap(),
            "two\n"
        );
        // Nothing of the user's own went, here or in the sandbox home.
        assert_eq!(left(&root), [".claude", "AGENTS.md", "linked", "notes"]);
        assert!(root.join(".claude/settings.json").exists());
        assert!(elsewhere.join("linked").exists());
        assert_eq!(left(&f.sandbox()), [".zshrc"]);
        // A profile that is not removed after all gets its copies back.
        assert_eq!(f.state_of(Target::Workspace), Ok(State::Pending));
        assert_eq!(f.state(), Ok(State::Current));
        assert_eq!(f.sync_of(Target::Workspace), Ok(true));
        assert!(f.workspace().join("AGENTS.md").exists());

        // A workspace with nothing but the copies is left empty.
        for name in [".zshrc", "mine"] {
            std::fs::remove_file(f.workspace().join(name)).unwrap();
        }
        assert!(f.prune().unwrap() > 0);
        assert_eq!(left(&f.workspace()), [""; 0]);
    }

    #[test]
    fn nothing_is_asked_of_the_sandbox_without_files_to_compare() {
        let f = Fixture::new("prune-none");
        let never = || -> Option<Command> { panic!("a session was asked for") };
        let root = f.host().join(Target::Workspace.source());
        // Files for the home are not files for the workspace.
        std::fs::write(f.source().join(".zshrc"), "z\n").unwrap();
        assert_eq!(prune_from(&f.host(), "work", &never), Ok(0));
        std::fs::remove_dir(&root).unwrap();
        assert_eq!(prune_from(&f.host(), "work", &never), Ok(0));
    }

    #[test]
    fn a_profile_that_cannot_be_asked_keeps_its_copies_and_its_stamp() {
        let f = Fixture::new("prune-no-session");
        let root = f.host().join(Target::Workspace.source());
        std::fs::write(root.join("AGENTS.md"), "rules\n").unwrap();
        assert_eq!(f.sync_of(Target::Workspace), Ok(true));
        assert_eq!(prune_from(&f.host(), "work", &|| None), Ok(0));
        assert!(f.workspace().join("AGENTS.md").exists());
        assert_eq!(f.state_of(Target::Workspace), Ok(State::Current));

        // A session that fails is said, and is not a reason to believe the
        // copies are still there.
        let failing = || Some(Command::new("/usr/bin/false"));
        let err = prune_from(&f.host(), "work", &failing).unwrap_err();
        assert!(err.message().contains("could not compare"), "{err:?}");
        assert_eq!(f.state_of(Target::Workspace), Ok(State::Pending));
    }

    #[test]
    fn the_root_directory_has_to_be_in_the_users_home() {
        let f = Fixture::new("root-outside");
        let outside = f.root.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("planted"), "x\n").unwrap();
        let root = f.host().join(Target::Workspace.source());
        std::fs::remove_dir(&root).unwrap();
        std::os::unix::fs::symlink(&outside, &root).unwrap();
        let err = f.sync_of(Target::Workspace).unwrap_err();
        assert!(
            err.message().contains("not in your home directory"),
            "{err:?}"
        );
        assert!(!f.workspace().join("planted").exists());
        // Nor is it what a workspace is compared with.
        std::fs::write(f.workspace().join("planted"), "x\n").unwrap();
        let err = f.prune().unwrap_err();
        assert!(
            err.message().contains("not in your home directory"),
            "{err:?}"
        );
        assert!(f.workspace().join("planted").exists());
    }

    #[test]
    fn only_top_level_names_are_given_to_tar() {
        let listing = ".zshrc\tf 644 4 1.0\nd\td 755 0 1.0\nd/f\tf 644 1 1.0\n";
        assert_eq!(top_level(listing), ["./.zshrc", "./d"]);
    }
}

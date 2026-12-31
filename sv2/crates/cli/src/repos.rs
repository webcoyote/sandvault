//! `sv2 repo`: the sandbox's copies of git repositories, listed, cloned and
//! removed (docs/git-isolation-proposal.md).
//!
//! A removal loses nothing the user was not told of. First the sandbox
//! makes a ref of everything that git does not have as one: the uncommitted
//! work of each worktree, and each stash. All its refs are fetched into the
//! user's clone, or into a new repository when there is none, and those with
//! something new get a name there. Only then is the sandbox's copy deleted.
//!
//! The sandbox gives a digest of its refs when it is asked what there is,
//! which must be that of the refs that arrived, and must still be that of
//! its refs when it deletes them. So a change in between stops the removal.
//! The digest is against accidents and not against the sandbox, which can
//! delete its own work at any time.

use std::ffi::{OsStr, OsString};
use std::io::{self, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use sv2_common::{Error, Obelus};

use crate::repo::{valid_name, Service};
use crate::said::{Block, Value};
use crate::sync::{self, bare_git, counted, line, printable, remote_name, why, Session};
use crate::warn;

/// The names of files that may be lost without a word.
const DISPOSABLE: &str = include_str!("disposable.txt");
/// The user's own list, which replaces it, in their home.
const DISPOSABLE_FILE: &str = ".config/sandvault2/disposable";
/// Where the user's clone of each repository is: PROFILE/NAME holds the path
/// of its git directory.
const CLONES: &str = ".local/state/sandvault2/repos";
/// Where the work of a repository with no clone is saved.
const SAVED: &str = ".local/state/sandvault2/saved";
/// The sandbox's refs, from when they arrive until they have a name.
const ARRIVED: &str = "refs/sv2-saving";
/// What the names of saved branches and tags start with.
const SAVED_AS: &str = "sandbox-saved";
/// The most names shown of a list.
const TOLD: usize = 10;

/// What a removal may lose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loss {
    Nothing,
    /// The files that git does not keep.
    Ignored,
    /// Everything: nothing is saved.
    Everything,
}

impl Loss {
    pub const DISCARD_IGNORED: &'static str = "--discard-ignored";
    pub const FORCE: &'static str = "--force";
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verb {
    List,
    Clone { name: String, dir: Option<PathBuf> },
    Remove { name: String, loss: Loss },
}

/// The repositories of one profile's sandbox.
pub struct Repos<'a> {
    pub profile: &'a str,
    /// The host user's home.
    pub home: &'a Path,
    pub git: String,
    /// Where git finds `git-remote-sv2`.
    pub helper_dir: Option<PathBuf>,
    pub session: &'a Session<'a>,
}

/// A repository whose work is on the host.
#[derive(Debug)]
pub struct Saved {
    name: String,
    /// The user's clone, by its git directory.
    clone: Option<PathBuf>,
    digest: String,
    /// The names of what was saved, and the repository it is in.
    refs: Vec<String>,
    place: PathBuf,
    /// The files that will be lost.
    left: Vec<Left>,
    /// Held until the copy is gone: a session that starts in the clone would
    /// send new work there.
    _lock: Option<std::fs::File>,
}

/// Something in a repository's directories that git does not keep.
#[derive(Debug, PartialEq, Eq)]
struct Left {
    kind: String,
    path: String,
}

/// Note where the user's clone of a repository is, for a removal, which may
/// be asked for from anywhere. Without it the work is saved elsewhere.
pub fn remember(home: &Path, profile: &str, name: &str, common: &Path) {
    let dir = home.join(CLONES).join(profile);
    let temp = dir.join(format!(".{}", std::process::id()));
    let done = std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(&temp, common.as_os_str().as_bytes()))
        .and_then(|()| std::fs::rename(&temp, dir.join(name)));
    if let Err(e) = done {
        warn(&Error::new(
            format!("cannot write in {}: {e}", dir.display()),
            Obelus("absentminded postcard"),
        ));
    }
}

/// The patterns of `text`, one on each line.
fn patterns(text: &str) -> String {
    text.lines()
        .map(|l| l.trim().trim_end_matches('/'))
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The sandbox's answer to `check`: the digest, and what git does not keep.
fn parse_check(text: &str) -> Option<(String, Vec<Left>)> {
    let mut lines = text.lines();
    let digest = lines.next()?.strip_prefix("digest ")?;
    if ![40, 64].contains(&digest.len()) || !digest.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let left = lines
        .map(|l| {
            let (kind, path) = l.split_once(' ')?;
            ["ignored", "repo", "loose"].contains(&kind).then(|| Left {
                kind: kind.to_string(),
                path: path.to_string(),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some((digest.to_string(), left))
}

/// The name a ref of the sandbox's is saved under, or None for one that is
/// not saved: `name` is without `refs/`, and `set` tells this removal from
/// those before it.
fn saved_name(name: &str, set: &str) -> Option<String> {
    let (kind, rest) = name.split_once('/').unwrap_or((name, ""));
    let named = |tail: &str, rest: &str| Some(format!("heads/{SAVED_AS}/{set}{tail}/{rest}"));
    match (kind, rest) {
        ("heads", _) => named("", rest),
        ("tags", _) => Some(format!("tags/{SAVED_AS}/{set}/{rest}")),
        // Copies of another repository's; and the latest stash, which is
        // sandvault/stash/0.
        ("remotes" | "stash", _) => None,
        ("sandvault", _) => match rest.split_once('/') {
            Some(("wip", branch)) => named("-wip", branch),
            Some(("stash", n)) => named("-stash", n),
            _ => None,
        },
        // Notes and the like. A tag, as those need not be commits.
        _ => Some(format!("tags/{SAVED_AS}/{set}-refs/{name}")),
    }
}

/// A file's path for the terminal, which the sandbox chose.
fn shown(path: &str) -> String {
    path.chars()
        .map(|c| {
            if c == ' ' {
                c
            } else {
                printable(&c.to_string()).chars().next().unwrap_or('?')
            }
        })
        .collect()
}

/// `names`, a line each, and how many more there are.
fn listed(names: impl ExactSizeIterator<Item = String>) -> Vec<String> {
    let more = names.len().saturating_sub(TOLD);
    let mut lines: Vec<String> = names.take(TOLD).collect();
    if more > 0 {
        lines.push(format!("and {more} more"));
    }
    lines
}

/// A clone as the user knows it: its directory, for one with a worktree.
fn clone_dir(common: &Path) -> &Path {
    match common.parent() {
        Some(top) if common.file_name() == Some(OsStr::new(".git")) => top,
        _ => common,
    }
}

impl Repos<'_> {
    fn ask(&self, service: Service, args: &[&str], failed: Error) -> Result<String, Error> {
        let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        sync::step(self.session, service, &args, failed)
    }

    fn command(&self, dir: &Path, args: &[&str]) -> Command {
        let mut c = bare_git(&self.git, self.helper_dir.as_deref(), dir);
        c.args(args);
        c
    }

    /// Run git in the repository `dir`, with `input`; what it prints. The
    /// error is what git said, for the caller's own.
    fn git(&self, dir: &Path, args: &[&str], input: &[u8]) -> io::Result<Vec<u8>> {
        let mut child = self
            .command(dir, args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| io::Error::other(format!("cannot run {}: {e}", self.git)))?;
        // It reads all of it before it prints. An error is in its status.
        let _ = child.stdin.take().map(|mut i| i.write_all(input));
        let out = child.wait_with_output()?;
        if out.status.success() {
            Ok(out.stdout)
        } else {
            Err(io::Error::other(why(&out)))
        }
    }

    fn address(&self, name: &str) -> String {
        format!("sv2::{}/{name}", self.profile)
    }

    /// Whether the repository with the git directory `common` is a clone of
    /// the sandbox's `name`, and not one a sandbox can write.
    fn is_clone(&self, common: &Path, name: &str) -> bool {
        let Ok(real) = common.canonicalize() else {
            return false;
        };
        let key = format!("remote.{}.url", remote_name(self.profile));
        !sync::is_shared(&real)
            && self
                .git(&real, &["config", "--get", &key], b"")
                .is_ok_and(|url| line(&url) == self.address(name).as_bytes())
    }

    /// The user's clone of `name`: the one they are in, or the last one a
    /// session started in.
    fn clone_of(&self, name: &str, cwd: Option<&Path>) -> Option<PathBuf> {
        let here = cwd
            .and_then(|d| sync::around(d).ok().flatten())
            .map(|p| p.common);
        let noted = || {
            std::fs::read(self.home.join(CLONES).join(self.profile).join(name))
                .ok()
                .map(|path| PathBuf::from(OsString::from_vec(path)))
        };
        here.filter(|c| self.is_clone(c, name))
            .or_else(|| noted().filter(|c| self.is_clone(c, name)))
    }

    /// The sandbox's repositories, and how many branches each has. A name
    /// may be one that sv2 cannot use.
    fn names(&self) -> Result<Vec<(String, usize)>, Error> {
        let failed = Error::new(
            format!(
                "the sandbox of profile '{}' did not list its repositories",
                self.profile
            ),
            Obelus("tonguetied usher"),
        );
        self.ask(Service::List, &["-"], failed)?
            .lines()
            .map(|l| {
                let (n, name) = l.split_once(' ')?;
                Some((name.to_string(), n.trim().parse().ok()?))
            })
            .collect::<Option<_>>()
            .ok_or_else(sync::garbled)
    }

    /// `sv2 repo list`.
    pub fn list(&self) -> Result<Block, Error> {
        let mut block = Block::new("Repositories in the sandbox of", self.profile);
        for (name, branches) in self.names()? {
            let s = if branches == 1 { "" } else { "es" };
            let value = Value::new()
                .count(branches.to_string())
                .plain(format!(" branch{s}, "));
            let value = if !valid_name(&name) {
                value.plain("a name sv2 cannot use")
            } else if let Some(clone) = self.clone_of(&name, None) {
                value
                    .plain("your clone: ")
                    .path(shown(&clone_dir(&clone).to_string_lossy()))
            } else {
                value.plain("no clone of yours")
            };
            block.push(&shown(&name), value);
        }
        if block.fields.is_empty() {
            block.push(
                "none yet",
                Value::new().plain("sv2 run in a git clone of yours makes one"),
            );
        }
        Ok(block)
    }

    /// `sv2 repo clone`. What git says of its progress is for the user.
    pub fn clone(&self, name: &str, dir: Option<&Path>, cwd: &Path) -> Result<Block, Error> {
        check_name(name)?;
        let dir = cwd.join(dir.unwrap_or(Path::new(name)));
        // The directory need not exist, nor those above it.
        let real = dir.ancestors().find_map(|d| d.canonicalize().ok());
        if sync::is_shared(&dir) || real.is_some_and(|d| sync::is_shared(&d)) {
            return Err(Error::new(
                format!("not cloned to {}: a sandbox can write there, and could make your git run programs. Name a directory outside the workspaces", dir.display()),
                Obelus("glass aquarium"),
            ));
        }
        let remote = remote_name(self.profile);
        let failed = |why: String| {
            Error::new(
                format!("'{name}' was not cloned: {why}"),
                Obelus("unrequited photocopier"),
            )
        };
        let status = self
            .command(
                cwd,
                &[
                    "clone",
                    "--origin",
                    &remote,
                    "--no-tags",
                    "--no-recurse-submodules",
                    "--",
                    &self.address(name),
                ],
            )
            .arg(&dir)
            .status()
            .map_err(|e| failed(e.to_string()))?;
        if !status.success() {
            return Err(failed(format!("git ended with {status}")));
        }
        sync::add_remote(
            &|args| self.command(&dir, args),
            &remote,
            &self.address(name),
        )?;
        self.git(
            &dir,
            &["fetch", "--quiet", "--no-recurse-submodules", &remote],
            b"",
        )
        .map_err(|why| {
            Error::new(
                format!("the clone was made, but not all of the sandbox's work was fetched: {why}. Try: git fetch {remote}"),
                Obelus("halfhearted boomerang"),
            )
        })?;
        remember(self.home, self.profile, name, &dir.join(".git"));
        Ok(Block::new("Clone repository", name)
            .field("to", Value::new().path(dir.to_string_lossy()))
            .field("git remote", Value::new().plain(remote)))
    }

    fn disposable(&self) -> Result<String, Error> {
        let file = self.home.join(DISPOSABLE_FILE);
        match std::fs::read_to_string(&file) {
            Ok(text) => Ok(patterns(&text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(patterns(DISPOSABLE)),
            Err(e) => Err(Error::new(
                format!("cannot read {}: {e}", file.display()),
                Obelus("smudged monocle"),
            )),
        }
    }

    /// Bring all the work of `name` to the host. An error means that it is
    /// not all there, and that nothing may be removed.
    pub fn save(&self, name: &str, loss: Loss, cwd: Option<&Path>) -> Result<Saved, Error> {
        check_name(name)?;
        let clone = self.clone_of(name, cwd);
        let lock = clone.as_deref().map(sync::lock).transpose()?;
        let failed = Error::new(
            format!("the work in '{name}' was not saved, so nothing was removed"),
            Obelus("cautious pallbearer"),
        );
        let answer = self.ask(Service::Check, &[name, &self.disposable()?], failed)?;
        let (digest, left) = parse_check(&answer).ok_or_else(sync::garbled)?;
        if loss == Loss::Nothing && !left.is_empty() {
            return Err(self.stopped(name, &left));
        }
        let (place, made) = match &clone {
            Some(c) => (c.clone(), false),
            None => (self.new_place(name, digest.len())?, true),
        };
        let refs = self.keep(&place, name, &digest);
        if made && refs.as_ref().map_or(true, Vec::is_empty) {
            // Made above, and nothing is in it.
            let _ = std::fs::remove_dir_all(&place);
        }
        Ok(Saved {
            name: name.to_string(),
            clone,
            digest,
            refs: refs?,
            place,
            left,
            _lock: lock,
        })
    }

    /// Why a removal stopped, and what to do.
    fn stopped(&self, name: &str, left: &[Left]) -> Error {
        let files = listed(left.iter().map(|l| {
            let what = match l.kind.as_str() {
                "repo" => " (a git repository, with work of its own)",
                "loose" => " (outside the worktrees)",
                _ => "",
            };
            format!("  {}{what}", shown(&l.path))
        }));
        Error::new(
            format!(
                "nothing was removed: '{name}' has files that git does not keep, so they cannot be saved\n{}\nCopy what you need: sv2 -p={} shell cat FILE > COPY\nThen add {} to lose them. ~/{DISPOSABLE_FILE} can list names that never matter.",
                files.join("\n"),
                self.profile,
                Loss::DISCARD_IGNORED
            ),
            Obelus("sentimental broom"),
        )
    }

    /// A new repository to save in. Bare, so nothing of it is a file that
    /// could be run.
    fn new_place(&self, name: &str, digest: usize) -> Result<PathBuf, Error> {
        let dir = self.home.join(SAVED).join(self.profile);
        let failed = |why: io::Error| {
            Error::new(
                format!(
                    "cannot make a repository in {} to save '{name}' in: {why}",
                    dir.display()
                ),
                Obelus("homesick suitcase"),
            )
        };
        std::fs::create_dir_all(&dir).map_err(failed)?;
        let mut n = 1;
        let place = loop {
            let file = match n {
                1 => format!("{name}.git"),
                _ => format!("{name}-{n}.git"),
            };
            match std::fs::create_dir(dir.join(&file)) {
                Ok(()) => break dir.join(file),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
                Err(e) => return Err(failed(e)),
            }
        };
        let format = if digest == 64 { "sha256" } else { "sha1" };
        let format = format!("--object-format={format}");
        self.git(&place, &["init", "--quiet", "--bare", &format], b"")
            .map_err(failed)?;
        Ok(place)
    }

    /// Fetch every ref of `name` into the repository `dir`, and name those
    /// with something that is in none of its branches; the names.
    fn keep(&self, dir: &Path, name: &str, digest: &str) -> Result<Vec<String>, Error> {
        let result = self.arrive(dir, name, digest);
        // Also after a failure. What has a name by now stays.
        if let Err(why) = self.drop_refs(dir, &[ARRIVED]) {
            warn(&Error::new(
                format!(
                    "cannot delete {ARRIVED} in {}: {why}",
                    clone_dir(dir).display()
                ),
                Obelus("lingering houseguest"),
            ));
        }
        result
    }

    fn arrive(&self, dir: &Path, name: &str, digest: &str) -> Result<Vec<String>, Error> {
        let failed = |why: io::Error| {
            Error::new(
                format!("the work in '{name}' was not saved, so nothing was removed: {why}"),
                Obelus("overcautious lifeguard"),
            )
        };
        // Those of a removal that was cut off.
        self.drop_refs(dir, &[ARRIVED]).map_err(failed)?;
        self.git(
            dir,
            &[
                "fetch",
                "--quiet",
                "--no-tags",
                "--no-recurse-submodules",
                "--no-write-fetch-head",
                &self.address(name),
                &format!("+refs/*:{ARRIVED}/*"),
                // The user's own work.
                "^refs/remotes/host/*",
                "^refs/remotes/host-wip/*",
            ],
            b"",
        )
        .map_err(failed)?;
        // As guest/repo.sh prints them for its digest.
        let refs = self
            .git(
                dir,
                &[
                    "for-each-ref",
                    "--format=%(objectname) %(refname:lstrip=2)",
                    ARRIVED,
                ],
                b"",
            )
            .map_err(failed)?;
        let ours = self
            .git(dir, &["hash-object", "--stdin"], &refs)
            .map_err(failed)?;
        if line(&ours) != digest.as_bytes() {
            return Err(Error::new(
                format!("the work in '{name}' changed while it was being saved, or not all of it arrived; nothing was removed. Try again"),
                Obelus("fidgety portrait"),
            ));
        }
        let refs = String::from_utf8(refs).map_err(|e| failed(io::Error::other(e)))?;
        let refs: Vec<(&str, &str)> = refs.lines().filter_map(|l| l.split_once(' ')).collect();
        let set = self.free_set(dir).map_err(failed)?;
        let tags = self
            .git(
                dir,
                &[
                    "for-each-ref",
                    "--format=%(objectname) %(refname:lstrip=2)",
                    "refs/tags",
                ],
                b"",
            )
            .map_err(failed)?;
        let tags = String::from_utf8_lossy(&tags);
        // The user's tag, or one saved by a removal that then failed.
        let has_tag = |id: &str, tag: &str| {
            tags.lines()
                .filter_map(|l| l.split_once(' '))
                .any(|(i, t)| {
                    i == id
                        && (t == tag
                            || t.strip_prefix(SAVED_AS)
                                .and_then(|t| t.strip_prefix('/')?.split_once('/'))
                                .is_some_and(|(_, t)| t == tag))
                })
        };
        let mut input = String::new();
        let mut names = Vec::new();
        let mut heads: Vec<&str> = Vec::new();
        // In git's order "heads" is before "sandvault": what a branch has is
        // not saved again as its uncommitted work.
        for (id, from) in refs {
            let Some(to) = saved_name(from, &set) else {
                continue;
            };
            let there = match from.strip_prefix("tags/") {
                Some(tag) => has_tag(id, tag),
                None => {
                    let mut args = vec!["rev-list", "-n", "1", id, "--not", "--branches", "--tags"];
                    if !from.starts_with("heads/") {
                        args.extend(&heads);
                    }
                    args.push("--");
                    // It fails for what is no commit.
                    self.git(dir, &args, b"").is_ok_and(|out| out.is_empty())
                }
            };
            if there {
                continue;
            }
            if from.starts_with("heads/") {
                heads.push(id);
            }
            input += &format!("create refs/{to} {id}\n");
            names.push(to);
        }
        // All of them or none.
        self.git(dir, &["update-ref", "--stdin"], input.as_bytes())
            .map_err(failed)?;
        // A clone of a new repository checks out what its HEAD names.
        if self
            .git(dir, &["rev-parse", "-q", "--verify", "HEAD"], b"")
            .is_err()
        {
            if let Some(first) = names.iter().find(|n| n.starts_with("heads/")) {
                let _ = self.git(
                    dir,
                    &["symbolic-ref", "HEAD", &format!("refs/{first}")],
                    b"",
                );
            }
        }
        Ok(names)
    }

    /// The first of PROFILE, PROFILE-2 and so on that nothing was saved
    /// under. A profile's name has no dash.
    fn free_set(&self, dir: &Path) -> io::Result<String> {
        let mut n = 1;
        loop {
            let set = match n {
                1 => self.profile.to_string(),
                _ => format!("{}-{n}", self.profile),
            };
            let mut args = vec!["for-each-ref".to_string(), "--count=1".to_string()];
            for tail in ["", "-wip", "-stash", "-refs"] {
                for kind in ["heads", "tags"] {
                    args.push(format!("refs/{kind}/{SAVED_AS}/{set}{tail}"));
                }
            }
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            if self.git(dir, &args, b"")?.is_empty() {
                return Ok(set);
            }
            n += 1;
        }
    }

    fn drop_refs(&self, dir: &Path, under: &[&str]) -> io::Result<()> {
        let mut args = vec!["for-each-ref", "--format=delete %(refname)"];
        args.extend(under);
        let refs = self.git(dir, &args, b"")?;
        // Not through a ref that names another (sandbox/HEAD).
        self.git(dir, &["update-ref", "--no-deref", "--stdin"], &refs)
            .map(|_| ())
    }

    /// Save every repository, for the removal of the profile.
    pub fn save_all(&self, loss: Loss, cwd: Option<&Path>) -> Result<Vec<Saved>, Error> {
        let names = self.names()?;
        if let Some((name, _)) = names.iter().find(|(n, _)| !valid_name(n)) {
            return Err(Error::new(
                format!("sv2 cannot save the repository '{}' in ~/repos of the sandbox, because of its name: rename it in a session, with letters, digits, '.', '_' and '-' only", shown(name)),
                Obelus("illegible nametag"),
            ));
        }
        names
            .iter()
            .map(|(name, _)| self.save(name, loss, cwd))
            .collect()
    }

    /// `sv2 repo remove`.
    pub fn remove(
        &self,
        name: &str,
        loss: Loss,
        cwd: Option<&Path>,
        say: &dyn Fn(&Block),
    ) -> Result<(), Error> {
        check_name(name)?;
        let (clone, digest, _saved) = if loss == Loss::Everything {
            (self.clone_of(name, cwd), String::new(), None)
        } else {
            let saved = self.save(name, loss, cwd)?;
            say(&saved.block());
            (saved.clone.clone(), saved.digest.clone(), Some(saved))
        };
        let failed = Error::new(
            format!("'{name}' was not removed from the sandbox"),
            Obelus("tenacious barnacle"),
        );
        self.ask(Service::Delete, &[name, &digest], failed)?;
        let mut block = Block::new("Remove repository", name);
        block.push("sandbox", Value::new().plain("its copy is deleted"));
        if let Some(remote) = self.detach(name, clone.as_deref()) {
            block.push(
                "git remote",
                Value::new().plain(format!("{remote} removed")),
            );
        }
        say(&block);
        Ok(())
    }

    /// Once the sandbox's copy is gone: take the git remote out of the
    /// user's clone, and what was fetched from it. The remote's name.
    pub fn detach(&self, name: &str, clone: Option<&Path>) -> Option<String> {
        let _ = std::fs::remove_file(self.home.join(CLONES).join(self.profile).join(name));
        let clone = clone?;
        let remote = remote_name(self.profile);
        let refs = [
            format!("refs/remotes/{remote}"),
            format!("refs/remotes/{remote}-wip"),
        ];
        let done = self
            .git(clone, &["remote", "remove", &remote], b"")
            .and_then(|_| self.drop_refs(clone, &[&refs[0], &refs[1]]));
        match done {
            Ok(()) => Some(remote),
            Err(why) => {
                warn(&Error::new(
                    format!(
                        "the git remote '{remote}' is left in {}: {why}",
                        clone_dir(clone).display()
                    ),
                    Obelus("clingy burr"),
                ));
                None
            }
        }
    }

    /// `detach`, for each repository of a profile that is gone: those that
    /// were saved, and those noted, when nothing was.
    pub fn detach_all(&self, saved: &[Saved]) {
        for s in saved {
            self.detach(&s.name, s.clone.as_deref());
        }
        let noted = std::fs::read_dir(self.home.join(CLONES).join(self.profile));
        for entry in noted.into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if valid_name(&name) {
                self.detach(&name, self.clone_of(&name, None).as_deref());
            }
        }
        // Empty by now, or it holds what sv2 did not write.
        let _ = std::fs::remove_dir(self.home.join(CLONES).join(self.profile));
    }
}

impl Saved {
    /// What was saved, and where.
    pub fn block(&self) -> Block {
        let mut block = Block::new("Save repository", self.name.as_str());
        if self.refs.is_empty() {
            block.push("saved", Value::new().plain("nothing: you have all of it"));
        } else {
            block.push(
                "in",
                Value::new().path(clone_dir(&self.place).to_string_lossy()),
            );
            let names = self.refs.iter().map(|r| match r.strip_prefix("tags/") {
                Some(tag) => format!("tag {}", printable(tag)),
                None => format!("branch {}", printable(r.trim_start_matches("heads/"))),
            });
            for name in listed(names) {
                block.more("saved", Value::new().plain(name));
            }
        }
        if !self.left.is_empty() {
            block.push(
                "to be lost",
                counted(self.left.len(), "file").plain(" or directories git does not keep"),
            );
        }
        block
    }
}

/// Refuse a name before it goes anywhere.
fn check_name(name: &str) -> Result<(), Error> {
    if valid_name(name) {
        return Ok(());
    }
    Err(Error::new(
        format!("'{name}' is not a name of a repository; see: sv2 repo list"),
        Obelus("misprinted ticket"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::tests::World;

    const COPY: &str = "home/repos/my-app/main";
    const BARE: &str = "home/repos/my-app/.git";

    /// Do `what` with the repositories of the sandbox in `w`. The host
    /// user's home is `w`'s top, with the sandbox's in it.
    fn with<T>(w: &World, what: impl FnOnce(&Repos) -> T) -> T {
        what(&Repos {
            profile: "default",
            home: &w.root,
            git: "/usr/bin/git".into(),
            helper_dir: Some(w.root.join("bin")),
            session: &|s, a| w.session(s, a),
        })
    }

    /// A world with a session behind it, whose clone is noted.
    fn world(tag: &str) -> World {
        let w = World::new(&format!("repos-{tag}"));
        w.before("my app").unwrap().remember(&w.root, "default");
        w.git(BARE, &["config", "user.name", "a"]);
        w.git(BARE, &["config", "user.email", "a@a"]);
        w
    }

    fn remove(w: &World, loss: Loss) -> Result<(), String> {
        with(w, |r| r.remove("my-app", loss, None, &|_| ())).map_err(|e| e.shown())
    }

    fn saved(w: &World, dir: &str) -> Vec<String> {
        w.git(
            dir,
            &[
                "for-each-ref",
                "--format=%(refname)",
                "refs/heads/sandbox-saved",
                "refs/tags",
            ],
        )
        .lines()
        .map(str::to_string)
        .collect()
    }

    #[test]
    fn a_removal_saves_all_that_the_user_does_not_have() {
        let w = world("saves");
        // A branch the user has all of, one with a commit and more, a tag,
        // and two stashes.
        w.git(BARE, &["branch", "merged"]);
        w.write(&format!("{COPY}/g"), "stash one\n");
        w.git(COPY, &["stash", "-q"]);
        w.write(&format!("{COPY}/g"), "stash two\n");
        w.git(COPY, &["stash", "-q"]);
        w.write(&format!("{COPY}/g"), "agent\n");
        w.commit(COPY, "agent");
        w.git(COPY, &["tag", "v1"]);
        w.write(&format!("{COPY}/new"), "not committed\n");
        let head = w.git(COPY, &["rev-parse", "HEAD"]);
        remove(&w, Loss::Nothing).unwrap();
        assert!(!w.root.join("home/repos/my-app").exists());
        assert_eq!(
            saved(&w, "my app"),
            [
                "refs/heads/sandbox-saved/default-stash/0",
                "refs/heads/sandbox-saved/default-stash/1",
                "refs/heads/sandbox-saved/default-wip/main",
                "refs/heads/sandbox-saved/default/main",
                "refs/tags/sandbox-saved/default/v1",
            ]
        );
        let show = |what: &str| w.git("my app", &["show", what]);
        assert_eq!(
            w.git("my app", &["rev-parse", "sandbox-saved/default/main"]),
            head
        );
        assert_eq!(show("sandbox-saved/default-wip/main:new"), "not committed");
        assert_eq!(show("sandbox-saved/default-stash/0:g"), "stash two");
        assert_eq!(show("sandbox-saved/default-stash/1:g"), "stash one");
        // The rest is as before the first session.
        assert_eq!(w.git("my app", &["remote"]), "");
        assert_eq!(
            w.git("my app", &["for-each-ref", "refs/remotes", ARRIVED]),
            ""
        );
        assert!(!w.root.join(CLONES).join("default/my-app").exists());
    }

    #[test]
    fn what_was_saved_before_keeps_its_name() {
        let w = world("twice");
        for text in ["one\n", "two\n"] {
            w.write(&format!("{COPY}/new"), text);
            w.commit(COPY, "agent");
            w.write("my app/src/f", text);
            remove(&w, Loss::Nothing).unwrap();
            w.before("my app").unwrap().remember(&w.root, "default");
        }
        assert_eq!(
            saved(&w, "my app"),
            [
                "refs/heads/sandbox-saved/default-2/main",
                "refs/heads/sandbox-saved/default/main"
            ]
        );
        // Nothing new: nothing saved.
        remove(&w, Loss::Nothing).unwrap();
        assert_eq!(saved(&w, "my app").len(), 2);
    }

    #[test]
    fn files_git_does_not_keep_stop_a_removal() {
        let w = world("ignored");
        w.write("my app/.gitignore", "ignored\nnode_modules\nsecret dir\n");
        w.commit("my app", "ignore");
        w.before("my app").unwrap();
        // Those that never matter do not.
        std::fs::create_dir(w.root.join(COPY).join("node_modules")).unwrap();
        w.write(&format!("{COPY}/node_modules/x"), "x");
        with(&w, |r| r.save("my-app", Loss::Nothing, None).map(|_| ())).unwrap();
        // One of each kind.
        w.write(&format!("{COPY}/ignored"), "x");
        w.write("home/repos/my-app/note", "x");
        w.git(COPY, &["init", "-q", "src/inner"]);
        w.write(&format!("{COPY}/src/inner/f"), "x");
        w.commit(&format!("{COPY}/src/inner"), "inner");
        let e = remove(&w, Loss::Nothing).unwrap_err();
        for path in ["main/ignored\n", "my-app/note (out", "src/inner (a git"] {
            assert!(e.contains(path), "{path}: {e}");
        }
        assert!(!e.contains("node_modules"), "{e}");
        assert!(w.root.join(COPY).join("ignored").exists());
        assert_eq!(saved(&w, "my app"), [""; 0]);
        // The user's list replaces the default.
        std::fs::create_dir_all(w.root.join(".config/sandvault2")).unwrap();
        w.write(DISPOSABLE_FILE, "# mine\nignored\nno*\ninner/\n");
        remove(&w, Loss::Nothing).unwrap();
        assert!(!w.root.join("home/repos/my-app").exists());
    }

    #[test]
    fn nothing_is_removed_when_saving_fails() {
        let w = world("fails");
        w.write(&format!("{COPY}/new"), "x");
        // A worktree that git cannot read, a ref that does not arrive, and
        // a clone that cannot be written.
        let index = w.git(COPY, &["rev-parse", "--absolute-git-dir"]) + "/index";
        let was = std::fs::read(&index).unwrap();
        std::fs::write(&index, "broken").unwrap();
        assert!(remove(&w, Loss::Nothing).is_err());
        std::fs::write(&index, was).unwrap();
        w.git(BARE, &["config", "transfer.hideRefs", "refs/sandvault"]);
        let e = remove(&w, Loss::Nothing).unwrap_err();
        assert!(e.contains("not all of it arrived"), "{e}");
        w.git(BARE, &["config", "--unset", "transfer.hideRefs"]);
        w.git("my app", &["branch", "sandbox-saved"]);
        assert!(remove(&w, Loss::Nothing).is_err());
        assert_eq!(w.git("my app", &["for-each-ref", ARRIVED]), "");
        w.git("my app", &["branch", "-D", "sandbox-saved"]);
        assert!(w.root.join(COPY).join("new").exists());
        assert_eq!(w.git("my app", &["remote"]), "sandbox");
        // Work that is done after the saving, and before the deletion.
        with(&w, |r| {
            let s = r.save("my-app", Loss::Nothing, None).unwrap();
            w.write(&format!("{COPY}/later"), "x");
            let failed = Error::new("changed", Obelus("test only"));
            assert!(r
                .ask(Service::Delete, &["my-app", &s.digest], failed)
                .is_err());
        });
        assert!(w.root.join(COPY).join("later").exists());
        // What was saved then is not saved twice.
        remove(&w, Loss::Nothing).unwrap();
        assert_eq!(
            saved(&w, "my app"),
            [
                "refs/heads/sandbox-saved/default-2-wip/main",
                "refs/heads/sandbox-saved/default-wip/main"
            ]
        );
    }

    #[test]
    fn work_with_no_clone_is_saved_in_a_new_repository() {
        let w = world("no-clone");
        w.write(&format!("{COPY}/new"), "x");
        std::fs::rename(w.root.join("my app"), w.root.join("gone")).unwrap();
        // One the agent made, not bare, with nothing in it but a commit.
        w.git("", &["init", "-q", "-b", "trunk", "home/repos/own"]);
        w.write("home/repos/own/f", "own\n");
        w.commit("home/repos/own", "own");
        with(&w, |r| {
            let all = r.save_all(Loss::Nothing, None).unwrap();
            assert_eq!(all.len(), 2);
            r.detach_all(&all);
        });
        let dir = ".local/state/sandvault2/saved/default";
        assert_eq!(w.git(&format!("{dir}/own.git"), &["show", "HEAD:f"]), "own");
        assert_eq!(
            w.git(
                &format!("{dir}/my-app.git"),
                &["show", "sandbox-saved/default-wip/main:new"]
            ),
            "x"
        );
        // --force saves nothing.
        remove(&w, Loss::Everything).unwrap();
        assert!(!w.root.join("home/repos/my-app").exists());
        assert!(!w.root.join(dir).join("my-app-2.git").exists());
    }

    #[test]
    fn a_profile_removed_by_force_leaves_no_remote() {
        let w = world("force");
        with(&w, |r| r.detach_all(&[]));
        assert_eq!(w.git("my app", &["remote"]), "");
        assert!(!w.root.join(CLONES).join("default").exists());
    }

    #[test]
    fn repositories_are_listed_and_cloned() {
        let w = world("clone");
        w.git("", &["init", "-q", "-b", "trunk", "home/repos/own"]);
        w.write("home/repos/own/f", "own\n");
        w.commit("home/repos/own", "own");
        w.write("home/repos/own/f", "more\n");
        std::fs::create_dir_all(w.root.join("home/repos/an odd\u{1b}name/.git")).unwrap();
        let list = || {
            let b = with(&w, |r| r.list()).unwrap();
            crate::said::lines(&[b], false).join("\n")
        };
        let text = list();
        assert!(text.contains("1 branch, no clone of yours"), "{text}");
        assert!(text.contains("/my app"), "{text}");
        assert!(
            text.contains("an odd?name: 0 branches, a name sv2"),
            "{text}"
        );
        with(&w, |r| {
            r.clone("own", Some(Path::new("mine")), &w.root).unwrap();
            // It has no sound name, so a profile with it is not removed.
            assert!(r.save_all(Loss::Nothing, None).is_err());
            for dir in ["/Users/Shared/sv-x/own", "/Users/sandvault/x/own"] {
                assert!(r.clone("own", Some(Path::new(dir)), &w.root).is_err());
            }
            assert!(r.clone("../own", None, &w.root).is_err());
        });
        assert!(list().contains("/mine"));
        assert_eq!(w.git("mine", &["show", "sandbox-wip/trunk:f"]), "more");
        assert_eq!(w.git("mine", &["remote"]), "sandbox");
        // A session in it works in that repository, and a branch the agent
        // does not have checked out gets a worktree beside it.
        assert_eq!(w.before("mine").unwrap().dir, w.at("repos/own"));
        w.git("mine", &["switch", "-qc", "topic"]);
        assert_eq!(
            w.before("mine").unwrap().dir,
            w.at("repos/own.worktrees/topic")
        );
    }

    #[test]
    fn the_answer_to_check_is_checked() {
        let id = "a".repeat(40);
        let (digest, left) = parse_check(&format!("digest {id}\nignored /x y\n")).unwrap();
        assert_eq!((digest, left[0].path.as_str()), (id.clone(), "/x y"));
        for bad in [
            "",
            "digest x\n",
            "ignored /x\n",
            &format!("digest {id}\nwhat /x\n"),
        ] {
            assert!(parse_check(bad).is_none(), "{bad:?}");
        }
        assert!(patterns(DISPOSABLE).lines().any(|l| l == "node_modules"));
        assert!(!patterns(DISPOSABLE).contains('#'));
    }
}

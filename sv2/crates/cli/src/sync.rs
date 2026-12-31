//! The sync around a session that starts in a clone of the host user's.
//!
//! The user runs `sv2` in a clone of their own; the session works in the
//! sandbox's copy, in the sandbox home (docs/git-isolation-proposal.md).
//! Commits cross by `git-remote-sv2` (repo.rs), so the user's git never
//! reads the sandbox's repository.
//!
//! - **Before** ([`before`]): the branch the user is on goes to the sandbox
//!   as `host/BRANCH`, what is not committed as `host-wip/BRANCH`; the
//!   sandbox moves its own BRANCH forward when that loses nothing, and the
//!   session starts in that branch's worktree. The first time, the
//!   repository there and the git remote here are made.
//! - **After** ([`Synced::after`]): the sandbox's work is fetched, as
//!   `sandbox/BRANCH` and `sandbox-wip/BRANCH`. It is not merged: that is
//!   the user's review. A file of the sandbox's in the user's worktree
//!   could be run by their editor, build or hooks.
//!
//! What the sandbox answers is checked before it is used, and used only to
//! say where in the sandbox the session starts.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Output, Stdio};

use sv2_common::{Error, Obelus, DEFAULT_PROFILE, WORKSPACE_ROOT};

use crate::repo::{valid_name, Address, Service, NAME_LIMIT};
use crate::said::{say, Block, Value};
use crate::warn;

/// Starts a session that runs `guest/repo.sh` for one step.
pub type Session<'a> = dyn Fn(Service, &[OsString]) -> Command + 'a;

/// git's variables that name a repository, a file of one, or configuration:
/// `git rev-parse --local-env-vars`. A hook that runs sv2 has them set, and
/// they would win over the directory.
const LOCAL_ENV: [&str; 17] = [
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_CONFIG",
    "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_COUNT",
    "GIT_OBJECT_DIRECTORY",
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_IMPLICIT_WORK_TREE",
    "GIT_GRAFT_FILE",
    "GIT_INDEX_FILE",
    "GIT_NO_REPLACE_OBJECTS",
    "GIT_REPLACE_REF_BASE",
    "GIT_PREFIX",
    "GIT_SHALLOW_FILE",
    "GIT_COMMON_DIR",
    "GIT_INTERNAL_SUPER_PREFIX",
    "GIT_NAMESPACE",
];

/// The most branches told of after a session.
const TOLD: usize = 10;

/// The host user's clone.
#[derive(Debug)]
pub struct Project {
    git: String,
    /// Where git finds `git-remote-sv2`, before PATH.
    helper_dir: Option<PathBuf>,
    /// The top of the worktree.
    top: PathBuf,
    /// The current directory below it, or nothing.
    prefix: OsString,
    /// The git directory its worktrees share.
    pub common: PathBuf,
    branch: String,
}

/// Bytes git printed, without the newline at the end.
pub fn line(out: &[u8]) -> &[u8] {
    out.strip_suffix(b"\n").unwrap_or(out)
}

/// What git said went wrong, on one line.
pub fn why(out: &Output) -> String {
    let text = String::from_utf8_lossy(&out.stderr);
    let text = text.trim().replace('\n', "; ");
    if text.is_empty() {
        format!("git ended with {}", out.status)
    } else {
        text
    }
}

pub fn bare_git(git: &str, helper_dir: Option<&Path>, dir: &Path) -> Command {
    let mut c = Command::new(git);
    for name in LOCAL_ENV {
        c.env_remove(name);
    }
    if let Some(helper) = helper_dir {
        let mut path = helper.as_os_str().to_owned();
        path.push(":");
        path.push(std::env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin".into()));
        c.env("PATH", path);
    }
    c.current_dir(dir).stdin(Stdio::null());
    c
}

/// The user's git, and the directory `git-remote-sv2` is in.
pub fn host_git() -> Result<(String, Option<PathBuf>), Error> {
    let Some(git) = crate::identity::host_git(crate::agent::brew_prefix()) else {
        return Err(Error::new(
            "git is not installed, and this needs it: xcode-select --install",
            Obelus("missing trowel"),
        ));
    };
    // Beside this program, as the build and the package leave it.
    let helper_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.canonicalize().ok())
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .filter(|dir| dir.join(crate::repo::HELPER_NAME).exists());
    Ok((git, helper_dir))
}

/// Whether a sandbox can write `dir`: a workspace of `sv2` or of `sv`.
pub fn is_shared(dir: &Path) -> bool {
    dir.starts_with(WORKSPACE_ROOT)
        || dir.strip_prefix("/Users/Shared").is_ok_and(|rest| {
            rest.iter()
                .next()
                .is_some_and(|d| d.as_bytes().starts_with(b"sv-"))
        })
}

/// The user's clone that `cwd` is in. None when there is none, and for a
/// repository a sandbox can write, in which git must not be run: those of
/// the workspaces of `sv2` and `sv`.
pub fn around(cwd: &Path) -> Result<Option<Project>, Error> {
    // Looked for by name first: outside a repository git is not needed.
    if is_shared(cwd) || !cwd.ancestors().any(|d| d.join(".git").exists()) {
        return Ok(None);
    }
    let (git, helper_dir) = host_git()?;
    Project::find(git, helper_dir, cwd).map(Some)
}

impl Project {
    fn find(git: String, helper_dir: Option<PathBuf>, cwd: &Path) -> Result<Project, Error> {
        let ask = |args: &[&str]| -> Result<Output, Error> {
            bare_git(&git, None, cwd)
                .args(args)
                .output()
                .map_err(|e| Error::new(format!("cannot run {git}: {e}"), Obelus("rusty spigot")))
        };
        let part = |arg: &str| -> Result<OsString, Error> {
            let out = ask(&["rev-parse", "--path-format=absolute", arg])?;
            if !out.status.success() {
                return Err(Error::new(
                    format!(
                        "cannot use the git repository of this directory: {}",
                        why(&out)
                    ),
                    Obelus("cracked compass"),
                ));
            }
            Ok(OsStr::from_bytes(line(&out.stdout)).to_owned())
        };
        let top = PathBuf::from(part("--show-toplevel")?);
        // git ends it with a slash.
        let prefix = part("--show-prefix")?;
        let prefix = prefix.as_bytes().strip_suffix(b"/").unwrap_or_default();
        let prefix = OsStr::from_bytes(prefix).to_owned();
        let common = PathBuf::from(part("--git-common-dir")?);
        let head = ask(&["rev-parse", "-q", "--verify", "HEAD^{commit}"])?;
        if !head.status.success() {
            return Err(Error::new(
                "this git repository has no commit yet, so there is nothing to give the sandbox: commit something, then run sv2 again",
                Obelus("blank canvas"),
            ));
        }
        let on = ask(&["symbolic-ref", "-q", "--short", "HEAD"])?;
        // With no branch checked out, the sandbox gets one for the commit.
        let branch = if on.status.success() {
            String::from_utf8_lossy(line(&on.stdout)).into_owned()
        } else {
            let head = String::from_utf8_lossy(line(&head.stdout)).into_owned();
            format!("detached-{}", head.get(..10).unwrap_or(&head))
        };
        Ok(Project {
            git,
            helper_dir,
            top,
            prefix,
            common,
            branch,
        })
    }

    fn git(&self, args: &[&str]) -> Command {
        let mut c = bare_git(&self.git, self.helper_dir.as_deref(), &self.top);
        c.args(args);
        c
    }

    /// What git prints, or None when it fails.
    fn ask(&self, args: &[&str]) -> Option<String> {
        let out = self.git(args).output().ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(line(&out.stdout)).into_owned())
    }

    /// Run git for what it does. What it says goes in the error.
    fn run(&self, what: &str, args: &[&str], obelus: Obelus) -> Result<(), Error> {
        let out = self.git(args).output().map_err(|e| {
            Error::new(
                format!("{what}: cannot run {}: {e}", self.git),
                Obelus("wheezy bellows"),
            )
        })?;
        if out.status.success() {
            return Ok(());
        }
        Err(Error::new(format!("{what}: {}", why(&out)), obelus))
    }

    /// The name to ask for in the sandbox: the directory's, in the
    /// characters a repository's name has there.
    fn wanted_name(&self) -> String {
        let dir = self.top.file_name().unwrap_or_default().to_string_lossy();
        let name: String = dir
            .chars()
            .map(|c| match c {
                c if c.is_ascii_alphanumeric() || "._-".contains(c) => c,
                _ => '-',
            })
            .collect();
        let name = name.trim_start_matches(['.', '-']);
        // Room for the "-2" of a name that is taken.
        let name = &name[..name.len().min(NAME_LIMIT - 4)];
        if name.is_empty() { "project" } else { name }.to_string()
    }

    /// A commit of the worktree as it is, without the files git ignores,
    /// and how many files it changes; None when all is committed. The
    /// user's index is not touched: a copy is used.
    fn uncommitted(&self) -> Result<Option<(String, usize)>, Error> {
        let failed = |why: String| {
            Error::new(
                format!("your uncommitted changes were not sent to the sandbox: {why}"),
                Obelus("butterfingered courier"),
            )
        };
        let index = self
            .common
            .join(format!("sv2-index-{}", std::process::id()));
        let result = (|| {
            let own = self
                .ask(&["rev-parse", "--path-format=absolute", "--git-path", "index"])
                .ok_or_else(|| failed("git does not say where its index is".into()))?;
            if Path::new(&own).exists() {
                std::fs::copy(&own, &index).map_err(|e| failed(format!("{own}: {e}")))?;
            }
            let step = |args: &[&str]| -> Result<String, Error> {
                let out = self
                    .git(&["-c", "advice.addEmbeddedRepo=false"])
                    .args(args)
                    .env("GIT_INDEX_FILE", &index)
                    // The user may have no identity set, and it is not
                    // their commit.
                    .envs([
                        ("GIT_AUTHOR_NAME", "sandvault"),
                        ("GIT_AUTHOR_EMAIL", "sandvault@localhost"),
                        ("GIT_COMMITTER_NAME", "sandvault"),
                        ("GIT_COMMITTER_EMAIL", "sandvault@localhost"),
                    ])
                    .output()
                    .map_err(|e| failed(e.to_string()))?;
                if !out.status.success() {
                    return Err(failed(why(&out)));
                }
                Ok(String::from_utf8_lossy(line(&out.stdout)).into_owned())
            };
            step(&["add", "-A"])?;
            let tree = step(&["write-tree"])?;
            if tree == step(&["rev-parse", "HEAD^{tree}"])? {
                return Ok(None);
            }
            let commit = step(&["commit-tree", &tree, "-p", "HEAD", "-m", "Uncommitted work"])?;
            Ok(Some((commit.clone(), self.changed("HEAD", &commit))))
        })();
        let _ = std::fs::remove_file(&index);
        result
    }

    /// How many files differ between two commits.
    fn changed(&self, from: &str, to: &str) -> usize {
        self.ask(&["diff-tree", "-r", "-z", "--name-only", from, to])
            .map_or(0, |names| {
                names.split('\0').filter(|n| !n.is_empty()).count()
            })
    }

    /// The remote of `profile` and the repository it names, when it is set
    /// up. An error when a remote of the user's has the name.
    pub fn remote(&self, remote: &str, profile: &str) -> Result<Option<String>, Error> {
        let Some(url) = self.ask(&["config", "--get", &format!("remote.{remote}.url")]) else {
            return Ok(None);
        };
        match Address::parse(&url) {
            Ok(a) if url.starts_with("sv2::") && a.profile == profile => Ok(Some(a.name)),
            _ => Err(Error::new(
                format!("this repository has a git remote '{remote}' that is not the sandbox of profile '{profile}'; sv2 needs the name. Rename yours: git remote rename {remote} NEW-NAME"),
                Obelus("mistaken identity"),
            )),
        }
    }

    fn add_remote(&self, remote: &str, address: &str) -> Result<(), Error> {
        add_remote(&|args| self.git(args), remote, address)
    }

    /// Fetch, saying nothing but what goes wrong. Never into submodules.
    fn fetch(&self, remote: &str) -> Result<(), Error> {
        let out = self
            .git(&[
                "fetch",
                "--quiet",
                "--no-recurse-submodules",
                "--no-write-fetch-head",
                remote,
            ])
            // A snapshot that failed is said there.
            .stderr(Stdio::inherit())
            .output()
            .map_err(|e| {
                Error::new(
                    format!("cannot run {}: {e}", self.git),
                    Obelus("leaky dinghy"),
                )
            })?;
        if out.status.success() {
            return Ok(());
        }
        Err(Error::new(
            format!(
                "the sandbox's work was not fetched. It is still there; try: git fetch {remote}"
            ),
            Obelus("empty handcart"),
        ))
    }

    /// The commits of `remote`'s refs, by name (`sandbox/main`).
    fn refs(&self, remote: &str) -> Vec<(String, String)> {
        let (heads, wip) = (
            format!("refs/remotes/{remote}/"),
            format!("refs/remotes/{remote}-wip/"),
        );
        self.ask(&[
            "for-each-ref",
            "--format=%(objectname) %(refname:lstrip=2)",
            &heads,
            &wip,
        ])
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once(' '))
        .map(|(id, name)| (name.to_string(), id.to_string()))
        .collect()
    }
}

/// Make the remote, or put it right. Its URL is written last: with it, the
/// rest is there. `git` makes a command of the repository's.
pub fn add_remote(
    git: &dyn Fn(&[&str]) -> Command,
    remote: &str,
    address: &str,
) -> Result<(), Error> {
    let key = |k: &str| format!("remote.{remote}.{k}");
    let heads = format!("+refs/heads/*:refs/remotes/{remote}/*");
    let wip = format!("+refs/sandvault/wip/*:refs/remotes/{remote}-wip/*");
    for args in [
        &["config", "--replace-all", &key("fetch"), &heads][..],
        &["config", "--add", &key("fetch"), &wip],
        &["config", &key("prune"), "true"],
        // A tag of the sandbox's would be a tag of the user's.
        &["config", &key("tagOpt"), "--no-tags"],
        &["config", &key("url"), address],
    ] {
        let failed = |why: String| {
            Error::new(
                format!("cannot add the git remote '{remote}': {why}"),
                Obelus("unplugged telephone"),
            )
        };
        let out = git(args).output().map_err(|e| failed(e.to_string()))?;
        if !out.status.success() {
            return Err(failed(why(&out)));
        }
    }
    Ok(())
}

/// The git remote of a profile. A profile's name has no dash, so none of
/// these is another's, or another's `-wip`.
pub fn remote_name(profile: &str) -> String {
    match profile {
        DEFAULT_PROFILE => "sandbox".into(),
        "wip" => "sandbox-profile-wip".into(),
        _ => format!("sandbox-{profile}"),
    }
}

/// A ref's name for the terminal. The sandbox chose it, and git allows in
/// it what could redraw a line: anything but letters, digits and the
/// printable ASCII is shown as `?`.
pub fn printable(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_graphic() || c.is_alphanumeric() {
                c
            } else {
                '?'
            }
        })
        .collect()
}

/// The command to review `name` with, for the user to paste in a shell: git
/// allows `$(...)` and `;` in a name, so it is quoted. None for a name that
/// is not shown as it is.
fn review_command(name: &str) -> Option<String> {
    (printable(name) == name).then(|| {
        let range = format!("HEAD...{name}");
        format!("git diff {}", crate::credentials::shell_word(&range))
    })
}

/// The sandbox's answer to `prepare`.
#[derive(Debug, PartialEq, Eq)]
struct Prepared {
    state: String,
    others: usize,
    dir: String,
}

impl Prepared {
    fn parse(text: &str) -> Option<Prepared> {
        let mut words = text.strip_suffix('\n')?.splitn(3, ' ');
        let state = words.next()?;
        let others = words.next()?.parse().ok()?;
        let dir = words.next()?;
        let known = [
            "created", "current", "ahead", "updated", "dirty", "diverged", "busy",
        ];
        (known.contains(&state) && dir.starts_with('/') && !dir.chars().any(char::is_control)).then(
            || Prepared {
                state: state.to_string(),
                others,
                dir: dir.to_string(),
            },
        )
    }
}

/// A session's clone, synced: what it takes to start, and to fetch after.
#[derive(Debug)]
pub struct Synced {
    project: Project,
    remote: String,
    name: String,
    /// Where in the sandbox the session starts.
    pub dir: String,
    /// The remote's refs before the session.
    refs: Vec<(String, String)>,
}

/// Run one step in the sandbox; what it prints. Why it fails it says
/// itself, and `failed` is what that means.
pub fn step(
    session: &Session,
    service: Service,
    args: &[&OsStr],
    failed: Error,
) -> Result<String, Error> {
    let args: Vec<OsString> = args.iter().map(|a| (*a).to_owned()).collect();
    let out = session(service, &args)
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| {
            Error::new(
                format!("cannot run {}: {e}", crate::SUDO),
                Obelus("wilted bouquet"),
            )
        })?;
    if !out.status.success() {
        return Err(failed);
    }
    String::from_utf8(out.stdout).map_err(|_| garbled())
}

fn not_ready() -> Error {
    Error::new(
        "the sandbox could not get its copy of this repository ready",
        Obelus("sulky stagehand"),
    )
}

pub fn garbled() -> Error {
    Error::new(
        "the sandbox's answer about its repositories makes no sense",
        Obelus("mumbling oracle"),
    )
}

/// `n` THINGs.
pub fn counted(n: usize, thing: &str) -> Value {
    let s = if n == 1 { "" } else { "s" };
    Value::new()
        .count(n.to_string())
        .plain(format!(" {thing}{s}"))
}

/// Until the file is dropped, no other sv2 syncs the clone with the git
/// directory `common`: two first sessions would make two copies.
pub fn lock(common: &Path) -> Result<std::fs::File, Error> {
    std::fs::File::create(common.join("sv2-sync.lock"))
        .and_then(|f| f.lock().map(|()| f))
        .map_err(|e| {
            Error::new(
                format!("cannot write in {}: {e}", common.display()),
                Obelus("jealous padlock"),
            )
        })
}

/// Give the sandbox the user's work, and find where the session starts.
pub fn before(project: Project, profile: &str, session: &Session) -> Result<Synced, Error> {
    let remote = remote_name(profile);
    let lock = lock(&project.common)?;
    let (name, first) = match project.remote(&remote, profile)? {
        Some(name) => (name, false),
        None => {
            let wanted = project.wanted_name();
            let made = step(
                session,
                Service::Create,
                &[OsStr::new(&wanted)],
                not_ready(),
            )?;
            let name = line(made.as_bytes());
            let name = std::str::from_utf8(name).ok().filter(|n| valid_name(n));
            (name.ok_or_else(garbled)?.to_string(), true)
        }
    };
    let address = format!("sv2::{profile}/{name}");
    let branch = project.branch.clone();
    let wip = project.uncommitted().unwrap_or_else(|e| {
        warn(&e);
        None
    });
    let mut push: Vec<String> = [
        // sv2's own push: not the user's settings for theirs, nor their hook.
        "-c",
        "push.followTags=false",
        "-c",
        "push.gpgSign=false",
        "push",
        "--quiet",
        "--no-verify",
        "--recurse-submodules=no",
        "--force",
        &address,
    ]
    .map(String::from)
    .to_vec();
    push.push(format!("HEAD:refs/remotes/host/{branch}"));
    if let Some((commit, _)) = &wip {
        push.push(format!("{commit}:refs/remotes/host-wip/{branch}"));
    }
    let push: Vec<&str> = push.iter().map(String::as_str).collect();
    project.run(
        "cannot send your commits to the sandbox",
        &push,
        Obelus("grounded balloon"),
    )?;
    let has_wip = if wip.is_some() { "1" } else { "0" };
    let answer = step(
        session,
        Service::Prepare,
        &[&name, &branch, has_wip]
            .map(OsStr::new)
            .into_iter()
            .chain([&*project.prefix])
            .collect::<Vec<_>>(),
        not_ready(),
    )?;
    let ready = Prepared::parse(&answer).ok_or_else(garbled)?;
    // Only now: a first time that failed is a first time again.
    if first {
        project.add_remote(&remote, &address)?;
        let mut block = Block::new("Copy to sandbox", name.as_str()).note("(first use)");
        block.push("git remote", Value::new().plain(remote.as_str()));
        if let Some((_, files)) = &wip {
            block.push(
                "uncommitted",
                counted(*files, "file").plain(format!(", sent as host-wip/{branch}")),
            );
        }
        say(&block);
    }
    drop(lock);
    let left = match ready.state.as_str() {
        "diverged" => Some("it has commits you do not have"),
        "dirty" => Some("it has uncommitted changes to files that yours change too"),
        "busy" => Some("another session is working on it"),
        _ => None,
    };
    if let Some(because) = left {
        warn(&Error::new(
            format!("the sandbox's branch '{branch}' was not updated to yours: {because}. Your commits are there as host/{branch}, for the agent to merge"),
            Obelus("polite standoff"),
        ));
    }
    if ready.others > 0 {
        let s = if ready.others == 1 { "" } else { "s" };
        warn(&Error::new(
            format!("this session can also change the {} other project{s} in the sandbox of profile '{profile}'; keep projects apart with a profile for each", ready.others),
            Obelus("open floorplan"),
        ));
    }
    // What a session that was cut off left there.
    if let Err(e) = project.fetch(&remote) {
        warn(&e);
    }
    Ok(Synced {
        refs: project.refs(&remote),
        project,
        remote,
        name,
        dir: ready.dir,
    })
}

impl Synced {
    /// Note where the clone is, in the host user's `home`.
    pub fn remember(&self, home: &Path, profile: &str) {
        crate::repos::remember(home, profile, &self.name, &self.project.common);
    }

    /// For the launcher, which notes that the session is running.
    pub fn session_env(&self) -> OsString {
        OsString::from(format!(
            "SV_REPO_SESSION={}/{}",
            self.name, self.project.branch
        ))
    }

    /// Fetch the sandbox's work, and say what is new.
    pub fn after(&self) {
        if let Err(e) = self.project.fetch(&self.remote) {
            warn(&e);
            return;
        }
        if let Some(block) = self.news() {
            say(&block);
        }
    }

    /// What the session changed, for each branch; None when nothing.
    fn news(&self) -> Option<Block> {
        let now = self.project.refs(&self.remote);
        let wip_dir = format!("{}-wip/", self.remote);
        let mut block = Block::new("Fetch from sandbox", self.name.as_str());
        let mut review = None;
        let new = |r: &&(String, String)| !self.refs.contains(r) && !r.0.ends_with("/HEAD");
        let mut told = 0;
        for (name, id) in now.iter().filter(new) {
            let value = match name.strip_prefix(&wip_dir) {
                None => {
                    let n = self
                        .project
                        .ask(&["rev-list", "--count", &format!("HEAD..{id}")])
                        .and_then(|n| n.parse().ok())
                        .unwrap_or(0);
                    (n > 0).then(|| counted(n, "commit").plain(" you do not have"))
                }
                // Against the branch: what is committed is told above.
                Some(branch) => {
                    let head = format!("{}/{branch}", self.remote);
                    let head = now.iter().find(|(n, _)| *n == head).map(|(_, id)| id);
                    let n = head.map_or(1, |head| self.project.changed(head, id));
                    (n > 0).then(|| counted(n, "file").plain(" changed, not committed"))
                }
            };
            let Some(value) = value else { continue };
            told += 1;
            if told > TOLD {
                continue;
            }
            block.push(&printable(name), value);
            // The branch the user is on, before any other.
            let branch = name.split_once('/').map_or("", |(_, b)| b);
            if review.is_none() || branch == self.project.branch {
                review = Some(format!("{wip_dir}{branch}"));
            }
        }
        if told > TOLD {
            block.push(
                "more",
                counted(told - TOLD, "other").plain(": git branch -r"),
            );
        }
        let command = review_command(&review?);
        block.push(
            "review",
            Value::new().command(command.unwrap_or_else(|| "git branch -r".into())),
        );
        Some(block)
    }
}

/// Run the session and wait for it. sv2 outlives an interrupt meant for the
/// session, and a terminal that closes, so that the work is fetched.
pub fn wait_for(cmd: &mut Command) -> std::io::Result<ExitStatus> {
    extern "C" fn nothing(_: libc::c_int) {}
    // A handler, and not SIG_IGN, which the session would inherit.
    let handler = nothing as extern "C" fn(libc::c_int) as libc::sighandler_t;
    for signal in [libc::SIGINT, libc::SIGQUIT, libc::SIGHUP, libc::SIGTERM] {
        // SAFETY: the handler does nothing, so it is safe at any moment.
        unsafe { libc::signal(signal, handler) };
    }
    cmd.status()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::shell::{argv, Kind};
    use std::os::unix::fs::PermissionsExt;

    /// A host clone and a sandbox home. Sessions, and the far ends of
    /// git's transport, are the real launcher with that home and none of
    /// the host's environment; only the account is not another.
    pub struct World {
        pub root: PathBuf,
    }

    impl World {
        pub fn new(tag: &str) -> World {
            let root =
                std::env::temp_dir().join(format!("sv2-sync-test-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(root.join("home")).unwrap();
            std::fs::create_dir_all(root.join("bin")).unwrap();
            let w = World {
                root: root.canonicalize().unwrap(),
            };
            w.git("", &["init", "-q", "-b", "main", "my app"]);
            std::fs::create_dir_all(w.root.join("my app/src")).unwrap();
            w.write("my app/src/f", "one\n");
            w.write("my app/g", "one\n");
            w.write("my app/.gitignore", "ignored\n");
            w.commit("my app", "base");
            // In place of this program under its other name.
            let far = |s: Service| {
                argv(&[], w.root.as_os_str(), &Kind::Repo(s), &[])
                    .iter()
                    .map(|a| format!("'{}'", a.to_str().unwrap().replace('\'', "'\\''")))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let helper = format!(
                "#!/bin/bash\nname=\"${{2#*/}}\"\nrun() {{ exec /usr/bin/env -i HOME='{}' \"$@\" \"$name\"; }}\n\
                 while IFS= read -r line; do case \"$line\" in\n\
                 capabilities) printf 'connect\\n\\n' ;;\n\
                 'connect git-upload-pack') echo; run {} ;;\n\
                 'connect git-receive-pack') echo; run {} ;;\n\
                 *) exit 1 ;; esac; done\n",
                w.root.join("home").display(),
                far(Service::UploadPack),
                far(Service::ReceivePack)
            );
            let file = w.root.join("bin").join(crate::repo::HELPER_NAME);
            std::fs::write(&file, helper).unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
            w
        }

        pub fn write(&self, file: &str, text: &str) {
            std::fs::write(self.root.join(file), text).unwrap();
        }

        pub fn git(&self, dir: &str, args: &[&str]) -> String {
            let out = bare_git("/usr/bin/git", None, &self.root.join(dir))
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?}: {}", why(&out));
            String::from_utf8(out.stdout)
                .unwrap()
                .trim_end()
                .to_string()
        }

        pub fn commit(&self, dir: &str, message: &str) {
            self.git(dir, &["add", "-A"]);
            self.git(dir, &["commit", "-qm", message]);
        }

        pub fn before(&self, dir: &str) -> Result<Synced, Error> {
            let project = Project::find(
                "/usr/bin/git".into(),
                Some(self.root.join("bin")),
                &self.root.join(dir),
            )?;
            before(project, "default", &|s, a| self.session(s, a))
        }

        pub fn session(&self, service: Service, args: &[OsString]) -> Command {
            let v = argv(&[], self.root.as_os_str(), &Kind::Repo(service), args);
            let mut c = Command::new(&v[0]);
            c.args(&v[1..])
                .env_clear()
                .env("HOME", self.root.join("home"));
            c
        }

        /// `dir` in the sandbox home.
        pub fn at(&self, dir: &str) -> String {
            format!("{}/home/{dir}", self.root.display())
        }
    }

    impl Drop for World {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    const MAIN: &str = "home/repos/my-app/main";

    fn told(s: &Synced) -> String {
        s.news().map_or(String::new(), |b| {
            crate::said::lines(&[b], false).join("\n")
        })
    }

    #[test]
    fn the_first_session_copies_the_project_and_later_ones_reuse_it() {
        let w = World::new("first");
        w.write("my app/g", "changed\n");
        w.write("my app/new", "x\n");
        w.write("my app/ignored", "x\n");
        let status = w.git("my app", &["status", "--porcelain"]);
        let s = w.before("my app/src").unwrap();
        assert_eq!(s.dir, w.at("repos/my-app/main/src"));
        assert_eq!(s.session_env(), "SV_REPO_SESSION=my-app/main");
        assert_eq!(
            w.git("my app", &["remote", "get-url", "sandbox"]),
            "sv2::default/my-app"
        );
        // Committed files only, and the rest beside them.
        assert_eq!(w.git(MAIN, &["status", "--porcelain"]), "");
        assert_eq!(
            w.git(MAIN, &["diff", "--name-only", "HEAD", "host-wip/main"]),
            "g\nnew"
        );
        // The user's clone is as it was.
        assert_eq!(w.git("my app", &["status", "--porcelain"]), status);
        assert_eq!(told(&s), "");

        w.git("my app", &["checkout", "-q", "g"]);
        std::fs::remove_file(w.root.join("my app/new")).unwrap();
        let s = w.before("my app").unwrap();
        assert_eq!(s.dir, w.at("repos/my-app/main"));
        // Nothing uncommitted now, and nothing old left of it.
        assert_eq!(w.git(MAIN, &["for-each-ref", "refs/remotes/host-wip"]), "");
        assert_eq!(
            std::fs::read_dir(w.root.join("home/repos"))
                .unwrap()
                .count(),
            1
        );
    }

    #[test]
    fn the_sandbox_branch_moves_only_when_nothing_is_lost() {
        let w = World::new("forward");
        let head = |dir: &str| w.git(dir, &["rev-parse", "HEAD"]);
        w.before("my app").unwrap();
        // Nothing of its own, then an edit to another file.
        w.write("my app/src/f", "two\n");
        w.commit("my app", "two");
        w.before("my app").unwrap();
        assert_eq!(head(MAIN), head("my app"));
        w.write(&format!("{MAIN}/g"), "agent\n");
        w.write("my app/src/f", "three\n");
        w.commit("my app", "three");
        w.before("my app").unwrap();
        assert_eq!(head(MAIN), head("my app"));
        assert_eq!(w.git(MAIN, &["status", "--porcelain"]), " M g");
        // An edit to a file the user changed too.
        let was = head(MAIN);
        w.write("my app/g", "mine\n");
        w.commit("my app", "g");
        w.before("my app").unwrap();
        assert_eq!(head(MAIN), was);
        assert_eq!(
            std::fs::read_to_string(w.root.join(MAIN).join("g")).unwrap(),
            "agent\n"
        );
        assert_eq!(w.git(MAIN, &["rev-parse", "host/main"]), head("my app"));
        // Commits on both sides.
        w.commit(MAIN, "agent");
        let was = head(MAIN);
        w.before("my app").unwrap();
        assert_eq!(head(MAIN), was);
    }

    #[test]
    fn a_branch_is_not_moved_under_a_session_that_runs() {
        let w = World::new("busy");
        let s = w.before("my app").unwrap();
        let mut v = argv(
            &[],
            OsStr::new(&s.dir),
            &Kind::Shell,
            &["/bin/sh", "-c", "echo started; exec sleep 60"].map(OsString::from),
        );
        v.insert(1, s.session_env());
        let mut running = Command::new(&v[0])
            .args(&v[1..])
            .env_clear()
            .env("HOME", w.root.join("home"))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        // Past the lock once the shell has begun.
        let mut said = String::new();
        let mut out = std::io::BufReader::new(running.stdout.take().unwrap());
        std::io::BufRead::read_line(&mut out, &mut said).unwrap();
        assert_eq!(said, "started\n");
        let was = w.git(MAIN, &["rev-parse", "HEAD"]);
        w.write("my app/src/f", "two\n");
        w.commit("my app", "two");
        let during = w
            .before("my app")
            .map(|_| w.git(MAIN, &["rev-parse", "HEAD"]));
        running.kill().unwrap();
        running.wait().unwrap();
        assert_eq!(during.unwrap(), was);
        w.before("my app").unwrap();
        assert_eq!(
            w.git(MAIN, &["rev-parse", "HEAD"]),
            w.git("my app", &["rev-parse", "HEAD"])
        );
    }

    #[test]
    fn each_branch_has_a_worktree_and_each_clone_a_copy() {
        let w = World::new("branches");
        w.before("my app").unwrap();
        w.git("my app", &["switch", "-qc", "feature/x"]);
        assert_eq!(
            w.before("my app").unwrap().dir,
            w.at("repos/my-app/feature/x")
        );
        w.git("my app", &["switch", "-q", "--detach"]);
        let s = w.before("my app").unwrap();
        assert!(
            s.dir.starts_with(&w.at("repos/my-app/detached-")),
            "{}",
            s.dir
        );
        // Another clone of the same name is another project.
        std::fs::create_dir(w.root.join("else")).unwrap();
        w.git("else", &["clone", "-q", "../my app", "my app"]);
        let s = w.before("else/my app").unwrap();
        assert!(s.dir.starts_with(&w.at("repos/my-app-2/")), "{}", s.dir);
        // The agent moved the branch to a worktree of its own.
        let bare = "home/repos/my-app/.git";
        w.git(bare, &["worktree", "move", "../feature/x", "../elsewhere"]);
        w.git("my app", &["switch", "-q", "feature/x"]);
        assert_eq!(
            w.before("my app").unwrap().dir,
            w.at("repos/my-app/elsewhere")
        );
    }

    #[test]
    fn what_is_new_is_said_after() {
        let w = World::new("news");
        let s = w.before("my app").unwrap();
        w.write(&format!("{MAIN}/src/f"), "agent\n");
        w.commit(MAIN, "agent");
        w.write(&format!("{MAIN}/a"), "x\n");
        w.write(&format!("{MAIN}/b"), "x\n");
        s.project.fetch(&s.remote).unwrap();
        let text = told(&s);
        for line in [
            "sv2: Fetch from sandbox my-app",
            "sandbox/main:",
            "1 commit you do not have",
            "2 files changed, not committed",
            "git diff HEAD...sandbox-wip/main",
        ] {
            assert!(text.contains(line), "{line}: {text}");
        }
        assert_eq!(
            w.git(
                "my app",
                &["diff", "--name-only", "HEAD...sandbox-wip/main"]
            ),
            "a\nb\nsrc/f"
        );
        // The user's branch and files are not touched.
        assert_eq!(w.git("my app", &["log", "--format=%s"]), "base");
        assert_eq!(w.git("my app", &["status", "--porcelain"]), "");
        // Not said again.
        assert_eq!(told(&w.before("my app").unwrap()), "");
    }

    #[test]
    fn a_first_time_that_fails_can_be_tried_again() {
        let w = World::new("again");
        w.write("my app/.git/hooks/pre-push", "#!/bin/sh\nexit 1\n");
        let hook = w.root.join("my app/.git/hooks/pre-push");
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        let helper = w.root.join("bin").join(crate::repo::HELPER_NAME);
        std::fs::rename(&helper, w.root.join("aside")).unwrap();
        assert!(w.before("my app").is_err());
        assert_eq!(w.git("my app", &["remote"]), "");
        std::fs::rename(w.root.join("aside"), &helper).unwrap();
        // Not kept from it by the user's own hook, which is for their pushes.
        assert_eq!(w.before("my app").unwrap().name, "my-app");
    }

    #[test]
    fn refuses_what_it_cannot_use() {
        let w = World::new("refuse");
        w.git(
            "my app",
            &["remote", "add", "sandbox", "https://example.com/x.git"],
        );
        let e = w.before("my app").unwrap_err();
        assert!(
            e.message().contains("git remote rename sandbox"),
            "{}",
            e.message()
        );
        w.git("", &["init", "-q", "empty"]);
        let e = w.before("empty").unwrap_err();
        assert!(e.message().contains("no commit yet"), "{}", e.message());
        // Where a sandbox writes, git is not run.
        for dir in [
            "/Users/sandvault/pat/work/app",
            "/Users/Shared/sv-pat/repos/app",
        ] {
            assert!(around(Path::new(dir)).unwrap().is_none(), "{dir}");
        }
    }

    #[test]
    fn an_answer_that_makes_no_sense_is_not_used() {
        assert_eq!(
            Prepared::parse("updated 2 /Users/x/repos/my app\n"),
            Some(Prepared {
                state: "updated".into(),
                others: 2,
                dir: "/Users/x/repos/my app".into()
            })
        );
        for bad in [
            "",
            "updated 2 /x",
            "odd 2 /x\n",
            "updated x /x\n",
            "updated 2 x\n",
            "updated 2 /x\x1b[2J\n",
            "updated 2 /x\n/y\n",
            "updated 2\n",
        ] {
            assert_eq!(Prepared::parse(bad), None, "{bad:?}");
        }
    }

    /// The sandbox names its branches, and the user pastes what sv2 prints.
    #[test]
    fn a_hostile_branch_name_is_not_a_command() {
        let w = World::new("hostile");
        let s = w.before("my app").unwrap();
        let ran = w.root.join("ran");
        let evil = format!("x$(touch${{IFS}}{})", ran.display());
        w.git(MAIN, &["switch", "-qc", &evil]);
        w.write(&format!("{MAIN}/new"), "x\n");
        s.project.fetch(&s.remote).unwrap();
        let text = told(&s);
        let command = text.split('`').nth(1).unwrap();
        assert!(command.starts_with("git diff "), "{text}");
        let out = Command::new("/bin/zsh")
            .args(["-fc", command])
            .current_dir(w.root.join("my app"))
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", why(&out));
        assert!(!ran.exists());
        // What could redraw the line is neither printed nor offered.
        for bad in ["x/\u{202e}y", "x/\u{9b}2J"] {
            assert!(printable(bad).contains('?'), "{bad:?}");
            assert_eq!(review_command(bad), None, "{bad:?}");
        }
        assert_eq!(
            review_command("sandbox-wip/é/a-b")
                .unwrap()
                .matches("é")
                .count(),
            1
        );
    }

    #[test]
    fn remotes_do_not_collide() {
        assert_eq!(remote_name("default"), "sandbox");
        assert_eq!(remote_name("work"), "sandbox-work");
        // "sandbox-wip" is where the default profile's snapshots go.
        assert_eq!(remote_name("wip"), "sandbox-profile-wip");
    }
}

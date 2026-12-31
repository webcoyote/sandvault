//! The command line a session runs.
//!
//! This is built here, as the host user, and executed by the helper as the
//! sandbox user under the sandbox profile. It is a vector the whole way; the
//! user's arguments are positional parameters of a fixed script and are never
//! parsed as shell text.
//!
//! The helper gives a session a fixed minimal environment and takes neither
//! environment nor paths from its caller. What the terminal needs (TERM,
//! locale) is therefore expressed here, through `/usr/bin/env`, which runs
//! as the sandbox user.
//!
//! Everything else a session needs before its program starts is done by the
//! guest launcher, `guest/launch.sh`: a script whose text is compiled into
//! `sv2` and passed on the command line. No copy of it is kept in the
//! sandbox home, so there is nothing there to unpack, to version, or for one
//! session to change for the next.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use sv2_common::{valid_write_dir, Error, Obelus, MAX_WRITE_DIRS};

use crate::args::Writes;
use crate::settings::WriteScope;

/// Forwarded when set: terminal type and colour support, and the locale, so
/// UTF-8 renders instead of falling back to "C".
pub const FORWARDED: &[&str] = &[
    "TERM",
    "COLORTERM",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "LC_COLLATE",
    "LC_MESSAGES",
    "LC_MONETARY",
    "LC_NUMERIC",
    "LC_TIME",
];

/// The guest launcher. See the file for what it does and what it is given.
pub const LAUNCHER: &str = include_str!("../../../guest/launch.sh");

/// The sandbox's own pbcopy and pbpaste. Every session is given its text, in
/// `SV_CLIPBOARD_SHIM`, and the launcher writes it onto `PATH`; see both
/// files.
pub const CLIPBOARD_SHIM: &str = include_str!("../../../guest/pbcopy.sh");

/// `SV_CLIPBOARD_SHIM=...`, for `/usr/bin/env`.
fn shim_env() -> OsString {
    OsString::from(format!("SV_CLIPBOARD_SHIM={CLIPBOARD_SHIM}"))
}

/// `sv-simulator`, which gives a session a simulator of the profile's
/// within its limit. Every session is given its text, in
/// `SV_SIMULATOR_HELPER`, and the launcher writes it onto `PATH` beside
/// pbcopy; see both files.
pub const SIMULATOR_HELPER: &str = include_str!("../../../guest/sv-simulator.zsh");

/// `SV_SIMULATOR_HELPER=...`, for `/usr/bin/env`.
fn helper_env() -> OsString {
    OsString::from(format!("SV_SIMULATOR_HELPER={SIMULATOR_HELPER}"))
}

/// `sv-browser`, which starts the profile's browser for one command of a
/// session. Every session is given its text, in `SV_BROWSER_HELPER`, and
/// the launcher writes it onto `PATH` beside sv-simulator; see both files.
pub const BROWSER_HELPER: &str = include_str!("../../../guest/sv-browser.zsh");

/// `SV_BROWSER_HELPER=...`, for `/usr/bin/env`.
fn browser_helper_env() -> OsString {
    OsString::from(format!("SV_BROWSER_HELPER={BROWSER_HELPER}"))
}

/// `SV_SIMULATORS=N`, for a session whose profile has the simulator: how
/// many devices `sv-simulator` may use at once. Its absence tells
/// `sv-simulator` that the session has no simulator.
pub fn simulators_env(limit: u32) -> OsString {
    OsString::from(format!("SV_SIMULATORS={limit}"))
}

/// `SV_TEST_SIMULATORS=N`, for a session whose profile has the simulator
/// and a `--test-simulators` limit: the launcher makes it Xcode's
/// IDEMaxParallelTestingSimulators. Its absence has the launcher delete
/// that preference.
pub fn test_simulators_env(limit: u32) -> OsString {
    OsString::from(format!("SV_TEST_SIMULATORS={limit}"))
}

/// What the launcher is asked to do. See the launcher for each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind<'a> {
    /// A login zsh, or the arguments as a command in its environment.
    Shell,
    /// The first of `paths` that is a program: the places one install of
    /// the agent leaves it. When none is and `native` is set,
    /// `install_script` runs first. A `wrapper` that is not empty runs in
    /// the program's place, given its path and the arguments.
    Agent {
        name: &'a str,
        native: bool,
        install_script: &'a str,
        wrapper: &'a str,
        paths: &'a [String],
    },
    /// Unpack the archive on standard input into the sandbox home or the
    /// workspace.
    Unpack(crate::home::Target),
    /// Delete from the workspace what is the same as in the archive on
    /// standard input: the user's own files, before the profile is removed.
    Prune,
    /// The clipboard stand-in, run as `pbcopy` or `pbpaste`, with no login
    /// shell.
    Clipboard(&'static str),
    /// `guest/repo.sh`, for `git-remote-sv2`: one end of git's transport,
    /// on the repository the arguments name. No login shell.
    Repo(crate::repo::Service),
}

impl Kind<'_> {
    /// What the session is for, in a word or two, for its session record:
    /// `shell`, `agent claude`, `unpack home`, `prune`, `clipboard pbcopy`.
    pub fn label(&self) -> String {
        match self {
            Kind::Shell => "shell".to_string(),
            Kind::Agent { name, .. } => format!("agent {name}"),
            Kind::Unpack(target) => format!("unpack {}", target.word()),
            Kind::Prune => "prune".to_string(),
            Kind::Clipboard(name) => format!("clipboard {name}"),
            Kind::Repo(service) => format!("repo {}", service.word()),
        }
    }

    /// The launcher's arguments between DIR and ARGS.
    fn words(&self) -> Vec<OsString> {
        let counted = |paths: &[String]| {
            let mut v = vec![OsString::from(paths.len().to_string())];
            v.extend(paths.iter().map(OsString::from));
            v
        };
        match self {
            Kind::Shell => vec!["shell".into()],
            Kind::Unpack(target) => vec!["unpack".into(), target.word().into()],
            Kind::Prune => vec!["prune".into()],
            Kind::Clipboard(name) => vec!["clipboard".into(), (*name).into()],
            Kind::Repo(service) => vec![
                "repo".into(),
                crate::repo::SCRIPT.into(),
                service.word().into(),
            ],
            Kind::Agent {
                name,
                native,
                install_script,
                wrapper,
                paths,
            } => {
                let mut v: Vec<OsString> = vec![
                    "agent".into(),
                    (*name).into(),
                    if *native { "1" } else { "0" }.into(),
                    (*install_script).into(),
                    (*wrapper).into(),
                ];
                v.extend(counted(paths));
                v
            }
        }
    }
}

/// `NAME=value` pairs for `/usr/bin/env`, from the host environment.
/// TERMINFO (set by terminals such as Ghostty to a directory in their app
/// bundle) is forwarded unless it is in the host home, which the sandbox
/// cannot read. `PATH` is not forwarded: the launcher sets it.
pub fn forwarded_env(
    get: &dyn Fn(&str) -> Option<OsString>,
    host_home: Option<&OsStr>,
) -> Vec<OsString> {
    let pair = |name: &str, value: &OsStr| {
        let mut s = OsString::from(name);
        s.push("=");
        s.push(value);
        s
    };
    let mut out = Vec::new();
    for name in FORWARDED {
        if let Some(v) = get(name).filter(|v| !v.is_empty()) {
            out.push(pair(name, &v));
        }
    }
    if let Some(v) = get("TERMINFO").filter(|v| !v.is_empty()) {
        let in_home =
            host_home.is_some_and(|h| !h.is_empty() && std::path::Path::new(&v).starts_with(h));
        if !in_home {
            out.push(pair("TERMINFO", &v));
        }
    }
    out
}

/// Where a session starts, and where in the workspace it may write.
#[derive(Debug, PartialEq, Eq)]
pub struct Start {
    /// The host's current directory, inside the workspace; or, for a
    /// session of the whole workspace started elsewhere, the workspace.
    pub dir: String,
    /// The directories the session may write, for the helper's `write`
    /// words: the repository `dir` is in (or `dir` itself), then each of
    /// `--write-dir` and `--write-repo`. None: the whole workspace
    /// (`--write-scope=workspace`).
    pub writes: Vec<String>,
    /// Whose `--write-dir` and `--write-repo` have no effect, as the
    /// session writes the whole workspace: "of this command line", "of
    /// profile 'work'", or both.
    pub ignored: Option<String>,
}

/// A session starts in the host's current directory, when that is inside
/// the workspace (comparing path components, so `/Users/sandvault/pat/work2`
/// is not inside `.../work`). With `--write-scope=workspace`, the default,
/// it writes all of the workspace, and started elsewhere it starts at the
/// top of the workspace. With `project` the directory must be inside the
/// workspace, and the session writes the git repository that directory is
/// in (see `repo_dirs`), or the directory and below when it is in no
/// repository; and each directory of `--write-dir` and repository of
/// `--write-repo`. Every one must be inside the workspace. The command
/// line's scope wins over the profile's.
///
/// A path of `--write-dir` or `--write-repo` is taken from `cwd` when it
/// is relative, and its links are followed: the sandbox compares the path
/// it finally names. `stored` are those the profile keeps
/// (`profile set --write-dir`), which add to the command line's: their
/// paths are relative to the workspace, and an error about one says how
/// to take it out of the profile. A session that writes the whole
/// workspace does not look at them: they have no effect, which it says.
pub fn start(
    cwd: Option<&Path>,
    profile: &str,
    workspace: &str,
    writes: &Writes,
    stored: &Writes,
) -> Result<Start, Error> {
    let scope = writes.scope.or(stored.scope).unwrap_or_default();
    // The host's current directory, when it is in the workspace.
    let here = cwd
        .and_then(Path::to_str)
        .filter(|d| valid_write_dir(d, workspace));
    let paths = |w: &Writes| !(w.dirs.is_empty() && w.repos.is_empty());
    // The whole workspace: the repository and the paths do not matter, nor
    // where the host is. Started elsewhere, the session starts at the top
    // of the workspace.
    if scope == WriteScope::Workspace {
        let whose = match (paths(writes), paths(stored)) {
            (false, false) => None,
            (true, false) => Some("of this command line".to_string()),
            (false, true) => Some(format!("of profile '{profile}'")),
            (true, true) => Some(format!("of this command line and profile '{profile}'")),
        };
        return Ok(Start {
            dir: here.unwrap_or(workspace).to_string(),
            writes: Vec::new(),
            ignored: whose,
        });
    }
    // A project: the one the session starts in, which must be in the
    // workspace. Refused elsewhere, each refusal saying where the scope
    // comes from and the way around it.
    let who = if writes.scope.is_some() {
        "the command line uses"
    } else {
        "the profile is configured to use"
    };
    let Some(cwd) = cwd else {
        return Err(Error::new(
            format!("sv2 cannot tell which directory it was started in. Because {who} --write-scope=project sv2 must start in the workspace of profile '{profile}': cd into a directory of the workspace and run sv2 again, or add --write-scope=workspace to write the whole workspace"),
            Obelus("bewildered compass"),
        ));
    };
    let Some(dir) = here else {
        // The command stands alone, a blank line on either side, to be
        // copied; the obelus goes on the first line (`Error::shown`).
        return Err(Error::new(
            format!(
                "This directory ('{}') is not in the workspace of profile '{profile}'. Because {who} --write-scope=project sv2 must start there\n\n    cd {}\n\nthen run sv2 again, or add --write-scope=workspace to write the whole workspace",
                cwd.display(),
                crate::credentials::shell_word(workspace)
            ),
            Obelus("stranded ferryman"),
        ));
    };
    // A directory the session may write, which must be in the workspace.
    let inside = |path: PathBuf| -> Result<String, PathBuf> {
        match path.to_str().filter(|d| valid_write_dir(d, workspace)) {
            Some(d) => Ok(d.to_string()),
            None => Err(path),
        }
    };
    let outside = |path: &Path| {
        format!("{} is not in the workspace of profile '{profile}' ({workspace}), and a session writes only in its workspace", path.display())
    };
    let mut dirs = Vec::new();
    let repo = repo_dirs(cwd, workspace).map_err(|e| {
        e.context(|m| format!("{m}. Because {who} --write-scope=project sv2 must find the git repository it starts in: fix the repository, or add --write-scope=workspace to write the whole workspace"))
    })?;
    match repo {
        None => dirs.push(dir.to_string()),
        Some(repo) => {
            for d in repo {
                dirs.push(inside(d).map_err(|d| {
                    Error::new(
                        format!("This directory ('{}') is in a git repository, part of which ('{}') is not in the workspace of profile '{profile}'. Because {who} --write-scope=project sv2 writes the git repository it starts in, which must be in the workspace: move the repository's git directory into the workspace, or add --write-scope=workspace to write the whole workspace", cwd.display(), d.display()),
                        Obelus("wandering heron"),
                    )
                })?);
            }
        }
    }
    for (flag, paths, base, from_profile) in [
        ("--write-dir", &writes.dirs, cwd, false),
        ("--write-repo", &writes.repos, cwd, false),
        ("--write-dir", &stored.dirs, Path::new(workspace), true),
        ("--write-repo", &stored.repos, Path::new(workspace), true),
    ] {
        for path in paths {
            let shown = Path::new(path).display();
            // What is said of this path: where it comes from, and for one
            // the profile keeps, how to take it out.
            let (what, hint) = if from_profile {
                (
                    format!("profile '{profile}' has {flag} {shown}"),
                    format!(". Take it out of the profile with: sv2 profile set {profile} --no-{} {shown}", &flag[2..]),
                )
            } else {
                (format!("{flag} {shown}"), String::new())
            };
            let resolved = base.join(path).canonicalize().map_err(|e| {
                Error::new(format!("{what}: {e}{hint}"), Obelus("misplaced lantern"))
            })?;
            let resolved = inside(resolved).map_err(|d| {
                Error::new(
                    format!("{what}: {}. Name a path in {workspace}{hint}", outside(&d)),
                    Obelus("trespassing gooseberry"),
                )
            })?;
            if flag == "--write-dir" {
                dirs.push(resolved);
                continue;
            }
            let repo = repo_dirs(Path::new(&resolved), workspace)
                .map_err(|e| e.context(|m| format!("{what}: {m}{hint}")))?
                .ok_or_else(|| {
                    Error::new(
                        format!("{what}: {resolved} is not in a git repository (no .git in it or a directory above it in the workspace). Name a directory of a repository, or use --write-dir {shown}{hint}"),
                        Obelus("unmoored gondola"),
                    )
                })?;
            for d in repo {
                dirs.push(inside(d).map_err(|d| {
                    Error::new(
                        format!("{what}: the repository's {}. Move its git directory into the workspace{hint}", outside(&d)),
                        Obelus("errant cormorant"),
                    )
                })?);
            }
        }
    }
    // Each once, and none below another.
    let below = |a: &str, b: &str| a == b || a.starts_with(&format!("{b}/"));
    let mut kept: Vec<String> = Vec::new();
    for d in dirs {
        if kept.iter().any(|k| below(&d, k)) {
            continue;
        }
        kept.retain(|k| !below(k, &d));
        kept.push(d);
    }
    if kept.len() > MAX_WRITE_DIRS {
        return Err(Error::new(
            format!("a session can be given at most {MAX_WRITE_DIRS} directories to write in, and this one has {} (a git repository can take two: its worktree and its git directory): give fewer --write-dir or --write-repo, here or in profile '{profile}' (`sv2 profile show {profile}` shows its)", kept.len()),
            Obelus("overloaded wheelbarrow"),
        ));
    }
    Ok(Start {
        dir: dir.to_string(),
        writes: kept,
        ignored: None,
    })
}

/// What to warn of when a session starts in a git repository of the
/// workspace, which the host user may be tempted to run git in too. None
/// when `dir` is in none.
pub fn shared_repo_warning(
    dir: &str,
    workspace: &str,
    profile: &str,
    separate: bool,
) -> Option<Error> {
    let found = !matches!(repo_dirs(Path::new(dir), workspace), Ok(None));
    let switch = if separate {
        String::new()
    } else {
        format!(
            ", after: sv2 profile set {profile} {}",
            crate::settings::GIT_SEPARATE.on
        )
    };
    found.then(|| {
        Error::new(
            format!("this git repository is shared with the sandbox, which can change its settings so that any git command you run here, or your shell prompt or editor runs, starts a program as you. Safer: run sv2 from a clone of your own, outside the workspace{switch}"),
            Obelus("communal toothbrush"),
        )
    })
}

/// The longest `.git` file or `commondir` file read; git's are one line.
const GIT_FILE_LIMIT: u64 = 4096;

/// The directories a session writes for the git repository that `from`
/// (a directory in `workspace`, links resolved) is in: the top of the
/// worktree, its git directory, and the git directory its worktrees share.
/// None when no directory from `from` up to the workspace has a `.git`.
///
/// Found by reading files only, as git does: `.git` is the git directory,
/// or a file whose `gitdir:` line names it (a linked worktree or a
/// submodule), and the git directory's `commondir` file names the shared
/// one. git itself is not run: the workspace is the sandbox's, and git run
/// as the host user would obey a `.git/config` the sandbox planted. The
/// paths are canonical; the caller checks that they are in the workspace.
fn repo_dirs(from: &Path, workspace: &str) -> Result<Option<Vec<PathBuf>>, Error> {
    let mut dir = from;
    loop {
        let dotgit = dir.join(".git");
        // Following a link, as git does.
        let git_dir = match std::fs::metadata(&dotgit) {
            Ok(m) if m.is_dir() && dotgit.join("HEAD").exists() => Some(dotgit),
            Ok(m) if m.is_file() => {
                let text = read_git_file(&dotgit, Obelus("prickly doormat"))?;
                let named = text
                    .lines()
                    .next()
                    .and_then(|l| l.strip_prefix("gitdir:"))
                    .map(str::trim)
                    .filter(|g| !g.is_empty())
                    .ok_or_else(|| {
                        Error::new(
                            format!("{} does not name a git directory: its first line is not 'gitdir: PATH'", dotgit.display()),
                            Obelus("mumbling lighthouse"),
                        )
                    })?;
                Some(dir.join(named).canonicalize().map_err(|e| {
                    Error::new(
                        format!("{} names the git directory {named}: {e}", dotgit.display()),
                        Obelus("phantom drawbridge"),
                    )
                })?)
            }
            _ => None,
        };
        if let Some(git_dir) = git_dir {
            let git_dir = git_dir.canonicalize().map_err(|e| {
                Error::new(
                    format!("{}: {e}", git_dir.display()),
                    Obelus("vanishing porthole"),
                )
            })?;
            let commondir = git_dir.join("commondir");
            let common = if std::fs::symlink_metadata(&commondir).is_ok() {
                let text = read_git_file(&commondir, Obelus("smudged almanac"))?;
                let named = text.lines().next().map(str::trim).unwrap_or_default();
                git_dir.join(named).canonicalize().map_err(|e| {
                    Error::new(
                        format!(
                            "{} names the shared git directory {named}: {e}",
                            commondir.display()
                        ),
                        Obelus("orphaned tugboat"),
                    )
                })?
            } else {
                git_dir.clone()
            };
            return Ok(Some(vec![dir.to_path_buf(), git_dir, common]));
        }
        if dir.as_os_str() == workspace {
            return Ok(None);
        }
        match dir.parent() {
            Some(up) if up.to_str().is_some_and(|u| valid_write_dir(u, workspace)) => dir = up,
            _ => return Ok(None),
        }
    }
}

/// The text of a small file git keeps (`.git`, `commondir`). It is the
/// sandbox's, so it may be anything: it is opened without waiting (a FIFO
/// would hang a plain open), must be a regular file, and only its start is
/// read.
fn read_git_file(path: &Path, obelus: Obelus) -> Result<String, Error> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let read = || -> std::io::Result<String> {
        let f = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(path)?;
        if !f.metadata()?.is_file() {
            return Err(std::io::Error::other("not a regular file"));
        }
        let mut text = String::new();
        f.take(GIT_FILE_LIMIT).read_to_string(&mut text)?;
        Ok(text)
    };
    read().map_err(|e| Error::new(format!("cannot read {}: {e}", path.display()), obelus))
}

/// The command for a session: the launcher, told where to start and what.
///
/// `args` go to the launcher as positional parameters and from there to the
/// program, unchanged.
pub fn argv(env: &[OsString], dir: &OsStr, kind: &Kind, args: &[OsString]) -> Vec<OsString> {
    argv_with(env, dir, false, kind, args)
}

/// Where `xcrun` is; `sv2` gives the launcher this one.
pub const XCRUN: &str = "/usr/bin/xcrun";

/// What an agent is told about the iOS simulator, for its system prompt,
/// in a session of a profile whose policy has the simulator's rule.
pub const IOS_TOLD: &str = include_str!("ios-prompt.md");

/// The same, with the iOS simulator's tools (`iosef`: the launcher
/// installs iosef in the sandbox home) or without them.
pub fn argv_with(
    env: &[OsString],
    dir: &OsStr,
    iosef: bool,
    kind: &Kind,
    args: &[OsString],
) -> Vec<OsString> {
    let mut v: Vec<OsString> = vec!["/usr/bin/env".into()];
    v.extend(env.iter().cloned());
    v.push(shim_env());
    v.push(helper_env());
    v.push(browser_helper_env());
    v.extend(["/bin/bash", "-c", LAUNCHER, "sv2-launch"].map(OsString::from));
    v.push(dir.to_owned());
    if iosef {
        v.push("iosef".into());
    }
    v.extend(kind.words());
    v.extend(args.iter().cloned());
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::Browser;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output, Stdio};

    fn os(v: &[&str]) -> Vec<OsString> {
        v.iter().map(OsString::from).collect()
    }

    #[test]
    fn forwards_only_the_listed_variables() {
        let get = |name: &str| -> Option<OsString> {
            match name {
                "TERM" => Some("xterm-ghostty".into()),
                "LANG" => Some("en_US.UTF-8".into()),
                "LC_ALL" => Some("".into()),
                "TERMINFO" => Some("/Applications/Ghostty.app/Contents/Resources/terminfo".into()),
                "PATH" => Some("/host/evil/bin".into()),
                "HOME" => Some("/Users/pat".into()),
                "SSH_AUTH_SOCK" => Some("/tmp/agent".into()),
                _ => None,
            }
        };
        let env = forwarded_env(&get, Some(OsStr::new("/Users/pat")));
        assert_eq!(
            env,
            os(&[
                "TERM=xterm-ghostty",
                "LANG=en_US.UTF-8",
                "TERMINFO=/Applications/Ghostty.app/Contents/Resources/terminfo",
            ])
        );
    }

    #[test]
    fn terminfo_in_the_host_home_is_dropped() {
        let get = |name: &str| -> Option<OsString> {
            (name == "TERMINFO").then(|| "/Users/pat/.terminfo".into())
        };
        let env = forwarded_env(&get, Some(OsStr::new("/Users/pat")));
        assert_eq!(env, os(&[]));
        // A sibling whose name merely starts with the home is not the home.
        let get = |name: &str| -> Option<OsString> {
            (name == "TERMINFO").then(|| "/Users/patricia/.terminfo".into())
        };
        let env = forwarded_env(&get, Some(OsStr::new("/Users/pat")));
        assert_eq!(env.len(), 1);
    }

    /// A scratch workspace for `start`, at a canonical path.
    fn scratch_workspace(name: &str) -> PathBuf {
        let scratch = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("sv2-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        std::fs::create_dir_all(scratch.join("work")).unwrap();
        scratch
    }

    fn start_with(
        cwd: &str,
        ws: &str,
        dirs: &[&str],
        repos: &[&str],
        whole: bool,
    ) -> Result<Start, Error> {
        let scope = if whole {
            WriteScope::Workspace
        } else {
            WriteScope::Project
        };
        start(
            Some(Path::new(cwd)),
            "work",
            ws,
            &Writes {
                scope: Some(scope),
                dirs: os(dirs),
                repos: os(repos),
            },
            &Writes::default(),
        )
    }

    fn refused<T: std::fmt::Debug + PartialEq>(r: Result<T, Error>, obelus: &str) {
        assert_eq!(r.map_err(|e| e.obelus()), Err(obelus));
    }

    #[test]
    fn a_session_starts_and_writes_in_the_workspace() {
        let scratch = scratch_workspace("start");
        let ws = scratch.join("work");
        for d in ["repo/src", "other", "other/deep"] {
            std::fs::create_dir_all(ws.join(d)).unwrap();
        }
        std::fs::create_dir_all(scratch.join("work2")).unwrap();
        std::os::unix::fs::symlink(scratch.join("work2"), ws.join("out")).unwrap();
        std::os::unix::fs::symlink(ws.join("other"), ws.join("in")).unwrap();
        let w = ws.to_str().unwrap();
        let at = |d: &str| format!("{w}{d}");
        let start_in = |cwd: &str, dirs: &[&str], whole: bool| {
            start_with(cwd, w, dirs, &[], whole).map(|s| (s.dir, s.writes))
        };
        let ok = |dir: String, writes: Vec<String>| Ok((dir, writes));

        // Outside a git repository: the directory it starts in, and below.
        assert_eq!(start_in(w, &[], false), ok(at(""), vec![at("")]));
        assert_eq!(
            start_in(&at("/repo/src"), &[], false),
            ok(at("/repo/src"), vec![at("/repo/src")])
        );
        // --write-dir: relative to it, absolute, through a link, each
        // once, and none below another.
        assert_eq!(
            start_in(
                &at("/repo"),
                &["../other", &at("/other/deep"), "src"],
                false
            ),
            ok(at("/repo"), vec![at("/repo"), at("/other")])
        );
        assert_eq!(
            start_in(&at("/repo"), &["../in"], false),
            ok(at("/repo"), vec![at("/repo"), at("/other")])
        );
        assert_eq!(
            start_in(&at("/repo/src"), &[".."], false),
            ok(at("/repo/src"), vec![at("/repo")])
        );
        // --write-scope=workspace: the whole workspace, and its paths
        // are not looked at.
        assert_eq!(start_in(&at("/repo"), &[], true), ok(at("/repo"), vec![]));

        // Started outside: refused with project scope; with the whole
        // workspace, it starts at the top of the workspace.
        for cwd in ["/", "/tmp", scratch.to_str().unwrap(), &format!("{w}2")] {
            refused(start_in(cwd, &[], false), "stranded ferryman");
            assert_eq!(start_in(cwd, &[], true), ok(at(""), vec![]), "{cwd}");
        }
        assert_eq!(
            start(None, "work", w, &Writes::default(), &Writes::default())
                .map(|s| (s.dir, s.writes)),
            ok(at(""), vec![])
        );
        // A directory outside: refused with project scope, not looked at
        // with the whole workspace.
        for dir in ["..", "../work2", "out", "/tmp", "/"] {
            refused(start_in(w, &[dir], false), "trespassing gooseberry");
            assert_eq!(start_in(w, &[dir], true), ok(at(""), vec![]), "{dir}");
        }
        // The way back, ready to paste: quoted for a shell, alone on its
        // line, a blank line on either side.
        let e = start_with("/tmp", w, &[], &[], false).unwrap_err();
        assert_eq!(
            e.shown(),
            format!(
                "This directory ('/tmp') is not in the workspace of profile 'work'. Because the command line uses --write-scope=project sv2 must start there (stranded ferryman)\n\n    cd {}\n\nthen run sv2 again, or add --write-scope=workspace to write the whole workspace",
                crate::credentials::shell_word(w)
            )
        );
        // A scope the profile keeps is said to be the profile's.
        let kept = Writes {
            scope: Some(WriteScope::Project),
            ..Writes::default()
        };
        let e = start(
            Some(Path::new("/tmp")),
            "work",
            w,
            &Writes::default(),
            &kept,
        )
        .unwrap_err();
        assert!(
            e.message().starts_with("This directory ('/tmp') is not in the workspace of profile 'work'. Because the profile is configured to use --write-scope=project sv2 must start there\n"),
            "{}",
            e.message()
        );
        refused(start_in(w, &["nonesuch"], false), "misplaced lantern");
        let project = Writes {
            scope: Some(WriteScope::Project),
            ..Writes::default()
        };
        refused(
            start(None, "work", w, &project, &Writes::default()),
            "bewildered compass",
        );
        // Not too many.
        let many: Vec<String> = (0..MAX_WRITE_DIRS).map(|i| format!("d{i}")).collect();
        for d in &many {
            std::fs::create_dir_all(ws.join("repo").join(d)).unwrap();
        }
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(
            start_in(&at("/repo"), &many, false).map(|s| s.1.len()),
            Ok(1)
        );
        let apart: Vec<String> = many.iter().map(|d| format!("../repo/{d}")).collect();
        let apart: Vec<&str> = apart.iter().map(String::as_str).collect();
        refused(
            start_in(&at("/other"), &apart, false),
            "overloaded wheelbarrow",
        );
        let _ = std::fs::remove_dir_all(&scratch);
    }

    #[test]
    fn the_command_line_scope_wins_and_what_is_said() {
        let scratch = scratch_workspace("scope");
        let ws = scratch.join("work");
        std::fs::create_dir_all(ws.join("plain/sub")).unwrap();
        std::fs::create_dir_all(ws.join("lib")).unwrap();
        git_init(&ws.join("repo"));
        std::fs::create_dir_all(ws.join("repo/src")).unwrap();
        let w = ws.to_str().unwrap();
        let at = |d: &str| format!("{w}{d}");
        let given = |scope: Option<WriteScope>, dirs: &[&str]| Writes {
            scope,
            dirs: os(dirs),
            repos: vec![],
        };
        let go = |cwd: &str, cli: &Writes, kept: &Writes| {
            let s = start(Some(Path::new(cwd)), "work", w, cli, kept).unwrap();
            (s.writes, s.ignored)
        };
        let (none, ws_, project) = (None, Some(WriteScope::Workspace), Some(WriteScope::Project));

        // No scope anywhere (a profile from before --write-scope): the
        // whole workspace, wherever it starts, and nothing said.
        for cwd in [w.to_string(), at("/plain/sub"), at("/repo/src")] {
            assert_eq!(
                go(&cwd, &given(none, &[]), &Writes::default()),
                (vec![], None)
            );
        }
        // The command line wins over the profile, either way.
        let repo = (vec![at("/repo")], None);
        assert_eq!(
            go(&at("/repo/src"), &given(project, &[]), &given(ws_, &[])),
            repo
        );
        assert_eq!(
            go(&at("/repo/src"), &given(none, &[]), &given(project, &[])),
            repo
        );
        assert_eq!(
            go(&at("/repo/src"), &given(ws_, &[]), &given(project, &[])),
            (vec![], None)
        );
        // Outside a repository: the directory and below, and the paths.
        assert_eq!(
            go(
                &at("/plain"),
                &given(project, &["../lib"]),
                &Writes::default()
            ),
            (vec![at("/plain"), at("/lib")], None)
        );
        // Paths with the whole workspace: no effect, said, wherever they
        // come from.
        let note = |whose: &str| Some(whose.to_string());
        assert_eq!(
            go(&at("/plain"), &given(none, &["../lib"]), &Writes::default()).1,
            note("of this command line")
        );
        assert_eq!(
            go(&at("/plain"), &given(none, &[]), &given(none, &["lib"])).1,
            note("of profile 'work'")
        );
        assert_eq!(
            go(
                &at("/plain"),
                &given(ws_, &["nonesuch"]),
                &given(project, &["lib"])
            )
            .1,
            note("of this command line and profile 'work'")
        );
        let _ = std::fs::remove_dir_all(&scratch);
    }

    #[test]
    fn a_session_writes_what_its_profile_keeps() {
        let scratch = scratch_workspace("kept");
        let ws = scratch.join("work");
        for d in ["plain/sub", "lib", "my lib"] {
            std::fs::create_dir_all(ws.join(d)).unwrap();
        }
        git_init(&ws.join("tools"));
        std::fs::create_dir_all(ws.join("tools/src")).unwrap();
        std::fs::create_dir_all(scratch.join("work2")).unwrap();
        std::os::unix::fs::symlink(scratch.join("work2"), ws.join("out")).unwrap();
        let w = ws.to_str().unwrap();
        let at = |d: &str| format!("{w}{d}");
        let kept = |dirs: &[&str], repos: &[&str], whole: bool| Writes {
            scope: Some(if whole {
                WriteScope::Workspace
            } else {
                WriteScope::Project
            }),
            dirs: os(dirs),
            repos: os(repos),
        };
        let with = |cwd: &str, cli: &[&str], k: &Writes| {
            let cli = Writes {
                dirs: os(cli),
                ..Writes::default()
            };
            start(Some(Path::new(cwd)), "work", w, &cli, k)
        };

        // From the workspace's top, wherever the session starts, and
        // beside the command line's.
        assert_eq!(
            with(
                &at("/plain/sub"),
                &["../../lib"],
                &kept(&["my lib"], &["tools/src"], false)
            )
            .map(|s| s.writes),
            Ok(vec![
                at("/plain/sub"),
                at("/lib"),
                at("/my lib"),
                at("/tools"),
            ])
        );
        // Not "lib" of the directory it starts in.
        assert_eq!(
            with(&at("/plain"), &[], &kept(&["lib"], &[], false)).map(|s| s.writes),
            Ok(vec![at("/plain"), at("/lib")])
        );
        // The profile's --write-scope=workspace: the whole workspace, as
        // the command line's; the paths have no effect, and are not
        // looked at.
        assert_eq!(
            with(&at("/plain"), &[], &kept(&["lib"], &[], true)).map(|s| s.writes),
            Ok(vec![])
        );
        assert_eq!(
            with(&at("/plain"), &[], &kept(&["gone"], &[], true)).map(|s| s.writes),
            Ok(vec![])
        );

        // A bad one says it is the profile's, and how to take it out.
        let said = |k: &Writes| {
            with(&at("/plain"), &[], k).map_err(|e| (e.obelus(), e.message().to_string()))
        };
        let (obelus, message) = said(&kept(&["gone"], &[], false)).unwrap_err();
        assert_eq!(obelus, "misplaced lantern");
        assert!(
            message.starts_with("profile 'work' has --write-dir gone: "),
            "{message}"
        );
        assert!(
            message.ends_with(
                ". Take it out of the profile with: sv2 profile set work --no-write-dir gone"
            ),
            "{message}"
        );
        // A link out of the workspace, planted after the profile kept it.
        let (obelus, message) = said(&kept(&["out"], &[], false)).unwrap_err();
        assert_eq!(obelus, "trespassing gooseberry");
        assert!(
            message.ends_with("sv2 profile set work --no-write-dir out"),
            "{message}"
        );
        let (obelus, message) = said(&kept(&[], &["plain"], false)).unwrap_err();
        assert_eq!(obelus, "unmoored gondola");
        assert!(
            message.starts_with("profile 'work' has --write-repo plain: "),
            "{message}"
        );
        assert!(
            message.ends_with("sv2 profile set work --no-write-repo plain"),
            "{message}"
        );
        // The command line's say nothing of the profile.
        let e = with(&at("/plain"), &["gone"], &kept(&[], &[], false)).unwrap_err();
        assert!(
            e.message().starts_with("--write-dir gone: "),
            "{}",
            e.message()
        );
        assert!(!e.message().contains("profile"), "{}", e.message());
        let _ = std::fs::remove_dir_all(&scratch);
    }

    /// Makes the files git reads to find a repository, as `git init` and
    /// `git worktree add` leave them: no git is run.
    fn git_init(dir: &Path) {
        std::fs::create_dir_all(dir.join(".git/objects")).unwrap();
        std::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    }

    fn git_worktree(repo: &Path, name: &str, top: &Path) {
        let git_dir = repo.join(".git/worktrees").join(name);
        std::fs::create_dir_all(&git_dir).unwrap();
        std::fs::create_dir_all(top).unwrap();
        std::fs::write(git_dir.join("HEAD"), "ref: refs/heads/x\n").unwrap();
        std::fs::write(git_dir.join("commondir"), "../..\n").unwrap();
        std::fs::write(top.join(".git"), format!("gitdir: {}\n", git_dir.display())).unwrap();
    }

    #[test]
    fn a_session_writes_the_git_repository_it_starts_in() {
        let scratch = scratch_workspace("repo");
        let ws = scratch.join("work");
        let w = ws.to_str().unwrap();
        let at = |d: &str| format!("{w}{d}");
        let repo = ws.join("repo");
        git_init(&repo);
        std::fs::create_dir_all(repo.join("src/deep")).unwrap();
        // A linked worktree nested in .git, and one beside the repository,
        // its gitdir: relative.
        git_worktree(&repo, "nested", &repo.join(".git/trees_/nested"));
        git_worktree(&repo, "beside", &ws.join("beside"));
        std::fs::write(
            ws.join("beside/.git"),
            "gitdir: ../repo/.git/worktrees/beside\n",
        )
        .unwrap();
        std::fs::create_dir_all(ws.join("beside/sub")).unwrap();
        std::fs::create_dir_all(ws.join("plain/sub")).unwrap();
        let writes = |cwd: &str, dirs: &[&str], repos: &[&str]| {
            start_with(cwd, w, dirs, repos, false).map(|s| s.writes)
        };

        // From any directory of the repository: its top, git dir in it.
        for cwd in ["/repo", "/repo/src", "/repo/src/deep", "/repo/.git"] {
            assert_eq!(writes(&at(cwd), &[], &[]), Ok(vec![at("/repo")]), "{cwd}");
        }
        // A linked worktree in .git: the shared git dir holds it, and every
        // worktree nested there, but not the main worktree.
        assert_eq!(
            writes(&at("/repo/.git/trees_/nested"), &[], &[]),
            Ok(vec![at("/repo/.git")])
        );
        // One beside the repository: the worktree and the shared git dir,
        // not the rest of the repository.
        for cwd in ["/beside", "/beside/sub"] {
            assert_eq!(
                writes(&at(cwd), &[], &[]),
                Ok(vec![at("/beside"), at("/repo/.git")]),
                "{cwd}"
            );
        }
        // Outside a repository: the start directory, as before.
        assert_eq!(
            writes(&at("/plain/sub"), &[], &[]),
            Ok(vec![at("/plain/sub")])
        );
        // A .git directory without HEAD is not a repository.
        std::fs::create_dir_all(ws.join("plain/.git")).unwrap();
        assert_eq!(
            writes(&at("/plain/sub"), &[], &[]),
            Ok(vec![at("/plain/sub")])
        );

        // --write-repo: the repository of PATH, from anywhere in it.
        assert_eq!(
            writes(&at("/plain/sub"), &[], &["../../beside/sub"]),
            Ok(vec![at("/plain/sub"), at("/beside"), at("/repo/.git")])
        );
        assert_eq!(
            writes(&at("/plain/sub"), &["."], &[&at("/repo/src")]),
            Ok(vec![at("/plain/sub"), at("/repo")])
        );
        // Refused: not in a repository, or outside the workspace.
        refused(
            start_with(&at("/plain"), w, &[], &["sub"], false),
            "unmoored gondola",
        );
        assert_eq!(
            start_with(&at("/plain"), w, &[], &["sub"], true).map(|s| s.writes),
            Ok(vec![])
        );
        refused(
            start_with(&at("/plain"), w, &[], &["/tmp"], false),
            "trespassing gooseberry",
        );
        refused(
            start_with(&at("/plain"), w, &[], &["nonesuch"], false),
            "misplaced lantern",
        );

        // A repository whose git directory is outside the workspace is
        // refused, by default and with --write-repo; --write-scope=workspace
        // does not look for the repository.
        let away = scratch.join("away");
        git_init(&away);
        std::fs::create_dir_all(ws.join("far")).unwrap();
        std::fs::write(
            ws.join("far/.git"),
            format!("gitdir: {}\n", away.join(".git").display()),
        )
        .unwrap();
        refused(
            writes(&at("/far"), &[], &[]).map(|_| unreachable!()),
            "wandering heron",
        );
        let e = start_with(&at("/far"), w, &[], &[], false).unwrap_err();
        assert_eq!(
            e.message(),
            format!(
                "This directory ('{}') is in a git repository, part of which ('{}') is not in the workspace of profile 'work'. Because the command line uses --write-scope=project sv2 writes the git repository it starts in, which must be in the workspace: move the repository's git directory into the workspace, or add --write-scope=workspace to write the whole workspace",
                at("/far"),
                away.join(".git").canonicalize().unwrap().display()
            )
        );
        refused(
            start_with(&at("/plain"), w, &[], &["../far"], false),
            "errant cormorant",
        );
        assert_eq!(
            start_with(&at("/far"), w, &[], &[], true).map(|s| s.writes),
            Ok(vec![])
        );
        // A shared git dir outside, through commondir.
        let wt = ws.join("far2");
        std::fs::create_dir_all(&wt).unwrap();
        let gd = ws.join("gd");
        std::fs::create_dir_all(&gd).unwrap();
        std::fs::write(gd.join("HEAD"), "x\n").unwrap();
        std::fs::write(
            gd.join("commondir"),
            format!("{}\n", away.join(".git").display()),
        )
        .unwrap();
        std::fs::write(wt.join(".git"), "gitdir: ../gd\n").unwrap();
        refused(
            writes(&at("/far2"), &[], &[]).map(|_| unreachable!()),
            "wandering heron",
        );

        // Broken: a .git file without gitdir:, naming nothing, a FIFO (read
        // without hanging), a commondir naming nothing.
        let broken = |name: &str, obelus: &str| {
            refused(
                start_with(&at(&format!("/{name}")), w, &[], &[], false),
                obelus,
            );
            refused(start_with(w, w, &[], &[name], false), obelus);
        };
        std::fs::create_dir_all(ws.join("b1")).unwrap();
        std::fs::write(ws.join("b1/.git"), "nonsense\n").unwrap();
        broken("b1", "mumbling lighthouse");
        let e = start_with(&at("/b1"), w, &[], &[], false).unwrap_err();
        assert!(
            e.message().ends_with(". Because the command line uses --write-scope=project sv2 must find the git repository it starts in: fix the repository, or add --write-scope=workspace to write the whole workspace"),
            "{}",
            e.message()
        );
        std::fs::create_dir_all(ws.join("b2")).unwrap();
        std::fs::write(ws.join("b2/.git"), "gitdir: gone\n").unwrap();
        broken("b2", "phantom drawbridge");
        std::fs::create_dir_all(ws.join("b3")).unwrap();
        std::fs::write(ws.join("b3/.git"), "gitdir: ../gd3\n").unwrap();
        std::fs::create_dir_all(ws.join("gd3")).unwrap();
        std::fs::write(ws.join("gd3/HEAD"), "x\n").unwrap();
        std::fs::write(ws.join("gd3/commondir"), "gone\n").unwrap();
        broken("b3", "orphaned tugboat");
        std::fs::create_dir_all(ws.join("b4")).unwrap();
        let fifo = std::ffi::CString::new(ws.join("b4/.git").to_str().unwrap()).unwrap();
        // SAFETY: fifo is a NUL-terminated path that outlives the call.
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        // A FIFO is not a file, so the directory is not a repository.
        assert_eq!(writes(&at("/b4"), &[], &[]), Ok(vec![at("/b4")]));
        // A commondir that is a FIFO is refused, not waited on.
        std::fs::create_dir_all(ws.join("b5")).unwrap();
        std::fs::create_dir_all(ws.join("gd5")).unwrap();
        std::fs::write(ws.join("gd5/HEAD"), "x\n").unwrap();
        std::fs::write(ws.join("b5/.git"), "gitdir: ../gd5\n").unwrap();
        let fifo = std::ffi::CString::new(ws.join("gd5/commondir").to_str().unwrap()).unwrap();
        // SAFETY: fifo is a NUL-terminated path that outlives the call.
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        broken("b5", "smudged almanac");
        // A .git link to a FIFO is read without hanging, and refused.
        std::fs::create_dir_all(ws.join("b6")).unwrap();
        std::os::unix::fs::symlink(ws.join("gd5/commondir"), ws.join("b6/.git")).unwrap();
        assert_eq!(writes(&at("/b6"), &[], &[]), Ok(vec![at("/b6")]));

        // Each repository can take two slots.
        let mut repos = Vec::new();
        for i in 0..MAX_WRITE_DIRS / 2 {
            let r = ws.join(format!("r{i}"));
            git_init(&ws.join(format!("m{i}")));
            git_worktree(&ws.join(format!("m{i}")), "w", &r);
            repos.push(r.to_str().unwrap().to_string());
        }
        let repos: Vec<&str> = repos.iter().map(String::as_str).collect();
        assert_eq!(writes(w, &[], &repos[1..]).map(|v| v.len()), Ok(1));
        refused(
            start_with(&at("/plain"), w, &[], &repos, false),
            "overloaded wheelbarrow",
        );
        let _ = std::fs::remove_dir_all(&scratch);
    }

    #[test]
    fn argv_shape() {
        let env = os(&["TERM=xterm"]);
        let v = argv(&env, OsStr::new("/ws"), &Kind::Shell, &os(&["tmux", "new"]));
        assert_eq!(
            v,
            os(&[
                "/usr/bin/env",
                "TERM=xterm",
                &format!("SV_CLIPBOARD_SHIM={CLIPBOARD_SHIM}"),
                &format!("SV_SIMULATOR_HELPER={SIMULATOR_HELPER}"),
                &format!("SV_BROWSER_HELPER={BROWSER_HELPER}"),
                "/bin/bash",
                "-c",
                LAUNCHER,
                "sv2-launch",
                "/ws",
                "shell",
                "tmux",
                "new"
            ])
        );
        // The helper requires an absolute command.
        assert!(v[0].to_str().unwrap().starts_with('/'));
        // iosef goes between the directory and the kind.
        let i = argv_with(&env, OsStr::new("/ws"), true, &Kind::Shell, &os(&["tmux"]));
        assert_eq!(i[9..], os(&["/ws", "iosef", "shell", "tmux"]));
        // The launcher travels on every command line, and sudo logs it.
        // The limit was 16 KB until the simulator of --ios (2026-11-27),
        // and 24 KB until the PATH of later login shells (2026-12-13).
        // It is a tripwire against growth nobody notices, not a bound of
        // the system's, which takes about a megabyte. (Browsers' own code
        // is in their definitions, and travels only with a profile's
        // browser.)
        assert!(LAUNCHER.len() < 28 * 1024, "the launcher has grown large");
        // So does the text of pbcopy and pbpaste.
        assert!(
            CLIPBOARD_SHIM.len() < 4 * 1024,
            "the clipboard shim has grown large"
        );
        // And of sv-simulator and sv-browser.
        assert!(
            SIMULATOR_HELPER.len() < 16 * 1024,
            "sv-simulator has grown large"
        );
        assert!(
            BROWSER_HELPER.len() < 12 * 1024,
            "sv-browser has grown large"
        );
    }

    /// A scratch home and starting directory for running the real launcher
    /// as the current user.
    struct Scratch {
        root: PathBuf,
        home: PathBuf,
        dir: PathBuf,
    }

    impl Scratch {
        fn new(tag: &str) -> Scratch {
            let root =
                std::env::temp_dir().join(format!("sv2-launch-test-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            // Resolved, so that it compares equal to what `pwd` prints.
            std::fs::create_dir_all(&root).unwrap();
            let root = root.canonicalize().unwrap();
            let home = root.join("home");
            let dir = root.join("dir with space");
            std::fs::create_dir_all(&home).unwrap();
            std::fs::create_dir_all(&dir).unwrap();
            Scratch { root, home, dir }
        }

        fn command(&self, v: &[OsString]) -> Command {
            let mut c = Command::new(&v[0]);
            c.args(&v[1..]).env_clear().env("HOME", &self.home);
            c
        }

        /// The launcher as a session gets it, with ARGS.
        fn run(&self, args: &[&str]) -> Output {
            let v = argv(&[], self.dir.as_os_str(), &Kind::Shell, &os(args));
            self.command(&v).stdin(Stdio::null()).output().unwrap()
        }

        fn stdout(&self, args: &[&str]) -> String {
            let out = self.run(args);
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8_lossy(&out.stdout).into_owned()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    /// Arguments arrive exactly as given: no word splitting, no expansion,
    /// no option parsing.
    #[test]
    fn arguments_survive_unchanged() {
        let s = Scratch::new("args");
        let tricky = [
            "/usr/bin/printf",
            "%s\\n",
            "a b",
            "$HOME",
            "`id`",
            "semi;colon",
            "quote'\"",
            "",
            "-l",
            "--",
            "ünï",
            "*",
        ];
        assert_eq!(
            s.stdout(&tricky),
            "a b\n$HOME\n`id`\nsemi;colon\nquote'\"\n\n-l\n--\nünï\n*\n"
        );
    }

    #[test]
    fn starts_in_the_directory_and_passes_the_exit_status_on() {
        let s = Scratch::new("dir");
        assert_eq!(s.stdout(&["/bin/pwd"]).trim_end(), s.dir.to_str().unwrap());
        assert_eq!(s.run(&["/bin/sh", "-c", "exit 7"]).status.code(), Some(7));

        // A directory that is not there is not an error: the session stays
        // where the helper put it.
        let v = argv(
            &[],
            OsStr::new("/nonexistent/sv2"),
            &Kind::Shell,
            &os(&["/bin/pwd"]),
        );
        let out = s.command(&v).current_dir(&s.home).output().unwrap();
        assert!(out.status.success());
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim_end(),
            s.home.to_str().unwrap()
        );
    }

    /// No arguments and piped input: the login shell reads the pipe.
    #[test]
    fn a_shell_without_arguments_reads_piped_input() {
        use std::io::Write;
        let s = Scratch::new("pipe");
        let v = argv(&[], s.dir.as_os_str(), &Kind::Shell, &[]);
        let mut child = s
            .command(&v)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(b"echo piped-$((6*7))\n")
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), "piped-42\n");
    }

    #[test]
    fn the_users_bin_directories_come_first_in_a_login_shell() {
        let s = Scratch::new("path");
        let path = s.stdout(&["/bin/sh", "-c", "printf %s \"$PATH\""]);
        let home = s.home.to_str().unwrap();
        assert!(
            path.starts_with(&format!("{home}/.local/bin:{home}/bin:")),
            "{path}"
        );
        let at = |dir: &str| path.split(':').position(|p| p == dir);
        let system = at("/usr/bin").expect("no /usr/bin in PATH");
        for brew in ["/opt/homebrew", "/usr/local"] {
            if Path::new(brew).join("bin/brew").exists() {
                let brew_bin = at(&format!("{brew}/bin")).expect("Homebrew is not in PATH");
                assert!(brew_bin < system, "Homebrew comes after the system: {path}");
                break;
            }
        }
        // Nothing from the environment this test runs in.
        assert!(!path.contains(".cargo"), "{path}");
    }

    #[test]
    fn a_zshrc_is_written_once() {
        let s = Scratch::new("seed");
        let zshrc = s.home.join(".zshrc");
        s.stdout(&["/usr/bin/true"]);
        assert_eq!(std::fs::read_to_string(&zshrc).unwrap(), "");

        // The user's own: a link that points nowhere is not replaced.
        std::fs::remove_file(&zshrc).unwrap();
        std::os::unix::fs::symlink(s.root.join("nowhere"), &zshrc).unwrap();
        s.stdout(&["/usr/bin/true"]);
        assert!(zshrc.symlink_metadata().unwrap().file_type().is_symlink());
        assert!(!s.root.join("nowhere").exists());
    }

    /// The order of PATH is put back at the end of ~/.zprofile, by the line
    /// sv2 adds there, for a command and for the shell: a file that resets
    /// PATH changes nothing, still runs once, and what it exports arrives.
    #[test]
    fn a_zprofile_that_resets_path_does_not_change_its_order() {
        use std::io::Write;
        let s = Scratch::new("zprofile");
        std::fs::write(
            s.home.join(".zprofile"),
            "export PATH=/usr/bin:/bin\nexport SV_TEST_MARK=\"mine$SV_TEST_MARK\"\n",
        )
        .unwrap();
        let home = s.home.to_str().unwrap();
        let lead = format!("{home}/.local/bin:{home}/bin:");
        let out = s.stdout(&[
            "/bin/sh",
            "-c",
            "printf '%s %s' \"$SV_TEST_MARK\" \"$PATH\"",
        ]);
        assert!(out.starts_with(&format!("mine {lead}")), "{out}");

        let v = argv(&[], s.dir.as_os_str(), &Kind::Shell, &[]);
        let mut child = s
            .command(&v)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(b"printf '%s %s' \"$SV_TEST_MARK\" \"$PATH\"\n")
            .unwrap();
        let out = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
        assert!(out.starts_with(&format!("mine {lead}")), "{out}");
        for brew in ["/opt/homebrew", "/usr/local"] {
            if Path::new(brew).join("bin/brew").exists() {
                let want =
                    format!("{lead}{home}/.local/share/sandvault2/bin:{brew}/bin:{brew}/sbin:");
                assert!(out.contains(&want), "{out}");
                break;
            }
        }
    }

    /// What sv2 adds to ~/.zprofile, counted.
    fn path_lines(home: &Path) -> usize {
        std::fs::read_to_string(home.join(".zprofile"))
            .unwrap_or_default()
            .lines()
            .filter(|l| l.contains(".local/share/sandvault2/zprofile"))
            .count()
    }

    /// A login zsh that the launcher does not start (a pane of herdr or
    /// tmux, `zsh -l`) has the same order of PATH, also when it starts with
    /// nothing in its environment but HOME (TASK-0067).
    #[test]
    fn a_login_shell_started_later_has_the_same_path_order() {
        let s = Scratch::new("later");
        let home = s.home.to_str().unwrap();
        let lead = format!("{home}/.local/bin:{home}/bin:{home}/.local/share/sandvault2/bin:");
        for inner in [
            "/bin/zsh -lc 'printf %s \"$PATH\"'",
            "/usr/bin/env -i HOME=\"$HOME\" /bin/zsh -lc 'printf %s \"$PATH\"'",
        ] {
            let out = s.stdout(&["/bin/sh", "-c", inner]);
            assert!(out.starts_with(&lead), "{inner}: {out}");
            for brew in ["/opt/homebrew", "/usr/local"] {
                if Path::new(brew).join("bin/brew").exists() {
                    let want = format!("{lead}{brew}/bin:{brew}/sbin:");
                    assert!(out.starts_with(&want), "{inner}: {out}");
                    break;
                }
            }
        }
        // Once, however many sessions start.
        assert_eq!(path_lines(&s.home), 1);
    }

    /// The line is added to a ~/.zprofile of the user's, after what is
    /// there, and the file sv2 keeps is put back when it differs.
    #[test]
    fn the_path_line_is_added_to_a_zprofile_that_lacks_it() {
        let s = Scratch::new("pathline");
        let zprofile = s.home.join(".zprofile");
        // No newline at the end: the line must not join the last one.
        std::fs::write(&zprofile, "export SV_TEST_MARK=mine").unwrap();
        let inner = "/bin/zsh -lc 'printf \"%s %s\" \"$SV_TEST_MARK\" \"$PATH\"'";
        let home = s.home.to_str().unwrap();
        let want = format!("mine {home}/.local/bin:");
        assert!(s.stdout(&["/bin/sh", "-c", inner]).starts_with(&want));
        let text = std::fs::read_to_string(&zprofile).unwrap();
        assert!(text.starts_with("export SV_TEST_MARK=mine\n[[ "), "{text}");
        assert!(text.ends_with('\n'), "{text}");
        assert_eq!(path_lines(&s.home), 1);

        // The user's copy replaces the file: the next session adds it again.
        std::fs::write(&zprofile, "export SV_TEST_MARK=mine\n").unwrap();
        assert!(s.stdout(&["/bin/sh", "-c", inner]).starts_with(&want));
        assert_eq!(path_lines(&s.home), 1);

        // sv2's own file, changed in the sandbox, is written again.
        let own = s.home.join(".local/share/sandvault2/zprofile");
        std::fs::write(&own, "export PATH=/usr/bin:/bin\n").unwrap();
        assert!(s.stdout(&["/bin/sh", "-c", inner]).starts_with(&want));
        assert_ne!(
            std::fs::read_to_string(&own).unwrap(),
            "export PATH=/usr/bin:/bin\n"
        );
    }

    /// A line that names sv2's file is the user's to move or turn off, and
    /// a ~/.zprofile that is not a file is left alone.
    #[test]
    fn the_path_line_is_left_as_the_user_has_it() {
        let s = Scratch::new("pathoff");
        let zprofile = s.home.join(".zprofile");
        let off = "# source ~/.local/share/sandvault2/zprofile\n";
        std::fs::write(&zprofile, off).unwrap();
        s.stdout(&["/usr/bin/true"]);
        assert_eq!(std::fs::read_to_string(&zprofile).unwrap(), off);
        // Off for the session's first shell too: every login shell agrees.
        let home = s.home.to_str().unwrap();
        let out = s.stdout(&["/bin/sh", "-c", "printf %s \"$PATH\""]);
        assert!(!out.starts_with(&format!("{home}/.local/bin:")), "{out}");
        assert!(out.contains(&format!(":{home}/.local/bin:")), "{out}");

        std::fs::remove_file(&zprofile).unwrap();
        std::os::unix::fs::symlink(s.root.join("nowhere"), &zprofile).unwrap();
        s.stdout(&["/usr/bin/true"]);
        assert!(zprofile
            .symlink_metadata()
            .unwrap()
            .file_type()
            .is_symlink());
        assert!(!s.root.join("nowhere").exists());
    }

    /// The host user's identity becomes ~/.gitconfig once, when the home
    /// has no git configuration, and is not left in the environment.
    #[test]
    fn the_git_identity_is_written_only_where_there_is_none() {
        let s = Scratch::new("gitconfig");
        let gitconfig = s.home.join(".gitconfig");
        let run = |text: &str, kind: &Kind| {
            let env = [OsString::from(format!("SV_SEED_GITCONFIG={text}"))];
            let v = argv(&env, s.dir.as_os_str(), kind, &os(&["/usr/bin/env"]));
            let out = s.command(&v).stdin(Stdio::null()).output().unwrap();
            String::from_utf8(out.stdout).unwrap()
        };
        // Not in the session that unpacks the user's own files: they may
        // bring a .gitconfig.
        let _ = run(
            "[user]\n\tname = early\n",
            &Kind::Unpack(crate::home::Target::Home),
        );
        assert!(!gitconfig.exists());

        let env = run("[user]\n\tname = \"first\"\n", &Kind::Shell);
        assert!(!env.contains("SV_SEED"), "{env}");
        assert_eq!(
            std::fs::read_to_string(&gitconfig).unwrap(),
            "[user]\n\tname = \"first\"\n"
        );
        let _ = run("[user]\n\tname = second\n", &Kind::Shell);
        assert_eq!(
            std::fs::read_to_string(&gitconfig).unwrap(),
            "[user]\n\tname = \"first\"\n"
        );

        // A home with git's other file gets none.
        std::fs::remove_file(&gitconfig).unwrap();
        std::fs::create_dir_all(s.home.join(".config/git")).unwrap();
        std::fs::write(s.home.join(".config/git/config"), "").unwrap();
        let _ = run("[user]\n\tname = third\n", &Kind::Shell);
        assert!(!gitconfig.exists());
    }

    /// `unpack workspace` unpacks into SV_WORKSPACE, `unpack home` into
    /// the home, and anything else is refused.
    #[test]
    fn unpack_goes_where_it_is_told() {
        use crate::home::Target;
        use std::io::Write;
        let s = Scratch::new("unpack");
        let ws = s.root.join("ws");
        let src = s.root.join("src");
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("AGENTS.md"), "rules\n").unwrap();
        let archive = Command::new("/usr/bin/tar")
            .args(["-c", "-f", "-", "-C"])
            .arg(&src)
            .arg("./AGENTS.md")
            .output()
            .unwrap()
            .stdout;
        let unpack = |kind: &Kind| {
            let v = argv(&[], s.dir.as_os_str(), kind, &[]);
            let mut child = s
                .command(&v)
                .env("SV_WORKSPACE", &ws)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            // The launcher may refuse before it reads.
            let _ = child.stdin.take().unwrap().write_all(&archive);
            child.wait_with_output().unwrap()
        };
        let out = unpack(&Kind::Unpack(Target::Workspace));
        assert!(out.status.success(), "{}", text(&out.stderr));
        assert_eq!(
            std::fs::read_to_string(ws.join("AGENTS.md")).unwrap(),
            "rules\n"
        );
        assert!(!s.home.join("AGENTS.md").exists());

        let out = unpack(&Kind::Unpack(Target::Home));
        assert!(out.status.success(), "{}", text(&out.stderr));
        assert!(s.home.join("AGENTS.md").exists());

        let v: Vec<OsString> = argv(&[], s.dir.as_os_str(), &Kind::Shell, &[])
            .into_iter()
            .map(|w| if w == "shell" { "unpack".into() } else { w })
            .chain([OsString::from("elsewhere")])
            .collect();
        let out = s.command(&v).stdin(Stdio::null()).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    }

    /// `prune` deletes from SV_WORKSPACE what is the same as in the
    /// archive, and the archive's directories that are then empty. What
    /// differs, what is only in the workspace, and what a link leads to
    /// stays.
    #[test]
    fn prune_deletes_only_what_is_the_same() {
        use std::io::Write;
        use std::os::unix::fs::{symlink, PermissionsExt};
        let s = Scratch::new("prune");
        let (ws, src, tmp) = (s.root.join("ws"), s.root.join("src"), s.root.join("tmp"));
        let put = |root: &Path, name: &str, text: &str| {
            let path = root.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        std::fs::create_dir_all(&tmp).unwrap();
        // The user's files, each as it was copied into the workspace...
        let same = [
            "AGENTS.md",
            ".dotfile",
            "-n",
            "a name with spaces é",
            ".claude/settings.json",
            "only/copies/deep",
            "mixed/copy",
            "linked/conf",
        ];
        for name in same {
            put(&src, name, name);
            put(&ws, name, name);
        }
        // ...a directory that is closed to its owner, as tar unpacks it...
        std::fs::set_permissions(src.join("only/copies"), PermissionsExt::from_mode(0o500))
            .unwrap();
        // ...and what is not the same in the workspace: changed (to the
        // same length), another kind either way, and absent.
        put(&src, "changed", "one\n");
        put(&ws, "changed", "two\n");
        put(&src, "now-a-directory", "x");
        put(&ws, "now-a-directory/kept", "x");
        put(&src, "now-a-file/inside", "x");
        put(&ws, "now-a-file", "x");
        put(&src, "absent", "x");
        std::fs::create_dir_all(src.join("empty")).unwrap();
        std::fs::create_dir_all(ws.join("empty")).unwrap();
        // Only in the workspace.
        put(&ws, "mine", "kept\n");
        put(&ws, "mixed/mine", "kept\n");
        put(&ws, ".claude/history", "kept\n");
        // A name of the user's that is a link in the workspace: neither the
        // link nor what it leads to is deleted, file or directory.
        put(&src, "link-to-file", "target\n");
        put(&ws, "target", "target\n");
        symlink("target", ws.join("link-to-file")).unwrap();
        std::fs::rename(ws.join("linked"), ws.join("real")).unwrap();
        symlink("real", ws.join("linked")).unwrap();

        let names: Vec<_> = std::fs::read_dir(&src)
            .unwrap()
            .map(|e| format!("./{}", e.unwrap().file_name().to_str().unwrap()))
            .collect();
        let archive = Command::new("/usr/bin/tar")
            .args(["-c", "-f", "-", "-C"])
            .arg(&src)
            .args(&names)
            .output()
            .unwrap()
            .stdout;
        // So that the scratch directory can be removed.
        std::fs::set_permissions(src.join("only/copies"), PermissionsExt::from_mode(0o700))
            .unwrap();
        let prune = |workspace: Option<&Path>| {
            let v = argv(&[], s.dir.as_os_str(), &Kind::Prune, &[]);
            let mut cmd = s.command(&v);
            if let Some(ws) = workspace {
                cmd.env("SV_WORKSPACE", ws);
            }
            let mut child = cmd
                .env("TMPDIR", &tmp)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            // The launcher may refuse before it reads.
            let _ = child.stdin.take().unwrap().write_all(&archive);
            child.wait_with_output().unwrap()
        };
        let out = prune(Some(&ws));
        assert!(out.status.success(), "{}", text(&out.stderr));

        for gone in [
            "AGENTS.md",
            ".dotfile",
            "-n",
            "a name with spaces é",
            ".claude/settings.json",
            "only",
            "mixed/copy",
            "empty",
        ] {
            assert!(ws.join(gone).symlink_metadata().is_err(), "{gone} stayed");
        }
        let read = |name: &str| std::fs::read_to_string(ws.join(name)).unwrap();
        assert_eq!(read("changed"), "two\n");
        assert_eq!(read("now-a-directory/kept"), "x");
        assert_eq!(read("now-a-file"), "x");
        assert_eq!(read("mine"), "kept\n");
        assert_eq!(read("mixed/mine"), "kept\n");
        assert_eq!(read(".claude/history"), "kept\n");
        assert_eq!(read("target"), "target\n");
        assert_eq!(read("real/conf"), "linked/conf");
        for link in ["link-to-file", "linked"] {
            assert!(ws.join(link).symlink_metadata().unwrap().is_symlink());
        }
        // The number of files, on standard output for sv2 to say; nothing
        // on standard error.
        assert_eq!(text(&out.stdout), "pruned 7\n");
        assert!(out.stderr.is_empty(), "{}", text(&out.stderr));
        // Nothing of the archive is left behind, and no startup file is
        // written into a home that is about to be removed.
        assert!(std::fs::read_dir(&tmp).unwrap().next().is_none());
        assert!(std::fs::read_dir(&s.home).unwrap().next().is_none());

        // Again: there is nothing left that is the same, and nothing said.
        let out = prune(Some(&ws));
        assert!(out.status.success(), "{}", text(&out.stderr));
        assert_eq!(text(&out.stderr), "");
        assert_eq!(read("changed"), "two\n");

        // Without a workspace it deletes nothing, wherever it is.
        let out = prune(None);
        assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
        assert_eq!(read("mine"), "kept\n");
    }

    /// What is not an archive is a failure that deletes nothing and leaves
    /// nothing behind.
    #[test]
    fn prune_of_what_is_no_archive_fails() {
        use std::io::Write;
        let s = Scratch::new("prune-bad");
        let (ws, tmp) = (s.root.join("ws"), s.root.join("tmp"));
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(ws.join("AGENTS.md"), "rules\n").unwrap();
        let v = argv(&[], s.dir.as_os_str(), &Kind::Prune, &[]);
        let mut child = s
            .command(&v)
            .env("SV_WORKSPACE", &ws)
            .env("TMPDIR", &tmp)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(&[b'x'; 4096])
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(!out.status.success(), "{}", text(&out.stderr));
        assert!(ws.join("AGENTS.md").exists());
        assert!(std::fs::read_dir(&tmp).unwrap().next().is_none());
    }

    /// A home that has its ~/.gitconfig does not read the identity, and
    /// that does not end the session. When the launcher piped it in, the
    /// writer could die of SIGPIPE and the session with it, 141 in place of
    /// the command's status (CI, 2026-11-30). More than a pipe holds makes
    /// that certain rather than a race.
    #[test]
    fn an_identity_left_unread_does_not_end_the_session() {
        let s = Scratch::new("gitconfig-unread");
        std::fs::write(s.home.join(".gitconfig"), "mine\n").unwrap();
        let big = format!("[user]\n\tname = {}\n", "x".repeat(256 * 1024));
        let env = [OsString::from(format!("SV_SEED_GITCONFIG={big}"))];
        let v = argv(
            &env,
            s.dir.as_os_str(),
            &Kind::Shell,
            &os(&["/bin/sh", "-c", "echo ran; exit 7"]),
        );
        let out = s.command(&v).stdin(Stdio::null()).output().unwrap();
        assert_eq!(out.status.code(), Some(7), "{}", text(&out.stderr));
        assert_eq!(String::from_utf8_lossy(&out.stdout), "ran\n");
        assert_eq!(
            std::fs::read_to_string(s.home.join(".gitconfig")).unwrap(),
            "mine\n"
        );
    }

    /// git is told that the workspace, and what is in it, is safe; nothing
    /// else, and only through the environment.
    #[test]
    fn the_workspace_is_safe_for_git() {
        let s = Scratch::new("safe");
        let v = argv(
            &[],
            s.dir.as_os_str(),
            &Kind::Shell,
            &os(&["/bin/sh", "-c", "env | grep ^GIT_CONFIG | sort"]),
        );
        let out = s
            .command(&v)
            .env("SV_WORKSPACE", "/Users/sandvault/pat/work")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8(out.stdout).unwrap(),
            "GIT_CONFIG_COUNT=2\n\
             GIT_CONFIG_KEY_0=safe.directory\n\
             GIT_CONFIG_KEY_1=safe.directory\n\
             GIT_CONFIG_VALUE_0=/Users/sandvault/pat/work\n\
             GIT_CONFIG_VALUE_1=/Users/sandvault/pat/work/*\n"
        );
        assert!(!s.home.join(".gitconfig").exists());

        // What an agent's definition set comes first and is kept.
        let env = [
            OsString::from("GIT_CONFIG_COUNT=1"),
            OsString::from("GIT_CONFIG_KEY_0=core.pager"),
            OsString::from("GIT_CONFIG_VALUE_0=cat"),
        ];
        let v = argv(
            &env,
            s.dir.as_os_str(),
            &Kind::Shell,
            &os(&["/bin/sh", "-c", "env | grep ^GIT_CONFIG | sort"]),
        );
        let out = s
            .command(&v)
            .env("SV_WORKSPACE", "/ws")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8(out.stdout).unwrap(),
            "GIT_CONFIG_COUNT=3\n\
             GIT_CONFIG_KEY_0=core.pager\n\
             GIT_CONFIG_KEY_1=safe.directory\n\
             GIT_CONFIG_KEY_2=safe.directory\n\
             GIT_CONFIG_VALUE_0=cat\n\
             GIT_CONFIG_VALUE_1=/ws\n\
             GIT_CONFIG_VALUE_2=/ws/*\n"
        );
    }

    /// A home that cannot be written still gets a session.
    #[test]
    fn a_read_only_home_is_reported_and_does_not_stop_the_session() {
        use std::os::unix::fs::PermissionsExt;
        let s = Scratch::new("readonly");
        std::fs::set_permissions(&s.home, std::fs::Permissions::from_mode(0o500)).unwrap();
        let out = s.run(&["/bin/echo", "ran"]);
        std::fs::set_permissions(&s.home, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), "ran\n");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("could not write"), "{err}");
    }

    /// pbcopy and pbpaste are the sandbox's own: what one session copies,
    /// another pastes, byte for byte, per pasteboard.
    #[test]
    fn pbcopy_and_pbpaste_keep_the_sandboxs_clipboard() {
        let s = Scratch::new("clip");
        let text = "a b\n$HOME `id`\nünï\n\n";
        s.stdout(&["/bin/sh", "-c", "printf %s \"$1\" | pbcopy", "sh", text]);
        assert_eq!(s.stdout(&["pbpaste"]), text);
        assert_eq!(s.stdout(&["pbpaste", "-Prefer", "txt"]), text);
        // Another pasteboard is another file.
        assert_eq!(s.stdout(&["pbpaste", "-pboard", "find"]), "");
        s.stdout(&["/bin/sh", "-c", "echo found | pbcopy -pboard find"]);
        assert_eq!(s.stdout(&["pbpaste", "-pboard", "find"]), "found\n");
        assert_eq!(s.stdout(&["pbpaste"]), text);
        // Only the sandbox user may read it.
        use std::os::unix::fs::PermissionsExt;
        let board = s.home.join(".local/state/sandvault2/clipboard/general");
        let mode = std::fs::metadata(&board).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{mode:o}");
        // What it refuses.
        for bad in [
            &["pbcopy", "-pboard", "secret"][..],
            &["pbcopy", "-Prefer", "txt"][..],
            &["pbpaste", "-x"][..],
            &["pbpaste", "-pboard"][..],
        ] {
            assert_eq!(s.run(bad).status.code(), Some(2), "{bad:?}");
        }
    }

    /// With SV_PBCOPY_DECLINE (sv2 -C, herdr's wrapper), pbcopy reads its
    /// input, writes nothing and fails without a word, so a program that
    /// falls back to OSC 52 when pbcopy fails (herdr) does (#445).
    #[test]
    fn pbcopy_fails_with_sv2_pbcopy_decline() {
        let s = Scratch::new("nocopy");
        s.stdout(&["/bin/sh", "-c", "echo before | pbcopy"]);
        // 1 MiB, more than a pipe holds, under pipefail: the writer must
        // not get SIGPIPE.
        let disabled = |env: &[&str], board: &str| {
            let cmd = format!("/usr/bin/head -c 1048576 /dev/zero | pbcopy {board}; echo $?");
            let v = argv(
                &os(env),
                s.dir.as_os_str(),
                &Kind::Shell,
                &os(&["/bin/bash", "-o", "pipefail", "-c", &cmd]),
            );
            s.command(&v).stdin(Stdio::null()).output().unwrap()
        };
        for board in ["", "-pboard find"] {
            let out = disabled(&["SV_PBCOPY_DECLINE=1"], board);
            assert_eq!(String::from_utf8_lossy(&out.stdout), "1\n", "{board}");
            assert_eq!(String::from_utf8_lossy(&out.stderr), "", "{board}");
        }
        assert_eq!(s.stdout(&["pbpaste"]), "before\n");
        assert_eq!(s.stdout(&["pbpaste", "-pboard", "find"]), "");
        // Empty is unset.
        let out = disabled(&["SV_PBCOPY_DECLINE="], "");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "0\n");
        assert_eq!(s.stdout(&["pbpaste"]).len(), 1048576);
    }

    /// The stand-ins are on PATH after the user's own directories, and put
    /// back when a session changed them.
    #[test]
    fn pbcopy_is_the_shim_unless_the_user_has_one() {
        let s = Scratch::new("shim");
        let dir = s.home.join(".local/share/sandvault2/bin");
        let which = |s: &Scratch| s.stdout(&["/bin/sh", "-c", "command -v pbcopy"]);
        assert_eq!(which(&s).trim_end(), dir.join("pbcopy").to_str().unwrap());
        assert_eq!(
            std::fs::read_link(dir.join("pbpaste")).unwrap(),
            Path::new("pbcopy")
        );

        std::fs::write(dir.join("pbcopy"), "#!/bin/sh\necho changed\n").unwrap();
        std::fs::remove_file(dir.join("pbpaste")).unwrap();
        s.stdout(&["/usr/bin/true"]);
        assert_eq!(
            std::fs::read_to_string(dir.join("pbcopy")).unwrap(),
            CLIPBOARD_SHIM
        );
        assert!(dir.join("pbpaste").symlink_metadata().is_ok());

        use std::os::unix::fs::PermissionsExt;
        let mine = s.home.join("bin/pbcopy");
        std::fs::create_dir_all(mine.parent().unwrap()).unwrap();
        std::fs::write(&mine, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&mine, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(which(&s).trim_end(), mine.to_str().unwrap());
    }

    /// sv-simulator is on PATH in every session, put back when a session
    /// changed it, and in a session that was not given SV_SIMULATORS says
    /// that there is no simulator.
    #[test]
    fn sv_simulator_is_on_path_in_every_session() {
        let s = Scratch::new("svsim");
        let dir = s.home.join(".local/share/sandvault2/bin");
        let which = s.stdout(&["/bin/sh", "-c", "command -v sv-simulator"]);
        assert_eq!(which.trim_end(), dir.join("sv-simulator").to_str().unwrap());
        assert_eq!(
            std::fs::read_to_string(dir.join("sv-simulator")).unwrap(),
            SIMULATOR_HELPER
        );
        std::fs::write(dir.join("sv-simulator"), "#!/bin/sh\necho changed\n").unwrap();
        let v = argv(
            &[OsString::from("SV_PROFILE=work")],
            s.dir.as_os_str(),
            &Kind::Shell,
            &os(&["sv-simulator", "run", "/usr/bin/true"]),
        );
        let out = s.command(&v).stdin(Stdio::null()).output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        let err = text(&out.stderr);
        assert!(
            err.starts_with("Error: the iOS simulator is not available in this session"),
            "{err}"
        );
        assert!(
            err.contains("sv2 profile set work --policy sv2/default-ios"),
            "{err}"
        );
        // Not left in the session's environment.
        let env = s.stdout(&["/usr/bin/env"]);
        assert!(!env.contains("SV_SIMULATOR_HELPER"), "{env}");
    }

    /// What `sv2 clipboard` runs: the stand-in, given standard input or
    /// read from standard output, with no login shell whose startup files
    /// could print into it, and nothing else.
    #[test]
    fn the_clipboard_kind_runs_only_the_stand_in() {
        use std::io::Write;
        let s = Scratch::new("clipkind");
        std::fs::write(
            s.home.join(".zprofile"),
            "echo from-zprofile\necho from-zprofile >&2\n",
        )
        .unwrap();
        let clip = |name: &'static str, input: &[u8]| {
            let v = argv(&[], s.dir.as_os_str(), &Kind::Clipboard(name), &[]);
            let mut c = s
                .command(&v)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            c.stdin.take().unwrap().write_all(input).unwrap();
            c.wait_with_output().unwrap()
        };
        let text = "ünï\n$HOME\n\n";
        let out = clip("pbcopy", text.as_bytes());
        assert!(out.status.success(), "{out:?}");
        assert_eq!(out.stdout, b"");
        let out = clip("pbpaste", b"");
        assert!(out.status.success(), "{out:?}");
        assert_eq!(out.stdout, text.as_bytes());
        assert!(!String::from_utf8_lossy(&out.stderr).contains("zprofile"));
        // A session pastes what sv2 put there, after what its login shell
        // printed: the reason sv2 does not use one.
        assert_eq!(s.stdout(&["pbpaste"]), format!("from-zprofile\n{text}"));

        let out = clip("sh", b"");
        assert_eq!(out.status.code(), Some(2));
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("expected pbcopy or pbpaste"), "{err}");
    }

    impl Scratch {
        /// The launcher asked for an agent whose candidates are `paths`.
        fn agent(&self, native: bool, script: &str, paths: &[&str], args: &[&str]) -> Output {
            let paths: Vec<String> = paths.iter().map(|p| (*p).to_string()).collect();
            let kind = Kind::Agent {
                name: "tool",
                native,
                install_script: script,
                wrapper: "",
                paths: &paths,
            };
            let v = argv(&[], self.dir.as_os_str(), &kind, &os(args));
            self.command(&v).stdin(Stdio::null()).output().unwrap()
        }
    }

    fn text(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }

    #[test]
    fn an_agent_is_the_first_candidate_that_is_a_program() {
        let s = Scratch::new("agent");
        let home = s.home.to_str().unwrap();
        // Not programs: missing, a directory, a file without the execute
        // bit, a name that is not a path.
        std::fs::create_dir_all(s.home.join("adir")).unwrap();
        std::fs::write(s.home.join("plain"), "").unwrap();
        let missing = format!("{home}/missing");
        let adir = format!("{home}/adir");
        let plain = format!("{home}/plain");
        let out = s.agent(
            false,
            "",
            &[&missing, &adir, &plain, "echo", "/bin/echo", "/bin/cat"],
            &["a b", "$HOME", "--", "*"],
        );
        assert_eq!(text(&out.stdout), "a b $HOME -- *\n");
        // The agent starts without a word from sv2.
        assert_eq!(text(&out.stderr), "");
        // The agent's exit status is the session's.
        let out = s.agent(false, "", &["/bin/sh"], &["-c", "exit 9"]);
        assert_eq!(out.status.code(), Some(9));
    }

    /// With a wrapper the wrapper runs, in the login shell's environment,
    /// and is given the program and the arguments unchanged; it decides
    /// what happens next. Without one the program runs itself.
    #[test]
    fn a_wrapper_runs_in_the_programs_place() {
        let s = Scratch::new("wrapper");
        let paths = vec!["/bin/echo".to_string()];
        let run = |wrapper: &str, args: &[&str]| {
            let kind = Kind::Agent {
                name: "tool",
                native: false,
                install_script: "",
                wrapper,
                paths: &paths,
            };
            let v = argv(&[], s.dir.as_os_str(), &kind, &os(args));
            s.command(&v).stdin(Stdio::null()).output().unwrap()
        };
        let wrapper = r#"set -euo pipefail
printf '%s|' "$0" "$PWD" "${PATH%%:*}" >&2
printf '[%s]' "$@" >&2
exec "$@"
"#;
        let out = run(wrapper, &["a b", "$HOME", "*", ""]);
        assert_eq!(text(&out.stdout), "a b $HOME * \n");
        // Only the wrapper's own words: sv2 says nothing.
        let home = s.home.to_str().unwrap();
        let dir = s.dir.to_str().unwrap();
        assert_eq!(
            text(&out.stderr),
            format!("sv2-wrapper-tool|{dir}|{home}/.local/bin|[/bin/echo][a b][$HOME][*][]")
        );
        // It may refuse; its status is the session's, and nothing runs.
        let out = run("echo refused >&2; exit 4", &["x"]);
        assert_eq!(out.status.code(), Some(4));
        assert_eq!(text(&out.stdout), "");
        // An empty wrapper is none.
        let out = run("", &["plain"]);
        assert_eq!(text(&out.stdout), "plain\n");
        assert!(!text(&out.stderr).contains("wrapper"));
    }

    /// What a definition sets with `env` reaches the agent as written,
    /// through the launcher and the login shell.
    #[test]
    fn a_definitions_variables_reach_the_agent() {
        let s = Scratch::new("env");
        let paths = vec!["/bin/sh".to_string()];
        let kind = Kind::Agent {
            name: "tool",
            native: false,
            install_script: "",
            wrapper: "",
            paths: &paths,
        };
        let env = os(&[r#"OPENCODE_PERMISSION={"*":"allow"}"#, "A_SECOND=two words"]);
        let v = argv(
            &env,
            s.dir.as_os_str(),
            &kind,
            &os(&["-c", r#"printf '%s|%s' "$OPENCODE_PERMISSION" "$A_SECOND""#]),
        );
        let out = s.command(&v).stdin(Stdio::null()).output().unwrap();
        assert_eq!(text(&out.stdout), r#"{"*":"allow"}|two words"#);
    }

    /// Text for an agent's system prompt is one argument of several lines.
    /// It reaches the agent as written, through the launcher and the login
    /// shell, and what follows it is still the user's.
    #[test]
    fn text_for_the_system_prompt_reaches_the_agent_as_one_argument() {
        let s = Scratch::new("prompt");
        let told =
            "# A heading\n\n    $SV_BROWSER_ENDPOINT\n- `quoted` \"twice\" 'thrice'; * \\ \u{e9}\n";
        let out = s.agent(
            false,
            "",
            &["/bin/sh"],
            &[
                "-c",
                r#"printf '%s|' "$#" "$@""#,
                "agent",
                "--append-system-prompt",
                told,
                "a b",
            ],
        );
        assert_eq!(
            text(&out.stdout),
            format!("3|--append-system-prompt|{told}|a b|")
        );
    }

    /// A browser definition from its parts, as `sv2` would read it.
    fn browser_def(name: &str, install: &str, start: &str, ready: &str) -> Browser {
        let toml = format!(
            "schema = 1\ndescription = \"d\"\nsummary = \"s\"\n{}[run]\nstart = \"start.sh\"\nready = '{ready}'\n",
            if install.is_empty() {
                ""
            } else {
                "[install.guest]\nscript = \"install.sh\"\n"
            }
        );
        Browser::parse(name, Path::new("/d"), &toml, &|f| {
            Ok(if f == "install.sh" { install } else { start }.to_string())
        })
        .unwrap()
    }

    /// A built-in definition, read without the check for a directory a
    /// sandbox could write, which a checkout in a workspace would fail.
    fn builtin_browser(name: &str) -> Browser {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../browsers")
            .join(name);
        let text = std::fs::read_to_string(dir.join("browser.toml")).unwrap();
        Browser::parse(name, &dir, &text, &|f| {
            std::fs::read_to_string(dir.join(f)).map_err(|e| crate::test_error(e.to_string()))
        })
        .unwrap()
    }

    /// A session of profile "work" with the browser `b` (and the host
    /// program `program`), the environment `env` and a TMPDIR in the
    /// scratch directory, that runs `args`.
    fn browser_session(
        s: &Scratch,
        b: &Browser,
        program: &str,
        env: &[(&str, &str)],
        args: &[&str],
    ) -> Output {
        let mut e = os(&["SV_PROFILE=work"]);
        e.extend(b.session_env(program));
        let v = argv(&e, s.dir.as_os_str(), &Kind::Shell, &os(args));
        let mut c = s.command(&v);
        c.env("TMPDIR", &s.root)
            .env("SV_BROWSER_STATE", s.root.join("state"));
        for (k, v) in env {
            c.env(k, v);
        }
        c.stdin(Stdio::null()).output().unwrap()
    }

    /// `sv-browser run`, asked for its endpoint.
    fn endpoint(s: &Scratch, b: &Browser, program: &str, env: &[(&str, &str)]) -> Output {
        browser_session(
            s,
            b,
            program,
            env,
            &[
                "sv-browser",
                "run",
                "/bin/sh",
                "-c",
                r#"printf %s "$SV_BROWSER_ENDPOINT""#,
            ],
        )
    }

    fn gone(pid: &str) -> bool {
        !Command::new("/bin/kill")
            .args(["-0", pid.trim()])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
    }

    fn leftovers(s: &Scratch) -> bool {
        std::fs::read_dir(&s.root)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("sv2-browser."))
    }

    /// Wait up to five seconds for `done`.
    fn soon(done: impl Fn() -> bool) -> bool {
        for _ in 0..50 {
            if done() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        done()
    }

    /// A fake browser that records `start PROGRAM PID TMPDIR` in `record`
    /// and listens, as it says, on a port of its process ID.
    fn recording_browser(record: &Path) -> Browser {
        let r = record.display();
        browser_def(
            "fake",
            &format!("echo \"install $1\" >> '{r}'; echo installing"),
            &format!(
                "echo \"start $1 $$ $TMPDIR\" >> '{r}'\n: > \"$TMPDIR/storage\"\necho \"it said: ready on 127.0.0.1:$((20000 + $$ % 20000)).\" >&2\nexec /bin/sleep 60"
            ),
            "ready on 127.0.0.1:{port}.",
        )
    }

    /// The `start` lines of `record`, as PROGRAM PID TMPDIR.
    fn starts(record: &Path) -> Vec<(String, String, String)> {
        std::fs::read_to_string(record)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                let f: Vec<&str> = l.splitn(4, ' ').collect();
                (f[0] == "start").then(|| (f[1].into(), f[2].into(), f[3].into()))
            })
            .collect()
    }

    #[test]
    fn a_browser_is_started_for_one_command_and_stopped_after_it() {
        let s = Scratch::new("browser");
        let record = s.root.join("record");
        let b = recording_browser(&record);
        // No browser starts with the session.
        let out = browser_session(&s, &b, "/host/program", &[], &["/usr/bin/true"]);
        assert!(out.status.success(), "{}", text(&out.stderr));
        assert!(!record.exists());
        let out = endpoint(&s, &b, "/host/program", &[]);
        assert!(out.status.success(), "{}", text(&out.stderr));
        let (program, pid, tmp) = starts(&record).pop().unwrap();
        let port = 20000 + pid.parse::<u32>().unwrap() % 20000;
        assert_eq!(text(&out.stdout), format!("http://127.0.0.1:{port}"));
        let err = text(&out.stderr);
        assert!(
            err.contains(&format!(
                "sv-browser: fake listens at http://127.0.0.1:{port} for /bin/sh"
            )),
            "{err}"
        );
        // What the install script says is the user's to see.
        assert!(err.contains("installing"), "{err}");
        // Both scripts got the host's program; the start script a TMPDIR
        // of its own, in the browser's directory.
        let lines = std::fs::read_to_string(&record).unwrap();
        assert!(lines.starts_with("install /host/program\n"), "{lines}");
        assert_eq!(program, "/host/program");
        assert!(
            tmp.starts_with(s.root.join("sv2-browser.").to_str().unwrap())
                && tmp.ends_with("/tmp/"),
            "{tmp}"
        );
        // Stopped, and its directory removed with what it kept there, by
        // the time the command's sv-browser has ended.
        assert!(gone(&pid), "the browser is still running");
        assert!(!leftovers(&s), "the browser's directory is still there");

        // The command's exit status is sv-browser's; a command killed by a
        // signal leaves nothing either.
        for (script, code) in [("exit 7", 7), ("kill -9 $$", 137)] {
            let out = browser_session(
                &s,
                &b,
                "",
                &[],
                &["sv-browser", "run", "/bin/sh", "-c", script],
            );
            assert_eq!(out.status.code(), Some(code), "{}", text(&out.stderr));
            let (_, pid, _) = starts(&record).pop().unwrap();
            assert!(gone(&pid), "{script}: the browser is still running");
            assert!(
                !leftovers(&s),
                "{script}: the browser's directory is still there"
            );
        }

        // SV_NO_BROWSER_INSTALL: the install script does not run.
        std::fs::remove_file(&record).unwrap();
        let out = endpoint(&s, &b, "", &[("SV_NO_BROWSER_INSTALL", "1")]);
        assert!(out.status.success(), "{}", text(&out.stderr));
        let lines = std::fs::read_to_string(&record).unwrap();
        assert!(lines.starts_with("start  "), "{lines}");
        assert!(!lines.contains("install"), "{lines}");
    }

    /// Two commands at once have a browser each: two processes, two
    /// ports, two directories, and neither is left.
    #[test]
    fn two_commands_at_once_have_browsers_of_their_own() {
        let s = Scratch::new("two");
        let record = s.root.join("record");
        let b = recording_browser(&record);
        let both = r#"one() { sv-browser run /bin/sh -c 'echo "$SV_BROWSER_ENDPOINT"; /bin/sleep 1'; }
            one > "$1/a" & one > "$1/b"; wait"#;
        let root = s.root.to_str().unwrap();
        let out = browser_session(&s, &b, "", &[], &["/bin/sh", "-c", both, "sh", root]);
        assert!(out.status.success(), "{}", text(&out.stderr));
        let a = std::fs::read_to_string(s.root.join("a")).unwrap();
        let bb = std::fs::read_to_string(s.root.join("b")).unwrap();
        assert!(a.starts_with("http://127.0.0.1:"), "{a}");
        assert!(bb.starts_with("http://127.0.0.1:"), "{bb}");
        assert_ne!(a, bb);
        let started = starts(&record);
        assert_eq!(started.len(), 2, "{started:?}");
        assert_ne!(started[0].1, started[1].1);
        assert_ne!(started[0].2, started[1].2);
        for (_, pid, _) in &started {
            assert!(gone(pid), "a browser is still running");
        }
        assert!(!leftovers(&s));
    }

    /// sv-browser sent TERM passes it to the command and stops the
    /// browser; killed outright, its watcher stops the browser soon after.
    #[test]
    fn a_signal_to_sv_browser_stops_the_browser() {
        let s = Scratch::new("signal");
        let record = s.root.join("record");
        let b = recording_browser(&record);
        let term = r#"sv-browser run /bin/sleep 30 & p=$!
            while [ ! -s "$1" ]; do /bin/sleep 0.1; done; /bin/sleep 0.5
            kill -TERM $p; wait $p; echo $?"#;
        let out = browser_session(
            &s,
            &b,
            "",
            &[],
            &["/bin/sh", "-c", term, "sh", record.to_str().unwrap()],
        );
        assert_eq!(text(&out.stdout), "143\n", "{}", text(&out.stderr));
        let (_, pid, _) = starts(&record).pop().unwrap();
        assert!(gone(&pid), "the browser is still running");
        assert!(!leftovers(&s), "the browser's directory is still there");

        std::fs::remove_file(&record).unwrap();
        // The command outlives sv-browser, and would keep the session's
        // output open until it ends: so not on that output.
        let kill = r#"sv-browser run /bin/sleep 3 >/dev/null 2>&1 & p=$!
            while [ ! -s "$1" ]; do /bin/sleep 0.1; done; /bin/sleep 0.5
            kill -KILL $p"#;
        let out = browser_session(
            &s,
            &b,
            "",
            &[],
            &["/bin/sh", "-c", kill, "sh", record.to_str().unwrap()],
        );
        assert!(out.status.success(), "{}", text(&out.stderr));
        let (_, pid, _) = starts(&record).pop().unwrap();
        assert!(soon(|| gone(&pid)), "the browser is still running");
        assert!(
            soon(|| !leftovers(&s)),
            "the browser's directory is still there"
        );
    }

    /// A browser that writes to its directory as it stops (Chrome writes
    /// its profile) still leaves nothing behind.
    #[test]
    fn a_browser_that_writes_as_it_stops_leaves_nothing() {
        let s = Scratch::new("lingering");
        let b = browser_def(
            "slow",
            "",
            "trap '/bin/sleep 0.3; /bin/mkdir -p \"$TMPDIR/profile/late\"; exit 0' TERM\n\
             echo 'on 127.0.0.1:4343' >&2\n\
             while :; do /bin/sleep 0.1; done",
            "on 127.0.0.1:{port}",
        );
        let out = endpoint(&s, &b, "", &[]);
        assert_eq!(
            text(&out.stdout),
            "http://127.0.0.1:4343",
            "{}",
            text(&out.stderr)
        );
        assert!(!leftovers(&s), "the browser's directory is still there");
        // And it stays gone.
        std::thread::sleep(std::time::Duration::from_millis(1500));
        assert!(!leftovers(&s), "the browser's directory came back");
    }

    /// A browser that has stopped by itself before its command ends
    /// (Google Chrome does when its last window closes) leaves nothing
    /// either.
    #[test]
    fn a_browser_that_stopped_first_leaves_nothing() {
        let s = Scratch::new("stopped");
        let b = browser_def(
            "brief",
            "",
            "echo 'on 127.0.0.1:4444' >&2; /bin/sleep 0.3; exit 0",
            "on 127.0.0.1:{port}",
        );
        let out = browser_session(&s, &b, "", &[], &["sv-browser", "run", "/bin/sleep", "1"]);
        assert!(out.status.success(), "{}", text(&out.stderr));
        assert!(!leftovers(&s), "the browser's directory is still there");
    }

    /// The built-in chrome starts the newest of Playwright's headless
    /// shells in the home, by number.
    #[test]
    fn chrome_prefers_the_newest_headless_shell_in_the_home() {
        use std::os::unix::fs::PermissionsExt;
        let s = Scratch::new("headless");
        let shell_at = |revision: &str, port: &str| {
            let dir = s.home.join(format!(
                "Library/Caches/ms-playwright/chromium_headless_shell-{revision}/chrome-headless-shell-mac-arm64"
            ));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("chrome-headless-shell");
            std::fs::write(
                &path,
                format!("#!/bin/sh\necho 'DevTools listening on ws://127.0.0.1:{port}/devtools/browser/x' >&2\nexec /bin/sleep 60\n"),
            )
            .unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        // 1000 is newer than 999, though it sorts before it; a directory
        // that is not a revision is not looked at.
        shell_at("999", "2999");
        shell_at("1000", "3000");
        shell_at("zzz", "4000");
        let chrome = builtin_browser("chrome");
        // Its install script finds the shell and installs nothing.
        let out = endpoint(&s, &chrome, "/nonexistent/npx", &[]);
        assert_eq!(
            text(&out.stdout),
            "http://127.0.0.1:3000",
            "{}",
            text(&out.stderr)
        );
        let err = text(&out.stderr);
        assert!(!err.contains("installing"), "{err}");
        assert!(!err.contains("using Google Chrome"), "{err}");
    }

    /// The built-in moli and moli-lite: the one in the sandbox home, with
    /// --layout and without it, no color in its log, and storage in the
    /// browser's TMPDIR.
    #[test]
    fn moli_is_the_one_in_the_home() {
        use std::os::unix::fs::PermissionsExt;
        let s = Scratch::new("moli");
        let moli = builtin_browser("moli");
        let no_install = [("SV_NO_BROWSER_INSTALL", "1")];

        // None in the home, and none to be installed: the command does
        // not run.
        let out = endpoint(&s, &moli, "", &no_install);
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(text(&out.stdout), "");
        assert!(
            text(&out.stderr).contains("the browser moli did not start"),
            "{}",
            text(&out.stderr)
        );

        // A stand-in that says where it listens as Moli does, colors
        // included unless NO_COLOR is set.
        let record = s.root.join("record");
        let bin = s.home.join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let path = bin.join("moli");
        std::fs::write(
            &path,
            format!(
                "#!/bin/sh\nprintf '%s|%s|%s\\n' \"$*\" \"$NO_COLOR\" \"$TMPDIR\" > '{}'\n\
                 printf '2026-12-01T00:00:00Z \\033[32m INFO\\033[0m protocol server listening addr=127.0.0.1:5151\\n' >&2\n\
                 exec /bin/sleep 60\n",
                record.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        // moli has layout, moli-lite the same program without it.
        for (b, args) in [
            (&moli, "serve --layout --host 127.0.0.1 --port 0"),
            (
                &builtin_browser("moli-lite"),
                "serve --host 127.0.0.1 --port 0",
            ),
        ] {
            let out = endpoint(&s, b, "", &no_install);
            assert_eq!(
                text(&out.stdout),
                "http://127.0.0.1:5151",
                "{}",
                text(&out.stderr)
            );
            let line = std::fs::read_to_string(&record).unwrap();
            let fields: Vec<&str> = line.trim_end().split('|').collect();
            assert_eq!(fields[0], args, "{}", b.name);
            assert_eq!(fields[1], "1", "NO_COLOR");
            assert!(fields[2].ends_with("/tmp/"), "{}", fields[2]);
            assert!(!leftovers(&s), "the browser's directory is still there");
        }
    }

    #[test]
    fn a_browser_that_does_not_start_runs_no_command() {
        let s = Scratch::new("nobrowser");
        let run = |start: &str| {
            let b = browser_def("fake", "", start, "on {port}");
            browser_session(
                &s,
                &b,
                "",
                &[],
                &["sv-browser", "run", "/bin/echo", "the command ran"],
            )
        };
        // It ends without saying where it listens.
        let out = run("echo 'no display' >&2; exit 1");
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(text(&out.stdout), "");
        let err = text(&out.stderr);
        assert!(
            err.contains(
                "Error: the browser fake did not start; the last it said: (stagestruck walrus)"
            ),
            "{err}"
        );
        assert!(err.contains("no display"), "{err}");
        // It says nothing at all.
        let out = run("exit 0");
        assert_eq!(out.status.code(), Some(1));
        assert!(text(&out.stderr).contains("did not start, and said nothing"));
        assert!(!leftovers(&s));
    }

    /// sv-browser is on PATH in every session, put back when a session
    /// changed it, and in a session of a profile without a browser says
    /// how to give it one, and runs nothing.
    #[test]
    fn sv_browser_without_a_browser_names_the_profile_command() {
        let s = Scratch::new("svbrowser");
        let dir = s.home.join(".local/share/sandvault2/bin");
        let which = s.stdout(&["/bin/sh", "-c", "command -v sv-browser"]);
        assert_eq!(which.trim_end(), dir.join("sv-browser").to_str().unwrap());
        assert_eq!(
            std::fs::read_to_string(dir.join("sv-browser")).unwrap(),
            BROWSER_HELPER
        );
        std::fs::write(dir.join("sv-browser"), "#!/bin/sh\necho changed\n").unwrap();
        let v = argv(
            &[OsString::from("SV_PROFILE=work")],
            s.dir.as_os_str(),
            &Kind::Shell,
            &os(&["sv-browser", "run", "/bin/echo", "the command ran"]),
        );
        let out = s.command(&v).stdin(Stdio::null()).output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(text(&out.stdout), "");
        let err = text(&out.stderr);
        assert!(
            err.starts_with("Error: profile 'work' has no browser"),
            "{err}"
        );
        assert!(
            err.contains("sv2 profile set work --browser=BROWSER"),
            "{err}"
        );
        // Not left in the session's environment.
        let env = s.stdout(&["/usr/bin/env"]);
        assert!(!env.contains("SV_BROWSER_HELPER"), "{env}");
        // Without a command, or with one it does not know: usage.
        for args in [&["sv-browser"][..], &["sv-browser", "start"][..]] {
            let out = s.run(args);
            assert_eq!(out.status.code(), Some(2), "{args:?}");
            assert!(text(&out.stderr).contains("usage: sv-browser run COMMAND"));
        }
    }

    /// A profile whose policy has the simulator's rule: the launcher
    /// installs iosef (not here: SV_NO_IOSEF_INSTALL), and makes, boots
    /// and deletes no simulator. The session runs with nothing of
    /// SV_IOS_SIMULATOR_UDID, with the word and without it.
    #[test]
    fn the_simulators_policy_makes_no_simulator() {
        let s = Scratch::new("ios");
        for iosef in [true, false] {
            let v = argv_with(
                &[],
                s.dir.as_os_str(),
                iosef,
                &Kind::Shell,
                &os(&[
                    "/bin/sh",
                    "-c",
                    r#"printf '%s' "${SV_IOS_SIMULATOR_UDID-unset}""#,
                ]),
            );
            let out = s
                .command(&v)
                .env("SV_NO_IOSEF_INSTALL", "1")
                // Never the account's own Xcode preferences.
                .env("SV_XCODE_DEFAULTS_DOMAIN", s.root.join("xcode"))
                .stdin(Stdio::null())
                .output()
                .unwrap();
            assert!(out.status.success(), "{}", text(&out.stderr));
            assert_eq!(text(&out.stdout), "unset");
            assert_eq!(text(&out.stderr), "", "{iosef}");
        }
        // Nothing in the launcher runs simctl: no session start creates,
        // boots or deletes a simulator.
        assert!(!LAUNCHER.contains("simctl"));
        assert!(!LAUNCHER.contains("SV_IOS_SIMULATOR_UDID"));
    }

    /// --test-simulators: a session of a profile with the simulator sets
    /// Xcode's IDEMaxParallelTestingSimulators to SV_TEST_SIMULATORS, and
    /// deletes it when sv2 gives none, leaving the domain's other keys. Here
    /// in a plist of the scratch directory, not the account's preferences.
    #[test]
    fn the_test_simulators_limit_is_set_and_removed() {
        let s = Scratch::new("test-sims");
        let domain = s.root.join("xcode");
        let plist = s.root.join("xcode.plist");
        // defaults VERB DOMAIN ARGS...
        let defaults = |args: &[&str]| {
            Command::new("/usr/bin/defaults")
                .arg(args[0])
                .arg(&domain)
                .args(&args[1..])
                .output()
                .unwrap()
        };
        let key = "IDEMaxParallelTestingSimulators";
        let read = || {
            let out = defaults(&["read", key]);
            out.status
                .success()
                .then(|| text(&out.stdout).trim().to_string())
        };
        let out = defaults(&["write", "IDECustomDerivedDataLocation", ".DerivedData"]);
        assert!(out.status.success(), "{}", text(&out.stderr));
        // The session sees nothing of the variables.
        let session = |env: &[(&str, &str)], iosef: bool| {
            let v = argv_with(
                &[],
                s.dir.as_os_str(),
                iosef,
                &Kind::Shell,
                &os(&[
                    "/bin/sh",
                    "-c",
                    r#"printf '%s %s' "${SV_TEST_SIMULATORS-unset}" "${SV_XCODE_DEFAULTS_DOMAIN-unset}""#,
                ]),
            );
            let mut c = s.command(&v);
            c.env("SV_NO_IOSEF_INSTALL", "1")
                .env("SV_XCODE_DEFAULTS_DOMAIN", &domain)
                .stdin(Stdio::null());
            for (k, val) in env {
                c.env(k, val);
            }
            let out = c.output().unwrap();
            assert!(out.status.success(), "{}", text(&out.stderr));
            if iosef {
                assert_eq!(text(&out.stdout), "unset unset");
            }
            text(&out.stderr)
        };

        assert_eq!(session(&[("SV_TEST_SIMULATORS", "1")], true), "");
        assert_eq!(read().as_deref(), Some("1"));
        // An integer, as Xcode reads it.
        let dump = Command::new("/usr/bin/plutil")
            .args(["-extract", key, "raw", "-expect", "integer"])
            .arg(&plist)
            .output()
            .unwrap();
        assert_eq!(text(&dump.stdout).trim(), "1", "{}", text(&dump.stderr));
        assert_eq!(session(&[("SV_TEST_SIMULATORS", "3")], true), "");
        assert_eq!(read().as_deref(), Some("3"));
        // Not a number: said, and left as it was.
        let err = session(&[("SV_TEST_SIMULATORS", "0")], true);
        assert!(err.contains("SV_TEST_SIMULATORS is '0'"), "{err}");
        assert_eq!(read().as_deref(), Some("3"));
        // Only for a profile with the simulator: without the word, nothing
        // is done.
        assert_eq!(session(&[], false), "");
        assert_eq!(read().as_deref(), Some("3"));
        // No setting: deleted, and Xcode's own number applies. The other
        // keys stay. Again with nothing to delete: quiet.
        assert_eq!(session(&[], true), "");
        assert_eq!(read(), None);
        assert_eq!(session(&[], true), "");
        assert_eq!(read(), None);
        let out = defaults(&["read", "IDECustomDerivedDataLocation"]);
        assert_eq!(text(&out.stdout).trim(), ".DerivedData");
    }

    #[test]
    fn iosef_needs_a_kind_after_it() {
        // The launcher wants a KIND after it, and no longer knows the word
        // of --ios.
        for words in [&["iosef"][..], &["ios", "/usr/bin/xcrun", "shell"][..]] {
            let out = Command::new("/bin/bash")
                .args(["-c", LAUNCHER, "sv2-launch", "/"])
                .args(words)
                .env_clear()
                .env("HOME", "/nonexistent")
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(2), "{words:?}");
        }
    }

    #[test]
    fn a_missing_agent_is_installed_only_when_asked() {
        let s = Scratch::new("native");
        let home = s.home.to_str().unwrap();
        let tool = format!("{home}/.local/bin/tool");
        let install = r#"mkdir -p "$HOME/.local/bin"
printf '#!/bin/sh\necho "tool ran: $*"\n' > "$HOME/.local/bin/tool"
chmod +x "$HOME/.local/bin/tool"
echo "installer says hello" >&2
"#;

        // Not asked: nothing is installed, and nothing runs.
        let out = s.agent(false, install, &[&tool], &["x"]);
        assert_eq!(out.status.code(), Some(127));
        assert_eq!(text(&out.stdout), "");
        assert!(text(&out.stderr).contains("tool is not installed in this sandbox"));
        assert!(!Path::new(&tool).exists());
        // Asked, with no installer: the same.
        assert_eq!(s.agent(true, "", &[&tool], &[]).status.code(), Some(127));

        // An installer that fails stops the session with its status.
        let out = s.agent(true, "echo broken >&2; exit 3", &[&tool], &["x"]);
        assert_eq!(out.status.code(), Some(3));
        assert_eq!(text(&out.stdout), "");
        // One that succeeds without producing the program is reported.
        let out = s.agent(true, "true", &[&tool], &["x"]);
        assert_eq!(out.status.code(), Some(127));
        assert!(text(&out.stderr).contains("none of these exists"));

        // Asked: installed, then run with the arguments.
        let out = s.agent(true, install, &[&tool], &["one", "two words"]);
        assert_eq!(text(&out.stdout), "tool ran: one two words\n");
        let err = text(&out.stderr);
        assert!(err.contains("installing tool in the sandbox home"), "{err}");
        assert!(err.contains("installer says hello"), "{err}");

        // Present now: the installer is not run again.
        let out = s.agent(true, "echo again >&2; exit 5", &[&tool], &["x"]);
        assert_eq!(text(&out.stdout), "tool ran: x\n");
        assert!(!text(&out.stderr).contains("again"));
    }

    #[test]
    fn the_launcher_checks_its_list_of_paths() {
        let s = Scratch::new("paths");
        let bash = |args: &[&str]| {
            Command::new("/bin/bash")
                .args(["-c", LAUNCHER, "sv2-launch", "/"])
                .args(args)
                .env_clear()
                .env("HOME", &s.home)
                .output()
                .unwrap()
                .status
                .code()
        };
        // A count that is not a number, is zero, or exceeds what follows.
        assert_eq!(bash(&["agent", "tool", "0", "", ""]), Some(2));
        assert_eq!(
            bash(&["agent", "tool", "0", "", "", "x", "/bin/echo"]),
            Some(2)
        );
        assert_eq!(bash(&["agent", "tool", "0", "", "", "0"]), Some(2));
        // "probe" is no longer a kind: sv2 does not ask a sandbox what it has.
        assert_eq!(bash(&["probe", "1", "/bin/echo"]), Some(2));
        assert_eq!(
            bash(&["agent", "tool", "0", "", "", "3", "/bin/echo", "x"]),
            Some(2)
        );
        // The count separates paths from arguments: "/bin/cat" is an
        // argument here, not a candidate.
        let out = Command::new("/bin/bash")
            .args([
                "-c",
                LAUNCHER,
                "sv2-launch",
                "/",
                "agent",
                "tool",
                "0",
                "",
                "",
            ])
            .args(["1", "/bin/echo", "/bin/cat"])
            .env_clear()
            .env("HOME", &s.home)
            .output()
            .unwrap();
        assert_eq!(text(&out.stdout), "/bin/cat\n");
    }

    #[test]
    fn the_launcher_refuses_what_it_does_not_know() {
        let s = Scratch::new("usage");
        let bash = |args: &[&str]| {
            Command::new("/bin/bash")
                .args(["-c", LAUNCHER, "sv2-launch"])
                .args(args)
                .env_clear()
                .env("HOME", &s.home)
                .output()
                .unwrap()
        };
        assert_eq!(bash(&[]).status.code(), Some(2));
        assert_eq!(bash(&["/"]).status.code(), Some(2));
        let out = bash(&["/", "claude", "/bin/echo", "ran"]);
        assert_eq!(out.status.code(), Some(2));
        assert_eq!(String::from_utf8_lossy(&out.stdout), "");
    }
}

#[cfg(test)]
#[path = "shell/tests/sv_simulator.rs"]
mod sv_simulator_tests;

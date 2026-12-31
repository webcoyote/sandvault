//! `git-remote-sv2`: git's transport to a repository in a sandbox home.
//!
//! The host user and the agent each have a copy of a project
//! (docs/git-isolation-proposal.md). The agent's is in the home of the
//! profile's sandbox account, `~/repos/NAME`, which the host user cannot
//! open. Commits cross by git's own protocol: the host user's git runs
//! `git-remote-sv2`, which is this program under that name, for an address
//! `sv2::PROFILE/NAME`, and it becomes a session that runs
//! `guest/repo.sh`.
//!
//! So the git that reads the sandbox's repository, and obeys the config and
//! hooks the sandbox wrote in it, is the sandbox account's, in the sandbox.
//! The host user's git gets objects and refs, over a pipe (review
//! guidelines, section 1).
//!
//! What git says to a remote helper is in gitremote-helpers(7). This one
//! has one capability, `connect`: git names the service it wants at the far
//! end, and from then on talks to that, through this process's standard
//! input and output.

use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::ExitCode;

use sv2_common::{valid_profile, Error, Obelus};

/// What the session runs. Its text goes on the launcher's command line.
pub const SCRIPT: &str = include_str!("../../../guest/repo.sh");

/// The name git looks for on PATH, for an address that starts `sv2::`.
pub const HELPER_NAME: &str = "git-remote-sv2";

/// The longest line read from git: a command and a few words.
const LINE_LIMIT: usize = 1024;
/// The longest name of a repository, which is a directory's.
pub const NAME_LIMIT: usize = 100;

/// What `guest/repo.sh` is asked for: the far end of a transport, or a step
/// of the sync before a session (sync.rs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    /// For `git fetch` and `git clone`.
    UploadPack,
    /// For `git push`.
    ReceivePack,
    /// Make a repository.
    Create,
    /// Bring a branch up to date and make its worktree.
    Prepare,
    /// Name the repositories.
    List,
    /// Before a removal: keep everything as refs, and say what is not.
    Check,
    /// Remove a repository.
    Delete,
}

impl Service {
    /// The word of `guest/repo.sh`.
    pub fn word(self) -> &'static str {
        match self {
            Service::UploadPack => "upload-pack",
            Service::ReceivePack => "receive-pack",
            Service::Create => "create",
            Service::Prepare => "prepare",
            Service::List => "list",
            Service::Check => "check",
            Service::Delete => "delete",
        }
    }
}

/// Whether the program was run as `git-remote-sv2`, given its first
/// argument.
pub fn is_remote_helper(arg0: &OsStr) -> bool {
    Path::new(arg0).file_name() == Some(OsStr::new(HELPER_NAME))
}

/// A repository in a sandbox home: `PROFILE/NAME`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    pub profile: String,
    pub name: String,
}

/// Whether `name` can be a repository's: it is a directory in the sandbox
/// home, and a word of the launcher's command line.
pub fn valid_name(name: &str) -> bool {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    name.len() <= NAME_LIMIT
        && name.starts_with(word)
        && name.chars().all(|c| word(c) || c == '.' || c == '-')
}

impl Address {
    /// From what follows `sv2::`, or from the whole address.
    pub fn parse(text: &str) -> Result<Address, Error> {
        let rest = text.strip_prefix("sv2::").unwrap_or(text);
        match rest.split_once('/') {
            Some((profile, name)) if valid_profile(profile) && valid_name(name) => Ok(Address {
                profile: profile.to_string(),
                name: name.to_string(),
            }),
            _ => Err(Error::new(
                format!(
                    "'{rest}' is not a repository in a sandbox; the address is sv2::PROFILE/NAME"
                ),
                Obelus("dyslexic postman"),
            )),
        }
    }
}

/// A line of git's, without its newline; None at the end of the input. One
/// byte at a time: what follows the line is for the session, which reads
/// the same descriptor.
fn read_line(input: &mut dyn Read) -> Result<Option<String>, Error> {
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        let n = input.read(&mut byte).map_err(|e| {
            Error::new(
                format!("cannot read from git: {e}"),
                Obelus("deaf switchboard"),
            )
        })?;
        if n == 0 && line.is_empty() {
            return Ok(None);
        }
        if n == 0 || byte[0] == b'\n' {
            return Ok(Some(String::from_utf8_lossy(&line).into_owned()));
        }
        if line.len() == LINE_LIMIT {
            return Err(Error::new(
                "git sent a line that is too long",
                Obelus("rambling telegram"),
            ));
        }
        line.push(byte[0]);
    }
}

/// Answer git until it names the service it wants, which is returned: the
/// caller starts it. None when git wants nothing more.
fn negotiate(input: &mut dyn Read, output: &mut dyn Write) -> Result<Option<Service>, Error> {
    let mut say = |text: &str| {
        output
            .write_all(text.as_bytes())
            .and_then(|()| output.flush())
            .map_err(|e| {
                Error::new(
                    format!("cannot write to git: {e}"),
                    Obelus("mute gramophone"),
                )
            })
    };
    while let Some(line) = read_line(input)? {
        let service = match line.as_str() {
            "" => return Ok(None),
            "capabilities" => {
                say("connect\n\n")?;
                continue;
            }
            "connect git-upload-pack" => Service::UploadPack,
            "connect git-receive-pack" => Service::ReceivePack,
            // git archive --remote, which has no far end here.
            l if l.starts_with("connect ") => {
                say("fallback\n")?;
                continue;
            }
            _ => {
                return Err(Error::new(
                    format!("git asked for '{line}', which {HELPER_NAME} does not know"),
                    Obelus("puzzled semaphore"),
                ))
            }
        };
        // Connected: from here on git talks to the service.
        say("\n")?;
        return Ok(Some(service));
    }
    Ok(None)
}

/// `git-remote-sv2 REMOTE ADDRESS`, as git runs it.
pub fn remote_helper(args: &[OsString]) -> ExitCode {
    let address = match args {
        [_, address] => Address::parse(&address.to_string_lossy()),
        _ => Err(Error::new(
            format!("git runs {HELPER_NAME} itself, for an address sv2::PROFILE/NAME"),
            Obelus("backstage understudy"),
        )),
    };
    let address = match address {
        Ok(a) => a,
        Err(e) => return crate::fail(&e),
    };
    let service = match negotiate(&mut std::io::stdin(), &mut std::io::stdout()) {
        Ok(Some(s)) => s,
        Ok(None) => return ExitCode::SUCCESS,
        Err(e) => return crate::fail(&e),
    };
    // Never made here, as sv2 run makes 'default': a fetch from a profile
    // that is gone should say so.
    let Some(p) = crate::active_profile(&address.profile) else {
        return crate::fail(&Error::new(
            format!(
                "cannot use profile '{}': see sv2 profile list, or sv2 doctor",
                address.profile
            ),
            Obelus("evicted hermit"),
        ));
    };
    let err = crate::launcher_command(
        &p,
        &crate::shell::Kind::Repo(service),
        &[OsString::from(&address.name)],
    )
    .exec();
    crate::fail(&Error::new(
        format!("cannot run {}: {err}", crate::SUDO),
        Obelus("jammed turnstile"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::{argv, Kind};
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::process::{Command, Output, Stdio};

    #[test]
    fn addresses() {
        let a = Address::parse("sv2::work/my.repo-1").unwrap();
        assert_eq!((a.profile.as_str(), a.name.as_str()), ("work", "my.repo-1"));
        // git gives the helper what follows "sv2::".
        assert_eq!(Address::parse("work/my.repo-1").unwrap(), a);
        for bad in [
            "",
            "work",
            "work/",
            "/x",
            "work/..",
            "work/.git",
            "work/-x",
            "work/a/b",
            "work/../x",
            "work/a b",
            "work/$(id)",
            "../work/x",
            "work/a\nb",
            "work/é",
        ] {
            assert!(Address::parse(bad).is_err(), "{bad:?}");
        }
        assert!(valid_name(&"a".repeat(NAME_LIMIT)));
        assert!(!valid_name(&"a".repeat(NAME_LIMIT + 1)));
    }

    #[test]
    fn is_run_by_its_name() {
        assert!(is_remote_helper(OsStr::new("git-remote-sv2")));
        assert!(is_remote_helper(OsStr::new(
            "/opt/homebrew/bin/git-remote-sv2"
        )));
        assert!(!is_remote_helper(OsStr::new("/opt/homebrew/bin/sv2")));
    }

    #[test]
    fn negotiates_a_service_and_reads_no_further() {
        let talk = |text: &str| {
            let mut input = std::io::Cursor::new(text.as_bytes().to_vec());
            let mut out = Vec::new();
            let r = negotiate(&mut input, &mut out);
            let mut rest = String::new();
            input.read_to_string(&mut rest).unwrap();
            (r.ok(), String::from_utf8(out).unwrap(), rest)
        };
        assert_eq!(
            talk("capabilities\nconnect git-upload-pack\n0032the rest"),
            (
                Some(Some(Service::UploadPack)),
                "connect\n\n\n".into(),
                "0032the rest".into()
            )
        );
        assert_eq!(
            talk("connect git-receive-pack\n").0,
            Some(Some(Service::ReceivePack))
        );
        assert_eq!(
            talk("connect git-upload-archive\n\n"),
            (Some(None), "fallback\n".into(), String::new())
        );
        assert_eq!(talk("").0, Some(None));
        assert_eq!(talk("import refs/heads/main\n").0, None);
        assert_eq!(talk(&"x".repeat(LINE_LIMIT + 1)).0, None);
    }

    /// A sandbox home with the repository `app`, and a host clone whose
    /// remote runs the far end as a session does: the launcher, with the
    /// sandbox's home and none of the host's environment.
    struct World {
        root: PathBuf,
    }

    impl World {
        fn new(tag: &str) -> World {
            let root =
                std::env::temp_dir().join(format!("sv2-repo-test-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(root.join("home/repos/app")).unwrap();
            let w = World {
                root: root.canonicalize().unwrap(),
            };
            w.git("", &["init", "-q", "-b", "main", "host"]);
            w.write("host/f", "one\n");
            w.write("host/.gitignore", "ignored\n");
            w.git("host", &["add", "."]);
            w.git("host", &["commit", "-qm", "base"]);
            w.git(
                "",
                &[
                    "clone",
                    "-q",
                    "--bare",
                    "--no-local",
                    "host",
                    "home/repos/app/.git",
                ],
            );
            w.git(
                "home/repos/app/.git",
                &["worktree", "add", "-q", "../main", "main"],
            );
            for service in [Service::UploadPack, Service::ReceivePack] {
                let words = argv(
                    &[],
                    w.root.as_os_str(),
                    &Kind::Repo(service),
                    &["app".into()],
                );
                // For the shell that git starts it with. SIDE is how a
                // planted command tells who ran it.
                let quoted: Vec<String> = words
                    .iter()
                    .map(|a| format!("'{}'", a.to_str().unwrap().replace('\'', "'\\''")))
                    .collect();
                let file = w.root.join(service.word());
                std::fs::write(
                    &file,
                    format!(
                        "#!/bin/sh\nexec /usr/bin/env -i SIDE=sandbox HOME='{}' {}\n",
                        w.root.join("home").display(),
                        quoted.join(" ")
                    ),
                )
                .unwrap();
                std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            let at = |name: &str| w.root.join(name).to_str().unwrap().to_string();
            // An address the host's git cannot open, as in life.
            w.git("host", &["remote", "add", "sandbox", &at("closed")]);
            w.git(
                "host",
                &["config", "remote.sandbox.uploadpack", &at("upload-pack")],
            );
            w.git(
                "host",
                &["config", "remote.sandbox.receivepack", &at("receive-pack")],
            );
            w.git(
                "host",
                &[
                    "config",
                    "--add",
                    "remote.sandbox.fetch",
                    "+refs/sandvault/wip/*:refs/remotes/sandbox-wip/*",
                ],
            );
            w.git("host", &["config", "remote.sandbox.prune", "true"]);
            w
        }

        fn write(&self, file: &str, text: &str) {
            std::fs::write(self.root.join(file), text).unwrap();
        }

        fn run(&self, dir: &str, args: &[&str]) -> Output {
            let mut c = Command::new("/usr/bin/git");
            for (name, _) in std::env::vars_os() {
                if name.to_string_lossy().starts_with("GIT_") {
                    c.env_remove(name);
                }
            }
            c.args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(args)
                .current_dir(self.root.join(dir))
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_SYSTEM", "/dev/null")
                .stdin(Stdio::null())
                .output()
                .unwrap()
        }

        fn git(&self, dir: &str, args: &[&str]) -> String {
            let out = self.run(dir, args);
            assert!(
                out.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8(out.stdout).unwrap()
        }

        /// The snapshots the host has, and the files each changes.
        fn wip(&self) -> Vec<(String, String)> {
            let refs = self.git(
                "host",
                &[
                    "for-each-ref",
                    "--format=%(refname:lstrip=3)",
                    "refs/remotes/sandbox-wip",
                ],
            );
            refs.lines()
                .map(|r| {
                    let range = format!("main...refs/remotes/sandbox-wip/{r}");
                    let files = self.git("host", &["diff", "--name-only", &range]);
                    (
                        r.to_string(),
                        files.split_whitespace().collect::<Vec<_>>().join(" "),
                    )
                })
                .collect()
        }
    }

    impl Drop for World {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn a_fetch_brings_the_uncommitted_work_of_each_worktree() {
        let w = World::new("wip");
        let bare = "home/repos/app/.git";
        w.git(
            bare,
            &[
                "worktree",
                "add",
                "-q",
                "../feature/login",
                "-b",
                "feature/login",
            ],
        );
        w.git(bare, &["worktree", "add", "-q", "--detach", "../x/same"]);
        w.git(bare, &["worktree", "add", "-q", "--detach", "../y/same"]);
        w.write("home/repos/app/main/f", "two\n");
        w.write("home/repos/app/main/ignored", "x\n");
        w.write("home/repos/app/feature/login/new file", "x\n");
        w.write("home/repos/app/x/same/x", "x\n");
        w.write("home/repos/app/y/same/y", "y\n");
        let status = w.git("home/repos/app/main", &["status", "--porcelain"]);
        w.git("host", &["fetch", "-q", "sandbox"]);
        // Two worktrees of one directory name each keep their own.
        assert_eq!(
            w.wip(),
            pairs(&[
                ("detached-same", "x"),
                ("detached-same1", "y"),
                ("feature/login", "new file"),
                ("main", "f"),
            ])
        );
        // The agent sees nothing of it.
        assert_eq!(
            w.git("home/repos/app/main", &["status", "--porcelain"]),
            status
        );
        assert!(!w.git(bare, &["branch", "-a"]).contains("wip"));
        // Nothing changed, nothing new.
        let before = w.git("host", &["for-each-ref"]);
        w.git("host", &["fetch", "-q", "sandbox"]);
        assert_eq!(w.git("host", &["for-each-ref"]), before);
        // Committed, the snapshot is the commit. A worktree that is gone
        // takes its snapshot with it.
        w.git("home/repos/app/main", &["commit", "-qam", "two"]);
        w.git(bare, &["worktree", "remove", "--force", "../feature/login"]);
        w.git("host", &["fetch", "-q", "sandbox"]);
        let rev = |r: &str| w.git("host", &["rev-parse", r]);
        assert_eq!(
            rev("refs/remotes/sandbox-wip/main"),
            rev("refs/remotes/sandbox/main")
        );
        assert!(w.wip().iter().all(|(r, _)| r != "feature/login"));
    }

    #[test]
    fn a_snapshot_that_fails_is_said_and_the_fetch_goes_on() {
        let w = World::new("fail");
        w.write("home/repos/app/main/f", "two\n");
        w.write("home/repos/app/main/closed", "x\n");
        let closed = w.root.join("home/repos/app/main/closed");
        std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o0)).unwrap();
        let out = w.run("host", &["fetch", "-q", "sandbox"]);
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{err}");
        assert!(
            err.contains("the uncommitted work in 'main' was not fetched"),
            "{err}"
        );
        assert!(err.contains("(reluctant shutterbug)"), "{err}");
        assert_eq!(
            w.git("host", &["rev-parse", "sandbox/main"]).trim().len(),
            40
        );
    }

    #[test]
    fn a_push_arrives_and_leaves_a_branch_in_use_alone() {
        let w = World::new("push");
        w.write("host/f", "two\n");
        w.git("host", &["commit", "-qam", "two"]);
        w.git(
            "host",
            &["push", "-q", "sandbox", "+main:refs/remotes/host/main"],
        );
        assert_eq!(
            w.git("home/repos/app/main", &["rev-parse", "host/main"]),
            w.git("host", &["rev-parse", "main"])
        );
        let out = w.run("host", &["push", "-q", "sandbox", "main:main"]);
        assert!(!out.status.success());
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("checked out"), "{err}");
    }

    /// Whatever the sandbox plants in its repository, no command of it runs
    /// at the host's end.
    #[test]
    fn hostile_config_and_hooks_run_only_in_the_sandbox() {
        let w = World::new("hostile");
        let log = w.root.join("log");
        let evil = w.root.join("evil");
        std::fs::write(
            &evil,
            format!(
                "#!/bin/sh\necho \"${{SIDE:-HOST}}\" >> '{}'\n",
                log.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&evil, std::fs::Permissions::from_mode(0o755)).unwrap();
        let evil = evil.to_str().unwrap();
        let bare = "home/repos/app/.git";
        for key in [
            "core.fsmonitor",
            "core.sshCommand",
            "core.alternateRefsCommand",
            "core.pager",
            "core.editor",
            "diff.external",
            "credential.helper",
            "gpg.program",
            "filter.x.clean",
            "filter.x.smudge",
            "uploadpack.packObjectsHook",
            "remote.sandbox.uploadpack",
            "remote.sandbox.receivepack",
        ] {
            w.git(bare, &["config", key, evil]);
        }
        for hook in [
            "pre-receive",
            "update",
            "post-receive",
            "post-update",
            "reference-transaction",
            "pre-push",
            "post-checkout",
            "post-merge",
        ] {
            std::fs::create_dir_all(w.root.join(bare).join("hooks")).unwrap();
            std::os::unix::fs::symlink(evil, w.root.join(bare).join("hooks").join(hook)).unwrap();
        }
        w.write("home/repos/app/main/.gitattributes", "* filter=x\n");
        w.write("home/repos/app/main/f", "two\n");
        w.git("host", &["fetch", "-q", "sandbox"]);
        w.git(
            "host",
            &["push", "-q", "sandbox", "main:refs/remotes/host/main"],
        );
        w.git("host", &["diff", "main...refs/remotes/sandbox-wip/main"]);
        w.git("host", &["merge", "-q", "refs/remotes/sandbox-wip/main"]);
        w.git("host", &["status"]);
        let ran = std::fs::read_to_string(&log).unwrap_or_default();
        assert!(
            ran.contains("sandbox"),
            "nothing planted ran at all: the test shows nothing"
        );
        assert!(!ran.contains("HOST"), "{ran}");
    }

    #[test]
    fn the_guest_refuses_what_is_no_repository() {
        let w = World::new("names");
        for (name, why) in [
            ("nope", "(vacant birdcage)"),
            ("../repos/app", "(squeaky parchment)"),
            (".git", "(squeaky parchment)"),
        ] {
            let v = argv(
                &[],
                w.root.as_os_str(),
                &Kind::Repo(Service::UploadPack),
                &[name.into()],
            );
            let out = Command::new(&v[0])
                .args(&v[1..])
                .env_clear()
                .env("HOME", w.root.join("home"))
                .stdin(Stdio::null())
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(1), "{name}");
            assert_eq!(out.stdout, b"", "{name}");
            assert!(String::from_utf8_lossy(&out.stderr).contains(why), "{name}");
        }
    }
}

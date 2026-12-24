//! `launch NAME -- ARGV`: run ARGV as the profile's sandbox user, in that
//! user's own launchd domain, under the profile's sandbox.
//!
//! Stage 1 (this process, root, started by sudo) looks the profile up in the
//! registry and re-executes the installed helper through
//! `/bin/launchctl asuser <uid>`. Stage 2 (root, now in `user/<uid>`) becomes
//! the sandbox user, resets the environment, and executes
//! `/usr/bin/sandbox-exec -D SV_TAG=... -f <profile> ARGV`. Every step is an
//! `exec`, so the session's exit status is the helper's.
//!
//! `sv2` makes the session's ID and passes it (`session ID`), so that it can
//! write down which session is which before the session starts; the helper
//! takes only a well-formed one. It is `SV_SESSION_ID` in the session and
//! part of the tag of every denial the session's sandbox logs
//! (sv2_common::PROFILE_PARAM_TAG).
//!
//! ARGV is a vector from end to end; no shell parses it here. The helper
//! takes no path and no environment from the caller: anything `sv2` wants set
//! or changed inside the session, it expresses in ARGV, where it runs as the
//! sandbox user.

use std::ffi::OsString;
use std::os::unix::process::CommandExt;
use std::process::Command;

use sv2_common::{
    account_name, home_path, tag_params, valid_host_user, valid_profile, valid_session_id,
    valid_write_dir, workspace_path, Error, Obelus, HELPER_PATH, LAUNCH_SESSION, LAUNCH_WRITE,
    MAX_WRITE_DIRS, PROFILE_PARAM_WRITE,
};

use crate::ops::{self, Caller};
use crate::registry::{State, MAX_ID, MIN_ID};
use crate::sys::{self, Res};

pub const STAGE2: &str = "stage2";

/// What a session is given besides its command: the words that stand
/// between the profile's name (or, in stage 2, the account's details) and
/// `--`.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Session<'a> {
    /// Its ID, after `session`: a UUID that `sv2` made
    /// (sv2_common::valid_session_id).
    pub id: &'a str,
    /// The directories it may write in the workspace, each after `write`.
    /// None: the whole workspace.
    pub writes: Vec<&'a str>,
}

impl Session<'_> {
    /// The words again, for stage 2.
    fn words(&self) -> Vec<&str> {
        let mut words = vec![LAUNCH_SESSION, self.id];
        words.extend(self.writes.iter().flat_map(|dir| [LAUNCH_WRITE, dir]));
        words
    }

    /// Each directory is the workspace or below it, and there are not too
    /// many.
    fn check_writes(&self, workspace: &str) -> Res<()> {
        if self.writes.len() > MAX_WRITE_DIRS {
            return Err(Error::new(
                format!("a session can be given at most {MAX_WRITE_DIRS} directories to write in"),
                Obelus("overstuffed satchel"),
            ));
        }
        match self.writes.iter().find(|d| !valid_write_dir(d, workspace)) {
            Some(dir) => Err(Error::new(
                format!("cannot let a session write '{dir}': it is not a directory in the workspace {workspace}"),
                Obelus("wandering signpost"),
            )),
            None => Ok(()),
        }
    }

    /// `-D SV_WRITE_0=DIR ...` for sandbox-exec: each directory, or the
    /// whole workspace when there are none.
    fn write_params(&self, workspace: &str) -> Vec<String> {
        let dirs: Vec<&str> = if self.writes.is_empty() {
            vec![workspace]
        } else {
            self.writes.clone()
        };
        dirs.iter()
            .enumerate()
            .flat_map(|(i, d)| ["-D".to_string(), format!("{PROFILE_PARAM_WRITE}{i}={d}")])
            .collect()
    }
}

/// Split `session ID [write DIR]... -- ARGV...`. Returns the session's
/// words and what follows `--`, which must be something. The ID must be
/// well-formed.
fn split_at_dashes(rest: &[OsString]) -> Option<(Session<'_>, &[OsString])> {
    let word = |i: usize| rest.get(i).and_then(|a| a.to_str());
    if word(0) != Some(LAUNCH_SESSION) {
        return None;
    }
    let id = word(1).filter(|id| valid_session_id(id))?;
    let mut session = Session {
        id,
        writes: Vec::new(),
    };
    let mut i = 2;
    while word(i) == Some(LAUNCH_WRITE) {
        session.writes.push(word(i + 1)?);
        i += 2;
    }
    if word(i) != Some("--") {
        return None;
    }
    (rest.len() > i + 1).then(|| (session, &rest[i + 1..]))
}

pub fn split_launch_args(args: &[OsString]) -> Res<(&str, Session<'_>, &[OsString])> {
    // The caller's obelus: each place that finds the arguments wrong.
    let usage = |o: Obelus| {
        Error::new(
            "usage: launch NAME session UUID [write DIR]... -- COMMAND [ARGS...]",
            o,
        )
    };
    let name = args
        .first()
        .and_then(|a| a.to_str())
        .ok_or_else(|| usage(Obelus("intrepid griffin")))?;
    let (session, argv) =
        split_at_dashes(&args[1..]).ok_or_else(|| usage(Obelus("pensive crankshaft")))?;
    check_command(&argv[0])?;
    Ok((name, session, argv))
}

/// The command is the first argument after `sandbox-exec -f FILE`, so one
/// that starts with `-` would be read as a sandbox-exec option (`-p` replaces
/// the profile). Requiring an absolute path rules that out and keeps `PATH`
/// out of the choice of program.
fn check_command(cmd: &OsString) -> Res<()> {
    if cmd.as_encoded_bytes().first() == Some(&b'/') {
        Ok(())
    } else {
        Err(sv2_common::Error::new(
            "the command must be an absolute path",
            Obelus("sassy wombat"),
        ))
    }
}

pub fn stage1(caller: &Caller, args: &[OsString]) -> Res<()> {
    let (profile, session, argv) = split_launch_args(args)?;
    if !valid_profile(profile) {
        return Err(sv2_common::Error::new(
            format!("invalid profile name '{profile}'"),
            Obelus("intrepid saxophone"),
        ));
    }
    // Shared, and deliberately inherited by stage 2: `profile-remove` takes
    // the lock exclusively, so it waits until this session's process is the
    // sandbox user and can be found and killed.
    let lock = ops::lock(false)?;
    let reg = ops::load_registry()?;
    ops::reject_sandbox_caller(&reg, caller)?;
    let entry = reg.find(caller.uid, profile).ok_or_else(|| {
        sv2_common::Error::new(
            format!("no profile named '{profile}'; run: sv2 profile add {profile}"),
            Obelus("tousled compass"),
        )
    })?;
    if entry.state != State::Active {
        return Err(sv2_common::Error::new(
            format!(
                "profile '{profile}' is {}; run: sv2 profile {} {profile}",
                entry.state.as_str(),
                if entry.state == State::Adding {
                    "add"
                } else {
                    "remove"
                }
            ),
            Obelus("hapless teacup"),
        ));
    }
    // No session on files that are missing or that another version wrote:
    // the sudoers file and sshd drop-in from `install`, and this profile's
    // sandbox file. Nor on a sandbox file that leaves a port of this Mac's
    // sshd open.
    ops::check_installed_files()?;
    ops::check_profile_file(&entry.host_user, &entry.profile)?;
    ops::check_ssh_ports_closed(&entry.host_user, &entry.profile)?;
    session.check_writes(&workspace_path(&entry.host_user, &entry.profile))?;
    lock.keep_across_exec()?;

    let err = Command::new("/bin/launchctl")
        .arg("asuser")
        .arg(entry.id.to_string())
        .arg(HELPER_PATH)
        .arg(STAGE2)
        .arg(entry.id.to_string())
        .arg(&entry.host_user)
        .arg(&entry.profile)
        .args(session.words())
        .arg("--")
        .args(argv)
        .env_clear()
        .current_dir("/")
        .exec();
    Err(sv2_common::Error::new(
        format!("cannot run /bin/launchctl: {err}"),
        Obelus("contrite rutabaga"),
    ))
}

pub struct Stage2Args<'a> {
    pub id: u32,
    pub host_user: &'a str,
    pub profile: &'a str,
    pub session: Session<'a>,
    pub argv: &'a [OsString],
}

/// `ID HOST_USER PROFILE session UUID [write DIR]... -- ARGV...`. Stage 2 is only reachable by root (the
/// sudoers line covers `call` alone), but it still checks what it is given.
pub fn parse_stage2_args(args: &[OsString]) -> Res<Stage2Args<'_>> {
    // The caller's obelus: each check of the arguments has its own.
    let bad = |o: Obelus| Error::new("stage2: bad arguments", o);
    if args.len() < 7 {
        return Err(bad(Obelus("hasty croquet")));
    }
    let (session, argv) =
        split_at_dashes(&args[3..]).ok_or_else(|| bad(Obelus("perplexed cormorant")))?;
    let id_str = args[0]
        .to_str()
        .ok_or_else(|| bad(Obelus("fretful barnacle")))?;
    if id_str.is_empty() || !id_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad(Obelus("pensive bagpipe")));
    }
    let id: u32 = id_str.parse().map_err(|_| bad(Obelus("puzzled parsnip")))?;
    let host_user = args[1]
        .to_str()
        .ok_or_else(|| bad(Obelus("peckish flagon")))?;
    let profile = args[2]
        .to_str()
        .ok_or_else(|| bad(Obelus("perplexed meerkat")))?;
    if !(MIN_ID..=MAX_ID).contains(&id) || !valid_host_user(host_user) || !valid_profile(profile) {
        return Err(bad(Obelus("earnest basilisk")));
    }
    check_command(&argv[0])?;
    session.check_writes(&workspace_path(host_user, profile))?;
    Ok(Stage2Args {
        id,
        host_user,
        profile,
        session,
        argv,
    })
}

/// The whole environment of a session. Nothing is inherited. The names are
/// the ones sv gives its sessions, so a script reads one name under either.
pub fn session_env(
    account: &str,
    host_user: &str,
    profile: &str,
    session_id: &str,
    tmpdir: Option<&str>,
) -> Vec<(&'static str, String)> {
    let mut env = vec![
        ("HOME", home_path(account)),
        ("USER", account.to_string()),
        ("LOGNAME", account.to_string()),
        ("SHELL", "/bin/zsh".to_string()),
        ("PATH", "/usr/bin:/bin:/usr/sbin:/sbin".to_string()),
        ("SV_HOST_USER", host_user.to_string()),
        ("SV_PROFILE", profile.to_string()),
        ("SV_WORKSPACE", workspace_path(host_user, profile)),
        ("SV_SESSION_ID", session_id.to_string()),
    ];
    if let Some(t) = tmpdir {
        env.push(("TMPDIR", t.to_string()));
    }
    env
}

pub fn stage2(args: &[OsString]) -> Res<()> {
    let a = parse_stage2_args(args)?;
    let account = account_name(a.host_user, a.profile);
    let sb = ops::profile_file(a.host_user, a.profile);
    let workspace = workspace_path(a.host_user, a.profile);

    // From here on this process is the sandbox user; the account must have
    // the UID the registry recorded, or the name and the ID disagree.
    match sys::passwd_by_name(&account) {
        Some(pw) if pw.uid == a.id => {}
        _ => {
            return Err(sv2_common::Error::new(
                format!("account {account} does not have UID {}", a.id),
                Obelus("solemn lozenge"),
            ))
        }
    }
    sys::become_user(a.id, a.id, &account)?;
    // The per-user temp dir is created on demand for the UID that asks, so
    // ask only now.
    let tmpdir = sys::user_temp_dir();

    // As the sandbox user, so a workspace or home the user has replaced with
    // something odd costs root nothing.
    if std::env::set_current_dir(&workspace).is_err()
        && std::env::set_current_dir(home_path(&account)).is_err()
    {
        std::env::set_current_dir("/").map_err(|e| {
            sv2_common::Error::new(format!("chdir /: {e}"), Obelus("persnickety alpaca"))
        })?;
    }

    let id = a.session.id;
    let mut cmd = Command::new("/usr/bin/sandbox-exec");
    cmd.args(a.session.write_params(&workspace))
        .args(tag_params(a.host_user, a.profile, id))
        .arg("-f")
        .arg(&sb)
        .args(a.argv)
        .env_clear();
    for (k, v) in session_env(&account, a.host_user, a.profile, id, tmpdir.as_deref()) {
        cmd.env(k, v);
    }
    // The session suspends its own programs as it likes.
    sys::restore_terminal_stops();
    // Releases the registry lock inherited from stage 1, and anything else.
    sys::close_inherited_fds();
    let err = cmd.exec();
    Err(sv2_common::Error::new(
        format!("cannot run /usr/bin/sandbox-exec: {err}"),
        Obelus("solemn gazebo"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(v: &[&str]) -> Vec<OsString> {
        v.iter().map(OsString::from).collect()
    }

    const ID: &str = "0A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D";

    /// `v` with `session ID` after its first `at` words: what sv2 passes.
    fn with_id(v: &[&str], at: usize) -> Vec<OsString> {
        let mut v = v.to_vec();
        if v.len() >= at {
            v.splice(at..at, [LAUNCH_SESSION, ID]);
        }
        os(&v)
    }

    /// Stage 1's arguments, with the session's ID.
    fn launch(v: &[&str]) -> Vec<OsString> {
        with_id(v, 1)
    }

    /// Stage 2's.
    fn stage2(v: &[&str]) -> Vec<OsString> {
        with_id(v, 3)
    }

    fn with_writes<'a>(writes: Vec<&'a str>) -> Session<'a> {
        Session { id: ID, writes }
    }

    #[test]
    fn launch_args() {
        let a = launch(&["work", "--", "/bin/zsh", "-l"]);
        let (name, session, argv) = split_launch_args(&a).unwrap();
        assert_eq!((name, session), ("work", with_writes(vec![])));
        assert_eq!(argv, &os(&["/bin/zsh", "-l"])[..]);

        // The words that may come before "--", and only there.
        let a = launch(&["work", "write", "/a", "write", "b c", "--", "/bin/zsh"]);
        let (_, session, argv) = split_launch_args(&a).unwrap();
        assert_eq!(session, with_writes(vec!["/a", "b c"]));
        assert_eq!(
            session.words(),
            [LAUNCH_SESSION, ID, "write", "/a", "write", "b c"]
        );
        assert_eq!(argv, &os(&["/bin/zsh"])[..]);
        let a = launch(&["work", "write", "--", "--", "/bin/zsh"]);
        assert_eq!(split_launch_args(&a).unwrap().1.writes, ["--"]);
        let a = launch(&["work", "--", "/bin/echo", "write", "/a"]);
        assert_eq!(split_launch_args(&a).unwrap().1, with_writes(vec![]));

        // Arguments are passed through untouched, including a later "--".
        let a = launch(&["work", "--", "/bin/echo", "--", "a b", "$HOME", ""]);
        let (_, _, argv) = split_launch_args(&a).unwrap();
        assert_eq!(argv, &os(&["/bin/echo", "--", "a b", "$HOME", ""])[..]);

        for bad in [
            &[][..],
            &["work"][..],
            &["work", "--"][..],
            &["work", "/bin/zsh"][..],
            &["--", "work", "/bin/zsh"][..],
            // The word of sv2 run --ios, which the simulator's policy
            // replaced.
            &["work", "ios", "--", "/bin/zsh"][..],
            &["work", "other", "--", "/bin/zsh"][..],
            &["work", "-D", "--", "/bin/zsh"][..],
            &["work", "write", "--", "/bin/zsh"][..],
            &["work", "write"][..],
            &["work", "write", "/a", "ios", "--", "/bin/zsh"][..],
            &["work", "write", "/a", "/b", "--", "/bin/zsh"][..],
        ] {
            assert!(split_launch_args(&launch(bad)).is_err(), "{bad:?}");
        }
    }

    /// `sandbox-exec -f FILE -p '(allow default)' /bin/zsh` would run the
    /// session under a profile of the caller's choosing.
    #[test]
    fn command_cannot_be_a_sandbox_exec_option() {
        for cmd in ["-p", "-f", "-D", "--", "zsh", "./zsh", ""] {
            let a = launch(&["work", "--", cmd, "(version 1)(allow default)", "/bin/zsh"]);
            assert!(split_launch_args(&a).is_err(), "stage 1 accepted {cmd:?}");
            let a = stage2(&["600", "pat", "work", "--", cmd, "/bin/zsh"]);
            assert!(parse_stage2_args(&a).is_err(), "stage 2 accepted {cmd:?}");
        }
    }

    #[test]
    fn stage2_args() {
        let a = stage2(&["600", "pat", "work", "--", "/bin/zsh"]);
        let p = parse_stage2_args(&a).unwrap();
        assert_eq!((p.id, p.host_user, p.profile), (600, "pat", "work"));
        assert_eq!(p.argv, &os(&["/bin/zsh"])[..]);
        assert_eq!(p.session, with_writes(vec![]));
        let ws = "/Users/sandvault/pat/work";
        let sub = "/Users/sandvault/pat/work/repo";
        let a = stage2(&[
            "600", "pat", "work", "write", ws, "write", sub, "--", "/bin/zsh",
        ]);
        let p = parse_stage2_args(&a).unwrap();
        assert_eq!(p.session.writes, [ws, sub]);

        for bad in [
            &["0", "pat", "work", "--", "/bin/zsh"][..],
            &["501", "pat", "work", "--", "/bin/zsh"][..],
            &["+600", "pat", "work", "--", "/bin/zsh"][..],
            &["600", "../x", "work", "--", "/bin/zsh"][..],
            &["600", "pat", "a-b", "--", "/bin/zsh"][..],
            &["600", "pat", "work", "/bin/zsh", "x"][..],
            &["600", "pat", "work", "--"][..],
            &["600", "pat", "work", "ios", "--", "/bin/zsh"][..],
            &["600", "pat", "work", "yes", "--", "/bin/zsh"][..],
            // Only the workspace of the profile, and below.
            &[
                "600",
                "pat",
                "work",
                "write",
                "/Users/sandvault/pat/other",
                "--",
                "/bin/zsh",
            ][..],
            &[
                "600",
                "pat",
                "work",
                "write",
                "/Users/sandvault/pat/work/../other",
                "--",
                "/bin/zsh",
            ][..],
            &["600", "pat", "work", "write", "/tmp", "--", "/bin/zsh"][..],
            &["600", "pat", "work", "write", "repo", "--", "/bin/zsh"][..],
        ] {
            assert!(parse_stage2_args(&stage2(bad)).is_err(), "{bad:?}");
        }
    }

    /// The session's ID is there, after `session`, first, and well-formed:
    /// it goes into the tag of the session's denials and is the session's
    /// SV_SESSION_ID.
    #[test]
    fn the_session_id_is_required_and_well_formed() {
        for id in [
            "",
            "0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d",
            "0A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4",
            "x",
            "--",
            "0A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D/x",
        ] {
            let a = os(&["work", LAUNCH_SESSION, id, "--", "/bin/zsh"]);
            assert!(split_launch_args(&a).is_err(), "stage 1 accepted {id:?}");
            let a = os(&["600", "pat", "work", LAUNCH_SESSION, id, "--", "/bin/zsh"]);
            assert!(parse_stage2_args(&a).is_err(), "stage 2 accepted {id:?}");
        }
        for bad in [
            &["work", "--", "/bin/zsh"][..],
            &["work", ID, "--", "/bin/zsh"][..],
            &["work", "write", "/a", LAUNCH_SESSION, ID, "--", "/bin/zsh"][..],
            &[
                "work",
                LAUNCH_SESSION,
                ID,
                LAUNCH_SESSION,
                ID,
                "--",
                "/bin/zsh",
            ][..],
        ] {
            assert!(split_launch_args(&os(bad)).is_err(), "{bad:?}");
        }
        assert!(parse_stage2_args(&os(&["600", "pat", "work", "--", "/bin/zsh"])).is_err());
        let a = launch(&["work", "--", "/bin/zsh"]);
        assert_eq!(split_launch_args(&a).unwrap().1.id, ID);
    }

    /// The directories become sandbox-exec's parameters; none is the whole
    /// workspace. Not too many, and only in the workspace.
    #[test]
    fn write_dirs_become_parameters() {
        let ws = "/Users/sandvault/pat/work";
        assert_eq!(
            Session::default().write_params(ws),
            ["-D", "SV_WRITE_0=/Users/sandvault/pat/work"]
        );
        let s = Session {
            id: ID,
            writes: vec![
                "/Users/sandvault/pat/work/a",
                "/Users/sandvault/pat/work/b c",
            ],
        };
        assert!(s.check_writes(ws).is_ok());
        assert_eq!(
            s.write_params(ws),
            [
                "-D",
                "SV_WRITE_0=/Users/sandvault/pat/work/a",
                "-D",
                "SV_WRITE_1=/Users/sandvault/pat/work/b c"
            ]
        );
        let many = Session {
            id: ID,
            writes: vec![ws; MAX_WRITE_DIRS + 1],
        };
        assert!(many.check_writes(ws).is_err());
        let outside = Session {
            id: ID,
            writes: vec![ws, "/Users/sandvault/pat/work2"],
        };
        assert!(outside.check_writes(ws).is_err());
    }

    #[test]
    fn session_environment_is_fixed() {
        let env = session_env(
            "sv2-pat-work",
            "pat",
            "work",
            "ID",
            Some("/var/folders/x/T/"),
        );
        let get = |k: &str| env.iter().find(|(n, _)| *n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("HOME"), Some("/Users/sv2-pat-work"));
        assert_eq!(get("USER"), Some("sv2-pat-work"));
        assert_eq!(get("PATH"), Some("/usr/bin:/bin:/usr/sbin:/sbin"));
        assert_eq!(get("SV_HOST_USER"), Some("pat"));
        assert_eq!(get("SV_PROFILE"), Some("work"));
        assert_eq!(get("SV_WORKSPACE"), Some("/Users/sandvault/pat/work"));
        assert_eq!(get("SV_SESSION_ID"), Some("ID"));
        assert_eq!(get("TMPDIR"), Some("/var/folders/x/T/"));
        assert!(env.iter().all(|(n, _)| !n.starts_with("SV2_")));
        assert!(session_env("a", "b", "c", "ID", None)
            .iter()
            .all(|(n, _)| *n != "TMPDIR"));
    }
}

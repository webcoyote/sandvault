//! `launch NAME -- ARGV`: run ARGV as the profile's sandbox user, in that
//! user's own launchd domain, under the profile's sandbox.
//!
//! Stage 1 (this process, root, started by sudo) looks the profile up in the
//! registry and re-executes the installed helper through
//! `/bin/launchctl asuser <uid>`. Stage 2 (root, now in `user/<uid>`) becomes
//! the sandbox user, resets the environment, and executes
//! `/usr/bin/sandbox-exec -f <profile> ARGV`. Every step is an `exec`, so the
//! session's exit status is the helper's.
//!
//! ARGV is a vector from end to end; no shell parses it here. The helper
//! takes no path and no environment from the caller: anything `sv2` wants set
//! or changed inside the session, it expresses in ARGV, where it runs as the
//! sandbox user.

use std::ffi::OsString;
use std::os::unix::process::CommandExt;
use std::process::Command;

use sv2_common::{
    account_name, home_path, valid_host_user, valid_profile, workspace_path, Error, Obelus,
    HELPER_PATH, LAUNCH_IOS,
};

use sv2_common::policy::{DEFAULT_POLICY, IOS_COMPONENT};

use crate::ops::{self, Caller};
use crate::registry::{State, MAX_ID, MIN_ID};
use crate::sys::{self, Res};

pub const STAGE2: &str = "stage2";

/// Split `NAME -- ARGV...`.
/// The one word that may stand between the profile's name (or, in stage 2,
/// the account's details) and `--`: whether the session may use the iOS
/// simulator. Returns that, and what follows `--`.
fn split_at_dashes(rest: &[OsString]) -> Option<(bool, &[OsString])> {
    let word = |i: usize| rest.get(i).and_then(|a| a.to_str());
    let (ios, after) = match (word(0), word(1)) {
        (Some("--"), _) => (false, 1),
        (Some(LAUNCH_IOS), Some("--")) => (true, 2),
        _ => return None,
    };
    (rest.len() > after).then(|| (ios, &rest[after..]))
}

pub fn split_launch_args(args: &[OsString]) -> Res<(&str, bool, &[OsString])> {
    // The caller's obelus: each place that finds the arguments wrong.
    let usage = |o: Obelus| Error::new("usage: launch NAME [ios] -- COMMAND [ARGS...]", o);
    let name = args
        .first()
        .and_then(|a| a.to_str())
        .ok_or_else(|| usage(Obelus("intrepid griffin")))?;
    let (ios, argv) =
        split_at_dashes(&args[1..]).ok_or_else(|| usage(Obelus("pensive crankshaft")))?;
    check_command(&argv[0])?;
    Ok((name, ios, argv))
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
    let (profile, ios, argv) = split_launch_args(args)?;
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
    // The simulator's rule is in a policy, not in every profile.
    let kept = ops::read_kept_policy(&entry.host_user, &entry.profile)?;
    if ios && !kept.includes(IOS_COMPONENT) {
        return Err(sv2_common::Error::new(format!("--ios needs a policy that includes {IOS_COMPONENT}, and profile '{profile}' has policy {}; run: sv2 profile set {profile} --policy {DEFAULT_POLICY}", kept.name), Obelus("pompous macaroon")));
    }
    ops::check_ssh_ports_closed(&entry.host_user, &entry.profile)?;
    lock.keep_across_exec()?;

    let err = Command::new("/bin/launchctl")
        .arg("asuser")
        .arg(entry.id.to_string())
        .arg(HELPER_PATH)
        .arg(STAGE2)
        .arg(entry.id.to_string())
        .arg(&entry.host_user)
        .arg(&entry.profile)
        .args(ios.then_some(LAUNCH_IOS))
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
    /// The session may use the iOS simulator.
    pub ios: bool,
    pub argv: &'a [OsString],
}

/// `ID HOST_USER PROFILE -- ARGV...`. Stage 2 is only reachable by root (the
/// sudoers line covers `call` alone), but it still checks what it is given.
pub fn parse_stage2_args(args: &[OsString]) -> Res<Stage2Args<'_>> {
    // The caller's obelus: each check of the arguments has its own.
    let bad = |o: Obelus| Error::new("stage2: bad arguments", o);
    if args.len() < 5 {
        return Err(bad(Obelus("hasty croquet")));
    }
    let (ios, argv) =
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
    Ok(Stage2Args {
        id,
        host_user,
        profile,
        ios,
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

    let mut cmd = Command::new("/usr/bin/sandbox-exec");
    cmd.args(crate::sandbox::ios_param(a.ios))
        .arg("-f")
        .arg(&sb)
        .args(a.argv)
        .env_clear();
    let id = sys::session_id();
    for (k, v) in session_env(&account, a.host_user, a.profile, &id, tmpdir.as_deref()) {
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

    #[test]
    fn launch_args() {
        let a = os(&["work", "--", "/bin/zsh", "-l"]);
        let (name, ios, argv) = split_launch_args(&a).unwrap();
        assert_eq!((name, ios), ("work", false));
        assert_eq!(argv, &os(&["/bin/zsh", "-l"])[..]);

        // The one word that may come before "--", and only there.
        let a = os(&["work", "ios", "--", "/bin/zsh", "ios"]);
        let (name, ios, argv) = split_launch_args(&a).unwrap();
        assert_eq!((name, ios), ("work", true));
        assert_eq!(argv, &os(&["/bin/zsh", "ios"])[..]);
        let a = os(&["work", "--", "/bin/echo", "ios", "--", "x"]);
        assert!(!split_launch_args(&a).unwrap().1);

        // Arguments are passed through untouched, including a later "--".
        let a = os(&["work", "--", "/bin/echo", "--", "a b", "$HOME", ""]);
        let (_, _, argv) = split_launch_args(&a).unwrap();
        assert_eq!(argv, &os(&["/bin/echo", "--", "a b", "$HOME", ""])[..]);

        for bad in [
            &[][..],
            &["work"][..],
            &["work", "--"][..],
            &["work", "/bin/zsh"][..],
            &["--", "work", "/bin/zsh"][..],
            &["work", "ios"][..],
            &["work", "ios", "--"][..],
            &["work", "ios", "/bin/zsh"][..],
            &["work", "IOS", "--", "/bin/zsh"][..],
            &["work", "ios", "ios", "--", "/bin/zsh"][..],
            &["work", "other", "--", "/bin/zsh"][..],
            &["work", "-D", "--", "/bin/zsh"][..],
        ] {
            assert!(split_launch_args(&os(bad)).is_err(), "{bad:?}");
        }
    }

    /// `sandbox-exec -f FILE -p '(allow default)' /bin/zsh` would run the
    /// session under a profile of the caller's choosing.
    #[test]
    fn command_cannot_be_a_sandbox_exec_option() {
        for cmd in ["-p", "-f", "-D", "--", "zsh", "./zsh", ""] {
            let a = os(&["work", "--", cmd, "(version 1)(allow default)", "/bin/zsh"]);
            assert!(split_launch_args(&a).is_err(), "stage 1 accepted {cmd:?}");
            let a = os(&["600", "pat", "work", "--", cmd, "/bin/zsh"]);
            assert!(parse_stage2_args(&a).is_err(), "stage 2 accepted {cmd:?}");
            let a = os(&["work", "ios", "--", cmd, "/bin/zsh"]);
            assert!(split_launch_args(&a).is_err(), "stage 1 accepted {cmd:?}");
            let a = os(&["600", "pat", "work", "ios", "--", cmd, "/bin/zsh"]);
            assert!(parse_stage2_args(&a).is_err(), "stage 2 accepted {cmd:?}");
        }
    }

    #[test]
    fn stage2_args() {
        let a = os(&["600", "pat", "work", "--", "/bin/zsh"]);
        let p = parse_stage2_args(&a).unwrap();
        assert_eq!((p.id, p.host_user, p.profile), (600, "pat", "work"));
        assert_eq!(p.argv, &os(&["/bin/zsh"])[..]);
        assert!(!p.ios);
        let a = os(&["600", "pat", "work", "ios", "--", "/bin/zsh", "x"]);
        let p = parse_stage2_args(&a).unwrap();
        assert!(p.ios);
        assert_eq!(p.argv, &os(&["/bin/zsh", "x"])[..]);

        for bad in [
            &["0", "pat", "work", "--", "/bin/zsh"][..],
            &["501", "pat", "work", "--", "/bin/zsh"][..],
            &["+600", "pat", "work", "--", "/bin/zsh"][..],
            &["600", "../x", "work", "--", "/bin/zsh"][..],
            &["600", "pat", "a-b", "--", "/bin/zsh"][..],
            &["600", "pat", "work", "/bin/zsh", "x"][..],
            &["600", "pat", "work", "--"][..],
            &["600", "pat", "work", "ios", "--"][..],
            &["600", "pat", "work", "ios", "/bin/zsh"][..],
            &["600", "pat", "work", "yes", "--", "/bin/zsh"][..],
        ] {
            assert!(parse_stage2_args(&os(bad)).is_err(), "{bad:?}");
        }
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

    #[test]
    fn session_ids_are_uuids_and_differ() {
        let (a, b) = (sys::session_id(), sys::session_id());
        assert_ne!(a, b);
        let groups: Vec<usize> = a.split('-').map(str::len).collect();
        assert_eq!(groups, [8, 4, 4, 4, 12], "{a}");
        assert!(
            a.chars()
                .all(|c| c == '-' || c.is_ascii_digit() || c.is_ascii_uppercase()),
            "{a}"
        );
        assert_eq!(&a[14..15], "4", "{a}");
        assert!("89AB".contains(&a[19..20]), "{a}");
    }
}

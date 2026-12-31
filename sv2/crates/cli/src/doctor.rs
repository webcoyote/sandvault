//! `sv2 doctor`: looks at what is installed and says what is wrong with it,
//! and what to run to put it right. It changes nothing, asks for no
//! password, and runs as the host user.
//!
//! What it looks at:
//!
//! - the installed helper, and whether it matches this `sv2`;
//! - the caller's profiles: one left half added or half removed (the helper
//!   was killed, or macOS refused a step) is finished by running the same
//!   command again;
//! - each profile's account, and what sshd would do with a login as it,
//!   against what its policy says (`SshLogin`); and, when one lets its
//!   sessions reach sshd, whether it takes a password for the caller;
//! - the ports this Mac's sshd listens on, and whether each profile's
//!   sandbox file closes them, unless its policy opens them;
//! - whether the policy file of each profile's policy still says what was
//!   applied to the profile;
//! - the user's own configuration (`home.rs`): whether there is any, and
//!   which sandbox homes have it;
//! - every agent definition: whether it can be read, whether its name is
//!   also a command, and whether macOS will let its program start;
//! - every browser definition: whether it can be read;
//! - what deleted accounts and sandvault 1's left in `/private/var/tmp`,
//!   which is in the way of a sandbox's services (`vartmp.rs`);
//! - that `sv2 audit` can read the system log: a denial made under
//!   `sandbox-exec`, with a tag, is found there and parsed.
//!
//! The profiles of other users are theirs to look at: the helper lists only
//! the caller's.

use std::ffi::OsStr;
use std::io::Write;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};

use sv2_common::policy::SshLogin;
use sv2_common::Error;
use sv2_common::{
    local_ports_left_open, sandbox_profile_file, ssh_ports, ssh_ports_in_services,
    ssh_ports_in_sshd_config, Obelus, ALLOWED_GROUP, EXIT_VERSION_MISMATCH, HELPER_PATH,
    REMOTE_LOGIN_GROUP, SANDBOX_GROUP, SERVICES_FILE, SSH_SELF_GROUP,
};

use crate::agent::{self, Sources};
use crate::report::{self, Stream, Text};
use crate::said::{Block, Look, Value};
use crate::{args, call_command, home, in_allowed_group, parse_profile_list, ProfileLine};

const SSHD: &str = "/usr/sbin/sshd";
const SSHD_DROPIN: &str = "/etc/ssh/sshd_config.d/000-sandvault2.conf";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Ok,
    /// Worth knowing; nothing is broken.
    Note,
    /// Something to put right; the line says how.
    Problem,
}

/// What was found, line by line, each under the kind of check that found
/// it (`section`).
#[derive(Debug, Default)]
pub struct Report {
    lines: Vec<(Level, String)>,
    /// The kind of check of each line: its key in what doctor prints.
    keys: Vec<&'static str>,
    key: &'static str,
}

impl Report {
    /// The kind of check the lines from now on are of: `helper`,
    /// `profiles`, `agents`.
    fn section(&mut self, key: &'static str) {
        self.key = key;
    }
    fn push(&mut self, level: Level, line: String) {
        self.lines.push((level, line));
        self.keys.push(self.key);
    }
    fn ok(&mut self, line: impl Into<String>) {
        self.push(Level::Ok, line.into());
    }
    fn note(&mut self, line: impl Into<String>) {
        self.push(Level::Note, line.into());
    }
    fn problem(&mut self, line: impl Into<String>) {
        self.push(Level::Problem, line.into());
    }

    pub fn problems(&self) -> usize {
        self.lines
            .iter()
            .filter(|(l, _)| *l == Level::Problem)
            .count()
    }

    /// On standard output: a block with one key for each kind of check,
    /// in the order they ran, each line with its mark, then how many
    /// problems there are. Colored as `color.rs` decides; the marks say
    /// the same without color (`+`, `-` and `x` where `✓`, `·` and `✗`
    /// would not show).
    fn print(&self) {
        crate::said::print(&[self.block(&crate::said::mark)], Stream::Out);
        let mut out = report::Report::terminal(Stream::Out);
        out.line(self.summary());
    }

    /// The block `print` prints, with `mark`'s marks.
    fn block(&self, mark: &dyn Fn(Look) -> Value) -> Block {
        let mut b = Block::new("Check installation", "");
        for ((level, line), key) in self.lines.iter().zip(&self.keys) {
            let look = match level {
                Level::Ok => Look::Ok,
                Level::Note => Look::Note,
                Level::Problem => Look::Problem,
            };
            let mut value = mark(look).plain(" ");
            // A command that ends the line is kept whole, to copy; one
            // with more said after it is left in the sentence.
            let (text, command) = match line.rfind(": sv2 ") {
                Some(at) if !line[at + 2..].contains([';', '(', ',']) && !line.ends_with('.') => {
                    (&line[..at + 1], Some(&line[at + 2..]))
                }
                _ => (line.as_str(), None),
            };
            value = if *level == Level::Problem {
                value.add(Look::Problem, text)
            } else {
                value.plain(text)
            };
            if let Some(c) = command {
                value = value.plain(" ").command(c);
            }
            b.more(key, value);
        }
        b
    }

    /// The last line: whether there is anything to put right.
    fn summary(&self) -> Text {
        match self.problems() {
            0 => Text::new().add(report::Look::Good, "nothing is wrong"),
            n => Text::new().add(report::Look::BadBold, format!("{n} to put right")),
        }
    }

    /// Without marks, for the tests.
    #[cfg(test)]
    fn text(&self) -> String {
        let mut out = String::new();
        for (level, line) in &self.lines {
            let tag = match level {
                Level::Ok => "ok      ",
                Level::Note => "note    ",
                Level::Problem => "PROBLEM ",
            };
            out.push_str(&format!("{tag}{line}\n"));
        }
        out
    }
}

// ---------------------------------------------------------------------------
// Profiles
// ---------------------------------------------------------------------------

/// A profile's state, as the helper lists it.
pub fn check_profile_states(profiles: &[ProfileLine], report: &mut Report) {
    report.section("profiles");
    if profiles.is_empty() {
        report.note("you have no profiles; 'sv2 run shell' creates the default one");
    }
    for p in profiles {
        match p.state.as_str() {
            "active" => report.ok(format!("profile '{}' ({})", p.name, p.account)),
            "adding" => report.problem(format!(
                "profile '{0}' was left half added; finish with: sv2 profile add {0}",
                p.name
            )),
            "removing" => report.problem(format!(
                "profile '{0}' was left half removed; finish with: sv2 profile remove {0}",
                p.name
            )),
            other => report.problem(format!(
                "profile '{}' is in a state this sv2 does not know: {other}",
                p.name
            )),
        }
    }
}

fn account_exists(account: &str) -> bool {
    crate::accounts::by_name(account).is_some()
}

// ---------------------------------------------------------------------------
// sshd
// ---------------------------------------------------------------------------

/// What sshd must report for a sandbox account, in the lower case of
/// `sshd -T`: each alone refuses the login (see the drop-in's text in the
/// helper).
const SSHD_REFUSALS: [&str; 3] = [
    "pubkeyauthentication no",
    "authorizedkeysfile none",
    "forcecommand /usr/bin/false",
];

/// The refusals missing from `sshd -T` output for an account, `group`
/// being the group whose `DenyGroups` must be among them. Empty means sshd
/// refuses the account every way the drop-in says.
pub fn sshd_missing_refusals(output: &str, group: &str) -> Vec<String> {
    let lines: Vec<String> = output.lines().map(|l| l.trim().to_lowercase()).collect();
    let mut missing: Vec<String> = SSHD_REFUSALS
        .iter()
        .filter(|want| !lines.iter().any(|l| l == *want))
        .map(|s| (*s).to_string())
        .collect();
    // DenyGroups is one line listing every denied group.
    let group = group.to_lowercase();
    let denied = lines.iter().any(|l| {
        l.strip_prefix("denygroups ")
            .is_some_and(|rest| rest.split([' ', ',']).any(|g| g == group))
    });
    if !denied {
        missing.push(format!("denygroups {group}"));
    }
    missing
}

/// Whether `sshd -T` output has any of the drop-in's `Match` refusals: the
/// account is in a group a block applies to. (`DenyGroups` of
/// `SANDBOX_GROUP` is global, and printed for every account.)
fn sshd_refuses_somehow(output: &str) -> bool {
    output
        .lines()
        .map(|l| l.trim().to_lowercase())
        .any(|l| SSHD_REFUSALS.contains(&l.as_str()))
}

/// An address of no host (RFC 5737), for asking sshd about a login from
/// another host.
const ELSEWHERE: &str = "192.0.2.1";

/// A profile's account, for asking sshd about it, with what its policy says
/// sshd is to do.
struct SshAccount<'a> {
    profile: &'a str,
    account: &'a str,
    policy: String,
    login: SshLogin,
    /// Remote Login allows only some users, and not this one.
    left_out: bool,
}

/// Whether Remote Login is limited to some users and `account` is not one:
/// macOS then ends a login sshd itself would take. `sshd -T` does not say
/// so, it is PAM's. dseditgroup exits 0 for a member, 67 for no member, and
/// 64 when there is no such group (every user is allowed), measured on
/// macOS 27.2.
fn remote_login_leaves_out(account: &str) -> bool {
    Command::new("/usr/sbin/dseditgroup")
        .args(["-o", "checkmember", "-m", account, REMOTE_LOGIN_GROUP])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.code() == Some(67))
}

/// What sshd's answers about an account mean for it: `elsewhere` is what it
/// applies to a login from another host, `here` to one from 127.0.0.1.
fn judge_sshd(a: &SshAccount, elsewhere: &str, here: &str, report: &mut Report) {
    let SshAccount {
        profile,
        account,
        policy,
        login,
        left_out,
    } = a;
    let not_allowed = format!(
        "policy {policy} allows a login as {account}, but Remote Login allows only some users and not this one, so macOS closes the connection; to allow it: sudo dseditgroup -o edit -a {account} -t user {REMOTE_LOGIN_GROUP}"
    );
    let set_again = format!("sv2 profile set {profile} --policy {policy}");
    match login {
        SshLogin::Refused => {
            let missing = sshd_missing_refusals(elsewhere, SANDBOX_GROUP);
            if missing.is_empty() {
                report.ok(format!("sshd refuses a login as {account}"));
            } else {
                report.problem(format!(
                    "sshd would not fully refuse a login as {account} (not in effect: {}). Something in sshd's configuration overrides {SSHD_DROPIN}; run 'sv2 install', and look for a Match block of your own that sets these",
                    missing.join("; ")
                ));
            }
        }
        SshLogin::FromThisMac => {
            let missing = sshd_missing_refusals(elsewhere, SSH_SELF_GROUP);
            if missing.is_empty() {
                report.ok(format!(
                    "sshd refuses a login as {account} from other hosts"
                ));
            } else {
                report.problem(format!(
                    "sshd would not fully refuse a login as {account} from another host (not in effect: {}), and policy {policy} allows one from this Mac only; run: {set_again}. If that does not do it, look for a Match block of your own that sets these",
                    missing.join("; ")
                ));
            }
            if sshd_refuses_somehow(here) {
                report.note(format!(
                    "sshd refuses a login as {account} from this Mac, which policy {policy} allows; run: {set_again}"
                ));
            } else if *left_out {
                report.note(not_allowed);
            } else {
                report.note(format!(
                    "sshd takes a login as {account} from this Mac (policy {policy}): a shell outside the sandbox"
                ));
            }
        }
        SshLogin::FromAnywhere => {
            if sshd_refuses_somehow(elsewhere) {
                report.note(format!(
                    "sshd refuses a login as {account} from other hosts, which policy {policy} allows; run: {set_again}"
                ));
            } else if *left_out {
                report.note(not_allowed);
            } else {
                report.note(format!(
                    "sshd takes a login as {account} from any address (policy {policy}): a shell outside the sandbox, for anyone the agent gives a key"
                ));
            }
        }
    }
}

/// How to have sshd take keys only. Both keywords: with PAM, as macOS has
/// it, keyboard-interactive asks for the password too. sshd takes the first
/// value it reads, so the file's name is before macOS's own (100-macos). It
/// is read at each connection: nothing to restart.
const NO_PASSWORDS: &str = "printf 'PasswordAuthentication no\\nKbdInteractiveAuthentication no\\n' | sudo tee /etc/ssh/sshd_config.d/010-no-passwords.conf";

/// Whether `sshd -T` output takes a password, by either of its ways.
fn sshd_takes_passwords(output: &str) -> bool {
    output
        .lines()
        .map(|l| l.trim().to_lowercase())
        .any(|l| l == "passwordauthentication yes" || l == "kbdinteractiveauthentication yes")
}

/// The caller's own account, which a session that reaches sshd can guess
/// the password of: `profiles` are those whose policies let theirs, and
/// `sshd` what it applies to a login as `user` from this Mac. Nothing is
/// said when no profile reaches sshd, or only keys are taken.
fn judge_own_login(user: &str, profiles: &[&str], sshd: &str, report: &mut Report) {
    if profiles.is_empty() || !sshd_takes_passwords(sshd) {
        return;
    }
    let (s, can, names) = (
        if profiles.len() == 1 { "" } else { "s" },
        if profiles.len() == 1 {
            "its agent"
        } else {
            "their agents"
        },
        profiles
            .iter()
            .map(|p| format!("'{p}'"))
            .collect::<Vec<_>>()
            .join(", "),
    );
    report.note(format!(
        "sshd takes a password for your account {user}, and profile{s} {names} can reach sshd, so {can} can guess at it. To take only keys, for every account of this Mac (add your own key first; no restart needed): {NO_PASSWORDS}"
    ));
}

/// Ask sshd what it would apply to a login as each account, from another
/// host and from this Mac. `sshd -T` wants a host key it can read; a
/// throwaway one in a private directory will do. A Match block with an
/// `Address` applies only when an address is given.
fn check_sshd(accounts: &[SshAccount], report: &mut Report) {
    report.section("accounts");
    if !Path::new(SSHD_DROPIN).is_file() {
        report.problem(format!(
            "{SSHD_DROPIN} is missing, so sshd does not refuse sandbox accounts; run: sv2 install"
        ));
        return;
    }
    if accounts.is_empty() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("sv2-doctor-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let key = dir.join("hostkey");
    let made = {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().mode(0o700).create(&dir).is_ok()
            && Command::new("/usr/bin/ssh-keygen")
                .args(["-q", "-t", "ed25519", "-N", "", "-f"])
                .arg(&key)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
    };
    if !made {
        report
            .note("could not make a throwaway host key, so sshd was not asked about the accounts");
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    // Err(true): sshd rejects its configuration; Err(false): it cannot run.
    let ask = |account: &str, addr: &str| -> Result<String, (bool, String)> {
        let out = Command::new(SSHD)
            .arg("-T")
            .arg("-h")
            .arg(&key)
            .arg("-C")
            .arg(format!(
                "user={account},addr={addr},host=sv2-doctor.invalid,laddr=127.0.0.1,lport=22"
            ))
            .stdin(Stdio::null())
            .output();
        match out {
            Ok(o) if o.status.success() => Ok(String::from_utf8_lossy(&o.stdout).into_owned()),
            Ok(o) => Err((true, String::from_utf8_lossy(&o.stderr).trim().to_string())),
            Err(e) => Err((false, e.to_string())),
        }
    };
    for a in accounts {
        match ask(a.account, ELSEWHERE).and_then(|e| Ok((e, ask(a.account, "127.0.0.1")?))) {
            Ok((elsewhere, here)) => judge_sshd(a, &elsewhere, &here, report),
            Err((true, e)) => {
                report.problem(format!("sshd cannot read its configuration: {e}"));
            }
            Err((false, e)) => report.note(format!("cannot run {SSHD}: {e}")),
        }
    }
    // A failure to ask was said above, of the same sshd.
    let open: Vec<&str> = accounts
        .iter()
        .filter(|a| a.login != SshLogin::Refused)
        .map(|a| a.profile)
        .collect();
    if !open.is_empty() {
        if let Some(me) = crate::accounts::by_uid(crate::accounts::uid()) {
            let me = me.name.to_string_lossy();
            if let Ok(own) = ask(&me, "127.0.0.1") {
                judge_own_login(&me, &open, &own, report);
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// This Mac's SSH ports
// ---------------------------------------------------------------------------

fn port_list(ports: &[u16]) -> String {
    let words: Vec<String> = ports.iter().map(u16::to_string).collect();
    words.join(", ")
}

/// Whether each profile's sandbox file closes the SSH ports found. The
/// helper makes the same comparison before every session and refuses one
/// that would fail it; here it is said without starting anything.
/// `sandbox_file` gives a profile's sandbox file as text.
/// `opened` gives the policy of a profile whose policy lets sshd take a
/// login as its account, which leaves the ports open: said, and not a
/// problem.
fn check_ssh_ports(
    profiles: &[&ProfileLine],
    ports: &[u16],
    sshd_error: Option<&str>,
    sandbox_file: &dyn Fn(&ProfileLine) -> Result<String, Error>,
    opened: &dyn Fn(&ProfileLine) -> Option<String>,
    report: &mut Report,
) {
    report.section("ports");
    if let Some(e) = sshd_error {
        report.problem(format!(
            "sshd cannot read its configuration, so the ports it names are not known: only {} can be checked. Repair it (sudo sshd -G shows where). sshd said: {e}",
            port_list(ports)
        ));
    }
    let extra = if ports.len() > 1 {
        format!(" (this Mac's sshd: {})", port_list(ports))
    } else {
        String::new()
    };
    for p in profiles {
        if let Some(policy) = opened(p) {
            report.note(format!(
                "profile '{}' can connect to this Mac's SSH port{extra}: policy {policy} lets it",
                p.name
            ));
            continue;
        }
        match sandbox_file(p) {
            Err(e) => report.problem(format!(
                "the sandbox file of profile '{0}' cannot be read ({1}); run: sv2 profile add {0}",
                p.name,
                e.shown()
            )),
            Ok(text) => {
                let open = local_ports_left_open(&text, ports);
                if open.is_empty() {
                    report.ok(format!(
                        "profile '{}' cannot connect to this Mac's SSH port{extra}",
                        p.name
                    ));
                } else {
                    report.problem(format!(
                        "this Mac's sshd listens on port {1}, which profile '{0}' does not close, so no session starts in it; run: sv2 profile add {0}",
                        p.name,
                        port_list(&open)
                    ));
                }
            }
        }
    }
}

/// The SSH ports of this Mac as the helper finds them (`find_ssh_ports`
/// there), read here as the user: both sources are readable by everyone.
fn find_ssh_ports() -> (Vec<u16>, Option<String>) {
    let mut found = std::fs::read_to_string(SERVICES_FILE)
        .map(|text| ssh_ports_in_services(&text))
        .unwrap_or_default();
    let out = Command::new(SSHD).arg("-G").stdin(Stdio::null()).output();
    let error = match out {
        Ok(o) if o.status.success() => {
            found.extend(ssh_ports_in_sshd_config(&String::from_utf8_lossy(
                &o.stdout,
            )));
            None
        }
        Ok(o) => Some(String::from_utf8_lossy(&o.stderr).trim().to_string()),
        Err(e) => Some(format!("cannot run {SSHD}: {e}")),
    };
    (ssh_ports(found), error)
}

/// The host user in an account's name: `sv2-<user>-<profile>`.
fn host_user_of(p: &ProfileLine) -> Option<&str> {
    p.account
        .strip_prefix("sv2-")?
        .strip_suffix(p.name.as_str())?
        .strip_suffix('-')
}

// ---------------------------------------------------------------------------
// Agents
// ---------------------------------------------------------------------------

fn is_program(path: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

pub fn check_agents(sources: &Sources, brew: Option<&str>, report: &mut Report) {
    report.section("agents");
    let names = sources.names();
    if sources.builtin.is_none() {
        report.note("no built-in agent definitions were found beside this sv2");
    }
    for name in &names {
        if name == "shell" {
            report
                .note("a definition named 'shell' is never used: shell is part of sv2".to_string());
            continue;
        }
        let def = match sources.load(name) {
            Ok(def) => def,
            Err(e) => {
                report.problem(e.shown());
                continue;
            }
        };
        if args::SUBCOMMANDS.contains(&name.as_str()) {
            report.note(format!(
                "agent '{name}' has the name of a command; run it with: sv2 run {name}"
            ));
        }
        let visible = def.host_paths(brew);
        match visible.iter().find(|p| is_program(p)) {
            Some(program) => match agent::gatekeeper_would_stop(Path::new(program)) {
                Some(file) => report.problem(format!(
                    "macOS will stop agent '{name}' as it starts: {} was downloaded and Apple has not notarized it. If you trust it: xattr -d com.apple.quarantine '{}'",
                    file.display(),
                    file.display()
                )),
                None => report.ok(format!("agent '{name}' ({program})")),
            },
            None if def.host_binary.is_empty() => report.note(format!(
                "agent '{name}' is installed inside the sandbox on first use"
            )),
            None => report.note(format!(
                "agent '{name}' is not installed on this Mac; sv2 installs it on first use"
            )),
        }
    }
}

/// Each browser definition can be read. What it installs is installed
/// when it is first used, so it is not looked for here.
pub fn check_browsers(sources: &Sources, report: &mut Report) {
    report.section("browsers");
    if sources.builtin.is_none() {
        report.note("no built-in browser definitions were found beside this sv2");
    }
    for name in sources.names() {
        match crate::browser::load(sources, &name) {
            Ok(b) => report.ok(format!("browser '{name}' ({})", b.dir.display())),
            Err(e) => report.problem(e.shown()),
        }
    }
}

// ---------------------------------------------------------------------------
// The whole examination
// ---------------------------------------------------------------------------

pub fn run(sources: &Sources) -> ExitCode {
    let mut report = Report::default();
    examine(sources, &mut report);
    report.print();
    if report.problems() == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Whether git can reach the sandbox's copies of repositories: it runs
/// `git-remote-sv2`, this program under another name (`repo.rs`), which it
/// looks for on PATH. sv2's own git also looks beside sv2. `exe` is this
/// program, with no links in its path.
fn check_git(git: Option<&str>, exe: Option<&Path>, path: &OsStr, report: &mut Report) {
    report.section("git");
    let Some(git) = git else {
        report.problem("git is not installed, and working from your own clone needs it: xcode-select --install");
        return;
    };
    // The wording of "never" is git's; a user's git config can have it for
    // every protocol it does not know.
    let setting = |key: &str| {
        crate::sync::bare_git(git, None, Path::new("/"))
            .args(["config", "--get", key])
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    // The first that is set decides.
    let refused = ["protocol.sv2.allow", "protocol.allow"]
        .into_iter()
        .find_map(|key| setting(key).map(|v| (key, v)))
        .filter(|(_, v)| v == "never");
    if let Some((key, _)) = refused {
        report.problem(format!(
            "your git config has {key}=never, so git refuses the sandbox's repositories; allow them: git config --global protocol.sv2.allow user"
        ));
    }

    let name = crate::repo::HELPER_NAME;
    let on_path = |name: &str| {
        std::env::split_paths(path)
            .map(|dir| dir.join(name))
            .find(|p| p.to_str().is_some_and(is_program))
    };
    let is_this = |p: &Path| exe.is_some() && p.canonicalize().ok().as_deref() == exe;
    let Some(found) = on_path(name) else {
        // Beside the sv2 the user runs, when that is on PATH.
        let fix = match (on_path("sv2").filter(|p| is_this(p)), exe) {
            (Some(sv2), _) => format!("ln -s sv2 {}", shell_word(&sv2.with_file_name(name))),
            (None, Some(exe)) if exe.with_file_name(name).exists() => format!(
                "add {} to PATH",
                exe.parent().unwrap_or(Path::new("/")).display()
            ),
            (None, Some(exe)) => format!(
                "ln -s {} DIR/{name}, with DIR a directory on PATH",
                shell_word(exe)
            ),
            (None, None) => "install sv2 again".to_string(),
        };
        report.problem(format!(
            "{name} is not on PATH, so git cannot fetch from a sandbox (git fetch sandbox); to fix it: {fix}"
        ));
        return;
    };
    if let Err(why) = answers(&found) {
        report.problem(format!(
            "{} does not work, so git cannot fetch from a sandbox: {why}. It should be a link to sv2",
            found.display()
        ));
    } else if is_this(&found) {
        report.ok(format!("git finds {name}: {}", found.display()));
    } else {
        report.note(format!(
            "git runs {}, which is of another sv2 than this one",
            found.display()
        ));
    }
}

fn shell_word(path: &Path) -> String {
    crate::credentials::shell_word(&path.to_string_lossy())
}

/// Ask a `git-remote-sv2` what it can do, as git does first. It starts no
/// session for that.
fn answers(helper: &Path) -> std::io::Result<()> {
    let mut child = Command::new(helper)
        .args(["doctor", "sv2::default/doctor"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    // One that reads nothing shows in what it prints.
    let _ = child
        .stdin
        .take()
        .map(|mut input| input.write_all(b"capabilities\n\n"));
    let out = child.wait_with_output()?;
    if out.status.success() && out.stdout == b"connect\n\n" {
        Ok(())
    } else {
        Err(std::io::Error::other(
            "it does not answer as git-remote-sv2",
        ))
    }
}

fn examine(sources: &Sources, report: &mut Report) {
    let brew = agent::brew_prefix();
    report.section("homebrew");
    if brew.is_none() {
        report.note("Homebrew was not found; agents can still be installed with --native");
    }

    check_git(
        crate::identity::host_git(brew).as_deref(),
        std::env::current_exe()
            .and_then(|exe| exe.canonicalize())
            .ok()
            .as_deref(),
        &std::env::var_os("PATH").unwrap_or_default(),
        report,
    );

    report.section("helper");
    if !Path::new(HELPER_PATH).is_file() {
        report.problem("sandvault2 is not installed; an administrator must run: sv2 install");
        check_agents(sources, brew, report);
        check_browsers(&Sources::locate(agent::DefKind::Browser), report);
        return;
    }
    let listed = call_command("profile-list")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    let profiles = match listed {
        Err(e) => {
            report.problem(format!("cannot run sudo: {e}"));
            None
        }
        Ok(out) if out.status.success() => {
            match parse_profile_list(&String::from_utf8_lossy(&out.stdout)) {
                Ok(profiles) => {
                    report.ok("installed, and the helper matches this sv2");
                    Some(profiles)
                }
                Err(e) => {
                    report.problem(e.shown());
                    None
                }
            }
        }
        Ok(out) if out.status.code() == Some(i32::from(EXIT_VERSION_MISMATCH)) => {
            report.problem(
                "the installed helper or its files are older or newer than this sv2; an administrator must run: sv2 install",
            );
            None
        }
        Ok(_) if !in_allowed_group() => {
            report.problem(format!(
                "you are not in the {ALLOWED_GROUP} group; an administrator must run: sv2 host user allow USER"
            ));
            None
        }
        Ok(out) => {
            report.problem(format!(
                "the helper could not list your profiles ({})",
                out.status
            ));
            None
        }
    };

    if let Some(profiles) = profiles {
        check_profile_states(&profiles, report);
        // A policy applies when it is set, not when its file is saved.
        report.section("policies");
        for p in profiles.iter().filter(|p| p.state == "active") {
            for line in crate::policies::drift(p) {
                report.note(line);
            }
        }
        let mut accounts = Vec::new();
        report.section("accounts");
        for p in profiles.iter().filter(|p| p.state == "active") {
            if account_exists(&p.account) {
                accounts.push(p.account.as_str());
            } else {
                report.problem(format!(
                    "profile '{0}' has no account ({1}); make it again with: sv2 profile add {0}",
                    p.name, p.account
                ));
            }
        }
        let with_accounts: Vec<&ProfileLine> = profiles
            .iter()
            .filter(|p| accounts.contains(&p.account.as_str()))
            .collect();
        // What each policy says of sshd. One that cannot be read (`drift`
        // said why) is held to the strictest.
        let logins: Vec<(String, SshLogin)> = with_accounts
            .iter()
            .map(|p| match crate::policies::kept_for(p) {
                Ok(k) => (k.name.clone(), k.ssh_login()),
                Err(_) => (p.policy.clone(), SshLogin::Refused),
            })
            .collect();
        let ssh_accounts: Vec<SshAccount> = with_accounts
            .iter()
            .zip(&logins)
            .map(|(p, (policy, login))| SshAccount {
                profile: &p.name,
                account: &p.account,
                policy: policy.clone(),
                login: *login,
                left_out: *login != SshLogin::Refused && remote_login_leaves_out(&p.account),
            })
            .collect();
        check_sshd(&ssh_accounts, report);
        let (ports, sshd_error) = find_ssh_ports();
        check_ssh_ports(
            &with_accounts,
            &ports,
            sshd_error.as_deref(),
            &|p| {
                let user = host_user_of(p).ok_or_else(|| {
                    Error::new(
                        "its account has an unexpected name",
                        Obelus("petulant cassowary"),
                    )
                })?;
                let path = sandbox_profile_file(user, &p.name);
                std::fs::read_to_string(&path)
                    .map_err(|e| Error::new(format!("{path}: {e}"), Obelus("nonchalant sprocket")))
            },
            &|p| {
                let at = with_accounts.iter().position(|w| w.name == p.name)?;
                let (policy, login) = &logins[at];
                (*login != SshLogin::Refused).then(|| policy.clone())
            },
            report,
        );
        report.section("home");
        if home::disabled() {
            report.note(format!(
                "SV_NO_SYNC is set: {} and {} are not copied",
                home::Target::Home.shown(),
                home::Target::Workspace.shown()
            ));
        } else {
            for target in home::Target::ALL {
                check_home(
                    target,
                    &with_accounts,
                    &|p| home::state(target, &p.name, &p.account),
                    report,
                );
            }
        }
    }
    // A directory that cannot be read is nothing to report.
    if let Ok(owners) = crate::vartmp::owners(Path::new(crate::vartmp::DIR)) {
        let name_of =
            |uid| crate::accounts::by_uid(uid).map(|a| a.name.to_string_lossy().into_owned());
        check_var_tmp(&crate::vartmp::leftovers(&owners, &name_of), report);
    }
    report.section("audit");
    if !crate::audit::can_read_log() {
        // Not a problem: sessions run as before, unrecorded.
        report.note("you are not an administrator, and macOS lets only administrators read the system log: sessions are not recorded, and sv2 audit cannot run for you");
    } else {
        match crate::audit::self_test() {
            Ok(kept) => {
                report.ok("a tagged denial reaches the system log, and sv2 audit reads it");
                if kept {
                    report.ok("macOS keeps the denials in its log, so sv2 audit also finds those no session recorded");
                } else {
                    report.note("macOS does not keep the denials in its log on this Mac: sv2 audit knows what each session recorded as it ran, and no more");
                }
            }
            Err(e) => report.problem(format!(
                "sv2 audit's self-test failed, so it may show nothing: {}",
                e.shown()
            )),
        }
    }
    check_agents(sources, brew, report);
    check_browsers(&Sources::locate(agent::DefKind::Browser), report);
}

/// What deleted accounts and sandvault 1's left in /private/var/tmp
/// (`vartmp.rs`): a note with the command that removes it. Nothing is
/// removed here.
fn check_var_tmp(left: &crate::vartmp::Leftovers, report: &mut Report) {
    report.section("/var/tmp");
    if left.is_empty() {
        return;
    }
    let mut whose = Vec::new();
    if left.gone > 0 {
        whose.push(format!(
            "{} to accounts that no longer exist",
            report::count(
                left.gone,
                "service directory belongs",
                "service directories belong"
            )
        ));
    }
    for (name, _, n) in &left.v1 {
        whose.push(format!(
            "{} to the sandvault 1 account {name}",
            report::count(
                *n,
                "service directory belongs",
                "service directories belong"
            )
        ));
    }
    let uids: Vec<u32> = left.v1.iter().map(|(_, uid, _)| *uid).collect();
    report.note(format!(
        "in {}, {}. A service of a sandbox that needs a directory of the same name cannot use it: in the iOS simulator, logging fails with OSLogErrorDomain Code=6. To remove what those accounts left there{}: {}",
        crate::vartmp::DIR,
        whose.join(", and "),
        if uids.is_empty() { "" } else { ", once no sandvault 1 session is open" },
        crate::vartmp::remove_command(left.gone > 0, &uids)
    ));
}

/// The user's own files (`home.rs`): whether there are any for `target`,
/// and which sandbox homes or workspaces have them. Nothing is copied here.
fn check_home(
    target: home::Target,
    profiles: &[&ProfileLine],
    state: &dyn Fn(&ProfileLine) -> Result<home::State, Error>,
    report: &mut Report,
) {
    let dir = target.shown();
    let place = target.place();
    for p in profiles {
        match state(p) {
            // The same for every profile: said once.
            Ok(home::State::Absent) => {
                let examples = match target {
                    home::Target::Home => ".zshrc, .gitconfig",
                    home::Target::Workspace => "AGENTS.md, .claude/",
                };
                report.note(format!(
                    "no {dir}: files you put there ({examples}) are copied into every {place}"
                ));
                return;
            }
            Ok(home::State::Empty) => {
                report.note(format!("{dir} is empty: nothing is copied into {place}s"));
                return;
            }
            Err(e) => {
                report.problem(format!("{dir} cannot be copied into {place}s: {}", e.shown()));
                return;
            }
            Ok(home::State::Current) => match target {
                home::Target::Home => report.ok(format!("{} home synced from {dir}", p.account)),
                home::Target::Workspace => {
                    report.ok(format!("{} workspace synced from {dir}", p.name))
                }
            },
            Ok(home::State::Pending) => report.note(format!(
                "{dir} has changed, or is new to profile '{0}': the next 'sv2 run' in '{0}' copies it",
                p.name
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_needs_the_remote_helper_on_path() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let dir = std::env::temp_dir().join(format!("sv2-doctor-git-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::create_dir_all(dir.join("other")).unwrap();
        let dir = dir.canonicalize().unwrap();
        let (sv2, helper) = (dir.join("bin/sv2"), dir.join("bin/git-remote-sv2"));
        let program = |file: &Path, answer: &str| {
            std::fs::write(
                file,
                format!("#!/bin/sh\ncat >/dev/null\nprintf '{answer}'\n"),
            )
            .unwrap();
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        program(&sv2, "connect\\n\\n");
        // No config of whoever runs the test: only what is about the helper.
        let said = |path: &Path| {
            let mut r = Report::default();
            check_git(Some("/usr/bin/false"), Some(&sv2), path.as_os_str(), &mut r);
            (r.problems(), r.text())
        };
        let (bin, other) = (dir.join("bin"), dir.join("other"));
        let (n, text) = said(&bin);
        assert!(
            n == 1 && text.contains(&format!("ln -s sv2 {}", helper.display())),
            "{text}"
        );
        symlink("sv2", &helper).unwrap();
        let (n, text) = said(&bin);
        assert!(
            n == 0 && text.contains("git finds git-remote-sv2"),
            "{text}"
        );
        let (n, text) = said(&other);
        assert!(
            n == 1 && text.contains(&format!("add {} to PATH", bin.display())),
            "{text}"
        );
        // Another sv2's, and one that is something else.
        program(&other.join("git-remote-sv2"), "connect\\n\\n");
        let (n, text) = said(&other);
        assert!(n == 0 && text.contains("another sv2"), "{text}");
        program(&other.join("git-remote-sv2"), "hello");
        let (n, text) = said(&other);
        assert!(n == 1 && text.contains("does not work"), "{text}");
        let mut r = Report::default();
        check_git(None, Some(&sv2), bin.as_os_str(), &mut r);
        assert_eq!(r.problems(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_users_configuration_is_reported_for_each_profile() {
        let (a, b) = (profile("default", "active"), profile("work", "active"));
        let lines = |state: &dyn Fn(&ProfileLine) -> Result<home::State, Error>| {
            let mut r = Report::default();
            check_home(home::Target::Home, &[&a, &b], state, &mut r);
            (r.problems(), r.text())
        };
        let (problems, text) = lines(&|p| {
            Ok(if p.name == "work" {
                home::State::Pending
            } else {
                home::State::Current
            })
        });
        assert_eq!(problems, 0);
        assert_eq!(
            text,
            "ok      sv2-pat-default home synced from ~/.config/sandvault2/home\n\
             note    ~/.config/sandvault2/home has changed, or is new to profile 'work': the next 'sv2 run' in 'work' copies it\n"
        );
        // What is true of the directory is said once, not for each profile.
        let (problems, text) = lines(&|_| Ok(home::State::Absent));
        assert_eq!((problems, text.lines().count()), (0, 1), "{text}");
        assert!(
            text.starts_with("note    no ~/.config/sandvault2/home"),
            "{text}"
        );
        let (problems, text) = lines(&|_| Ok(home::State::Empty));
        assert_eq!((problems, text.lines().count()), (0, 1), "{text}");
        let (problems, text) = lines(&|_| Err(crate::test_error("a link in it leads nowhere")));
        assert_eq!((problems, text.lines().count()), (1, 1), "{text}");
        assert!(
            text.contains("cannot be copied") && text.contains("leads nowhere"),
            "{text}"
        );
    }

    #[test]
    fn the_users_root_directory_is_reported_for_each_workspace() {
        let (a, b) = (profile("default", "active"), profile("work", "active"));
        let lines = |state: &dyn Fn(&ProfileLine) -> Result<home::State, Error>| {
            let mut r = Report::default();
            check_home(home::Target::Workspace, &[&a, &b], state, &mut r);
            (r.problems(), r.text())
        };
        let (problems, text) = lines(&|p| {
            Ok(if p.name == "work" {
                home::State::Pending
            } else {
                home::State::Current
            })
        });
        assert_eq!(problems, 0);
        assert_eq!(
            text,
            "ok      default workspace synced from ~/.config/sandvault2/root\n\
             note    ~/.config/sandvault2/root has changed, or is new to profile 'work': the next 'sv2 run' in 'work' copies it\n"
        );
        let (_, text) = lines(&|_| Ok(home::State::Absent));
        assert!(
            text.starts_with("note    no ~/.config/sandvault2/root")
                && text.contains("every workspace"),
            "{text}"
        );
    }

    #[test]
    fn ssh_ports_are_checked_against_each_sandbox_file() {
        let (a, b) = (profile("default", "active"), profile("work", "active"));
        let closes = |ports: &[u16]| -> String {
            ports
                .iter()
                .map(|p| sv2_common::policy::ssh_port_rule(*p) + "\n")
                .collect()
        };
        let lines = |ports: &[u16],
                     error: Option<&str>,
                     file: &dyn Fn(&ProfileLine) -> Result<String, Error>| {
            let mut r = Report::default();
            check_ssh_ports(&[&a, &b], ports, error, file, &|_| None, &mut r);
            (r.problems(), r.text())
        };
        let (problems, text) = lines(&[22], None, &|_| Ok(closes(&[22])));
        assert_eq!(problems, 0);
        assert_eq!(
            text,
            "ok      profile 'default' cannot connect to this Mac's SSH port\n\
             ok      profile 'work' cannot connect to this Mac's SSH port\n"
        );
        // sshd was moved after 'work' got its sandbox file.
        let (problems, text) = lines(&[22, 2222], None, &|p| {
            Ok(closes(if p.name == "work" { &[22] } else { &[22, 2222] }))
        });
        assert_eq!(problems, 1, "{text}");
        assert!(
            text.contains("ok      profile 'default' cannot connect to this Mac's SSH port (this Mac's sshd: 22, 2222)"),
            "{text}"
        );
        assert!(
            text.contains("listens on port 2222, which profile 'work' does not close")
                && text.contains("run: sv2 profile add work"),
            "{text}"
        );
        // A sandbox file from before the rule, and one that is not there.
        let (problems, text) = lines(&[22], None, &|p| {
            if p.name == "work" {
                Err(crate::test_error("no such file"))
            } else {
                Ok("(allow network*)\n".into())
            }
        });
        assert_eq!(problems, 2, "{text}");
        // sshd's configuration does not parse: said once, and the rest is
        // still checked.
        let (problems, text) = lines(&[22], Some("line 3: Bad option"), &|_| Ok(closes(&[22])));
        assert_eq!((problems, text.lines().count()), (1, 3), "{text}");
        assert!(text.contains("line 3: Bad option"), "{text}");
    }

    #[test]
    fn the_host_user_is_read_from_the_account() {
        assert_eq!(host_user_of(&profile("work", "active")), Some("pat"));
        let mut dashed = profile("work", "active");
        dashed.account = "sv2-pat-smith-work".into();
        assert_eq!(host_user_of(&dashed), Some("pat-smith"));
        dashed.account = "other".into();
        assert_eq!(host_user_of(&dashed), None);
    }

    fn profile(name: &str, state: &str) -> ProfileLine {
        ProfileLine {
            name: name.into(),
            state: state.into(),
            account: format!("sv2-pat-{name}"),
            workspace: format!("/Users/sandvault/pat/{name}"),
            policy: "default".into(),
        }
    }

    #[test]
    fn a_half_finished_profile_is_a_problem_with_its_remedy() {
        let mut r = Report::default();
        check_profile_states(
            &[
                profile("default", "active"),
                profile("work", "adding"),
                profile("old", "removing"),
                profile("odd", "frozen"),
            ],
            &mut r,
        );
        let text = r.text();
        assert_eq!(r.problems(), 3);
        assert!(
            text.contains("ok      profile 'default' (sv2-pat-default)"),
            "{text}"
        );
        assert!(text.contains("finish with: sv2 profile add work"), "{text}");
        assert!(
            text.contains("finish with: sv2 profile remove old"),
            "{text}"
        );
        assert!(text.contains("does not know: frozen"), "{text}");

        let mut r = Report::default();
        check_profile_states(&[], &mut r);
        assert_eq!(r.problems(), 0);
        assert!(r.text().starts_with("note    you have no profiles"));
    }

    #[test]
    fn what_sshd_says_about_an_account() {
        // As `sshd -T` prints for a sandbox account, among much else.
        let refused = "port 22\nPubkeyAuthentication no\nauthorizedkeysfile none\n\
                       forcecommand /usr/bin/false\ndenygroups other sv2-sandboxes\n";
        assert_eq!(
            sshd_missing_refusals(refused, SANDBOX_GROUP),
            Vec::<String>::new()
        );
        // For the host user: only the global list applies.
        let host = "pubkeyauthentication yes\nauthorizedkeysfile .ssh/authorized_keys\n\
                    forcecommand none\ndenygroups sv2-sandboxes\n";
        assert_eq!(
            sshd_missing_refusals(host, SANDBOX_GROUP),
            [
                "pubkeyauthentication no",
                "authorizedkeysfile none",
                "forcecommand /usr/bin/false"
            ]
        );
        // An admin's own Match block replaced the global DenyGroups.
        let overridden = refused.replace("other sv2-sandboxes", "other");
        assert_eq!(
            sshd_missing_refusals(&overridden, SANDBOX_GROUP),
            ["denygroups sv2-sandboxes"]
        );
        // A group whose name merely contains the name is not the group.
        let lookalike = refused.replace("other sv2-sandboxes", "sv2-sandboxes-old");
        assert_eq!(
            sshd_missing_refusals(&lookalike, SANDBOX_GROUP),
            ["denygroups sv2-sandboxes"]
        );
        assert_eq!(sshd_missing_refusals("", SANDBOX_GROUP).len(), 4);
        // The group of a profile that may log in from this Mac.
        let self_refused = refused.replace("other sv2-sandboxes", "sv2-sandboxes sv2-sshself");
        assert_eq!(
            sshd_missing_refusals(&self_refused, SSH_SELF_GROUP),
            Vec::<String>::new()
        );
        assert_eq!(
            sshd_missing_refusals(refused, SSH_SELF_GROUP),
            ["denygroups sv2-sshself"]
        );
    }

    /// The caller's password is spoken of only when a session can reach
    /// sshd and sshd takes one, by either way; never as a problem.
    #[test]
    fn a_password_sshd_takes_is_said_when_a_session_can_reach_it() {
        let judge = |profiles: &[&str], sshd: &str| {
            let mut r = Report::default();
            judge_own_login("pat", profiles, sshd, &mut r);
            assert_eq!(r.problems(), 0);
            r.text()
        };
        let sshd = |password: &str, kbd: &str| {
            format!(
                "port 22\nPasswordAuthentication {password}\nkbdinteractiveauthentication {kbd}\n"
            )
        };
        for (password, kbd) in [("yes", "yes"), ("yes", "no"), ("no", "yes")] {
            let text = judge(&["work"], &sshd(password, kbd));
            assert!(
                text.contains("your account pat, and profile 'work' can reach"),
                "{text}"
            );
            assert!(text.contains(NO_PASSWORDS), "{text}");
        }
        assert!(NO_PASSWORDS.contains(r"no\nKbdInteractiveAuthentication no\n'"));
        let text = judge(&["a", "b"], &sshd("yes", "yes"));
        assert!(text.contains("profiles 'a', 'b' can reach"), "{text}");
        assert_eq!(judge(&["work"], &sshd("no", "no")), "");
        assert_eq!(judge(&[], &sshd("yes", "yes")), "");
    }

    /// Each policy's account is held to what the policy says of sshd.
    #[test]
    fn sshd_is_judged_by_the_policy() {
        let refused = "pubkeyauthentication no\nauthorizedkeysfile none\n\
                       forcecommand /usr/bin/false\ndenygroups sv2-sandboxes\n";
        let self_refused = "pubkeyauthentication no\nauthorizedkeysfile none\n\
                            forcecommand /usr/bin/false\ndenygroups sv2-sandboxes sv2-sshself\n";
        let taken = "pubkeyauthentication yes\nauthorizedkeysfile .ssh/authorized_keys\n\
                     forcecommand none\ndenygroups sv2-sandboxes\n";
        let judge_as = |login, left_out, elsewhere: &str, here: &str| {
            let a = SshAccount {
                profile: "work",
                account: "sv2-pat-work",
                policy: "mine".into(),
                login,
                left_out,
            };
            let mut r = Report::default();
            judge_sshd(&a, elsewhere, here, &mut r);
            (r.problems(), r.text())
        };
        let judge = |login, elsewhere: &str, here: &str| judge_as(login, false, elsewhere, here);
        // Remote Login's list of users leaves the account out: sshd would
        // take the login, and macOS ends it.
        for (login, elsewhere) in [
            (SshLogin::FromThisMac, self_refused),
            (SshLogin::FromAnywhere, taken),
        ] {
            let (problems, text) = judge_as(login, true, elsewhere, taken);
            assert_eq!(problems, 0, "{text}");
            assert!(!text.contains("takes a login"), "{text}");
            assert!(
                text.contains("dseditgroup -o edit -a sv2-pat-work -t user com.apple.access_ssh"),
                "{text}"
            );
        }
        let (problems, text) = judge(SshLogin::Refused, refused, refused);
        assert_eq!(
            (problems, text.as_str()),
            (0, "ok      sshd refuses a login as sv2-pat-work\n")
        );
        let (problems, text) = judge(SshLogin::Refused, taken, taken);
        assert_eq!(problems, 1, "{text}");
        // From this Mac: refused from elsewhere, taken here.
        let (problems, text) = judge(SshLogin::FromThisMac, self_refused, taken);
        assert_eq!(problems, 0, "{text}");
        assert!(
            text.contains("refuses a login as sv2-pat-work from other hosts"),
            "{text}"
        );
        assert!(
            text.contains("takes a login as sv2-pat-work from this Mac (policy mine)"),
            "{text}"
        );
        // Taken from elsewhere too: the Match block is not in effect.
        let (problems, text) = judge(SshLogin::FromThisMac, taken, taken);
        assert_eq!(problems, 1, "{text}");
        assert!(
            text.contains("run: sv2 profile set work --policy mine"),
            "{text}"
        );
        // Still in the group refused everywhere: said, not a problem.
        let (problems, text) = judge(SshLogin::FromThisMac, refused, refused);
        assert_eq!(problems, 1, "{text}");
        assert!(
            text.contains(
                "refuses a login as sv2-pat-work from this Mac, which policy mine allows"
            ),
            "{text}"
        );
        // From anywhere.
        let (problems, text) = judge(SshLogin::FromAnywhere, taken, taken);
        assert_eq!(problems, 0, "{text}");
        assert!(text.contains("from any address (policy mine)"), "{text}");
        let (problems, text) = judge(SshLogin::FromAnywhere, refused, refused);
        assert_eq!(problems, 0, "{text}");
        assert!(text.contains("which policy mine allows"), "{text}");
    }

    #[test]
    fn what_is_left_in_var_tmp_is_a_note_with_its_command() {
        use crate::vartmp::Leftovers;
        let mut report = Report::default();
        check_var_tmp(&Leftovers::default(), &mut report);
        assert!(report.lines.is_empty(), "{report:?}");

        check_var_tmp(
            &Leftovers {
                gone: 220,
                v1: vec![("sandvault-pat".to_string(), 503, 1)],
            },
            &mut report,
        );
        assert_eq!(report.problems(), 0);
        let (level, line) = &report.lines[0];
        assert_eq!(*level, Level::Note);
        assert!(
            line.starts_with("in /private/var/tmp, 220 service directories belong to accounts that no longer exist, and 1 service directory belongs to the sandvault 1 account sandvault-pat. "),
            "{line}"
        );
        assert!(
            line.ends_with("To remove what those accounts left there, once no sandvault 1 session is open: sudo /usr/bin/find /private/var/tmp -mindepth 1 -maxdepth 1 \\( -nouser -o -user 503 \\) -exec /bin/rm -rf -- {} +"),
            "{line}"
        );

        // Deleted accounts only: no sandvault 1 session to wait for.
        let mut report = Report::default();
        check_var_tmp(
            &Leftovers {
                gone: 1,
                v1: vec![],
            },
            &mut report,
        );
        assert!(
            report.lines[0].1.ends_with("To remove what those accounts left there: sudo /usr/bin/find /private/var/tmp -mindepth 1 -maxdepth 1 -nouser -exec /bin/rm -rf -- {} +"),
            "{:?}",
            report.lines[0]
        );
    }

    #[test]
    fn the_report_counts_only_problems() {
        let mut r = Report::default();
        r.ok("fine");
        r.note("by the way");
        assert_eq!(r.problems(), 0);
        r.problem("broken; run: fix");
        assert_eq!(r.problems(), 1);
        assert_eq!(
            r.text(),
            "ok      fine\nnote    by the way\nPROBLEM broken; run: fix\n"
        );
    }

    #[test]
    fn each_kind_of_check_is_a_key_with_its_marks() {
        let mark = |l: Look| Value::new().add(l, format!("{l:?}"));
        let mut r = Report::default();
        r.section("helper");
        r.ok("installed, and the helper matches this sv2");
        r.section("profiles");
        r.ok("profile 'work' (sv2-pat-work)");
        r.problem("profile 'x' has no account (sv2-pat-x); make it again with: sv2 profile add x");
        r.note("by the way");
        let text = crate::said::lines(&[r.block(&mark)], false).join("\n");
        assert_eq!(
            text,
            "sv2: Check installation\n\
             \x20 helper:      Ok installed, and the helper matches this sv2\n\
             \x20 profiles:    Ok profile 'work' (sv2-pat-work)\n\
             \x20              Problem profile 'x' has no account (sv2-pat-x); make it again with: `sv2 profile add x`\n\
             \x20              Note by the way"
        );
        assert_eq!(r.summary().to_plain(), "1 to put right");
        assert_eq!(Report::default().summary().to_plain(), "nothing is wrong");
    }
}

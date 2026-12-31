//! The helper's verbs, except `launch`.
//!
//! Rules that hold for everything here (the first is "The rule sv2 is built
//! on", website/site/content/security.md):
//!
//! - Root never opens, reads, writes, or walks anything inside a workspace
//!   or a sandbox home. Root creates those two directories and removes them
//!   when empty; everything inside is done by the sandbox user.
//! - Ownership comes from the registry, keyed by the caller's UID.
//! - Every verb is safe to kill halfway and run again.

use std::fs::OpenOptions;
use std::os::unix::fs::OpenOptionsExt;
use std::thread::sleep;
use std::time::{Duration, Instant};

use sv2_common::{
    hand_back_argv, home_path, local_ports_left_open, ssh_ports, ssh_ports_in_services,
    ssh_ports_in_sshd_config, stamped_version, tag_params, valid_host_user, valid_profile,
    workspace_path, workspace_user_dir, Error, FileFlags, Obelus, ALLOWED_GROUP, HELPER_PATH,
    LOAD_TEST_SESSION_ID, MODE_CALL, REMOTE_LOGIN_GROUP, REMOTE_LOGIN_GROUP_OFF, RESERVED_ACCOUNT,
    SANDBOX_GROUP, SANDBOX_PROFILE_STAMP, SANDBOX_PROFILE_VERSION, SERVICES_FILE,
    SSHD_DROPIN_STAMP, SSHD_DROPIN_VERSION, SSH_SELF_GROUP, SUDOERS_STAMP, SUDOERS_VERSION,
    WORKSPACE_ROOT,
};

use sv2_common::policy::{self, Kept, SshLogin, DEFAULT_POLICY, MAX_POLICY_BYTES, SSH_LOGIN_KEY};
use sv2_common::said::{Block, Value};

use crate::registry::{Entry, Registry, State, MAX_PROFILES_PER_USER};
use crate::sys::{self, Lock, Res};
use crate::{ds, sandbox};

pub const STATE_DIR: &str = "/Library/Application Support/sandvault2";
const REGISTRY_NAME: &str = "registry";
const LOCK_NAME: &str = "lock";
const PROFILES_DIR_NAME: &str = "profiles";
const HELPER_DIR: &str = "/Library/PrivilegedHelperTools";
const HELPER_NAME: &str = "sv2-helper";
const SUDOERS_DIR: &str = "/etc/sudoers.d";
const SUDOERS_NAME: &str = "sandvault2";
/// Marks the allowed-users group as ours. `install` and `uninstall` refuse a
/// group of that name with any other RealName.
const ALLOWED_GROUP_REAL_NAME: &str = "sandvault2 allowed users";
/// Marks the group of all sandbox accounts as ours, in the same way.
const SANDBOX_GROUP_REAL_NAME: &str = "sandvault2 sandbox accounts";
/// The `RealName` install gives `SSH_SELF_GROUP`.
const SSH_SELF_GROUP_REAL_NAME: &str = "sandvault2 sandbox accounts with SSH from this Mac";
/// What marks `RESERVED_ACCOUNT` as one sandvault2 created.
const RESERVED_ACCOUNT_REAL_NAME: &str = "sandvault2 reserved name";
const SSHD: &str = "/usr/sbin/sshd";
const SSHD_DROPIN_DIR: &str = "/etc/ssh/sshd_config.d";
/// Sorts before every other drop-in (macOS ships `100-macos.conf`): among
/// `Match` blocks the first one to set a keyword wins.
const SSHD_DROPIN_NAME: &str = "000-sandvault2.conf";

/// The host user the helper is acting for: taken from `SUDO_UID` and nothing
/// else.
pub struct Caller {
    pub uid: u32,
    pub gid: u32,
    pub name: String,
}

fn lock_path() -> String {
    format!("{STATE_DIR}/{LOCK_NAME}")
}

fn registry_path() -> String {
    format!("{STATE_DIR}/{REGISTRY_NAME}")
}

fn profiles_user_dir(host_user: &str) -> String {
    format!("{STATE_DIR}/{PROFILES_DIR_NAME}/{host_user}")
}

pub fn profile_file(host_user: &str, profile: &str) -> String {
    format!("{}/{profile}.sb", profiles_user_dir(host_user))
}

/// Beside the rendered file: the policy it was rendered from, as `sv2` sent
/// it. Root never opens a file of the host user's, so this copy is what
/// `install` renders from again.
pub fn kept_policy_file(host_user: &str, profile: &str) -> String {
    format!(
        "{}/{profile}.{KEPT_POLICY_EXTENSION}",
        profiles_user_dir(host_user)
    )
}

const KEPT_POLICY_EXTENSION: &str = "policy";

/// The policy kept for a profile; `default` for one from before policies,
/// which has none kept.
pub fn read_kept_policy(host_user: &str, profile: &str) -> Res<Kept> {
    let path = kept_policy_file(host_user, profile);
    match std::fs::metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Kept::default_policy()),
        Err(e) => {
            return Err(sv2_common::Error::new(
                format!("read {path}: {e}"),
                Obelus("contrite buttonhook"),
            ))
        }
        // Root's own file, but no unbounded read for all that.
        Ok(m) if m.len() > (MAX_POLICY_BYTES + 128) as u64 => {
            return Err(sv2_common::Error::new(
                format!("{path} is larger than a policy may be."),
                Obelus("zealous armadillo"),
            ))
        }
        Ok(_) => {}
    }
    let text = std::fs::read_to_string(&path).map_err(|e| {
        sv2_common::Error::new(format!("read {path}: {e}"), Obelus("glum trombone"))
    })?;
    Kept::parse(&text).map_err(|e| e.context(|m| format!("{path}: {m}")))
}

fn sshd_dropin_path() -> String {
    format!("{SSHD_DROPIN_DIR}/{SSHD_DROPIN_NAME}")
}

fn sudoers_path() -> String {
    format!("{SUDOERS_DIR}/{SUDOERS_NAME}")
}

/// A root-owned file must carry the version this helper writes. A file that
/// is missing, unreadable, or carries another number is an error ending in
/// `fix`.
/// `obelus` is the caller's: each file checked has its own.
fn check_stamp(path: &str, key: &str, wanted: u32, fix: &str, obelus: Obelus) -> Res<()> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(sv2_common::Error::new(
                format!("{path} is missing; {fix}"),
                obelus,
            ))
        }
        Err(e) => return Err(sv2_common::Error::new(format!("read {path}: {e}"), obelus)),
    };
    match stamped_version(&text, key) {
        Some(v) if v == wanted => Ok(()),
        Some(v) => Err(sv2_common::Error::new(
            format!("{path} is version {v} and this helper writes version {wanted}; {fix}"),
            obelus,
        )),
        None => Err(sv2_common::Error::new(
            format!("{path} carries no version; {fix}"),
            obelus,
        )),
    }
}

/// The files `install` writes are the ones this helper writes. They can
/// differ when an install stopped after it replaced the helper: the sudoers
/// file gives a session its own terminal and the drop-in keeps the account
/// from logging in over SSH, so no session starts and no profile is built
/// on stale ones.
pub fn check_installed_files() -> Res<()> {
    const FIX: &str = "an admin must run: sv2 install";
    check_stamp(
        &sudoers_path(),
        SUDOERS_STAMP,
        SUDOERS_VERSION,
        FIX,
        Obelus("pensive walrus"),
    )?;
    check_stamp(
        &sshd_dropin_path(),
        SSHD_DROPIN_STAMP,
        SSHD_DROPIN_VERSION,
        FIX,
        Obelus("crestfallen hourglass"),
    )
}

/// The same for one profile's sandbox file, which `profile add` rewrites
/// without a password. There is no unsandboxed fallback: without a current
/// file, no session. And it must have been rendered from the policy kept
/// beside it: an interrupted `profile set` can leave one of the two new.
pub fn check_profile_file(host_user: &str, profile: &str) -> Res<()> {
    let kept = read_kept_policy(host_user, profile)?;
    // A policy this helper cannot render: say so, and not "run profile add",
    // which would fail the same way.
    if let Err(e) = sandbox::render(host_user, profile, None, &kept, &[]) {
        return Err(e.context(|m| format!("the policy of profile '{profile}' ({}) does not render: {m}; run: sv2 profile set {profile} --policy {DEFAULT_POLICY}", kept.name)));
    }
    let path = profile_file(host_user, profile);
    check_stamp(
        &path,
        SANDBOX_PROFILE_STAMP,
        SANDBOX_PROFILE_VERSION,
        &format!("run: sv2 profile add {profile}"),
        Obelus("sheepish trombone"),
    )?;
    let text = std::fs::read_to_string(&path).map_err(|e| {
        sv2_common::Error::new(format!("read {path}: {e}"), Obelus("wobbly pickle"))
    })?;
    policy_matches(profile, &text, &kept)
}

/// The rendered file says it was rendered from the kept policy.
fn policy_matches(profile: &str, rendered: &str, kept: &Kept) -> Res<()> {
    match policy::rendered_policy(rendered) {
        Some((name, print)) if name == kept.name && print == kept.fingerprint() => Ok(()),
        Some((name, _)) => Err(sv2_common::Error::new(format!("the sandbox file of profile '{profile}' was not rendered from the policy kept for it; run: sv2 profile set {profile} --policy {name}"), Obelus("startled pretzel"))),
        None => Err(sv2_common::Error::new(format!("the sandbox file of profile '{profile}' does not say which policy it has; run: sv2 profile add {profile}"), Obelus("bewildered rutabaga"))),
    }
}

/// What this Mac says its sshd listens on, besides port 22.
pub struct SshPorts {
    /// Port 22 and every port found, each once.
    pub ports: Vec<u16>,
    /// Why sshd's configuration gave none: it does not parse, or sshd did
    /// not answer. The ports are then those of the other source alone.
    pub sshd_error: Option<Error>,
}

/// From the text of /etc/services, if it could be read, and what `sshd -G`
/// printed or why it printed nothing.
fn ssh_ports_from(services: Option<&str>, sshd: Result<&str, Error>) -> SshPorts {
    let mut found = services.map(ssh_ports_in_services).unwrap_or_default();
    let sshd_error = match sshd {
        Ok(printed) => {
            found.extend(ssh_ports_in_sshd_config(printed));
            None
        }
        Err(e) => Some(e),
    };
    SshPorts {
        ports: ssh_ports(found),
        sshd_error,
    }
}

/// sshd answers in a few milliseconds; one that does not is not waited for.
const SSHD_ANSWER_LIMIT: Duration = Duration::from_secs(5);

/// Both files are root's, and sshd is run as install runs it: nothing here
/// comes from the caller. A configuration sshd rejects is not an error: the
/// caller decides, and a session must not depend on it (a typing mistake in
/// sshd_config would otherwise stop every sandbox).
pub fn find_ssh_ports() -> SshPorts {
    let services = std::fs::read_to_string(SERVICES_FILE).ok();
    let sshd = match sys::run_timed(SSHD, ["-G"], SSHD_ANSWER_LIMIT, SSHD_ANSWER_LIMIT, &|| {}) {
        Ok(Some(out)) if out.status.success() => {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        }
        Ok(Some(out)) => Err(sshd_failed(&out, Obelus("startled spatula"))),
        Ok(None) => Err(sv2_common::Error::new(
            format!("{SSHD} -G did not answer."),
            Obelus("frazzled mongoose"),
        )),
        Err(e) => Err(e),
    };
    ssh_ports_from(services.as_deref(), sshd.as_deref().map_err(|e| e.clone()))
}

/// The ports among `wanted` that a profile's sandbox file leaves open, as an
/// error that ends in the command that closes them.
fn ports_left_open_error(profile: &str, profile_text: &str, wanted: &[u16]) -> Res<()> {
    let open = local_ports_left_open(profile_text, wanted);
    if open.is_empty() {
        return Ok(());
    }
    let list: Vec<String> = open.iter().map(u16::to_string).collect();
    Err(sv2_common::Error::new(format!("this Mac's sshd listens on port {}, which the sandbox file of profile '{profile}' does not close; run: sv2 profile add {profile}", list.join(" and on port ")), Obelus("contrite muffin")))
}

/// No session that could reach this Mac's sshd: every SSH port found now
/// must be closed in the profile's sandbox file. The file is written at
/// `profile add`, and the port can be moved afterwards. A file that closes
/// more ports than are found now is accepted. A profile whose kept policy
/// lets sshd take a login as its account (`SshLogin`) is meant to reach
/// them: its file has no such rules, and nothing is checked.
pub fn check_ssh_ports_closed(host_user: &str, profile: &str) -> Res<()> {
    if read_kept_policy(host_user, profile)?.ssh_login() != SshLogin::Refused {
        return Ok(());
    }
    let path = profile_file(host_user, profile);
    let text = std::fs::read_to_string(&path).map_err(|e| {
        sv2_common::Error::new(format!("read {path}: {e}"), Obelus("impish pangolin"))
    })?;
    ports_left_open_error(profile, &text, &find_ssh_ports().ports)
}

pub fn lock(exclusive: bool) -> Res<Lock> {
    Lock::acquire(&lock_path(), exclusive)
}

pub fn load_registry() -> Res<Registry> {
    let path = registry_path();
    let text = std::fs::read_to_string(&path).map_err(|e| {
        sv2_common::Error::new(
            format!("read {path}: {e} (is sandvault2 installed? run: sv2 install)"),
            Obelus("intrepid armadillo"),
        )
    })?;
    Registry::parse(&text)
}

fn save_registry(reg: &Registry) -> Res<()> {
    let text = reg.serialize();
    // Never write a registry the next run would refuse to read.
    Registry::parse(&text).map_err(|e| e.context(|m| format!("internal error: {m}")))?;
    sys::write_atomic(STATE_DIR, REGISTRY_NAME, text.as_bytes(), 0o600, |_| Ok(()))
}

/// A sandbox account must never drive the helper, whatever group it is in.
pub fn reject_sandbox_caller(reg: &Registry, caller: &Caller) -> Res<()> {
    if reg.is_sandbox_id(caller.uid) {
        return Err(sv2_common::Error::new(
            format!("{} is a sandbox account.", caller.name),
            Obelus("cheeky weasel"),
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// profile-add
// ---------------------------------------------------------------------------

/// The text of a policy, from standard input: what `sv2` read from the
/// host user's file, with includes of the user's own policies replaced
/// (sv2_common::policy::expand_user_includes). Root never opens the file.
///
/// Read before the registry lock is taken: the caller decides when its
/// standard input ends, and must not hold up anyone else meanwhile. At most
/// `MAX_POLICY_BYTES`; more is refused, not cut.
pub fn read_policy_from_stdin(name: &str) -> Res<Kept> {
    use std::io::Read;
    // A component alone is no policy: refused here too, whatever sv2 did.
    policy::check_settable(name)?;
    let mut bytes = Vec::new();
    std::io::stdin()
        .lock()
        .take(MAX_POLICY_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| {
            sv2_common::Error::new(
                format!("cannot read the policy from standard input: {e}"),
                Obelus("gallant clarinet"),
            )
        })?;
    if bytes.len() > MAX_POLICY_BYTES {
        return Err(sv2_common::Error::new(
            format!("the policy is larger than {} KiB.", MAX_POLICY_BYTES / 1024),
            Obelus("wobbly gherkin"),
        ));
    }
    let text = String::from_utf8(bytes).map_err(|_| {
        sv2_common::Error::new("the policy is not valid UTF-8.", Obelus("jovial tortoise"))
    })?;
    let items = policy::parse(&text)
        .map_err(|e| e.to_error().context(|m| format!("policy {name}: {m}")))?;
    let kept = Kept {
        name: name.to_string(),
        items,
    };
    // An include of a name this helper does not have: refused before any
    // change, not found when the profile is rendered.
    sandbox::render("check", "check", None, &kept, &[])
        .map(|_| kept)
        .map_err(|e| e.context(|m| format!("policy {name}: {m}")))
}

/// The refusals of `install` and `profile add`, by obelus, that `sv2 doctor`
/// has nothing to add to: they say what is wrong and what to do, or doctor
/// does not look at what they are about. Every other error of the two ends
/// with the hint to run it (`doctor_hint`).
const DOCTOR_HAS_NOTHING_TO_ADD: &[&str] = &[
    // A sandbox account driving the helper.
    "cheeky weasel",
    // profile add: a name that is no profile name.
    "wobbly basilisk",
    // profile add: the files of an older install; names `sv2 install`.
    "pensive walrus",
    "crestfallen hourglass",
    // profile add: a removal to finish first, the limit of profiles, a
    // profile or an account that is someone else's.
    "placid radish",
    "drowsy basilisk",
    "intrepid alpaca",
    "startled omelette",
    // install: a directory of this Mac that root does not own alone, a name
    // taken by something sv2 did not create, an sshd configuration to fix.
    "earnest parsnip",
    "sullen colander",
    "homesick pelican",
    "bashful bobbin",
    "hesitant beanstalk",
    "smug platypus",
    "pompous umbrella",
];

/// An error of `install` or `profile add`, which may have stopped partway:
/// `sv2 doctor` says what is left as it is and what to run. On a message of
/// several lines the hint ends the first, as the obelus does, so that a last
/// line to copy stays last.
fn doctor_hint(e: Error) -> Error {
    if DOCTOR_HAS_NOTHING_TO_ADD.contains(&e.obelus()) {
        return e;
    }
    e.context(|m| {
        const HINT: &str = "; to find what is wrong, run: sv2 doctor";
        match m.split_once('\n') {
            Some((first, rest)) => format!("{first}{HINT}\n{rest}"),
            None => format!("{m}{HINT}"),
        }
    })
}

pub fn profile_add(caller: &Caller, profile: &str, policy: Option<&Kept>) -> Res<()> {
    add_profile(caller, profile, policy).map_err(doctor_hint)
}

fn add_profile(caller: &Caller, profile: &str, policy: Option<&Kept>) -> Res<()> {
    if !valid_profile(profile) {
        return Err(sv2_common::Error::new(
            format!("invalid profile name '{profile}': use 1-16 characters from a-z and 0-9"),
            Obelus("wobbly basilisk"),
        ));
    }
    let _lock = lock(true)?;
    let mut reg = load_registry()?;
    reject_sandbox_caller(&reg, caller)?;
    check_installed_files()?;

    match reg.find(caller.uid, profile).map(|e| e.state) {
        Some(State::Removing) => {
            return Err(sv2_common::Error::new(format!("removal of profile '{profile}' did not finish; run: sv2 profile remove {profile}"), Obelus("placid radish")));
        }
        // `adding`: a killed run left off somewhere below. `active`: run the
        // same idempotent steps again, which repairs anything missing.
        Some(State::Adding) | Some(State::Active) => {}
        None => {
            if reg.for_user(caller.uid).count() >= MAX_PROFILES_PER_USER {
                return Err(sv2_common::Error::new(
                    format!("limit of {MAX_PROFILES_PER_USER} profiles per user reached."),
                    Obelus("drowsy basilisk"),
                ));
            }
            if reg.account_taken_by_other(caller.uid, &caller.name, profile) {
                return Err(sv2_common::Error::new(format!("the registry lists profile '{profile}' for another user named {}; an admin must remove it.", caller.name), Obelus("intrepid alpaca")));
            }
            let account = sv2_common::account_name(&caller.name, profile);
            if ds::user_exists(&account)? || ds::group_exists(&account)? {
                return Err(sv2_common::Error::new(format!("an account or group named {account} exists but is not in the registry; refusing to adopt it."), Obelus("startled omelette")));
            }
            let id = reg.allocate_id(sys::id_in_use)?;
            reg.entries.push(Entry {
                host_uid: caller.uid,
                host_user: caller.name.clone(),
                profile: profile.to_string(),
                id,
                state: State::Adding,
            });
            // The intent is on disk before the first system change.
            save_registry(&reg)?;
        }
    }

    let entry = reg.find(caller.uid, profile).cloned().ok_or_else(|| {
        sv2_common::Error::new(
            "internal error: entry vanished.",
            Obelus("dithering hourglass"),
        )
    })?;
    // The policy asked for; otherwise the one it has, so that `add` run
    // again to repair a profile keeps its policy.
    let kept = match policy {
        Some(k) => k.clone(),
        None => read_kept_policy(&entry.host_user, &entry.profile)?,
    };
    build_profile(&entry, caller.gid, &kept)?;
    reg.set_state(caller.uid, profile, State::Active);
    save_registry(&reg)?;
    sys::tell(ssh_field(
        Block::new("Add workspace", entry.profile.as_str())
            .field("account", Value::new().name(entry.account()))
            .field(
                "workspace",
                Value::new().path(workspace_path(&entry.host_user, &entry.profile)),
            )
            .field("policy", Value::new().name(kept.name.as_str())),
        &kept,
    ));
    Ok(())
}

// ---------------------------------------------------------------------------
// profile-set, profile-stop
// ---------------------------------------------------------------------------

/// The caller's active profile `profile`, under a lock it holds.
fn active_entry(caller: &Caller, profile: &str, exclusive: bool) -> Res<(Lock, Entry)> {
    if !valid_profile(profile) {
        return Err(sv2_common::Error::new(
            format!("invalid profile name '{profile}'"),
            Obelus("pensive dumpling"),
        ));
    }
    let lock = lock(exclusive)?;
    let reg = load_registry()?;
    reject_sandbox_caller(&reg, caller)?;
    let entry = reg.find(caller.uid, profile).cloned().ok_or_else(|| {
        sv2_common::Error::new(
            format!("no profile named '{profile}'; run: sv2 profile add {profile}"),
            Obelus("verbose narwhal"),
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
            Obelus("nervous quokka"),
        ));
    }
    Ok((lock, entry))
}

/// Give a profile another policy. Sessions started afterwards have it; a
/// process that is running keeps the rules it started under (`sv2` names
/// them and offers `profile-stop`). The exclusive lock waits for any launch
/// that is between its checks and its `sandbox-exec`.
pub fn profile_set(caller: &Caller, profile: &str, kept: &Kept) -> Res<()> {
    let (_lock, entry) = active_entry(caller, profile, true)?;
    check_installed_files()?;
    let found = find_ssh_ports();
    write_with_ssh_groups(&entry, kept, &found.ports)?;
    sys::tell(ssh_field(
        Block::new("Change settings", entry.profile.as_str())
            .note("(sessions started from now on)")
            .field("policy", Value::new().name(kept.name.as_str())),
        kept,
    ));
    Ok(())
}

/// `block` with what sshd does with a login as the account, when its policy
/// lets it take one.
fn ssh_field(block: Block, kept: &Kept) -> Block {
    match kept.ssh_login() {
        SshLogin::Refused => block,
        login => block.field(
            SSH_LOGIN_KEY,
            Value::new()
                .plain(login.about())
                .dim(" (a shell outside the sandbox)"),
        ),
    }
}

/// Write the profile's sandbox file and put its account in the sshd groups
/// its policy says (`set_ssh_groups`), in the order that is never more open
/// than either: a profile closed to sshd is refused by sshd before its file
/// changes, one opened gets its file first.
fn write_with_ssh_groups(entry: &Entry, kept: &Kept, ssh_ports: &[u16]) -> Res<()> {
    let login = kept.ssh_login();
    if login == SshLogin::Refused {
        set_ssh_groups(&entry.account(), login)?;
        write_profile_file(entry, kept, ssh_ports)
    } else {
        write_profile_file(entry, kept, ssh_ports)?;
        set_ssh_groups(&entry.account(), login)
    }
}

/// Put `account` in the groups the sshd drop-in reads for `login`:
/// `SANDBOX_GROUP` (refused), `SSH_SELF_GROUP` (refused but from 127.0.0.1
/// and ::1), or neither (taken as any account is). It joins the group it
/// goes to before it leaves the other, so that it is never less refused
/// than both on the way; in both, `DenyGroups` refuses it. Only groups
/// `install` created are used.
fn set_ssh_groups(account: &str, login: SshLogin) -> Res<()> {
    check_group_is_ours(SANDBOX_GROUP, SANDBOX_GROUP_REAL_NAME)?;
    check_group_is_ours(SSH_SELF_GROUP, SSH_SELF_GROUP_REAL_NAME)?;
    match login {
        SshLogin::Refused => {
            ds::add_member(account, SANDBOX_GROUP)?;
            ds::purge_member(account, SSH_SELF_GROUP)?;
        }
        SshLogin::FromThisMac => {
            ds::add_member(account, SSH_SELF_GROUP)?;
            ds::purge_member(account, SANDBOX_GROUP)?;
        }
        SshLogin::FromAnywhere => {
            ds::purge_member(account, SSH_SELF_GROUP)?;
            ds::purge_member(account, SANDBOX_GROUP)?;
        }
    }
    // So that sshd does not go on with a membership the directory service
    // cached. It did not in 6 of 6 tries without this (macOS 27.2); flushing
    // is harmless.
    if let Err(e) = sys::run("/usr/bin/dscacheutil", ["-flushcache"]) {
        crate::warn(&e.context(|m| format!("the directory service's cache was not flushed, so sshd may go on with the account's old groups for a while: {m}")));
    }
    Ok(())
}

fn check_group_is_ours(group: &str, real_name: &str) -> Res<()> {
    match ds::group_real_name(group)? {
        Some(real) if real == real_name => Ok(()),
        _ => Err(sv2_common::Error::new(format!("the {group} group is missing or was not created by sv2; an admin must run: sv2 install"), Obelus("flustered tollbooth"))),
    }
}

/// End every process of a profile's account: what still runs under the
/// policy it had before. As `profile remove` does, without removing.
pub fn profile_stop(caller: &Caller, profile: &str) -> Res<()> {
    let (_lock, entry) = active_entry(caller, profile, true)?;
    kill_sandbox_processes(entry.id)?;
    sys::tell(
        Block::new("Stop processes", entry.profile.as_str())
            .field("account", Value::new().name(entry.account()))
            .field("ended", "every process"),
    );
    Ok(())
}

fn build_profile(entry: &Entry, host_gid: u32, kept: &Kept) -> Res<()> {
    let account = entry.account();
    let home = home_path(&account);

    sys::progress(&format!("Creating the account {account}"));
    ds::ensure_group(&account, entry.id)?;
    ds::ensure_user(&account, entry.id, entry.id, &home)?;
    // Before the account has a home it could put an authorized_keys file in.
    join_sandbox_group(&account)?;
    ds::remove_from_staff(&account)?;
    ds::add_member(&account, &account)?;

    sys::progress(&format!("Making the home and workspace of {account}"));
    ensure_home(entry, &account)?;
    ensure_workspace(entry, &account, host_gid)?;
    sys::progress(&format!("Writing the sandbox profile of {account}"));
    let found = find_ssh_ports();
    if let Some(e) = &found.sshd_error {
        let warning = e.clone().context(|m| {
            format!(
                "sshd's configuration could not be read, so only port{} {} of this Mac {} closed to the sandbox. If sshd listens on another port, repair the configuration and run this command again: {m}",
                if found.ports.len() == 1 { "" } else { "s" },
                found.ports.iter().map(u16::to_string).collect::<Vec<_>>().join(", "),
                if found.ports.len() == 1 { "is" } else { "are" },
            )
        });
        crate::warn(&warning);
    }
    write_with_ssh_groups(entry, kept, &found.ports)
}

/// Put a sandbox account in the group the sshd drop-in refuses. Only a group
/// `install` created is used: a profile is not built on a machine where the
/// SSH route out of the sandbox cannot be closed. Once the profile's file is
/// written, `set_ssh_groups` moves it to the group its policy says.
fn join_sandbox_group(account: &str) -> Res<()> {
    match ds::group_real_name(SANDBOX_GROUP)? {
        Some(real) if real == SANDBOX_GROUP_REAL_NAME => ds::add_member(account, SANDBOX_GROUP),
        _ => Err(sv2_common::Error::new(format!("the {SANDBOX_GROUP} group is missing or was not created by sv2; an admin must run: sv2 install"), Obelus("blustery pancake"))),
    }
}

/// The sandbox home: `/Users` is root-owned, so nobody can swap the entry.
/// Root creates the directory and hands it over; it never looks inside.
fn ensure_home(entry: &Entry, account: &str) -> Res<()> {
    let users = sys::open_dir("/Users")?;
    let created = sys::mkdir_at(&users, account, 0o700)?;
    let home = sys::open_dir_at(&users, account)?;
    if !created {
        let st = sys::fstat(&home)?;
        if st.uid != entry.id && st.uid != 0 {
            return Err(sv2_common::Error::new(
                format!(
                    "/Users/{account} exists and belongs to UID {}; refusing to use it.",
                    st.uid
                ),
                Obelus("timid mongoose"),
            ));
        }
    }
    sys::fchown(&home, entry.id, entry.id)?;
    sys::fchmod(&home, 0o700)
}

/// Access-control entries for the workspace. The sandbox user reaches the
/// workspace only through these; the host user needs them for what the
/// sandbox creates.
///
/// Three shapes, measured with `ls -le` at depth 0, 1 and 2:
/// - `root`: the workspace directory itself, not inherited. No `delete`,
///   `writesecurity` or `chown`: the sandbox must not remove, rename, or
///   re-permission the workspace itself.
/// - `dirs`: inherited by every directory below.
/// - `files`: inherited by every file below. Without `search`, which on a
///   file is the execute bit.
fn workspace_aces(host_user: &str, account: &str) -> Vec<String> {
    const COMMON: &str = "readattr,writeattr,readextattr,writeextattr,readsecurity";
    let root = format!("list,add_file,search,add_subdirectory,delete_child,{COMMON}");
    let dirs = format!(
        "list,add_file,search,add_subdirectory,delete_child,delete,{COMMON},writesecurity,chown,directory_inherit,only_inherit"
    );
    let files = format!(
        "read,write,append,delete,{COMMON},writesecurity,chown,file_inherit,directory_inherit,only_inherit"
    );
    vec![
        format!("user:{account} allow {root}"),
        format!("user:{account} allow {dirs}"),
        format!("user:{account} allow {files}"),
        format!("user:{host_user} allow {dirs}"),
        format!("user:{host_user} allow {files}"),
    ]
}

/// `WORKSPACE_ROOT`, in `/Users`, where only root can create a name. Its
/// name is `RESERVED_ACCOUNT`'s, which no other account can then be given.
fn ensure_workspace_root() -> Res<std::os::fd::OwnedFd> {
    let users = sys::open_dir("/Users")?;
    sys::ensure_root_dir_at(&users, RESERVED_ACCOUNT, WORKSPACE_ROOT)
}

/// `/Users/sandvault/<user>/<profile>`. `sandvault` and `sandvault/<user>` must be root-owned
/// and are refused otherwise; below them nobody but root can create or
/// replace a name (finding 5).
fn ensure_workspace(entry: &Entry, account: &str, host_gid: u32) -> Res<()> {
    let root = ensure_workspace_root()?;
    let user_dir_path = workspace_user_dir(&entry.host_user);
    let user_dir = sys::ensure_root_dir_at(&root, &entry.host_user, &user_dir_path)?;

    let path = workspace_path(&entry.host_user, &entry.profile);
    let created = sys::mkdir_at(&user_dir, &entry.profile, 0o700)?;
    let ws = sys::open_dir_at(&user_dir, &entry.profile)
        .map_err(|e| e.context(|m| format!("{path}: {m}")))?;
    if !created {
        // Left by an earlier `profile remove` because it was not empty.
        let st = sys::fstat(&ws)?;
        if st.uid != entry.host_uid && st.uid != 0 {
            return Err(sv2_common::Error::new(
                format!(
                    "{path} exists and belongs to UID {}; refusing to use it.",
                    st.uid
                ),
                Obelus("sheepish saxophone"),
            ));
        }
    }
    // Only the directory itself is touched, never its contents. By path is
    // safe here: both parents are root-owned and were just verified, so the
    // name cannot be replaced; -h in case that ever stops being true.
    sys::run_ok("/bin/chmod", ["-h", "-N", path.as_str()])?;
    for ace in workspace_aces(&entry.host_user, account) {
        sys::run_ok("/bin/chmod", ["-h", "+a", ace.as_str(), path.as_str()])?;
    }
    sys::fchown(&ws, entry.host_uid, host_gid)?;
    sys::fchmod(&ws, 0o700)
}

/// The account the load test runs as: it has no privileges, and is nobody
/// whose files a profile could reach.
const LOAD_TEST_ACCOUNT: &str = "nobody";

/// `sandbox-exec` loads a profile in well under a second.
const LOAD_TEST_LIMIT: Duration = Duration::from_secs(10);

/// The rendered text holds rules of the host user's, so it is loaded as an
/// account without privileges, and for a bounded time: never as root. It
/// is given the tag parameter, without which it does not load, as a
/// session of `entry` with the session ID of a load test.
fn validate_sandbox_profile(path: &str, entry: &Entry) -> Res<()> {
    let nobody = sys::passwd_by_name(LOAD_TEST_ACCOUNT)
        .filter(|pw| pw.uid != 0 && pw.gid != 0)
        .ok_or_else(|| {
            sv2_common::Error::new(
                format!(
                    "no unprivileged account named {LOAD_TEST_ACCOUNT} to test the profile as."
                ),
                Obelus("flustered dormouse"),
            )
        })?;
    let [d, tag] = tag_params(&entry.host_user, &entry.profile, LOAD_TEST_SESSION_ID);
    let out = sys::run_timed_as(
        "/usr/bin/sandbox-exec",
        [d.as_str(), tag.as_str(), "-f", path, "/usr/bin/true"],
        nobody.uid,
        nobody.gid,
        LOAD_TEST_LIMIT,
    )?
    .ok_or_else(|| {
        sv2_common::Error::new(
            format!(
                "rendered sandbox profile did not load within {} seconds.",
                LOAD_TEST_LIMIT.as_secs()
            ),
            Obelus("wary lobster"),
        )
    })?;
    if !out.status.success() {
        return Err(sv2_common::Error::new(
            format!(
                "rendered sandbox profile does not load: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ),
            Obelus("hopeful turnip"),
        ));
    }
    Ok(())
}

/// Root-owned, outside the workspace and the sandbox home, world-readable
/// (the sandbox user's `sandbox-exec` reads it). A profile that does not load
/// is never renamed into place.
///
/// The rendered file is written first, then the kept policy: interrupted
/// between the two, the rendered file names a policy that is not the kept
/// one, and `check_profile_file` refuses a session until the same command
/// is run again.
fn write_profile_file(entry: &Entry, kept: &Kept, ssh_ports: &[u16]) -> Res<()> {
    let text = sandbox::render(
        &entry.host_user,
        &entry.profile,
        Some(entry.id),
        kept,
        ssh_ports,
    )?;
    sys::ensure_root_dir(&format!("{STATE_DIR}/{PROFILES_DIR_NAME}"))?;
    let dir = profiles_user_dir(&entry.host_user);
    sys::ensure_root_dir(&dir)?;
    sys::write_atomic(
        &dir,
        &format!("{}.sb", entry.profile),
        text.as_bytes(),
        0o444,
        |path| validate_sandbox_profile(path, entry),
    )?;
    let kept_text = kept.text();
    let kept_path = kept_policy_file(&entry.host_user, &entry.profile);
    // A profile from before policies, on default, gets its kept copy here
    // too: then every profile has one.
    if std::fs::read_to_string(&kept_path).ok().as_deref() != Some(kept_text.as_str()) {
        sys::write_atomic(
            &dir,
            &format!("{}.{KEPT_POLICY_EXTENSION}", entry.profile),
            kept_text.as_bytes(),
            0o444,
            |_| Ok(()),
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// profile-remove
// ---------------------------------------------------------------------------

pub fn profile_remove(caller: &Caller, profile: &str) -> Res<()> {
    if !valid_profile(profile) {
        return Err(sv2_common::Error::new(
            format!("invalid profile name '{profile}'"),
            Obelus("lackadaisical basilisk"),
        ));
    }
    let _lock = lock(true)?;
    let mut reg = load_registry()?;
    reject_sandbox_caller(&reg, caller)?;
    if reg.find(caller.uid, profile).is_none() {
        return Err(sv2_common::Error::new(
            format!("no profile named '{profile}'"),
            Obelus("restless dumpling"),
        ));
    }
    remove_entry(&mut reg, caller.uid, profile)
}

fn processes_remain(uid: u32) -> Res<bool> {
    let out = sys::run("/usr/bin/pgrep", ["-u", &uid.to_string()])?;
    match out.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(sv2_common::Error::new(
            format!(
                "pgrep failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ),
            Obelus("lofty lozenge"),
        )),
    }
}

/// How long removal goes on killing an account's processes before it gives
/// up (and leaves the profile `removing`, to be finished by another run).
const KILL_WAIT: Duration = Duration::from_secs(10);

/// Detached processes may outlive `sv2 run`, so removal kills every process
/// of the sandbox UID. The caller holds the exclusive lock, and a launch
/// holds the shared lock until its process has become the sandbox user, so
/// no session can slip in behind this.
fn kill_sandbox_processes(id: u32) -> Res<()> {
    // Tear down the account's launchd domain; fails when there is none.
    let _ = sys::run("/bin/launchctl", ["bootout", &format!("user/{id}")]);
    let deadline = Instant::now() + KILL_WAIT;
    loop {
        sys::kill_all_processes_of(id, id)?;
        // A killed process takes a moment to disappear from the table.
        for _ in 0..10 {
            if !processes_remain(id)? {
                return Ok(());
            }
            sleep(Duration::from_millis(20));
        }
        if Instant::now() >= deadline {
            return Err(sv2_common::Error::new(format!("processes of UID {id} are still running after {} seconds of being killed; run the removal again.", KILL_WAIT.as_secs()), Obelus("unsinkable gosling")));
        }
    }
}

/// How long a tool run as the sandbox user during removal may take. Far
/// more than emptying a large home takes; it is there for a tool that
/// waits on something that will never come, as `chmod -N` once waited in
/// `open` on a FIFO that nothing was left to write.
const SANDBOX_TOOL_LIMIT: Duration = Duration::from_secs(10 * 60);

/// Run a tool as the sandbox user, from `/`, with nothing inherited.
fn run_as_sandbox(id: u32, program: &str, args: &[&str]) -> Res<()> {
    sandbox_run_succeeds(id, program, args).map(|_| ())
}

/// As `run_as_sandbox`; true when the tool exited 0. An error when it ran
/// longer than `SANDBOX_TOOL_LIMIT`, and was killed.
fn sandbox_run_succeeds(id: u32, program: &str, args: &[&str]) -> Res<bool> {
    match sys::run_timed_quiet_as(program, args, id, id, SANDBOX_TOOL_LIMIT)? {
        Some(status) => Ok(status.success()),
        None => Err(sv2_common::Error::new(
            format!(
                "{program} {} had not finished after {} minutes, and was stopped; run the removal again.",
                args.join(" "),
                SANDBOX_TOOL_LIMIT.as_secs() / 60
            ),
            Obelus("marooned metronome"),
        )),
    }
}

/// Before the account goes, have it let the host user at what it owns in the
/// workspace. A kept workspace is the host user's own files after a remove,
/// but an entry of the sandbox account that has no ACL is closed to the host
/// user, and once the account is deleted nobody but root could open it.
///
/// Root does not walk the workspace: `find`, `chflags` and `chmod` run as
/// the sandbox user, and all they do is clear the immutable and append-only
/// flags of what that account owns and add an ACL entry for the host user
/// to it, which the account could do itself. A flag left in place would
/// make the entry one that only root can ever remove. Every process of the
/// account is dead and the caller holds the exclusive lock, so nothing puts
/// an entry back in that state afterwards. Taking ownership is `sv2`'s part,
/// as the host user, once the helper has returned.
///
/// Nothing depends on the outcome here: what stays closed (a deny entry)
/// is reported by that pass of `sv2`.
fn hand_back_workspace(entry: &Entry) -> Res<()> {
    let argv = hand_back_argv(&entry.host_user, &entry.profile, entry.id, FileFlags::Clear);
    let args: Vec<&str> = argv[1..].iter().map(String::as_str).collect();
    run_as_sandbox(entry.id, &argv[0], &args)
}

/// Empty the sandbox home as the sandbox user, then remove the empty
/// directory as root. Root never walks the tree, so nothing planted in it
/// can redirect a root operation.
///
/// `rm` alone empties most homes. The sandbox may have left entries its
/// own `rm` cannot remove: immutable flags, mode-000 directories, deny
/// ACLs. Each blocks the tool that would clear the next, so the clearing
/// pass is repeated (`clearing_passes`); every process of the account is
/// dead, so the tree no longer changes underneath. A tree nested deeper
/// than the passes reach is left for the user, with the entry still
/// `removing`.
fn remove_home(entry: &Entry, account: &str) -> Res<()> {
    let home = home_path(account);
    let users = sys::open_dir("/Users")?;
    for tools in clearing_passes(8) {
        // None of these can remove the home itself (the sandbox user cannot
        // write /Users), so their exit status says nothing: the rmdir decides.
        for tool in tools {
            let argv = on(tool, &home);
            run_as_sandbox(entry.id, argv[0], &argv[1..])?;
        }
        if rmdir_home(&users, account, &home)? {
            return Ok(());
        }
    }
    Err(sv2_common::Error::new(format!("{home} could not be emptied as {account}; remove its contents and run the removal again."), Obelus("sleepy walrus")))
}

/// How long macOS may go on refusing the rmdir after the account is gone.
const HOME_RELEASE_WAIT: Duration = Duration::from_secs(15);

/// Remove the (emptied) home. Ok(false) means it is not empty yet.
///
/// macOS refuses, even to root, to remove the home of an account that
/// exists, and goes on refusing for a moment after the account record is
/// deleted: measured, 3 of 8 removals got EPERM here and every one succeeded
/// a second later. So a refusal is waited out, for a bounded time.
fn rmdir_home(users: &std::os::fd::OwnedFd, account: &str, home: &str) -> Res<bool> {
    let deadline = Instant::now() + HOME_RELEASE_WAIT;
    loop {
        match sys::try_rmdir_at(users, account)? {
            sys::Rmdir::Removed => return Ok(true),
            sys::Rmdir::NotEmpty => return Ok(false),
            sys::Rmdir::Refused if Instant::now() < deadline => sleep(Duration::from_millis(100)),
            sys::Rmdir::Refused => {
                return Err(sv2_common::Error::new(format!("macOS still refuses to remove {home} {} seconds after the account was deleted; run the removal again.", HOME_RELEASE_WAIT.as_secs()), Obelus("sassy parsnip")))
            }
        }
    }
}

/// The directories every account can make entries in (mode 1777).
const SHARED_TEMP_DIRS: [&str; 2] = ["/private/tmp", "/private/var/tmp"];

/// Where macOS keeps each account's own temporary and cache directories:
/// `/private/var/folders/XX/NAME`, XX and this directory being root's and
/// NAME the account's.
const USER_DIRS_ROOT: &str = "/private/var/folders";

/// What macOS makes in each account's directory under `USER_DIRS_ROOT`, all
/// of it marked `sunlnk` like the directory itself, so that the account
/// can empty them but neither it nor `rm` run as root can remove them.
const USER_DIR_PARTS: [&str; 4] = ["0", "C", "T", "X"];

/// What clears and then removes a tree, in order, each with `{}` where the
/// tree goes: the flags that would stop the rest; the FIFOs, which `chmod
/// -N` opens, and so waits on for good once every process that could write
/// them is dead; the ACLs and modes that would stop `rm`; then `rm`. Used
/// by `remove_home` and `remove_temporaries`.
const CLEARING_TOOLS: [&[&str]; 5] = [
    &["/usr/bin/chflags", "-R", "nouchg,nouappnd", "{}"],
    &["/usr/bin/find", "{}", "-type", "p", "-delete"],
    &["/bin/chmod", "-R", "-N", "{}"],
    &["/bin/chmod", "-R", "u+rwx", "{}"],
    REMOVE,
];

/// The last of `CLEARING_TOOLS`, the one that removes.
const REMOVE: &[&str] = &["/bin/rm", "-rf", "--", "{}"];

/// The tools of each pass over a tree, until what is left of it is gone:
/// `REMOVE` alone first, as most trees need nothing cleared and each tool
/// walks all of it, then `CLEARING_TOOLS`, at most `passes` times.
fn clearing_passes(passes: usize) -> impl Iterator<Item = &'static [&'static [&'static str]]> {
    std::iter::once(&[REMOVE][..]).chain(std::iter::repeat_n(&CLEARING_TOOLS[..], passes))
}

/// `tool`, one of `CLEARING_TOOLS`, on `path`.
fn on<'a>(tool: &[&'a str], path: &'a str) -> Vec<&'a str> {
    tool.iter()
        .map(|a| if *a == "{}" { path } else { a })
        .collect()
}

/// The arguments of the `find` that runs `tool`, one of `CLEARING_TOOLS`,
/// on every entry at the top of the shared temporary directories that user
/// `id` owns.
fn shared_temp_find_args(id: u32, tool: &[&str]) -> Vec<String> {
    let mut args: Vec<String> = SHARED_TEMP_DIRS.iter().map(|d| d.to_string()).collect();
    args.extend(["-mindepth", "1", "-maxdepth", "1", "-user"].map(String::from));
    args.push(id.to_string());
    args.push("-exec".to_string());
    args.extend(tool.iter().map(|a| a.to_string()));
    // find takes `+` only right after a final `{}`.
    let end = if tool.last() == Some(&"{}") { "+" } else { ";" };
    args.push(end.to_string());
    args
}

/// The account's own directories under `/private/var/folders`: for each,
/// the root-owned directory it is in (held open), that directory's name and
/// its own. Root reads only the names in root-owned directories and each
/// entry's owner, from a handle opened without following a link.
fn user_dirs_of(id: u32) -> Vec<(std::os::fd::OwnedFd, String, String)> {
    let names = |path: &str| -> Vec<String> {
        std::fs::read_dir(path)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .collect()
    };
    let owner = |dir: &std::os::fd::OwnedFd| sys::fstat(dir).map(|st| st.uid).ok();
    let mut found = Vec::new();
    let Ok(root) = sys::open_dir(USER_DIRS_ROOT) else {
        return found;
    };
    if owner(&root) != Some(0) {
        return found;
    }
    for group in names(USER_DIRS_ROOT) {
        let Ok(dir) = sys::open_dir_at(&root, &group) else {
            continue;
        };
        if owner(&dir) != Some(0) {
            continue;
        }
        for name in names(&format!("{USER_DIRS_ROOT}/{group}")) {
            let theirs = sys::open_dir_at(&dir, &name)
                .ok()
                .is_some_and(|d| owner(&d) == Some(id));
            if theirs {
                if let Ok(held) = dir.try_clone() {
                    found.push((held, group.clone(), name));
                }
            }
        }
    }
    found
}

/// Remove what the account left where temporary files go: its entries at
/// the top of /private/tmp and /private/var/tmp, and its own directories
/// under /private/var/folders. Once the account is deleted nobody but root
/// could remove them, and they stay for good: measured on 2026-12-14 on a
/// Mac where profiles had been added and removed for weeks, 873 of 923
/// directories under /private/var/folders, 220 entries of /private/var/tmp
/// and 31 of /private/tmp belonged to accounts that no longer existed.
///
/// As `remove_home`: the sandbox user empties, and root only removes a
/// directory that is empty, by name: the account's own under
/// /private/var/folders, inside a directory that is root's, and the fixed
/// `USER_DIR_PARTS` in it. macOS marks all of these `sunlnk`, which only
/// root can clear (`sys::try_rmdir_unlinkable_at`). Root never walks a tree
/// the account could write. Every process of the account is dead, so
/// nothing changes underneath.
///
/// As in `remove_home`, each clearing tool can be blocked by what the next
/// one clears (an immutable file in a mode-000 directory stops `chflags`
/// until `chmod` has opened the directory, and then stops `rm`), so the
/// clearing pass is repeated, at most `TEMPORARIES_PASSES` times. A
/// directory under /private/var/folders is done once all that is left in
/// it is what macOS protects.
///
/// Nothing depends on the outcome: what cannot be removed (macOS protects
/// some cache directories even from their owner) stays, as all of it did
/// before. On macOS 27 that includes the account's directory under
/// /private/var/folders itself, and its 0 and X, which System Integrity
/// Protection marks; only emptying it succeeds. `report_kept_user_dirs`
/// says what stays.
fn remove_temporaries(id: u32) {
    for tools in clearing_passes(TEMPORARIES_PASSES) {
        let mut cleared = false;
        for tool in tools {
            let args = shared_temp_find_args(id, tool);
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            // What counts is the last tool's, rm's: find fails when any rm
            // it ran did, and with nothing found it runs none and succeeds.
            cleared = sandbox_run_succeeds(id, "/usr/bin/find", &args).unwrap_or(false);
        }
        if cleared {
            break;
        }
    }
    for (dir, group, name) in &user_dirs_of(id) {
        let path = format!("{USER_DIRS_ROOT}/{group}/{name}");
        for tools in clearing_passes(TEMPORARIES_PASSES) {
            for tool in tools {
                // rm cannot remove the directory itself, which is in root's,
                // so its exit status says nothing: the rmdir decides, or,
                // where macOS protects the directory, what is left in it.
                let argv = on(tool, &path);
                let _ = run_as_sandbox(id, argv[0], &argv[1..]);
            }
            if remove_user_dir(dir, name, id) || only_protected_left(dir, name) {
                break;
            }
        }
    }
}

/// Say what is left of the account's directory under /private/var/folders
/// once it has been emptied, and whether it is only what macOS keeps from
/// everybody (`sys::protected_at`). Measured on 2026-12-16 (macOS 27):
/// every account's directory there, and the 0 and X in it, carry
/// `com.apple.rootless`, so no account's directory can be removed while
/// System Integrity Protection is on, and an account that used
/// LaunchServices and TLS also keeps `0/com.apple.LaunchServices.dv`,
/// `T/com.apple.trustd` and `T/TemporaryItems`. That is returned, as lines
/// of the `temporaries` field of what `profile remove` says. Anything else left in it is a warning: the removal should
/// have emptied it.
///
/// Root reads only names and attributes, from handles opened without
/// following a link, one level into each part: a protected entry covers
/// what is in it, and an entry that is not is reported whatever it holds.
/// Every process of the account is dead, so nothing changes underneath.
fn report_kept_user_dirs(id: u32) -> Vec<Value> {
    let mut kept = Vec::new();
    for (dir, group, name) in &user_dirs_of(id) {
        let path = format!("{USER_DIRS_ROOT}/{group}/{name}");
        let Ok(own) = sys::open_dir_at(dir, name) else {
            continue;
        };
        let (protected, unprotected) = left_in(&own);
        let itself = sys::protected_at(dir, name);
        if !unprotected.is_empty() || (!itself && protected.is_empty()) {
            // Something macOS does not protect, or a directory nothing keeps
            // that should have gone, empty.
            let left = if unprotected.is_empty() {
                "nothing".to_string()
            } else {
                unprotected.join(", ")
            };
            crate::warn(&sv2_common::Error::new(
                format!("kept {path}: removing the profile left {left} in it"),
                Obelus("tottering samovar"),
            ));
        } else {
            let why = if protected.is_empty() || itself {
                "kept: macOS protects it"
            } else {
                "kept: macOS protects what is left in it"
            };
            kept.push(Value::new().path(path.as_str()));
            kept.push(Value::from(why));
        }
    }
    kept
}

/// What is left in `own`, an account's directory under /private/var/folders:
/// the entries macOS protects, and the others, each shown by its path in
/// `own`. Root reads only names and attributes, from handles opened without
/// following a link, one level into each part: a protected entry covers
/// what is in it.
fn left_in(own: &std::os::fd::OwnedFd) -> (Vec<String>, Vec<String>) {
    let (mut protected, mut unprotected) = (Vec::new(), Vec::new());
    let mut sort = |parent: &std::os::fd::OwnedFd, entry: &str, shown: String| {
        if sys::protected_at(parent, entry) {
            protected.push(shown);
        } else {
            unprotected.push(shown);
        }
    };
    for entry in sys::names_in(own).unwrap_or_default() {
        // Only the parts macOS makes are looked into, and only when
        // they are not protected themselves.
        let part = (USER_DIR_PARTS.contains(&entry.as_str()) && !sys::protected_at(own, &entry))
            .then(|| sys::open_dir_at(own, &entry).ok())
            .flatten();
        let Some(part) = part else {
            sort(own, &entry, entry.clone());
            continue;
        };
        for inner in sys::names_in(&part).unwrap_or_default() {
            sort(&part, &inner, format!("{entry}/{inner}"));
        }
    }
    (protected, unprotected)
}

/// Whether all that is left of the account's directory `name` is what
/// macOS protects, which no further pass can remove.
fn only_protected_left(dir: &std::os::fd::OwnedFd, name: &str) -> bool {
    sys::open_dir_at(dir, name).map_or(true, |own| left_in(&own).1.is_empty())
}

/// How many times `remove_temporaries` repeats its clearing pass, as
/// `remove_home` does.
const TEMPORARIES_PASSES: usize = 8;

/// Remove the account's emptied directory `name` under /private/var/folders
/// and the `USER_DIR_PARTS` in it; true once it is gone. Only an empty
/// directory goes. The root-owned one it is in stays: macOS made it and may
/// be about to use it for another account.
fn remove_user_dir(dir: &std::os::fd::OwnedFd, name: &str, id: u32) -> bool {
    if let Ok(own) = sys::open_dir_at(dir, name) {
        for part in USER_DIR_PARTS {
            let _ = sys::try_rmdir_unlinkable_at(&own, part, id);
        }
    }
    matches!(
        sys::try_rmdir_unlinkable_at(dir, name, id),
        Ok(sys::Rmdir::Removed)
    )
}

fn remove_entry(reg: &mut Registry, host_uid: u32, profile: &str) -> Res<()> {
    let entry = reg.find(host_uid, profile).cloned().ok_or_else(|| {
        sv2_common::Error::new("internal error: entry vanished.", Obelus("placid bagpipe"))
    })?;
    let account = entry.account();

    reg.set_state(host_uid, profile, State::Removing);
    save_registry(reg)?;

    kill_sandbox_processes(entry.id)?;
    hand_back_workspace(&entry)?;
    sys::remove_file(&profile_file(&entry.host_user, &entry.profile))?;
    sys::remove_file(&kept_policy_file(&entry.host_user, &entry.profile))?;
    // The account record goes before its home: macOS refuses, even to root,
    // to remove the home directory of an account that still exists (EPERM).
    // v1 used the same order. Everything after this works from the numeric
    // ID, which the registry entry keeps until the end.
    // The shared group lists members by name, and a later profile of the
    // same name gets the same account name: leave no entry behind.
    ds::purge_member(&account, SANDBOX_GROUP)?;
    ds::purge_member(&account, SSH_SELF_GROUP)?;
    // The user may have let the account in through Remote Login, for a
    // policy that lets it log in. The next account of the name is not it.
    ds::purge_member(&account, REMOTE_LOGIN_GROUP)?;
    ds::purge_member(&account, REMOTE_LOGIN_GROUP_OFF)?;
    ds::delete_user(&account)?;
    ds::delete_group(&account)?;
    remove_home(&entry, &account)?;
    remove_temporaries(entry.id);
    // Emptying them ran tools as the sandbox UID; leave nothing of it.
    kill_sandbox_processes(entry.id)?;
    let temporaries = report_kept_user_dirs(entry.id);

    // The user's files are never deleted: only an empty workspace goes.
    let ws_path = workspace_path(&entry.host_user, &entry.profile);
    let user_dir_path = workspace_user_dir(&entry.host_user);
    let mut workspace_kept = false;
    if sys::exists(&user_dir_path) {
        let user_dir = sys::open_dir(&user_dir_path)?;
        workspace_kept = !sys::rmdir_at(&user_dir, &entry.profile)?;
    }

    reg.remove(host_uid, profile);
    save_registry(reg)?;

    // Tidy the per-user directories once the user's last profile is gone.
    // Both calls only ever remove an empty directory.
    if reg.for_user(host_uid).next().is_none() {
        if let Ok(root) = sys::open_dir(WORKSPACE_ROOT) {
            let _ = sys::rmdir_at(&root, &entry.host_user);
        }
        if let Ok(profiles) = sys::open_dir(&format!("{STATE_DIR}/{PROFILES_DIR_NAME}")) {
            let _ = sys::rmdir_at(&profiles, &entry.host_user);
        }
    }

    sys::tell(
        Block::new("Remove workspace", entry.profile.as_str()).field(
            "account",
            Value::new().name(account.as_str()).plain(" deleted"),
        ),
    );
    if workspace_kept {
        sys::tell_field(
            "workspace",
            Value::new()
                .path(ws_path.as_str())
                .plain(" kept: not empty"),
        );
        sys::tell_more(
            "workspace",
            Value::new().dim(format!("(`sv2 profile add {}` reuses it)", entry.profile)),
        );
    }
    for line in temporaries {
        sys::tell_more("temporaries", line);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// profile-list
// ---------------------------------------------------------------------------

/// One line per profile of the caller:
/// `profile <name> <state> <account> <workspace> <policy>`. No field
/// contains a space. The policy is `-` when the kept one cannot be read.
pub fn profile_list(caller: &Caller) -> Res<()> {
    let _lock = lock(false)?;
    let reg = load_registry()?;
    reject_sandbox_caller(&reg, caller)?;
    for e in reg.for_user(caller.uid) {
        let policy = read_kept_policy(&e.host_user, &e.profile).map_or("-".to_string(), |k| k.name);
        say!(
            "profile {} {} {} {} {policy}",
            e.profile,
            e.state.as_str(),
            e.account(),
            workspace_path(&e.host_user, &e.profile)
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// install / uninstall / user-allow / user-deny (admin mode only)
// ---------------------------------------------------------------------------

fn sudoers_content() -> String {
    format!(
        "# {SUDOERS_STAMP}: {SUDOERS_VERSION}\n\
         # sandvault2: written by 'sv2 install', removed by 'sv2 uninstall'.\n\
         # Members of {ALLOWED_GROUP} may create, list, remove and enter their own\n\
         # sandboxes without a password. Only the helper's '{MODE_CALL}' mode is covered;\n\
         # install, uninstall and user allow/deny fall through to ordinary sudo rules.\n\
         %{ALLOWED_GROUP} ALL=(root) NOPASSWD: {HELPER_PATH} {MODE_CALL} *\n\
         # A session gets a terminal of its own. On the caller's terminal it could\n\
         # queue keystrokes (TIOCSTI) for the caller's shell to run afterwards.\n\
         Defaults!{HELPER_PATH} use_pty\n"
    )
}

fn validate_sudoers(path: &str) -> Res<()> {
    let out = sys::run("/usr/sbin/visudo", ["-c", "-f", path])?;
    if out.status.success() {
        return Ok(());
    }
    Err(sv2_common::Error::new(
        format!(
            "generated sudoers file is not valid: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ),
        Obelus("puzzled muffin"),
    ))
}

/// The file that keeps sandbox accounts from logging in over SSH.
///
/// A sandbox account's `authorized_keys` is in its own writable home, so with
/// Remote Login on it could connect to itself and get a shell that is not
/// under its sandbox profile. Two independent refusals, each measured alone
/// against a real login (OpenSSH 10.5, macOS 26.7):
///
/// - `DenyGroups`: sshd treats a member as an invalid user, whatever it
///   offers. Several `DenyGroups` lines add up, so this does not replace an
///   admin's own.
/// - the `Match` block: no way to authenticate, and `/usr/bin/false` in place
///   of any command. It ends where this file ends, so it does not swallow the
///   drop-ins read after it.
///
/// An account whose profile's policy lets sshd take a login from this Mac
/// (`SshLogin::FromThisMac`) is in `SSH_SELF_GROUP` instead, which gets both
/// refusals from every address but 127.0.0.1 and ::1: `Deny*` keywords are
/// taken in a `Match` block, and `Address *,!127.0.0.1,!::1` matches every
/// other address, `::ffff:127.0.0.1` and `fe80::1` among them (measured with
/// `sshd -T -C`, OpenSSH 10.6, 2026-12-31). One whose policy lets sshd take
/// a login from anywhere is in neither group.
///
/// Only keywords every OpenSSH that macOS ships accepts: a file sshd rejects
/// would stop `install`.
fn sshd_dropin_content() -> String {
    // The global DenyGroups refuses SANDBOX_GROUP from everywhere; the
    // other group's is in its block, which applies only off loopback.
    const REFUSALS: &str = "\x20   PubkeyAuthentication no\n\
             \x20   PasswordAuthentication no\n\
             \x20   KbdInteractiveAuthentication no\n\
             \x20   HostbasedAuthentication no\n\
             \x20   AuthorizedKeysFile none\n\
             \x20   AllowAgentForwarding no\n\
             \x20   AllowTcpForwarding no\n\
             \x20   AllowStreamLocalForwarding no\n\
             \x20   X11Forwarding no\n\
             \x20   PermitTunnel no\n\
             \x20   PermitTTY no\n\
             \x20   ForceCommand /usr/bin/false\n";
    format!(
        "# {SSHD_DROPIN_STAMP}: {SSHD_DROPIN_VERSION}\n\
         # sandvault2: written by 'sv2 install', removed by 'sv2 uninstall'.\n\
         # Sandbox accounts may not log in over SSH: a login would run outside the\n\
         # sandbox profile. Every sandbox account is a member of {SANDBOX_GROUP},\n\
         # unless its profile's policy lets it log in: from this Mac alone\n\
         # ({SSH_SELF_GROUP}, refused from any other address), or from anywhere\n\
         # (in neither group).\n\
         DenyGroups {SANDBOX_GROUP}\n\
         Match Group {SANDBOX_GROUP}\n\
         {REFUSALS}\
         Match Group {SSH_SELF_GROUP} Address *,!127.0.0.1,!::1\n\
         \x20   DenyGroups {SSH_SELF_GROUP}\n\
         {REFUSALS}"
    )
}

/// `sshd -G` parses a configuration and prints it. Unlike `-t` it needs no
/// host keys, which a Mac that never had Remote Login on does not have.
/// `config` None means sshd's own `/etc/ssh/sshd_config`. `obelus` is the
/// caller's, for what sshd said when it rejects the configuration.
fn sshd_parse(config: Option<&str>, obelus: Obelus) -> Res<String> {
    let mut args = vec!["-G"];
    if let Some(path) = config {
        args.extend(["-f", path]);
    }
    let out = sys::run(SSHD, args)?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    Err(sshd_failed(&out, obelus))
}

/// `sshd -G` that exited with a failure, and what it said, if anything.
fn sshd_failed(out: &std::process::Output, obelus: Obelus) -> Error {
    let said = String::from_utf8_lossy(&out.stderr);
    let said = said.trim();
    if said.is_empty() {
        Error::new(format!("{SSHD} -G failed ({})", out.status), obelus)
    } else {
        Error::new(format!("{SSHD} -G failed ({}): {said}", out.status), obelus)
    }
}

fn validate_sshd_dropin(path: &str) -> Res<()> {
    sshd_parse(Some(path), Obelus("forlorn kumquat"))
        .map(|_| ())
        .map_err(|e| e.context(|m| format!("generated sshd drop-in is not valid: {m}")))
}

/// Whether a configuration printed by `sshd -G` denies the sandbox group.
/// sshd prints one `DenyGroups` line per group; the keyword's case has
/// changed between versions.
fn denies_sandbox_group(printed: &str) -> bool {
    printed.lines().any(|line| {
        let mut words = line.split_whitespace();
        words
            .next()
            .is_some_and(|k| k.eq_ignore_ascii_case("DenyGroups"))
            && words.any(|g| g == SANDBOX_GROUP)
    })
}

/// The drop-in only counts if sshd reads it: `config` must parse as a whole
/// and must include the drop-in directory.
fn check_sshd_reads_dropin(config: Option<&str>) -> Res<()> {
    let shown = config.unwrap_or("/etc/ssh/sshd_config");
    let printed = sshd_parse(config, Obelus("smug platypus")).map_err(|e| {
        e.context(|m| format!("sshd rejects its configuration ({shown}), so SSH logins of sandbox accounts cannot be ruled out; fix it and run the install again: {m}"))
    })?;
    if denies_sandbox_group(&printed) {
        return Ok(());
    }
    Err(sv2_common::Error::new(format!("sshd does not read {}: {shown} needs the line 'Include {SSHD_DROPIN_DIR}/*' before any other setting; add it and run the install again.", sshd_dropin_path()), Obelus("pompous umbrella")))
}

fn install_sshd_dropin() -> Res<()> {
    let dir = sys::open_dir(SSHD_DROPIN_DIR)
        .map_err(|e| {
            e.context(|m| format!("{m}: this sshd has no drop-in directory, so SSH logins of sandbox accounts cannot be refused."))
        })?;
    let st = sys::fstat(&dir)?;
    if st.uid != 0 || st.mode & 0o022 != 0 {
        return Err(sv2_common::Error::new(
            format!("{SSHD_DROPIN_DIR} is not a root-only directory."),
            Obelus("sullen colander"),
        ));
    }
    sys::write_atomic(
        SSHD_DROPIN_DIR,
        SSHD_DROPIN_NAME,
        sshd_dropin_content().as_bytes(),
        0o644,
        validate_sshd_dropin,
    )?;
    check_sshd_reads_dropin(None)
}

/// The group's ID comes from the registry's allocator, not from
/// `dseditgroup`: an ID that a removed sandbox once had would hand every
/// sandbox the files that one left in `/tmp` with group access.
fn ensure_sandbox_group(reg: &mut Registry) -> Res<()> {
    match ds::group_real_name(SANDBOX_GROUP)? {
        None => {
            let gid = reg.allocate_id(sys::id_in_use)?;
            save_registry(reg)?;
            ds::create_group_with_id(SANDBOX_GROUP, gid, SANDBOX_GROUP_REAL_NAME)
        }
        Some(real) if real == SANDBOX_GROUP_REAL_NAME => Ok(()),
        Some(real) => Err(sv2_common::Error::new(format!("a group named {SANDBOX_GROUP} already exists ('{real}') and was not created by sv2; refusing to use it."), Obelus("hesitant beanstalk"))),
    }
}

/// `SSH_SELF_GROUP`, made as `ensure_sandbox_group` makes its group.
fn ensure_ssh_self_group(reg: &mut Registry) -> Res<()> {
    match ds::group_real_name(SSH_SELF_GROUP)? {
        None => {
            let gid = reg.allocate_id(sys::id_in_use)?;
            save_registry(reg)?;
            ds::create_group_with_id(SSH_SELF_GROUP, gid, SSH_SELF_GROUP_REAL_NAME)
        }
        Some(real) if real == SSH_SELF_GROUP_REAL_NAME => Ok(()),
        Some(real) => Err(sv2_common::Error::new(format!("a group named {SSH_SELF_GROUP} already exists ('{real}') and was not created by sv2; refusing to use it."), Obelus("prickly gondola"))),
    }
}

/// What install makes of an existing account named `RESERVED_ACCOUNT`, from
/// its `RealName` and `UniqueID` as `ds::user_attr` reads them: Ok(Some(uid))
/// to keep the ID it has, Ok(None) to give it a new one, Err(()) when the
/// account is not sandvault2's.
///
/// A record with neither attribute is one a killed install created just
/// before marking it; nobody can log in to it, so it is completed.
fn reserved_account_id(real_name: Option<&str>, uid: Option<&str>) -> Result<Option<u32>, ()> {
    match real_name {
        None => Ok(None),
        Some(r) if r == RESERVED_ACCOUNT_REAL_NAME => Ok(uid.and_then(|u| u.parse().ok())),
        Some("") if uid.is_none_or(str::is_empty) => Ok(None),
        Some(_) => Err(()),
    }
}

/// Take the name `RESERVED_ACCOUNT` with a hidden account, so that no new
/// account gets `WORKSPACE_ROOT` as its home folder. Without it, an admin
/// who creates an account named `sv2` in System Settings is asked whether to
/// use the folder that is already there, and saying yes can give that
/// account every workspace.
fn reserve_workspace_name(reg: &mut Registry) -> Res<()> {
    let real_name = ds::user_attr(RESERVED_ACCOUNT, "RealName")?;
    let uid = ds::user_attr(RESERVED_ACCOUNT, "UniqueID")?;
    let existing = reserved_account_id(real_name.as_deref(), uid.as_deref()).map_err(|()| {
        sv2_common::Error::new(format!("an account named {RESERVED_ACCOUNT} already exists, and sandvault2 did not create it. sandvault2 keeps its workspaces in {WORKSPACE_ROOT}, which is that account's home folder. Rename or delete the account, then run the install again."), Obelus("homesick pelican"))
    })?;
    let uid = match existing {
        Some(uid) => uid,
        None => {
            let uid = reg.allocate_id(sys::id_in_use)?;
            save_registry(reg)?;
            uid
        }
    };
    ds::ensure_reserved_user(RESERVED_ACCOUNT, uid, RESERVED_ACCOUNT_REAL_NAME)
}

fn reserved_account_is_ours() -> Res<bool> {
    Ok(ds::user_attr(RESERVED_ACCOUNT, "RealName")?.as_deref() == Some(RESERVED_ACCOUNT_REAL_NAME))
}

fn ensure_allowed_group() -> Res<()> {
    match ds::group_real_name(ALLOWED_GROUP)? {
        None => ds::create_group_auto_id(ALLOWED_GROUP, ALLOWED_GROUP_REAL_NAME),
        Some(real) if real == ALLOWED_GROUP_REAL_NAME => Ok(()),
        Some(real) => Err(sv2_common::Error::new(format!("a group named {ALLOWED_GROUP} already exists ('{real}') and was not created by sv2; refusing to use it."), Obelus("bashful bobbin"))),
    }
}

/// Copy the running executable to the root-owned helper path. This is the
/// one place root reads a file the admin controls: the admin chose to run it
/// as root, with a password, a moment ago.
///
/// The file is found by path a second time, so whoever can write its
/// directory could swap it between sudo's exec and this read. That is not
/// defended against, because it gains them nothing: they could have swapped
/// it before sudo ran it, and been root outright. The defence is where the
/// file is installed from, not here.
fn install_helper_binary() -> Res<()> {
    let me = std::env::current_exe().map_err(|e| {
        sv2_common::Error::new(
            format!("cannot find my own executable: {e}"),
            Obelus("smug walrus"),
        )
    })?;
    if me == std::path::Path::new(HELPER_PATH) {
        return Ok(());
    }
    let bytes = std::fs::read(&me).map_err(|e| {
        sv2_common::Error::new(
            format!("read {}: {e}", me.display()),
            Obelus("fickle ferret"),
        )
    })?;
    match std::fs::create_dir(HELPER_DIR) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => {
            return Err(sv2_common::Error::new(
                format!("create {HELPER_DIR}: {e}"),
                Obelus("capricious anvil"),
            ))
        }
    }
    let dir = sys::open_dir(HELPER_DIR)?;
    let st = sys::fstat(&dir)?;
    if st.uid != 0 || st.mode & 0o022 != 0 {
        return Err(sv2_common::Error::new(
            format!("{HELPER_DIR} is not a root-only directory."),
            Obelus("earnest parsnip"),
        ));
    }
    sys::write_atomic(HELPER_DIR, HELPER_NAME, &bytes, 0o755, |_| Ok(()))
}

pub fn install(caller: &Caller) -> Res<()> {
    install_steps(caller).map_err(doctor_hint)
}

fn install_steps(caller: &Caller) -> Res<()> {
    install_helper_binary()?;

    sys::ensure_root_dir(STATE_DIR)?;
    sys::ensure_root_dir(&format!("{STATE_DIR}/{PROFILES_DIR_NAME}"))?;
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(lock_path())
        .map_err(|e| {
            sv2_common::Error::new(
                format!("create {}: {e}", lock_path()),
                Obelus("squeamish hornpipe"),
            )
        })?;
    let _lock = lock(true)?;

    let mut reg = if sys::exists(&registry_path()) {
        load_registry()?
    } else {
        let reg = Registry::default();
        save_registry(&reg)?;
        reg
    };
    reject_sandbox_caller(&reg, caller)?;

    // The name first: once the directory exists, a new account by its name
    // would be offered it.
    reserve_workspace_name(&mut reg)?;
    ensure_workspace_root()?;

    ensure_allowed_group()?;
    ds::add_member(&caller.name, ALLOWED_GROUP)?;

    // The SSH route out of the sandbox. Upgrade path: accounts created by a
    // version without the group join it here. (An `adding` profile joins when
    // its `profile add` is run again; it has no session until then.) Each
    // goes to the group its policy says below, once its file is rendered.
    ensure_sandbox_group(&mut reg)?;
    ensure_ssh_self_group(&mut reg)?;
    for e in reg.entries.iter().filter(|e| e.state == State::Active) {
        ds::add_member(&e.account(), SANDBOX_GROUP)?;
    }
    install_sshd_dropin()?;

    // Upgrade path for the sandbox profiles: re-render every profile the
    // registry lists from the policy kept for it, so that a profile on a
    // built-in policy gets this version's. sshd's configuration parses here:
    // installing the drop-in has just required it.
    //
    // A kept policy that includes a built-in policy this helper no longer
    // has does not render. Its old file goes, so that no session starts on
    // it, and the others are rendered all the same: `launch` names the fix.
    let found = find_ssh_ports();
    for e in reg.entries.iter().filter(|e| e.state == State::Active) {
        let kept = read_kept_policy(&e.host_user, &e.profile)?;
        if let Err(err) = sandbox::render(&e.host_user, &e.profile, Some(e.id), &kept, &found.ports)
        {
            sys::remove_file(&profile_file(&e.host_user, &e.profile))?;
            // No session, and no login either.
            set_ssh_groups(&e.account(), SshLogin::Refused)?;
            crate::warn(&err.context(|m| {
                format!(
                    "profile {} of {} has no sandbox file until its policy is set again: {m}",
                    e.profile, e.host_user
                )
            }));
            continue;
        }
        write_with_ssh_groups(e, &kept, &found.ports)?;
    }

    // Last: the sudoers line makes the rest reachable.
    sys::write_atomic(
        SUDOERS_DIR,
        SUDOERS_NAME,
        sudoers_content().as_bytes(),
        0o440,
        validate_sudoers,
    )?;

    // The artifact versions are not shown: `sv2 --version` has them.
    sys::tell(
        Block::new("Install sandvault2", sv2_common::VERSION).field(
            "allowed",
            Value::new()
                .name(caller.name.as_str())
                .dim(" (`sv2 run shell` starts a sandbox)"),
        ),
    );
    Ok(())
}

/// Refuses while any profile exists, unless `all_profiles` is set.
///
/// Removes exactly what the registry lists, then the installed artifacts,
/// except the registry itself. With every profile gone it holds only
/// `next-id`, which is what keeps an account ID from being given out twice:
/// a sandbox created after a reinstall must not get the ID of an earlier
/// one, and with it the files that one left in `/tmp`.
///
/// The exclusive lock keeps every `call` verb out while accounts go. One
/// profile that cannot be removed does not stop the others, but it does stop
/// the uninstall before the sudoers line, registry and helper are touched:
/// the machine is left installed and consistent, and `sv2 uninstall` can be
/// run again.
/// Why `uninstall` will not go ahead: the profiles that exist, each with
/// the user it belongs to. A profile is a sandbox home with whatever the
/// agents kept in it (logins, installed programs), and none of that comes
/// back. So it goes only when asked for by name: by each user's own
/// `profile remove`, or by `uninstall --all-profiles`.
fn profiles_in_the_way(reg: &Registry) -> Option<Error> {
    if reg.entries.is_empty() {
        return None;
    }
    let mut lines: Vec<String> = reg
        .entries
        .iter()
        .map(|e| format!("  {}: {} (account {})", e.host_user, e.profile, e.account()))
        .collect();
    lines.sort();
    Some(Error::new(
        format!(
            "not uninstalled: these sandbox profiles exist, and uninstalling deletes their accounts and sandbox homes for good:\n{}\nRemove them first (each user: sv2 profile remove NAME), or remove everything with: sv2 uninstall --all-profiles",
            lines.join("\n")
        ),
        Obelus("squeamish teacup"),
    ))
}

/// Before uninstall removes `WORKSPACE_ROOT`: remove each workspace in it
/// that is empty, and each user's directory left empty. `profile remove`
/// keeps a workspace with files in it; once its user has emptied it, nobody
/// but root can remove the directory (its parent is root's), and it would
/// keep `WORKSPACE_ROOT`, and with it the reserved account, for good.
///
/// Only rmdir, which removes nothing but an empty directory and follows no
/// link. Names are listed only in root's directories: `WORKSPACE_ROOT` and
/// the per-user directories in it, which only root can write; a workspace
/// is never read. Returns the workspaces that stay, for the user to see.
fn remove_empty_workspaces(root: &std::os::fd::OwnedFd) -> Vec<String> {
    let names = |path: &str| -> Vec<String> {
        std::fs::read_dir(path)
            .map(|dir| {
                dir.filter_map(|e| e.ok()?.file_name().into_string().ok())
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut kept = Vec::new();
    let mut users = names(WORKSPACE_ROOT);
    users.sort();
    for user in users {
        let user_path = format!("{WORKSPACE_ROOT}/{user}");
        let Ok(user_dir) = sys::open_dir_at(root, &user) else {
            continue;
        };
        if !matches!(sys::fstat(&user_dir), Ok(st) if st.uid == 0) {
            continue;
        }
        let mut profiles = names(&user_path);
        profiles.sort();
        for profile in profiles {
            if !matches!(
                sys::try_rmdir_at(&user_dir, &profile),
                Ok(sys::Rmdir::Removed)
            ) {
                kept.push(format!("{user_path}/{profile}"));
            }
        }
        let _ = sys::rmdir_at(root, &user);
    }
    kept
}

pub fn uninstall(all_profiles: bool) -> Res<()> {
    if sys::exists(&lock_path()) {
        let _lock = lock(true)?;
        if sys::exists(&registry_path()) {
            let mut reg = load_registry()?;
            if !all_profiles {
                if let Some(refusal) = profiles_in_the_way(&reg) {
                    return Err(refusal);
                }
            }
            let all: Vec<(u32, String)> = reg
                .entries
                .iter()
                .map(|e| (e.host_uid, e.profile.clone()))
                .collect();
            // One obelus is shown: that of the first profile that could not
            // be removed.
            let mut failures = Vec::new();
            let mut first: Option<Error> = None;
            for (host_uid, profile) in all {
                if let Err(e) = remove_entry(&mut reg, host_uid, &profile) {
                    failures.push(format!(
                        "profile {profile} of UID {host_uid}: {}",
                        e.message()
                    ));
                    first.get_or_insert(e);
                }
            }
            if let Some(first) = first {
                return Err(first.context(|_| {
                    format!(
                        "not uninstalled; these profiles could not be removed:\n  {}",
                        failures.join("\n  ")
                    )
                }));
            }
        }
        sys::remove_file(&sudoers_path())?;
        if let Ok(state) = sys::open_dir(STATE_DIR) {
            let _ = sys::rmdir_at(&state, PROFILES_DIR_NAME);
        }
        sys::remove_file(&lock_path())?;
    }
    sys::remove_file(&sudoers_path())?;
    let mut done = Block::new("Uninstall sandvault2", "");
    // Every sandbox account is gone, so there is nobody left to refuse.
    sys::remove_file(&sshd_dropin_path())?;
    for (group, real_name) in [
        (SANDBOX_GROUP, SANDBOX_GROUP_REAL_NAME),
        (SSH_SELF_GROUP, SSH_SELF_GROUP_REAL_NAME),
    ] {
        match ds::group_real_name(group)? {
            Some(real) if real == real_name => ds::delete_group(group)?,
            Some(_) => done.more(
                "group",
                Value::new().name(group).plain(" kept: not created by sv2"),
            ),
            None => {}
        }
    }
    // The registry stays, and nothing is said about it: it is sandvault's
    // own bookkeeping, not something the user has to look after.
    if !sys::exists(&registry_path()) {
        if let Ok(parent) = sys::open_dir("/Library/Application Support") {
            if !sys::rmdir_at(&parent, "sandvault2")? {
                done.push(
                    "state",
                    Value::new().path(STATE_DIR).plain(" kept: not empty"),
                );
            }
        }
    }

    match ds::group_real_name(ALLOWED_GROUP)? {
        Some(real) if real == ALLOWED_GROUP_REAL_NAME => ds::delete_group(ALLOWED_GROUP)?,
        Some(_) => done.more(
            "group",
            Value::new()
                .name(ALLOWED_GROUP)
                .plain(" kept: not created by sv2"),
        ),
        None => {}
    }

    if let Ok(users) = sys::open_dir("/Users") {
        // Only when it is ours; rmdir removes it only when empty.
        if let Ok(root) = sys::open_dir_at(&users, RESERVED_ACCOUNT) {
            if sys::fstat(&root)?.uid == 0 {
                let kept = remove_empty_workspaces(&root);
                if !sys::rmdir_at(&users, RESERVED_ACCOUNT)? {
                    done.push(
                        "workspaces",
                        Value::new()
                            .path(WORKSPACE_ROOT)
                            .plain(" kept: these still have files"),
                    );
                    for path in kept {
                        done.more("workspaces", Value::new().path(path));
                    }
                }
            }
        }
    }
    // The name stays taken for as long as the directory is there.
    if reserved_account_is_ours()? {
        if sys::exists(WORKSPACE_ROOT) {
            done.push(
                "account",
                Value::new().name(RESERVED_ACCOUNT).plain(format!(
                    " kept: keeps {WORKSPACE_ROOT} from becoming a new account's home folder"
                )),
            );
        } else {
            ds::delete_user(RESERVED_ACCOUNT)?;
        }
    }

    sys::remove_file(HELPER_PATH)?;
    sys::tell(done);
    Ok(())
}

fn check_allowable_user(user: &str) -> Res<sys::Passwd> {
    if !valid_host_user(user) {
        return Err(sv2_common::Error::new(
            format!("invalid user name '{user}'"),
            Obelus("raucous chandelier"),
        ));
    }
    let pw = sys::passwd_by_name(user).ok_or_else(|| {
        sv2_common::Error::new(format!("no such user: {user}"), Obelus("cheeky gumdrop"))
    })?;
    if pw.uid == 0 {
        return Err(sv2_common::Error::new(
            "root cannot be a sandvault user.",
            Obelus("unruly ocelot"),
        ));
    }
    if user == RESERVED_ACCOUNT && reserved_account_is_ours()? {
        return Err(sv2_common::Error::new(format!("{user} is the account that keeps the name of {WORKSPACE_ROOT} taken; nobody uses it."), Obelus("haphazard canoe")));
    }
    let _lock = lock(false)?;
    if load_registry()?.is_sandbox_id(pw.uid) {
        return Err(sv2_common::Error::new(
            format!("{user} is a sandbox account."),
            Obelus("solemn seahorse"),
        ));
    }
    Ok(pw)
}

pub fn user_allow(user: &str) -> Res<()> {
    check_allowable_user(user)?;
    ensure_allowed_group()?;
    ds::add_member(user, ALLOWED_GROUP)?;
    sys::tell(Block::new("Allow user", user).field("may", "create sandboxes"));
    Ok(())
}

pub fn user_deny(user: &str) -> Res<()> {
    if !valid_host_user(user) {
        return Err(sv2_common::Error::new(
            format!("invalid user name '{user}'"),
            Obelus("scatterbrained pickle"),
        ));
    }
    match ds::group_real_name(ALLOWED_GROUP)? {
        Some(real) if real == ALLOWED_GROUP_REAL_NAME => {}
        _ => {
            return Err(sv2_common::Error::new(
                "sandvault2 is not installed.",
                Obelus("hopeful parsnip"),
            ))
        }
    }
    ds::remove_member(user, ALLOWED_GROUP)?;
    sys::tell(
        Block::new("Deny user", user)
            .field("may not", "create or enter sandboxes")
            .field("profiles", "kept"),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOCTOR: &str = "; to find what is wrong, run: sv2 doctor";

    /// The user running the tests, as the helper's caller.
    fn this_user() -> Caller {
        Caller {
            uid: sys::getuid(),
            gid: 20,
            name: "pat".into(),
        }
    }

    /// An install that stops at its first change (here: this user may not
    /// write the helper's directory) says to run `sv2 doctor`.
    #[test]
    fn an_install_that_stops_partway_points_at_doctor() {
        // Run as root, install would replace the helper with this test.
        assert_ne!(sys::getuid(), 0, "run the tests as a user, not root");
        let e = install(&this_user()).expect_err("a user cannot install");
        assert!(e.message().ends_with(DOCTOR), "{}", e.shown());
        assert!(!DOCTOR_HAS_NOTHING_TO_ADD.contains(&e.obelus()));
    }

    /// A refusal that says what to do does not: install refusing a sandbox
    /// account, and profile add refusing a name that is no profile name.
    #[test]
    fn a_refusal_does_not_point_at_doctor() {
        let me = this_user();
        let reg = Registry {
            entries: vec![Entry {
                host_uid: 501,
                host_user: "someone".into(),
                profile: "default".into(),
                id: me.uid,
                state: State::Active,
            }],
            ..Registry::default()
        };
        let refused = reject_sandbox_caller(&reg, &me).expect_err("a sandbox account");
        let shown = doctor_hint(refused.clone());
        assert_eq!(shown, refused);
        assert!(!shown.message().contains("sv2 doctor"), "{}", shown.shown());

        let e = profile_add(&me, "Not A Name", None).expect_err("an invalid name");
        assert!(
            e.message().starts_with("invalid profile name"),
            "{}",
            e.shown()
        );
        assert!(!e.message().contains("sv2 doctor"), "{}", e.shown());
    }

    /// The hint goes on the first line, beside the obelus, and the obelus
    /// stays the one of the place that found the problem.
    #[test]
    fn the_hint_ends_the_first_line() {
        let e = Error::new("one\ntwo", test_obelus());
        assert_eq!(
            doctor_hint(e).shown(),
            format!("one{DOCTOR} (crestfallen squid)\ntwo")
        );
    }

    /// Each refusal listed is made in this file, so that one renamed or
    /// gone does not leave the list naming nothing.
    #[test]
    fn the_refusals_without_the_hint_are_made_here() {
        let source = include_str!("ops.rs");
        let open = concat!("Obel", "us(\"");
        for words in DOCTOR_HAS_NOTHING_TO_ADD {
            assert!(
                source.contains(&format!("{open}{words}\")")),
                "no obelus '{words}' in ops.rs"
            );
        }
    }

    #[test]
    fn the_shared_temporary_directories_are_searched_by_owner_at_the_top() {
        assert_eq!(
            shared_temp_find_args(1304, CLEARING_TOOLS[4]).join(" "),
            "/private/tmp /private/var/tmp -mindepth 1 -maxdepth 1 -user 1304 -exec /bin/rm -rf -- {} +"
        );
        assert_eq!(
            shared_temp_find_args(1304, CLEARING_TOOLS[1]).join(" "),
            "/private/tmp /private/var/tmp -mindepth 1 -maxdepth 1 -user 1304 -exec /usr/bin/find {} -type p -delete ;"
        );
        // The last tool is the one that removes; the others only clear.
        assert_eq!(CLEARING_TOOLS.last(), Some(&REMOVE));
    }

    /// rm alone first, as it is all most trees need; then the clearing
    /// passes, as many as asked for.
    #[test]
    fn a_tree_is_cleared_only_when_rm_alone_has_not_removed_it() {
        let passes: Vec<_> = clearing_passes(2).collect();
        assert_eq!(passes, [&[REMOVE][..], &CLEARING_TOOLS, &CLEARING_TOOLS]);
    }

    /// A FIFO is deleted before `chmod -N`, which opens what it changes,
    /// and would wait on it for good; after the flags that would keep it.
    #[test]
    fn fifos_go_after_the_flags_and_before_chmod_opens_them() {
        let at = |argv: &[&str]| CLEARING_TOOLS.iter().position(|t| *t == argv).unwrap();
        let fifos = at(&["/usr/bin/find", "{}", "-type", "p", "-delete"]);
        assert!(at(&["/usr/bin/chflags", "-R", "nouchg,nouappnd", "{}"]) < fifos);
        assert!(fifos < at(&["/bin/chmod", "-R", "-N", "{}"]));
        assert_eq!(
            on(CLEARING_TOOLS[1], "/Users/a b").join(" "),
            "/usr/bin/find /Users/a b -type p -delete"
        );
    }

    /// What the clearing tools do to a tree with a FIFO in it: they come
    /// back, and the tree is gone. Before the FIFOs were deleted first,
    /// `chmod -R -N` waited in `open` until killed.
    #[test]
    fn the_clearing_tools_finish_on_a_tree_with_a_fifo() {
        let dir = std::env::temp_dir().join(format!("sv2-clearing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("t")).unwrap();
        let fifo = std::ffi::CString::new(dir.join("t/in").to_str().unwrap()).unwrap();
        // SAFETY: a path we own, as a C string.
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o644) }, 0);
        let path = dir.to_str().unwrap();
        for tool in CLEARING_TOOLS {
            let argv = on(tool, path);
            let out = sys::run_timed(
                argv[0],
                &argv[1..],
                Duration::from_secs(20),
                Duration::from_secs(20),
                &|| {},
            )
            .unwrap();
            assert!(out.is_some(), "{} did not finish", argv.join(" "));
        }
        assert!(!dir.exists());
    }

    /// This user's own directory is found, by its owner, and nobody else's.
    #[test]
    fn an_accounts_directories_under_var_folders_are_found_by_owner() {
        let uid = sys::getuid();
        let temp = sys::user_temp_dir().expect("this user has a temporary directory");
        let temp = std::fs::canonicalize(&temp).unwrap();
        let dirs = user_dirs_of(uid);
        assert!(!dirs.is_empty());
        let mut holds_temp = false;
        for (_, group, name) in &dirs {
            let path = format!("{USER_DIRS_ROOT}/{group}/{name}");
            let meta = std::fs::symlink_metadata(&path).unwrap();
            assert!(meta.is_dir(), "{path}");
            assert_eq!(std::os::unix::fs::MetadataExt::uid(&meta), uid, "{path}");
            holds_temp |= temp.starts_with(&path);
        }
        assert!(holds_temp, "{} is in none of them", temp.display());
    }

    /// The obelus the tests give what sshd said.
    fn test_obelus() -> Obelus {
        Obelus("crestfallen squid")
    }

    /// What sshd said, as `find_ssh_ports` passes it on.
    fn sshd_said(text: &str) -> Error {
        Error::new(text, test_obelus())
    }

    /// Each generated file is pinned to its version number. When this fails,
    /// the text changed: bump the file's version in sv2_common (installed
    /// machines are then told to run `sv2 install`) and record the new
    /// fingerprint here.
    #[test]
    fn generated_files_are_pinned_to_their_versions() {
        let now = [
            ("sudoers", SUDOERS_VERSION, sudoers_content()),
            ("sshd drop-in", SSHD_DROPIN_VERSION, sshd_dropin_content()),
            (
                "sandbox profile",
                SANDBOX_PROFILE_VERSION,
                sandbox::render("pat", "work", Some(612), &Kept::default_policy(), &[]).unwrap(),
            ),
        ]
        .map(|(name, version, text)| (name, version, sys::fingerprint(&text)));
        let pinned = [
            ("sudoers", 2, 2_912_536_391_597_273_097u64),
            ("sshd drop-in", 2, 14_238_146_187_811_661_363),
            ("sandbox profile", 36, 913_619_064_524_420_915),
        ];
        assert_eq!(
            now, pinned,
            "a generated file's text changed: bump its version and update its pin"
        );
    }

    /// `sv2 doctor` reads the sandbox files where the helper writes them,
    /// and `sv2` the kept policies.
    #[test]
    fn the_sandbox_file_is_where_sv2_looks_for_it() {
        assert_eq!(
            profile_file("pat", "work"),
            sv2_common::sandbox_profile_file("pat", "work")
        );
        assert_eq!(
            kept_policy_file("pat", "work"),
            sv2_common::kept_policy_file("pat", "work")
        );
    }

    #[test]
    fn finds_the_ssh_ports_of_this_mac() {
        let services = "ssh 22/tcp\nssh 22/udp\n";
        let printed = "Port 22\nListenAddress 0.0.0.0:22\n";
        let found = ssh_ports_from(Some(services), Ok(printed));
        assert_eq!(found.ports, [22]);
        assert_eq!(found.sshd_error, None);
        // Either source alone can name another port.
        assert_eq!(
            ssh_ports_from(Some("ssh 2200/tcp\n"), Ok(printed)).ports,
            [22, 2200]
        );
        assert_eq!(
            ssh_ports_from(Some(services), Ok("Port 2222\nPort 22\n")).ports,
            [22, 2222]
        );
        // A configuration sshd rejects: the other source still counts, and
        // the reason is kept for whoever asked.
        let broken = ssh_ports_from(Some("ssh 2200/tcp\n"), Err(sshd_said("line 3: bad")));
        assert_eq!(broken.ports, [22, 2200]);
        assert_eq!(
            broken.sshd_error.as_ref().map(Error::message),
            Some("line 3: bad")
        );
        // Nothing readable at all: port 22 remains.
        assert_eq!(ssh_ports_from(None, Err(sshd_said("x"))).ports, [22]);
    }

    /// On a real Mac: whatever is found, port 22 is among it, and the files
    /// are read without a privilege.
    #[test]
    fn finding_the_ssh_ports_works_here() {
        let found = find_ssh_ports();
        assert!(found.ports.contains(&22), "{:?}", found.ports);
    }

    #[test]
    fn a_session_needs_every_ssh_port_closed() {
        let plain =
            sandbox::render("pat", "work", Some(612), &Kept::default_policy(), &[]).unwrap();
        let moved =
            sandbox::render("pat", "work", Some(612), &Kept::default_policy(), &[2222]).unwrap();
        assert_eq!(ports_left_open_error("work", &plain, &[22]), Ok(()));
        // More closed than found now is accepted.
        assert_eq!(ports_left_open_error("work", &moved, &[22]), Ok(()));
        assert_eq!(ports_left_open_error("work", &moved, &[22, 2222]), Ok(()));
        // The port was moved after the file was written.
        let e = ports_left_open_error("work", &plain, &[22, 2222])
            .unwrap_err()
            .message()
            .to_string();
        assert!(e.contains("port 2222"), "{e}");
        assert!(e.ends_with("run: sv2 profile add work"), "{e}");
        // A file from before the rule.
        let old = plain.replace(&policy::ssh_port_rule(22), "");
        assert_ne!(old, plain);
        let e = ports_left_open_error("work", &old, &[22])
            .unwrap_err()
            .message()
            .to_string();
        assert!(e.contains("port 22,"), "{e}");
    }

    #[test]
    fn generated_files_carry_their_versions() {
        assert_eq!(
            stamped_version(&sudoers_content(), SUDOERS_STAMP),
            Some(SUDOERS_VERSION)
        );
        assert_eq!(
            stamped_version(&sshd_dropin_content(), SSHD_DROPIN_STAMP),
            Some(SSHD_DROPIN_VERSION)
        );
    }

    #[test]
    fn a_stale_or_missing_file_is_refused() {
        let dir = std::env::temp_dir().join(format!("sv2-stamp-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("file");
        let path = path.to_str().unwrap();
        let check = || {
            check_stamp(
                path,
                SUDOERS_STAMP,
                2,
                "do the fix",
                Obelus("frisky pelican"),
            )
        };

        let missing = check().unwrap_err().message().to_string();
        std::fs::write(path, "# sv2-sudoers-version: 2\nrule\n").unwrap();
        let current = check();
        std::fs::write(path, "# sv2-sudoers-version: 1\nrule\n").unwrap();
        let older = check().unwrap_err().message().to_string();
        std::fs::write(path, "# sv2-sudoers-version: 3\nrule\n").unwrap();
        let newer = check().unwrap_err().message().to_string();
        // What a version before the stamps wrote.
        std::fs::write(path, "# sandvault2 0.1.1: written by 'sv2 install'\nrule\n").unwrap();
        let unstamped = check().unwrap_err().message().to_string();
        std::fs::remove_dir_all(&dir).unwrap();

        assert_eq!(current, Ok(()));
        assert!(missing.contains("is missing; do the fix"), "{missing}");
        assert!(
            older.contains("is version 1") && older.ends_with("do the fix"),
            "{older}"
        );
        assert!(newer.contains("is version 3"), "{newer}");
        assert!(
            unstamped.contains("carries no version; do the fix"),
            "{unstamped}"
        );
    }

    #[test]
    fn uninstall_names_the_profiles_in_its_way() {
        assert_eq!(profiles_in_the_way(&Registry::default()), None);
        let reg = Registry::parse(
            "sv2-registry 1\nnext-id 603\n\
             profile 502 sam default 601 active\n\
             profile 501 pat work 600 adding\n\
             profile 501 pat default 602 removing\n",
        )
        .unwrap();
        let refusal = profiles_in_the_way(&reg).unwrap();
        let text = refusal.message();
        // Every profile, whatever its state, with its owner; sorted.
        let listed: Vec<&str> = text.lines().filter(|l| l.starts_with("  ")).collect();
        assert_eq!(
            listed,
            [
                "  pat: default (account sv2-pat-default)",
                "  pat: work (account sv2-pat-work)",
                "  sam: default (account sv2-sam-default)",
            ]
        );
        assert!(text.contains("sv2 uninstall --all-profiles"), "{text}");
        assert!(text.contains("sv2 profile remove NAME"), "{text}");
    }

    #[test]
    fn sudoers_covers_only_call_mode() {
        let text = sudoers_content();
        let rules: Vec<&str> = text.lines().filter(|l| !l.starts_with('#')).collect();
        assert_eq!(
            rules,
            [
                "%sv2-users ALL=(root) NOPASSWD: /Library/PrivilegedHelperTools/sv2-helper call *",
                "Defaults!/Library/PrivilegedHelperTools/sv2-helper use_pty",
            ]
        );
        assert!(text.ends_with('\n'));
    }

    /// visudo -c only parses the file, so this needs no privileges.
    #[test]
    fn sudoers_passes_visudo() {
        let path = std::env::temp_dir().join(format!("sv2-sudoers-test-{}", std::process::id()));
        std::fs::write(&path, sudoers_content()).unwrap();
        let ok = validate_sudoers(path.to_str().unwrap());
        std::fs::write(&path, "%sv2-users ALL=(root NOPASSWD /x\n").unwrap();
        let bad = validate_sudoers(path.to_str().unwrap());
        std::fs::remove_file(&path).unwrap();
        assert_eq!(ok, Ok(()));
        assert!(bad.is_err(), "visudo accepted a broken file");
    }

    fn sshd_rules(text: &str) -> Vec<&str> {
        text.lines()
            .filter(|l| !l.starts_with('#'))
            .map(str::trim)
            .collect()
    }

    #[test]
    fn sshd_dropin_refuses_the_sandbox_group() {
        let text = sshd_dropin_content();
        let refusals = [
            "PubkeyAuthentication no",
            "PasswordAuthentication no",
            "KbdInteractiveAuthentication no",
            "HostbasedAuthentication no",
            "AuthorizedKeysFile none",
            "AllowAgentForwarding no",
            "AllowTcpForwarding no",
            "AllowStreamLocalForwarding no",
            "X11Forwarding no",
            "PermitTunnel no",
            "PermitTTY no",
            "ForceCommand /usr/bin/false",
        ];
        let mut want = vec!["DenyGroups sv2-sandboxes", "Match Group sv2-sandboxes"];
        want.extend(refusals);
        // The group of a profile that may log in from this Mac: refused the
        // same, from every other address.
        want.extend([
            "Match Group sv2-sshself Address *,!127.0.0.1,!::1",
            "DenyGroups sv2-sshself",
        ]);
        want.extend(refusals);
        assert_eq!(sshd_rules(&text), want);
        assert!(text.ends_with('\n'));
        // Nothing but Match blocks may follow the first: it would apply to
        // the group only, and nothing global may come after the first Match
        // line.
        let first_match = text.lines().position(|l| l.starts_with("Match")).unwrap();
        assert!(text
            .lines()
            .skip(first_match + 1)
            .all(|l| l.starts_with("    ") || l.starts_with("Match Group ")));
    }

    #[test]
    fn finds_the_deny_line_sshd_prints() {
        // OpenSSH 10 prints keywords as written in the manual, older ones in
        // lower case; one line per group.
        assert!(denies_sandbox_group(
            "UsePAM yes\nDenyGroups other\nDenyGroups sv2-sandboxes\n"
        ));
        assert!(denies_sandbox_group("denygroups sv2-sandboxes\n"));
        assert!(denies_sandbox_group("denygroups other sv2-sandboxes\n"));
        assert!(!denies_sandbox_group("DenyGroups sv2-sandboxes-not\n"));
        assert!(!denies_sandbox_group("DenyUsers sv2-sandboxes\n"));
        assert!(!denies_sandbox_group("AllowGroups sv2-sandboxes\n"));
        assert!(!denies_sandbox_group(""));
    }

    /// A scratch directory for the sshd tests. sshd -G only parses, so this
    /// needs no privileges and no host keys.
    struct SshdFixture(std::path::PathBuf);

    impl SshdFixture {
        fn new(tag: &str) -> SshdFixture {
            let dir = std::env::temp_dir().join(format!("sv2-sshd-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("d")).unwrap();
            SshdFixture(dir)
        }

        fn write(&self, name: &str, text: &str) -> String {
            let path = self.0.join(name);
            std::fs::write(&path, text).unwrap();
            path.to_str().unwrap().to_string()
        }

        /// A main configuration shaped like the one macOS ships.
        fn main_config(&self) -> String {
            let include = format!("Include {}/d/*\n", self.0.display());
            self.write(
                "sshd_config",
                &(include + "AuthorizedKeysFile .ssh/authorized_keys\n"),
            )
        }
    }

    impl Drop for SshdFixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// What sshd applies to a member of `SSH_SELF_GROUP`, by address. Its
    /// Match block is asked about as one of the user running the test, who
    /// is in no such group; `sshd -T` wants a host key, made here.
    #[test]
    fn sshd_refuses_the_ssh_self_group_off_loopback() {
        let fx = SshdFixture::new("self");
        let key = fx.0.join("hostkey");
        let made = std::process::Command::new("/usr/bin/ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-f"])
            .arg(&key)
            .status()
            .unwrap();
        assert!(made.success());
        let me = sys::run("/usr/bin/id", ["-un"]).unwrap();
        let me = String::from_utf8_lossy(&me.stdout).trim().to_string();
        // The user may be in SANDBOX_GROUP itself (a test run in a sandbox):
        // its block is pointed at a group nobody is in.
        let text = sshd_dropin_content()
            .replace(
                &format!("Match Group {SSH_SELF_GROUP} "),
                &format!("Match User {me} "),
            )
            .replace(
                &format!("Match Group {SANDBOX_GROUP}\n"),
                "Match Group sv2-nosuchgroup\n",
            );
        assert!(text.contains(&format!("Match User {me} Address")));
        let config = fx.write("config", &text);
        let applied = |addr: &str| {
            let out = std::process::Command::new(SSHD)
                .arg("-T")
                .arg("-f")
                .arg(&config)
                .arg("-h")
                .arg(&key)
                .arg("-C")
                .arg(format!(
                    "user={me},addr={addr},host=x,laddr=127.0.0.1,lport=22"
                ))
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8_lossy(&out.stdout).to_lowercase()
        };
        for addr in ["127.0.0.1", "::1"] {
            let printed = applied(addr);
            assert!(printed.contains("forcecommand none"), "{addr}: {printed}");
            assert!(printed.contains("pubkeyauthentication yes"), "{addr}");
            assert!(!printed.contains("denygroups sv2-sshself"), "{addr}");
        }
        for addr in [
            "10.0.0.5",
            "192.168.1.20",
            "fe80::1",
            "::ffff:127.0.0.1",
            "127.0.0.2",
        ] {
            let printed = applied(addr);
            assert!(
                printed.contains("forcecommand /usr/bin/false"),
                "{addr}: {printed}"
            );
            assert!(printed.contains("pubkeyauthentication no"), "{addr}");
            assert!(printed.contains("authorizedkeysfile none"), "{addr}");
            assert!(printed.contains("denygroups sv2-sshself"), "{addr}");
        }
    }

    #[test]
    fn sshd_dropin_passes_sshd() {
        let fx = SshdFixture::new("valid");
        let good = fx.write("good", &sshd_dropin_content());
        let bad = fx.write("bad", "Match Group x\n    NoSuchKeyword yes\n");
        assert_eq!(validate_sshd_dropin(&good), Ok(()));
        assert!(
            validate_sshd_dropin(&bad).is_err(),
            "sshd accepted a broken file"
        );
    }

    /// The drop-in is read first, and macOS's own drop-in after it sets
    /// keywords that are errors inside a Match block. The configuration
    /// parses only if our Match block ends with our file.
    #[test]
    fn sshd_dropin_does_not_swallow_later_dropins() {
        let fx = SshdFixture::new("order");
        fx.write(&format!("d/{SSHD_DROPIN_NAME}"), &sshd_dropin_content());
        fx.write(
            "d/100-macos.conf",
            "UsePAM yes\nAcceptEnv LANG LC_*\nDenyGroups other\n",
        );
        let main = fx.main_config();
        assert_eq!(check_sshd_reads_dropin(Some(&main)), Ok(()));
        let printed = sshd_parse(Some(&main), test_obelus())
            .unwrap()
            .to_lowercase();
        // Global settings stay global: only the Match block changes these.
        assert!(printed.contains("usepam yes"), "{printed}");
        assert!(printed.contains("pubkeyauthentication yes"), "{printed}");
        assert!(printed.contains("forcecommand none"), "{printed}");
        assert!(printed.contains("denygroups other"), "{printed}");
    }

    #[test]
    fn a_dropin_sshd_does_not_read_is_an_error() {
        // No drop-in in the included directory.
        let fx = SshdFixture::new("absent");
        fx.write("d/100-macos.conf", "UsePAM yes\n");
        let main = fx.main_config();
        let err = check_sshd_reads_dropin(Some(&main))
            .unwrap_err()
            .message()
            .to_string();
        assert!(err.contains("does not read"), "{err}");

        // A main configuration without the Include line.
        fx.write(&format!("d/{SSHD_DROPIN_NAME}"), &sshd_dropin_content());
        let no_include = fx.write("no-include", "AuthorizedKeysFile .ssh/authorized_keys\n");
        let err = check_sshd_reads_dropin(Some(&no_include))
            .unwrap_err()
            .message()
            .to_string();
        assert!(err.contains("does not read"), "{err}");

        // A configuration that does not parse at all.
        let broken = fx.write("broken", "NoSuchKeyword yes\n");
        let err = check_sshd_reads_dropin(Some(&broken))
            .unwrap_err()
            .message()
            .to_string();
        assert!(err.contains("rejects its configuration"), "{err}");
    }

    /// The temp file `write_atomic` validates sits in the drop-in directory.
    /// Its name starts with a dot, so the Include glob must not pick it up:
    /// a half-written or invalid candidate would otherwise be live.
    #[test]
    fn sshd_ignores_the_temp_file_being_validated() {
        let fx = SshdFixture::new("temp");
        fx.write(
            &format!("d/.{SSHD_DROPIN_NAME}.tmp.123"),
            "NoSuchKeyword yes\n",
        );
        let main = fx.main_config();
        assert!(sshd_parse(Some(&main), test_obelus()).is_ok());
    }

    /// Install takes over only an account named sv2 that it made, or the
    /// empty record a killed install left; anybody else's is refused.
    #[test]
    fn the_reserved_name_is_taken_over_only_when_it_is_ours() {
        let ours = Some(RESERVED_ACCOUNT_REAL_NAME);
        // None yet: a new ID.
        assert_eq!(reserved_account_id(None, None), Ok(None));
        // Ours: the ID it has, or a new one when a killed run left it out.
        assert_eq!(reserved_account_id(ours, Some("612")), Ok(Some(612)));
        assert_eq!(reserved_account_id(ours, Some("")), Ok(None));
        // Created and killed before it was marked: nothing in it but a name.
        assert_eq!(reserved_account_id(Some(""), Some("")), Ok(None));
        // Somebody's: a person's account, or a record with an ID and no name.
        assert_eq!(
            reserved_account_id(Some("Sam V. Two"), Some("502")),
            Err(())
        );
        assert_eq!(reserved_account_id(Some(""), Some("502")), Err(()));
        assert_eq!(reserved_account_id(Some("sandvault2"), None), Err(()));
    }

    #[test]
    fn workspace_root_ace_cannot_remove_or_repermission_the_workspace() {
        let aces = workspace_aces("pat", "sv2-pat-work");
        let root = &aces[0];
        assert!(root.starts_with("user:sv2-pat-work allow "));
        for inherit in ["file_inherit", "directory_inherit", "only_inherit"] {
            assert!(!root.contains(inherit));
        }
        let rights: Vec<&str> = root.rsplit(' ').next().unwrap().split(',').collect();
        for denied in ["delete", "writesecurity", "chown"] {
            assert!(!rights.contains(&denied), "root ACE grants {denied}");
        }
        // Every other entry only takes effect on children.
        for ace in &aces[1..] {
            assert!(ace.contains("only_inherit"), "{ace}");
        }
    }

    /// `write_profile_file` writes the rendered file, then the kept policy,
    /// each renamed into place whole. Killed between the two, or with only
    /// the second rename reaching the disk after a power cut, the pair
    /// disagrees: no session may start, and the message names the command
    /// that makes them agree again.
    #[test]
    fn an_interrupted_write_refuses_a_session_and_names_the_repair() {
        let old = Kept::default_policy();
        let new = Kept {
            name: "t".to_string(),
            items: policy::parse(
                "(include \"sv2/default\")\n(allow file-read* (subpath \"/opt\"))",
            )
            .unwrap(),
        };
        let rendered = |k: &Kept| sandbox::render("pat", "work", Some(612), k, &[]).unwrap();

        // Not interrupted, before or after.
        policy_matches("work", &rendered(&old), &old).unwrap();
        policy_matches("work", &rendered(&new), &new).unwrap();

        // Killed between the renames: new rendered file, old kept policy.
        let err = policy_matches("work", &rendered(&new), &old)
            .unwrap_err()
            .message()
            .to_string();
        assert!(
            err.ends_with("run: sv2 profile set work --policy t"),
            "{err}"
        );

        // Only the second rename on disk: old rendered file, new kept
        // policy. Refused too; the command puts the old policy back.
        let err = policy_matches("work", &rendered(&old), &new)
            .unwrap_err()
            .message()
            .to_string();
        assert!(
            err.ends_with(&format!(
                "run: sv2 profile set work --policy {DEFAULT_POLICY}"
            )),
            "{err}"
        );

        // Same name, other text: a policy edited and set again.
        let edited = Kept {
            name: "t".to_string(),
            items: policy::parse("(include \"sv2/default\")").unwrap(),
        };
        let err = policy_matches("work", &rendered(&new), &edited)
            .unwrap_err()
            .message()
            .to_string();
        assert!(
            err.ends_with("run: sv2 profile set work --policy t"),
            "{err}"
        );

        // A rendered file without the policy line.
        let bare: String = rendered(&old)
            .lines()
            .filter(|l| !l.starts_with(policy::RENDERED_POLICY_KEY))
            .map(|l| format!("{l}\n"))
            .collect();
        let err = policy_matches("work", &bare, &old)
            .unwrap_err()
            .message()
            .to_string();
        assert!(err.ends_with("run: sv2 profile add work"), "{err}");
    }

    #[test]
    fn inherited_file_ace_has_no_execute() {
        for ace in workspace_aces("pat", "sv2-pat-work") {
            if ace.contains("file_inherit") {
                let rights: Vec<&str> = ace.rsplit(' ').next().unwrap().split(',').collect();
                assert!(!rights.contains(&"search"), "{ace}");
                assert!(!rights.contains(&"execute"), "{ace}");
            }
        }
    }
}

//! sv2: run AI agents in a sandboxed macOS user account.
//!
//! Runs as the host user and never as root. Everything privileged goes
//! through `sv2-helper` under sudo. `sv2` itself does not open, read, or
//! write anything inside a workspace or a sandbox home, with two
//! exceptions: `sv2 repair` (see `repair.rs`), and the renames of
//! `sv2 profile migrate` (see `migrate.rs`).

mod accounts;
mod agent;
mod args;
mod audit;
mod browser;
mod clipboard;
mod color;
mod completions;
mod credentials;
mod defs;
mod doctor;
mod help;
mod home;
mod identity;
mod migrate;
mod policies;
mod probe;
mod repair;
mod repo;
mod report;
mod repos;
mod said;
mod settings;
mod shell;
mod sync;
mod vartmp;
mod wizard;

use std::ffi::{OsStr, OsString};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use sv2_common::policy::{DEFAULT_IOS_POLICY, IOS_SIMULATOR_COMPONENT};
use sv2_common::Error;
use sv2_common::{
    install_version, Obelus, ALLOWED_GROUP, DEFAULT_PROFILE, EXIT_VERSION_MISMATCH, HELPER_PATH,
    LAUNCH_SESSION, LAUNCH_WRITE, MODE_ADMIN, MODE_CALL, UNINSTALL_ALL_PROFILES, VERSION,
};

use args::Cmd;

const SUDO: &str = "/usr/bin/sudo";

/// The agent that needs no definition. It is part of sv2, so that
/// `sv2 run shell` works whatever state the definitions are in; a
/// definition of the same name is never used.
const SHELL: &str = "shell";

/// Every name `sv2 run` accepts: `shell`, then the definitions found.
/// Nothing is ever looked up on PATH.
fn agent_names(sources: &agent::Sources) -> Vec<String> {
    let mut names = vec![SHELL.to_string()];
    names.extend(sources.names().into_iter().filter(|n| n != SHELL));
    names
}

/// The host user's home, from the account record and not from `HOME`,
/// which the caller's environment sets.
fn passwd_home() -> Option<PathBuf> {
    let me = accounts::by_uid(accounts::uid())?;
    let dir = me.home.to_str()?;
    dir.starts_with('/').then(|| PathBuf::from(dir))
}

/// A command line sv2 does not accept: said on stderr, and exit 2.
fn usage_error(e: &args::UsageError) -> ExitCode {
    let browsers = if e.browsers {
        agent::Sources::locate(agent::DefKind::Browser).names()
    } else {
        Vec::new()
    };
    let color = color::enabled(report::Stream::Err);
    eprint!("{}", help::usage_error(e, &browsers, color));
    ExitCode::from(2)
}

/// Say on stderr what went wrong: `Error: MESSAGE`. Lines that only
/// inform keep the prefix `sv2:`, so `Error:` and `Warning:` find the
/// problems.
fn error(e: &Error) {
    eprint!(
        "{}",
        help::error_line(e, color::enabled(report::Stream::Err))
    );
}

/// An error that ends the command.
fn fail(e: &Error) -> ExitCode {
    error(e);
    ExitCode::FAILURE
}

/// A problem that sv2 goes on after: `Warning: MESSAGE`.
fn warn(e: &Error) {
    eprint!(
        "{}",
        help::warning_line(e, color::enabled(report::Stream::Err))
    );
}

/// An error for the tests, where any message will do.
#[cfg(test)]
fn test_error(message: impl Into<String>) -> Error {
    Error::new(message, Obelus("rambunctious okapi"))
}

fn exit_code(status: std::process::ExitStatus) -> ExitCode {
    use std::os::unix::process::ExitStatusExt;
    match (status.code(), status.signal()) {
        (Some(c), _) => u8::try_from(c).map_or(ExitCode::FAILURE, ExitCode::from),
        (None, Some(sig)) => u8::try_from(sig).map_or(ExitCode::FAILURE, |sig| {
            ExitCode::from(128u8.wrapping_add(sig))
        }),
        _ => ExitCode::FAILURE,
    }
}

/// The helper that ships beside this `sv2`, used for `install` and the other
/// admin verbs. Found from the resolved path of this executable, never from
/// the current directory or `PATH`.
fn bundled_helper() -> Result<PathBuf, Error> {
    let exe = std::env::current_exe()
        .and_then(|p| p.canonicalize())
        .map_err(|e| {
            Error::new(
                format!("cannot find my own executable: {e}"),
                Obelus("gleeful compass"),
            )
        })?;
    let dir = exe
        .parent()
        .ok_or_else(|| Error::new("my executable has no directory", Obelus("worried rutabaga")))?;
    let candidates = [dir.join("sv2-helper"), dir.join("../libexec/sv2-helper")];
    candidates
        .iter()
        .find(|p| p.is_file())
        .cloned()
        .ok_or_else(|| {
            Error::new(
                format!("sv2-helper not found beside {}", exe.display()),
                Obelus("frazzled cuttlefish"),
            )
        })
}

/// install, uninstall, user allow/deny. sudo asks for a password: no
/// sandvault sudoers rule covers the helper's admin mode.
///
/// Only `install` runs the helper beside this `sv2`, which is how the helper
/// gets installed at all. Once a root-owned copy exists, the other verbs use
/// that one, so a prefix someone else can write is not run as root again.
fn admin(verb: &str, extra: &[&str]) -> ExitCode {
    match admin_told(verb, extra) {
        Ok((status, blocks)) => {
            said::say_all(&blocks);
            exit_code(status)
        }
        Err(code) => code,
    }
}

/// `admin`, with what the helper told returned instead of said.
fn admin_told(
    verb: &str,
    extra: &[&str],
) -> Result<(std::process::ExitStatus, Vec<said::Block>), ExitCode> {
    let helper = if verb != "install" && Path::new(HELPER_PATH).is_file() {
        PathBuf::from(HELPER_PATH)
    } else {
        bundled_helper().map_err(|e| fail(&e))?
    };
    let mut cmd = Command::new(SUDO);
    cmd.arg("-p")
        .arg(format!("Password required for 'sv2 {verb}': "))
        .arg("--")
        .arg(&helper)
        .args([MODE_ADMIN, install_version().as_str(), verb])
        .args(extra);
    told(&mut cmd, None, Obelus("petulant cauldron"))
}

/// Run `cmd`, a helper verb, with `input` on its standard input (else the
/// terminal's); its status, and the blocks it told (`sv2_common::said`).
/// A line of its standard output that is no block is passed on as it is.
fn told(
    cmd: &mut Command,
    input: Option<&[u8]>,
    obelus: Obelus,
) -> Result<(std::process::ExitStatus, Vec<said::Block>), ExitCode> {
    let mut child = cmd
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::inherit()
        })
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| fail(&Error::new(format!("cannot run {SUDO}: {e}"), obelus)))?;
    // A helper that has stopped reading (it refused the arguments) closes
    // the pipe; what it says then is the error, not the write's.
    if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
        use std::io::Write;
        let _ = stdin.write_all(text);
    }
    let out = child
        .wait_with_output()
        .map_err(|e| fail(&Error::new(format!("cannot wait for {SUDO}: {e}"), obelus)))?;
    let (blocks, other) = sv2_common::said::decode(&String::from_utf8_lossy(&out.stdout));
    for line in other {
        println!("{line}");
    }
    Ok((out.status, blocks))
}

fn call_command(verb: &str) -> Command {
    let mut cmd = Command::new(SUDO);
    // -n: never prompt. The sudoers line makes this passwordless for members
    // of the allowed group; for anyone else it fails at once.
    cmd.args(["-n", "--", HELPER_PATH, MODE_CALL])
        .arg(install_version())
        .arg(verb);
    cmd
}

/// The helper's `launch` for a new session of `profile`, for `kind`
/// (shell::Kind::label): its ID is made, and its record written, now
/// (audit::begin). The words after it are the caller's.
fn launch_command(profile: &str, kind: &str) -> Command {
    launch_session(profile, &audit::begin(profile, kind))
}

/// The helper's `launch` for session `session` of `profile`, whose record
/// is written.
fn launch_session(profile: &str, session: &str) -> Command {
    let mut cmd = call_command("launch");
    cmd.arg(profile).args([LAUNCH_SESSION, session]);
    cmd
}

fn check_installed() -> Result<(), Error> {
    if Path::new(HELPER_PATH).is_file() {
        Ok(())
    } else {
        Err(Error::new(
            "sandvault2 is not installed; an admin must run: sv2 install",
            Obelus("whimsical ferret"),
        ))
    }
}

fn explain_call_failure(status: std::process::ExitStatus) {
    if status.code() == Some(i32::from(EXIT_VERSION_MISMATCH)) {
        error(&Error::new(
            "the installed helper or its files are out of date; an admin must run: sv2 install",
            Obelus("lumbering unicycle"),
        ));
    } else if !in_allowed_group() {
        error(&Error::new(
            format!(
                "you are not in the {ALLOWED_GROUP} group; an admin must run: sv2 host user allow USER"
            ),
            Obelus("hopeful tortoise"),
        ));
    }
    // Otherwise the helper has already printed what went wrong.
}

/// Whether the current user is in the allowed group. Used only to choose a
/// hint after a failure; sudo makes the actual decision.
fn in_allowed_group() -> bool {
    Command::new("/usr/sbin/dseditgroup")
        .args(["-o", "checkmember", ALLOWED_GROUP])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Run a helper verb that returns (not `launch`), with `input` on its
/// standard input; the blocks it told, for the caller to say, with what
/// it did itself. When the verb fails, what it told is said at once.
fn call_with(
    verb: &str,
    extra: &[&str],
    input: Option<&[u8]>,
) -> Result<Vec<said::Block>, ExitCode> {
    check_installed().map_err(|e| fail(&e))?;
    let mut cmd = call_command(verb);
    cmd.args(extra);
    let (status, blocks) = told(&mut cmd, input, Obelus("obstinate hedgehog"))?;
    if status.success() {
        Ok(blocks)
    } else {
        said::say_all(&blocks);
        explain_call_failure(status);
        Err(exit_code(status))
    }
}

/// `call_with`, with the terminal's standard input.
fn call(verb: &str, extra: &[&str]) -> Result<Vec<said::Block>, ExitCode> {
    call_with(verb, extra, None)
}

/// The first of `blocks`, the one a verb tells, or an empty one named
/// `action` and `name` when it told none.
fn first_block(blocks: Vec<said::Block>, action: &str, name: &str) -> said::Block {
    blocks
        .into_iter()
        .next()
        .unwrap_or_else(|| said::Block::new(action, name))
}

#[derive(Debug, PartialEq, Eq)]
struct ProfileLine {
    name: String,
    state: String,
    account: String,
    workspace: String,
    /// `-` when the helper could not read the one it keeps.
    policy: String,
}

/// What `profile list` adds to the helper's line, all read on the host.
#[derive(Debug, PartialEq, Eq)]
struct ProfileDetails {
    /// The workspace's disk use, as `du -h` shows it, or `-`.
    disk: String,
    /// How many repositories sv2 made a deploy key for.
    deploy_keys: usize,
    /// `classic` or `fine-grained`: what `github token login` stored.
    gh_token: Option<&'static str>,
    /// The browser `profile set --browser` gave it.
    browser: Option<String>,
    /// The options of `sv2 run` it keeps, as `Settings::options_summary`
    /// writes them.
    options: String,
}

/// The table `profile list` prints, one line per profile: what tells
/// them apart, in 80 columns; `profile show` has the rest. Each column is
/// as wide as its longest cell, with two spaces between columns; the last
/// is not padded.
fn format_profile_table(profiles: &[(ProfileLine, ProfileDetails)]) -> String {
    const HEADINGS: [&str; 4] = ["PROFILE", "STATE", "POLICY", "BROWSER"];
    let mut rows = vec![HEADINGS.map(String::from)];
    for (p, d) in profiles {
        rows.push([
            p.name.clone(),
            p.state.clone(),
            p.policy.clone(),
            d.browser.clone().unwrap_or_else(|| "-".into()),
        ]);
    }
    let last = HEADINGS.len() - 1;
    let widths: Vec<usize> = (0..last)
        .map(|col| rows.iter().map(|r| r[col].len()).max().unwrap_or(0))
        .collect();
    rows.iter()
        .map(|r| {
            let mut line = String::new();
            for (cell, w) in r.iter().zip(&widths) {
                line.push_str(&format!("{cell:<w$}  "));
            }
            line.push_str(&r[last]);
            line.push('\n');
            line
        })
        .collect()
}

/// What `profile show` prints of one profile.
fn profile_block(p: &ProfileLine, d: &ProfileDetails) -> said::Block {
    let none = || said::Value::new().dim("none");
    let mut b = said::Block::new("Show profile", p.name.as_str())
        .field("state", p.state.as_str())
        .field("account", said::Value::new().name(p.account.as_str()))
        .field(
            "workspace",
            said::Value::new()
                .path(p.workspace.as_str())
                .dim(format!(" ({})", d.disk)),
        )
        .field("policy", said::Value::new().name(p.policy.as_str()));
    b.push(
        "browser",
        d.browser
            .as_deref()
            .map_or_else(none, |n| said::Value::new().name(n)),
    );
    b.push(
        "deploy keys",
        match d.deploy_keys {
            0 => none(),
            n => said::Value::new().count(n.to_string()),
        },
    );
    b.push(
        "gh token",
        d.gh_token.map_or_else(none, |t| said::Value::new().name(t)),
    );
    b.push(
        "options",
        if d.options == "-" {
            none()
        } else {
            said::Value::from(d.options.as_str())
        },
    );
    b
}

/// A size in KiB (what `du -k` prints) as `du -h` shows it: `512K`, `1.5M`,
/// `12G`.
fn human_size(kib: u64) -> String {
    const UNITS: [&str; 5] = ["K", "M", "G", "T", "P"];
    let mut value = kib as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit > 0 && value < 9.95 {
        format!("{value:.1}{}", UNITS[unit])
    } else {
        format!("{value:.0}{}", UNITS[unit])
    }
}

/// The disk use from what `du -sk` printed and whether it succeeded: `-`
/// without a number, and a `+` after one that leaves out files du could not
/// read.
fn disk_cell(stdout: &str, success: bool) -> String {
    let Some(kib) = stdout
        .split_whitespace()
        .next()
        .and_then(|n| n.parse::<u64>().ok())
    else {
        return "-".into();
    };
    let size = human_size(kib);
    if success {
        size
    } else {
        format!("{size}+")
    }
}

/// The disk use of each workspace, `du` run for all at once. As the host
/// user, who reads the workspace; `du` opens no file in it and follows no
/// link (review-guidelines section 1). Its complaints about files it could
/// not read are left out: the `+` says so.
fn workspace_disk_use(profiles: &[ProfileLine]) -> Vec<String> {
    let children: Vec<_> = profiles
        .iter()
        .map(|p| {
            Path::new(&p.workspace).is_dir().then(|| {
                Command::new("/usr/bin/du")
                    .args(["-skx", "--"])
                    .arg(&p.workspace)
                    .current_dir("/")
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()
                    .ok()
            })
        })
        .collect();
    children
        .into_iter()
        .map(
            |child| match child.flatten().map(|c| c.wait_with_output()) {
                Some(Ok(out)) => {
                    disk_cell(&String::from_utf8_lossy(&out.stdout), out.status.success())
                }
                _ => "-".into(),
            },
        )
        .collect()
}

/// Lines of `profile <name> <state> <account> <workspace> <policy>` from
/// the helper.
fn parse_profile_list(text: &str) -> Result<Vec<ProfileLine>, Error> {
    text.lines()
        .map(
            |line| match line.split(' ').collect::<Vec<_>>().as_slice() {
                ["profile", name, state, account, workspace, policy] => Ok(ProfileLine {
                    name: (*name).into(),
                    state: (*state).into(),
                    account: (*account).into(),
                    workspace: (*workspace).into(),
                    policy: (*policy).into(),
                }),
                _ => Err(Error::new(
                    format!("unexpected line from sv2-helper: {line}"),
                    Obelus("verbose muffin"),
                )),
            },
        )
        .collect()
}

fn list_profiles() -> Result<Vec<ProfileLine>, ExitCode> {
    check_installed().map_err(|e| fail(&e))?;
    let out = call_command("profile-list")
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| {
            fail(&Error::new(
                format!("cannot run {SUDO}: {e}"),
                Obelus("nervous croquet"),
            ))
        })?;
    if !out.status.success() {
        explain_call_failure(out.status);
        return Err(exit_code(out.status));
    }
    parse_profile_list(&String::from_utf8_lossy(&out.stdout)).map_err(|e| fail(&e))
}

/// The caller's profiles, for tab completion: none when sv2 is not
/// installed or the helper fails. Its stderr is dropped, unlike everywhere
/// else, because completion runs in the middle of the line being typed,
/// where a message would garble it; `sv2 profile list` says what is wrong.
/// `sudo -n` never asks for a password, so a TAB never waits for one.
fn profile_names_quietly() -> Vec<String> {
    if !Path::new(HELPER_PATH).is_file() {
        return Vec::new();
    }
    let Ok(out) = call_command("profile-list")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    parse_profile_list(&String::from_utf8_lossy(&out.stdout))
        .map(|profiles| profiles.into_iter().map(|p| p.name).collect())
        .unwrap_or_default()
}

fn profile_list() -> ExitCode {
    match profile_rows(None) {
        Err(code) => code,
        Ok(rows) if rows.is_empty() => {
            said::say(
                &said::Block::new("Profiles", "").field(
                    "none yet",
                    said::Value::new()
                        .command("sv2 run shell")
                        .plain(" creates the default one"),
                ),
            );
            ExitCode::SUCCESS
        }
        Ok(rows) => {
            print!("{}", format_profile_table(&rows));
            ExitCode::SUCCESS
        }
    }
}

/// `sv2 profile show NAME`, on standard output: it is what was asked for.
fn profile_show(name: &str) -> ExitCode {
    match profile_rows(Some(name)) {
        Err(code) => code,
        Ok(rows) => match rows.first() {
            Some((p, d)) => {
                said::print(&[profile_block(p, d)], report::Stream::Out);
                ExitCode::SUCCESS
            }
            None => fail(&Error::new(
                format!("no profile named '{name}'; create it with: sv2 profile add {name}"),
                Obelus("bashful marionette"),
            )),
        },
    }
}

/// The caller's profiles (or only `only`), with what sv2 reads of each on
/// the host. The disk use is only for one profile (`profile show`): `du`
/// walks every file of a workspace.
fn profile_rows(only: Option<&str>) -> Result<Vec<(ProfileLine, ProfileDetails)>, ExitCode> {
    let profiles: Vec<ProfileLine> = list_profiles()?
        .into_iter()
        .filter(|p| only.is_none_or(|n| p.name == n))
        .collect();
    let disk = if only.is_some() {
        workspace_disk_use(&profiles)
    } else {
        vec!["-".to_string(); profiles.len()]
    };
    let home = passwd_home();
    Ok(profiles
        .into_iter()
        .zip(disk)
        .map(|(p, disk)| {
            let (deploy_keys, gh_token, set) = match &home {
                Some(home) => (
                    credentials::deploy_key_count(home, &p.name),
                    credentials::token_kind(home, &p.name),
                    settings::load_from(home, &p.name).unwrap_or_default(),
                ),
                None => (0, None, settings::Settings::default()),
            };
            let d = ProfileDetails {
                disk,
                deploy_keys,
                gh_token,
                options: set.options_summary(),
                browser: set.browser,
            };
            (p, d)
        })
        .collect())
}

/// The caller's profile `profile`, active and ready for a session. The
/// default profile is created on first use; any other has to exist.
fn ensure_profile(profile: &str) -> Result<ProfileLine, ExitCode> {
    let mut profiles = list_profiles()?;
    if !profiles.iter().any(|p| p.name == profile) {
        if profile != DEFAULT_PROFILE {
            return Err(fail(&Error::new(
                format!("no profile named '{profile}'; create it with: sv2 profile add {profile}"),
                Obelus("contrite squid"),
            )));
        }
        // What the helper tells goes to stderr, as all that is said:
        // stdout belongs to the session.
        let blocks = call_with("profile-add", &[DEFAULT_PROFILE], Some(b""))?;
        let block = first_block(blocks, "Add workspace", DEFAULT_PROFILE).note("(first use)");
        // A workspace kept from an earlier 'default' profile.
        repair::after_profile_add(DEFAULT_PROFILE).say_with(block);
        profiles = list_profiles()?;
        // As profile add does for a new profile.
        let made = settings::load(profile).and_then(|mut s| {
            s.turn(&settings::GIT_SEPARATE, true);
            let home = passwd_home().ok_or_else(|| {
                Error::new(
                    "cannot find your home directory",
                    Obelus("orphaned doormat"),
                )
            })?;
            settings::save_in(&home, profile, &s)
        });
        if let Err(e) = made {
            warn(&e.context(|m| format!("{m}; the profile works in the shared workspace until: sv2 profile set {profile} {}", settings::GIT_SEPARATE.on)));
        }
    }
    let Some(p) = profiles.into_iter().find(|p| p.name == profile) else {
        return Err(fail(&Error::new(
            "the helper did not list the profile it just created",
            Obelus("listless cuttlefish"),
        )));
    };
    if p.state != "active" {
        let verb = if p.state == "removing" {
            "remove"
        } else {
            "add"
        };
        return Err(fail(&Error::new(
            format!(
                "profile '{profile}' is {}; finish with: sv2 profile {verb} {profile}",
                p.state
            ),
            Obelus("meandering lighthouse"),
        )));
    }
    Ok(p)
}

/// The caller's profile `name`, when it is active, for a step that may be
/// left out. Why it cannot be had is not said here: the caller's next call
/// to the helper fails for the same reason, and says it.
fn active_profile(name: &str) -> Option<ProfileLine> {
    check_installed().ok()?;
    let out = call_command("profile-list")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|out| out.status.success())?;
    parse_profile_list(&String::from_utf8_lossy(&out.stdout))
        .ok()?
        .into_iter()
        .find(|p| p.name == name && p.state == "active")
}

/// Do `what` with the git repositories in the sandbox of `p`.
fn with_repos<T>(
    p: &ProfileLine,
    what: impl FnOnce(&repos::Repos) -> Result<T, Error>,
) -> Result<T, Error> {
    let home = passwd_home().ok_or_else(|| {
        Error::new(
            "your account has no home directory",
            Obelus("nomadic doormat"),
        )
    })?;
    let (git, helper_dir) = sync::host_git()?;
    what(&repos::Repos {
        profile: &p.name,
        home: &home,
        git,
        helper_dir,
        session: &|service, args| launcher_command(p, &shell::Kind::Repo(service), args),
    })
}

/// `sv2 repo`.
fn repo_command(profile: &str, verb: &repos::Verb) -> ExitCode {
    let Some(p) = active_profile(profile) else {
        return fail(&Error::new(
            format!("cannot use profile '{profile}': see sv2 profile list, or sv2 doctor"),
            Obelus("vanished bellhop"),
        ));
    };
    let cwd = std::env::current_dir();
    let done = with_repos(&p, |r| match verb {
        repos::Verb::List => r
            .list()
            .map(|block| said::print(&[block], report::Stream::Out)),
        repos::Verb::Clone { name, dir } => {
            let cwd = cwd.map_err(|e| {
                Error::new(
                    format!("cannot use the current directory: {e}"),
                    Obelus("bottomless puddle"),
                )
            })?;
            r.clone(name, dir.as_deref(), &cwd).map(|b| said::say(&b))
        }
        repos::Verb::Remove { name, loss } => {
            r.remove(name, *loss, cwd.ok().as_deref(), &said::say)
        }
    });
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(&e),
    }
}

/// Save the work in the git repositories of `p`, which is to be removed.
fn save_repos(p: &ProfileLine, loss: repos::Loss) -> Result<Vec<repos::Saved>, Error> {
    let cwd = std::env::current_dir().ok();
    let saved = with_repos(p, |r| r.save_all(loss, cwd.as_deref())).map_err(|e| {
        e.context(|m| {
            format!(
                "profile '{}' was not removed. {m}\nTo remove it and lose all work in its git repositories, add {}",
                p.name,
                repos::Loss::FORCE
            )
        })
    })?;
    for s in &saved {
        said::say(&s.block());
    }
    Ok(saved)
}

/// After the removal of profile `name`: its git remotes, in your clones.
fn forget_repos(name: &str, saved: &[repos::Saved]) {
    let (Some(home), Ok((git, helper_dir))) = (passwd_home(), sync::host_git()) else {
        return;
    };
    repos::Repos {
        profile: name,
        home: &home,
        git,
        helper_dir,
        // Nothing is asked of a sandbox that is gone.
        session: &|_, _| Command::new("/usr/bin/false"),
    }
    .detach_all(saved);
}

/// A profile about to be removed: what sv2 does on the host once the helper
/// has removed it (`finish_removal`).
struct Removal {
    name: String,
    /// Its sandbox account, to tell its block from the helper's others.
    account: String,
    saved: Vec<repos::Saved>,
    /// How many unchanged copies of `~/.config/sandvault2/root` its sandbox
    /// account deleted.
    pruned: u64,
}

/// Before the helper removes `profiles` (each with the line `profile-list`
/// gave, when there is one): the work in the git repositories of the
/// active ones is saved, unless `loss` is everything, and nothing is
/// removed when it cannot be. Then, as the helper keeps a workspace that
/// is not empty, and while there is a sandbox account to ask, that account
/// deletes its unchanged copies of `~/.config/sandvault2/root` from the
/// workspace (`home::prune`). Only an active profile can be asked; about
/// any other, and about a name that is no profile, the helper has the say.
fn prepare_removals(
    profiles: &[(String, Option<ProfileLine>)],
    loss: repos::Loss,
) -> Result<Vec<Removal>, Error> {
    fn active(line: &Option<ProfileLine>) -> Option<&ProfileLine> {
        line.as_ref().filter(|p| p.state == "active")
    }
    let mut removals = Vec::new();
    for (name, line) in profiles {
        let saved = match active(line).filter(|_| loss != repos::Loss::Everything) {
            None => Vec::new(),
            Some(p) => save_repos(p, loss)?,
        };
        removals.push(Removal {
            name: name.clone(),
            account: line.as_ref().map(|p| p.account.clone()).unwrap_or_default(),
            saved,
            pruned: 0,
        });
    }
    for (r, (_, line)) in removals.iter_mut().zip(profiles) {
        let p = active(line);
        r.pruned = home::prune(&r.name, &|| {
            p.map(|p| launcher_command(p, &shell::Kind::Prune, &[]))
        });
    }
    Ok(removals)
}

/// Whether `block` is the one the helper told of removing `r`.
fn tells_removal(block: &said::Block, r: &Removal) -> bool {
    block.action == "Remove workspace"
        && block.name == r.name
        && block.fields.iter().any(|f| {
            f.key == "account"
                && f.lines.first().is_some_and(|v| {
                    v.to_plain()
                        .strip_prefix(r.account.as_str())
                        .is_some_and(|rest| rest.starts_with(' '))
                })
        })
}

/// After the helper removed `r` and told `block` of it: what sv2 keeps on
/// the host of the profile is forgotten, and the files the removed account
/// owned in a kept workspace become yours. Says `block` with what was done.
fn finish_removal(r: &Removal, mut block: said::Block) {
    let name = r.name.as_str();
    if r.pruned > 0 {
        let files = if r.pruned == 1 { " file" } else { " files" };
        block.push(
            "pruned",
            said::Value::new()
                .count(r.pruned.to_string())
                .plain(format!("{files} the same as in "))
                .path(home::Target::Workspace.shown()),
        );
    }
    // Temporaries last, as in the mockup: after what sv2 did.
    let temporaries: Vec<_> = block
        .fields
        .iter()
        .position(|f| f.key == "temporaries")
        .map(|i| block.fields.remove(i))
        .into_iter()
        .collect();
    let after = repair::after_profile_remove(name);
    credentials::forget_profile(name);
    home::forget_profile(name);
    settings::forget_profile(name);
    // What sv2 audit kept of the profile's sessions: yours alone.
    if let Some(v) = forgotten_value(&audit::forget_profile(name)) {
        block.push("audit", v);
    }
    if let Some(p) = &after.permissions {
        block.push("permissions", p.clone());
    }
    block.fields.extend(temporaries);
    said::say(&block);
    forget_repos(name, &r.saved);
    if let Some(skipped) = after.skipped {
        skipped();
    }
}

/// `sv2 profile remove NAME`: `prepare_removals`, the helper, then
/// `finish_removal`.
fn profile_remove(name: &str, loss: repos::Loss) -> ExitCode {
    let removals = match prepare_removals(&[(name.to_string(), active_profile(name))], loss) {
        Ok(r) => r,
        Err(e) => return fail(&e),
    };
    match call("profile-remove", &[name]) {
        Ok(blocks) => {
            if let Some(r) = removals.first() {
                finish_removal(r, first_block(blocks, "Remove workspace", name));
            }
            ExitCode::SUCCESS
        }
        Err(code) => code,
    }
}

/// `sv2 uninstall [--all-profiles]`. With `--all-profiles`, your profiles
/// are removed as `profile remove` removes them (`prepare_removals`,
/// `finish_removal`); another user's sandbox is not yours to ask, and the
/// helper removes it alone.
fn uninstall(all_profiles: bool, loss: repos::Loss) -> ExitCode {
    let mut removals = Vec::new();
    if all_profiles {
        let profiles = match list_profiles() {
            Ok(p) => p,
            Err(_) if loss == repos::Loss::Everything => Vec::new(),
            Err(code) => return code,
        };
        let profiles: Vec<_> = profiles
            .into_iter()
            .map(|p| (p.name.clone(), Some(p)))
            .collect();
        removals = match prepare_removals(&profiles, loss) {
            Ok(r) => r,
            Err(e) => return fail(&e),
        };
    }
    let extra: &[&str] = if all_profiles {
        &[UNINSTALL_ALL_PROFILES]
    } else {
        &[]
    };
    let (status, blocks) = match admin_told("uninstall", extra) {
        Ok(told) => told,
        Err(code) => return code,
    };
    // A profile the helper told of is gone, even when it then failed.
    for block in blocks {
        match removals.iter().find(|r| tells_removal(&block, r)) {
            Some(r) => finish_removal(r, block),
            None => said::say(&block),
        }
    }
    let code = exit_code(status);
    if code == ExitCode::SUCCESS {
        forget_audit();
    }
    code
}

/// What `sv2 profile remove` says it removed of what sv2 audit kept, or
/// None when there was nothing.
fn forgotten_value(f: &audit::Forgotten) -> Option<said::Value> {
    if f.records == 0 && f.logs == 0 && f.kept == 0 {
        return None;
    }
    let plural =
        |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let mut v = said::Value::new().plain(format!(
        "removed {} and {}",
        plural(f.records, "session record", "session records"),
        plural(f.logs, "saved log", "saved logs")
    ));
    if f.kept > 0 {
        v = v.plain(format!(
            "; kept {} that sv2 did not write",
            plural(f.kept, "entry", "entries")
        ));
    }
    Some(v)
}

/// After `sv2 uninstall`: what sv2 audit kept of your sessions (their
/// records and saved logs, with the paths and command lines they hold),
/// and its folder, removed. Your own alone: another user's are theirs to
/// remove.
fn forget_audit() {
    let f = audit::forget_user();
    let folder = format!("~/{}", audit::AUDIT_DIR);
    if f.records + f.logs > 0 || f.folder {
        println!(
            "sv2: removed your {} session record{} and {} saved log{} of sv2 audit{}",
            f.records,
            if f.records == 1 { "" } else { "s" },
            f.logs,
            if f.logs == 1 { "" } else { "s" },
            if f.folder {
                format!(", and {folder}")
            } else {
                String::new()
            }
        );
    }
    if f.kept > 0 {
        println!(
            "sv2: kept {} entr{} in {folder} that sv2 did not write",
            f.kept,
            if f.kept == 1 { "y" } else { "ies" }
        );
    }
    println!(
        "sv2: other users of this Mac remove their own with: rm -r ~/{}",
        audit::AUDIT_DIR
    );
}

/// `--simulators=N` and the other settings of `profile add` and `profile
/// set`, `--browser=BROWSER`, the options of `sv2 run` it keeps on, and
/// the directories it writes, for a profile that exists.
///
/// What it has now, as fields of what `profile add` (`old` false) or
/// `profile set` (`old` true, to show what each was) says.
fn profile_settings(
    name: &str,
    c: &settings::Changes,
    old: bool,
) -> Result<Vec<settings::Said>, ExitCode> {
    let (changes, browser) = (&c.settings, c.browser.as_ref());
    if c.is_empty() {
        return Ok(Vec::new());
    }
    let profiles = list_profiles()?;
    let Some(p) = profiles.iter().find(|p| p.name == name) else {
        return Err(fail(&Error::new(
            format!("no profile named '{name}'; create it with: sv2 profile add {name}"),
            Obelus("vacant gazebo"),
        )));
    };
    // The browser is installed on this Mac now, as -b did before a
    // session, so that the first sv-browser run does not wait for it; and
    // a name that is no browser is not kept.
    if let Some(Some(b)) = browser {
        browser_ready(b, agent::brew_prefix()).map_err(|e| fail(&e))?;
    }
    let mut fields = settings::apply(
        name,
        &p.workspace,
        std::env::current_dir().ok().as_deref(),
        c,
        old,
    )
    .map_err(|e| fail(&e))?;
    // The limits count for nothing in a profile without the simulator.
    let simulator = policies::kept_for(p).is_ok_and(|k| k.includes(IOS_SIMULATOR_COMPONENT));
    let limits = [&settings::SIMULATORS, &settings::TEST_SIMULATORS];
    if changes
        .iter()
        .any(|(s, v)| v.is_some() && limits.contains(s))
        && !simulator
    {
        fields.push((
            "unused".into(),
            said::Value::new()
                .plain("the simulator limits, until ")
                .command(format!(
                    "sv2 profile set {name} --policy={DEFAULT_IOS_POLICY}"
                )),
        ));
    }
    Ok(fields)
}

/// The kinds of sv2's own sessions that run a command as a shell session
/// does (audit::OWN_KINDS): what their records say they were for.
pub(crate) const DEPLOY_KEY_SESSION: &str = "deploy-key";
pub(crate) const GITHUB_TOKEN_SESSION: &str = "github-token";
pub(crate) const MIGRATE_FIX_SESSION: &str = "migrate-fix";
pub(crate) const HAND_BACK_SESSION: &str = "hand-back";
#[cfg(test)]
pub(crate) const OWN_SESSION_KINDS: [&str; 4] = [
    DEPLOY_KEY_SESSION,
    GITHUB_TOKEN_SESSION,
    MIGRATE_FIX_SESSION,
    HAND_BACK_SESSION,
];

/// A command for one of sv2's own sessions in `p`, recorded as `own` (one
/// of the kinds above): the launcher, asked to run `args` as a command,
/// starting in the workspace.
fn own_session_command(p: &ProfileLine, own: &str, args: &[OsString]) -> Command {
    launcher_command_as(p, &shell::Kind::Shell, own, args)
}

/// A command for one session in `p`: the launcher, asked for `kind`. The
/// session's record is written now (audit::begin).
fn launcher_command(p: &ProfileLine, kind: &shell::Kind, args: &[OsString]) -> Command {
    launcher_command_as(p, kind, &kind.label(), args)
}

/// `launcher_command`, the session recorded as `label`.
fn launcher_command_as(
    p: &ProfileLine,
    kind: &shell::Kind,
    label: &str,
    args: &[OsString],
) -> Command {
    let home = std::env::var_os("HOME");
    let env = shell::forwarded_env(&|name| std::env::var_os(name), home.as_deref());
    let mut cmd = launch_command(&p.name, label);
    cmd.arg("--")
        .args(shell::argv(&env, OsStr::new(&p.workspace), kind, args));
    cmd
}

/// Install a Homebrew package for a browser or for the iOS simulator, as
/// an agent's is installed: from `/`, and with nothing on standard output, which is
/// the session's.
fn brew_install(brew: &str, what: &str, package: &agent::Brew) -> Result<(), Error> {
    let argv = agent::brew_install_argv(brew, package);
    said::say(
        &said::Block::new("Install", what)
            .field("with", said::Value::new().command(argv.join(" "))),
    );
    let status = Command::new(&argv[0])
        .args(&argv[1..])
        .current_dir("/")
        .stdout(Stdio::from(std::io::stderr()))
        .status()
        .map_err(|e| {
            Error::new(
                format!("cannot run {}: {e}", argv[0]),
                Obelus("lumbering ferret"),
            )
        })?;
    if status.success() {
        Ok(())
    } else {
        Err(Error::new(
            format!("Homebrew could not install {what} ({status})"),
            Obelus("quizzical turnip"),
        ))
    }
}

/// The browser definition `name`, and the program of its host install (or
/// nothing, when it has none). That install is made with Homebrew when it
/// is missing, as an agent's is: when a profile is given the browser, and
/// again before each of its sessions, if it has gone. When the definition
/// says it is optional, a failure is said and is not the end, and under
/// SV_NO_BROWSER_INSTALL it is not tried.
fn browser_ready(name: &str, brew: Option<&str>) -> Result<(browser::Browser, String), Error> {
    let sources = agent::Sources::locate(agent::DefKind::Browser);
    let b = browser::load(&sources, name).map_err(|e| {
        if e.message().starts_with("unknown browser") {
            e.context(|m| format!("{m}; the browsers are: {}", sources.names().join(", ")))
        } else {
            e
        }
    })?;
    let Some(host) = &b.host else {
        return Ok((b, String::new()));
    };
    let found = || b.host_paths(brew).into_iter().find(|p| is_program(p));
    if let Some(program) = found() {
        return Ok((b, program));
    }
    if host.optional && std::env::var_os("SV_NO_BROWSER_INSTALL").is_some() {
        return Ok((b, String::new()));
    }
    let installed = (|| {
        let Some(package) = &host.brew else {
            return Err(Error::new(
                format!(
                    "the browser {name} needs {}, which is not there",
                    b.host_paths(brew).join(" or ")
                ),
                Obelus("lanky alpaca"),
            ));
        };
        let (agent::Brew::Formula(what) | agent::Brew::Cask(what)) = package;
        let what = format!("{what} (for the browser {name})");
        let Some(brew) = brew else {
            return Err(Error::new(
                format!(
                    "{what} is installed with Homebrew, which is not installed (https://brew.sh)"
                ),
                Obelus("placid cuttlefish"),
            ));
        };
        brew_install(brew, &what, package)?;
        found().ok_or_else(|| {
            Error::new(
                format!(
                    "Homebrew ran, but {what} is still not at {}.",
                    b.host_paths(Some(brew)).join(" or ")
                ),
                Obelus("truant lantern"),
            )
        })
    })();
    match installed {
        Ok(program) => Ok((b, program)),
        Err(e) if host.optional => {
            warn(&e.context(|m| format!("{m}; going on without it")));
            Ok((b, String::new()))
        }
        Err(e) => Err(e),
    }
}

/// Whether the host user can see a program at `path`.
fn is_program(path: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// " or run: sv2 run --native NAME", when the agent has an installer.
fn native_hint(def: &agent::Definition) -> String {
    if !def.guest_binary.is_empty() {
        format!(
            ", or use its own install in the sandbox: sv2 run --native {}",
            def.name
        )
    } else {
        String::new()
    }
}

/// Make sure the host's install of the agent is there, installing it with
/// Homebrew, as the host user, when it is not. Only that install is looked
/// at: a copy the agent's own installer left in a sandbox home is a
/// different install, used with --native and never in place of this one.
fn ensure_installed(def: &agent::Definition, brew: Option<&str>) -> Result<(), Error> {
    let name = &def.name;
    if def.host_binary.is_empty() {
        return Err(Error::new(
            format!(
                "the definition of {name} has no install on this Mac ([install.host]){}",
                native_hint(def)
            ),
            Obelus("lackadaisical bumblebee"),
        ));
    }
    let visible = def.host_paths(brew);
    if visible.iter().any(|p| is_program(p)) {
        return Ok(());
    }
    let Some(package) = &def.brew else {
        return Err(Error::new(
            format!(
                "{name} is not installed, and its definition names no Homebrew package{}",
                native_hint(def)
            ),
            Obelus("hapless quokka"),
        ));
    };
    let Some(brew) = brew else {
        return Err(Error::new(format!("{name} is not installed and Homebrew was not found. Install Homebrew (https://brew.sh){}", native_hint(def)), Obelus("puzzled flugelhorn")));
    };
    let argv = agent::brew_install_argv(brew, package);
    said::say(
        &said::Block::new("Install", name)
            .field("with", said::Value::new().command(argv.join(" "))),
    );
    // From `/`, not from a directory a sandbox may be able to write. The
    // session's standard output is not Homebrew's to write to.
    let status = Command::new(&argv[0])
        .args(&argv[1..])
        .current_dir("/")
        .stdout(Stdio::from(std::io::stderr()))
        .status()
        .map_err(|e| {
            Error::new(
                format!("cannot run {}: {e}", argv[0]),
                Obelus("tousled ottoman"),
            )
        })?;
    if !status.success() {
        return Err(Error::new(
            format!(
                "Homebrew could not install {name} ({status}). Fix that{}",
                native_hint(def)
            ),
            Obelus("flustered foghorn"),
        ));
    }
    let Some(installed) = visible.iter().find(|p| is_program(p)) else {
        return Err(Error::new(
            format!(
                "Homebrew ran, but {name} is still not at {}.",
                visible.join(" or ")
            ),
            sv2_common::Obelus("vanishing parsnip"),
        ));
    };
    // Said now, when the program is new: macOS kills it without a word.
    if let Some(file) = agent::gatekeeper_would_stop(Path::new(installed)) {
        warn(&Error::new(format!("macOS will stop {name} as it starts (\"Killed: 9\"): Homebrew downloaded {} and Apple has not notarized it. If you trust it, approve it yourself: xattr -d com.apple.quarantine '{}'", file.display(), file.display()), Obelus("amiable doorknob")));
    }
    Ok(())
}

fn agent_new(sources: &agent::Sources, name: &str, from: Option<&str>) -> ExitCode {
    if name == SHELL {
        return fail(&Error::new(
            "shell is part of sv2 and has no definition",
            Obelus("bewildered omelette"),
        ));
    }
    let dir = match sources.create(name, from) {
        Ok(dir) => dir,
        Err(e) => return fail(&e),
    };
    println!("{}", dir.join("agent.toml").display());
    let mut block = said::Block::new("Add agent", name);
    if let Some(other) = from {
        block.push(
            "copy of",
            said::Value::new()
                .name(other)
                .dim(format!(" (used in place of any built-in {name})")),
        );
    }
    block.push(
        "next",
        said::Value::new()
            .plain("edit it, then ")
            .command(format!("sv2 run {name}")),
    );
    // Subcommands win over agents of the same name.
    if args::SUBCOMMANDS.contains(&name) {
        block.more(
            "next",
            said::Value::new().dim(format!(
                "('{name}' is also a command: `sv2 {name}` runs that)"
            )),
        );
    }
    said::say(&block);
    ExitCode::SUCCESS
}

fn browser_new(sources: &agent::Sources, name: &str, from: Option<&str>) -> ExitCode {
    let dir = match sources.create(name, from) {
        Ok(dir) => dir,
        Err(e) => return fail(&e),
    };
    println!("{}", dir.join("browser.toml").display());
    let mut block = said::Block::new("Add browser", name);
    if let Some(other) = from {
        block.push(
            "copy of",
            said::Value::new()
                .name(other)
                .dim(format!(" (used in place of any built-in {name})")),
        );
    }
    block.push(
        "next",
        said::Value::new()
            .plain("edit it and its start.sh, then ")
            .command(format!("sv2 profile set PROFILE --browser={name}")),
    );
    said::say(&block);
    ExitCode::SUCCESS
}

/// `sv2 run --ios`, which the simulator's policy replaced: refused, with
/// the command that gives a profile the simulator. For one release, then
/// the option goes (decided with Patrick, 2026-12-16).
fn ios_option_gone(profile: &str) -> Error {
    Error::new(format!("--ios is gone: the iOS simulator now comes with a profile's policy, in every session of the profile. To give profile '{profile}' the simulator, run: sv2 profile set {profile} --policy {DEFAULT_IOS_POLICY}"), Obelus("bewildered periscope"))
}

/// uv, with which the launcher installs iosef in the sandbox home, for a
/// profile with the simulator: installed with Homebrew (`install`) when it
/// is missing. What goes wrong is for a warning, as the session starts
/// anyway: without Homebrew there is no uv, and the session has no iosef
/// unless one was installed before.
fn uv_ready(
    brew: Option<&str>,
    install: impl FnOnce(&str, &str, &agent::Brew) -> Result<(), Error>,
) -> Result<(), Error> {
    let Some(brew) = brew else {
        return Err(Error::new("uv, with which a session installs iosef, is installed with Homebrew, which is not installed (https://brew.sh); so iosef cannot be installed in the sandbox home, and a session without it cannot tap or read the simulator's screen", Obelus("stranded tapir")));
    };
    if is_program(&format!("{brew}/bin/uv")) {
        return Ok(());
    }
    let uv = agent::Brew::Formula("uv".into());
    install(brew, "uv (which installs iosef)", &uv)
        .map_err(|e| e.context(|m| format!("{m}; going on without it")))
}

/// `sv2 run -b=NAME`, which the profile's browser replaced: refused, with
/// the command that gives a profile the browser. For a release or two,
/// then the option goes (decided with Patrick, 2026-12-17). `name` is what
/// followed `=`, which may be no browser's name, or nothing.
fn browser_option_gone(profile: &str, name: &str) -> Error {
    let name = if agent::valid_agent_name(name) {
        name
    } else {
        "BROWSER"
    };
    Error::new(format!("-b and --browser are gone: a profile now has a browser, which a command of any of its sessions starts for itself with sv-browser run COMMAND. To give profile '{profile}' the browser, run: sv2 profile set {profile} --browser={name}"), Obelus("flabbergasted toucan"))
}

/// Whether Xcode's simctl is there: the session would find out later, and
/// less clearly.
fn check_simctl(profile: &str) -> Result<(), Error> {
    let found = Command::new(shell::XCRUN)
        .args(["--find", "simctl"])
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if found {
        Ok(())
    } else {
        Err(Error::new(format!("the policy of profile '{profile}' gives it the iOS simulator, which needs Xcode and an iOS simulator runtime; the Command Line Tools alone have no simctl. Install Xcode, then: sudo xcode-select -s /Applications/Xcode.app"), Obelus("nonchalant meerkat")))
    }
}

/// The options of `sv2 run` besides the profile and the agent; see
/// `Cmd::Run` for each.
struct RunOptions {
    native: bool,
    browser: Option<String>,
    ios: bool,
    pbcopy_decline: bool,
    audit_off: bool,
    writes: args::Writes,
}

fn run(
    sources: &agent::Sources,
    profile: &str,
    options: RunOptions,
    agent: &str,
    agent_args: &[OsString],
) -> ExitCode {
    let RunOptions {
        native,
        browser,
        ios,
        pbcopy_decline,
        audit_off,
        writes,
    } = options;
    if ios {
        return fail(&ios_option_gone(profile));
    }
    if let Some(name) = browser {
        return fail(&browser_option_gone(profile, &name));
    }
    // The profile's settings: its browser, the simulators' limits, and
    // options of sv2 run it keeps on, which add to the command line's.
    let set = settings::load(profile).unwrap_or_else(|e| {
        warn(&e.context(|m| format!("{m}; going on with the defaults")));
        settings::Settings::default()
    });
    let pbcopy_decline = pbcopy_decline || set.has(&settings::PBCOPY_DECLINE);
    // --audit-recorder=off: the session gets no recorder, and its record says so.
    // macOS lets only administrators read the system log, so a session of
    // anyone else gets none either, quietly: its record says why.
    let no_recorder = if audit_off || set.has(&settings::AUDIT_OFF) {
        Some(audit::NoRecorder::Off)
    } else if !audit::can_read_log() {
        Some(audit::NoRecorder::NotAdmin)
    } else {
        None
    };
    let recorder = no_recorder.is_none();
    // Read the definition first: a name that cannot be run should not
    // create a profile on the way to saying so.
    let def = if agent == SHELL {
        None
    } else {
        match sources.load(agent) {
            Ok(d) => Some(d),
            Err(e) => return fail(&e),
        }
    };
    if native {
        match &def {
            None => {
                return fail(&Error::new("--native does not apply to shell: there is nothing to install", Obelus("rumpled lamppost")))
            }
            Some(d) if d.guest_binary.is_empty() => {
                return fail(&Error::new(format!("the definition of {agent} has no install of its own ([install.guest]); run it without --native"), Obelus("pompous barnacle")))
            }
            Some(_) => {}
        }
    }
    // The profile's --native is for an agent that has an install of its
    // own; shell and the others run as they would without it.
    let native = native
        || (set.has(&settings::NATIVE) && def.as_ref().is_some_and(|d| !d.guest_binary.is_empty()));
    // A definition with only the program's own install uses it
    // without being asked: there is no other install to choose.
    let native = def.as_ref().map_or(native, |d| d.uses_own_install(native));

    let p = match ensure_profile(profile) {
        Ok(p) => p,
        Err(code) => return code,
    };
    // A session starts without a word, but for what needs putting right.
    // A policy is applied when it is set, not when its file is saved.
    for line in policies::drift(&p) {
        warn(&Error::new(line, Obelus("stale gazpacho")));
    }
    // The iOS simulator comes with the policy: every session of a profile
    // whose policy has its rule gets its tools, and no other does. A
    // policy that cannot be read was warned of above, and gets none.
    let ios = policies::kept_for(&p).is_ok_and(|k| k.includes(IOS_SIMULATOR_COMPONENT));
    // The profile's browser is checked, and installed on this Mac if it
    // has gone, as -b did: sv-browser should not find out later, and less
    // clearly. Its definition goes to the session, for sv-browser.
    let browser = match set
        .browser
        .as_deref()
        .map(|b| browser_ready(b, agent::brew_prefix()))
    {
        None => None,
        Some(Ok(found)) => Some(found),
        Some(Err(e)) => {
            return fail(&e.context(|m| {
                format!("{m}; profile '{profile}' has this browser, which you can take away: sv2 profile set {profile} --browser=none")
            }))
        }
    };
    // Xcode has to be there, and uv, with which the launcher installs
    // iosef in the sandbox home, is installed like node. Without them the
    // session still starts: not every session of the profile is for iOS.
    if ios {
        match check_simctl(profile) {
            Err(e) => warn(&e),
            Ok(()) => {
                if std::env::var_os("SV_NO_IOSEF_INSTALL").is_none() {
                    if let Err(e) = uv_ready(agent::brew_prefix(), brew_install) {
                        warn(&e);
                    }
                }
            }
        }
    }

    // Where the session starts, and what it may write: from outside the
    // workspace, which exists now, the top of it, or refused for a project.
    let cwd = std::env::current_dir().ok();
    let kept = args::Writes {
        scope: Some(set.scope),
        dirs: set.write_dirs.iter().map(OsString::from).collect(),
        repos: set.write_repos.iter().map(OsString::from).collect(),
    };
    // From a clone of the user's own, in a profile that keeps git
    // repositories apart: in the sandbox's copy, brought up to date.
    let separate = settings::load(profile).is_ok_and(|s| s.has(&settings::GIT_SEPARATE));
    let project = match cwd.as_deref().filter(|_| separate).map(sync::around) {
        None | Some(Ok(None)) => None,
        Some(Ok(Some(project))) => Some(project),
        Some(Err(e)) => return fail(&e),
    };
    let synced = match project {
        None => None,
        Some(project) => {
            if writes.scope.or(kept.scope) == Some(settings::WriteScope::Project) {
                return fail(&Error::new(
                    format!("--write-scope=project cannot limit a session to one project when profile '{profile}' has {}: the projects are in the sandbox home, which every session writes. Add --write-scope=workspace", settings::GIT_SEPARATE.on),
                    Obelus("porous umbrella"),
                ));
            }
            let session = |service, args: &[OsString]| {
                launcher_command(&p, &shell::Kind::Repo(service), args)
            };
            match sync::before(project, profile, &session) {
                Ok(s) => {
                    if let Some(home) = passwd_home() {
                        s.remember(&home, profile);
                    }
                    Some(s)
                }
                Err(e) => return fail(&e),
            }
        }
    };
    let start = match &synced {
        Some(s) => Ok(shell::Start {
            dir: s.dir.clone(),
            writes: Vec::new(),
            ignored: None,
        }),
        None => shell::start(cwd.as_deref(), profile, &p.workspace, &writes, &kept),
    };
    let start = match start {
        Ok(s) => s,
        Err(e) => return fail(&e),
    };
    if synced.is_none() {
        if let Some(e) = shell::shared_repo_warning(&start.dir, &p.workspace, profile, separate) {
            warn(&e);
        }
    }
    if let Some(whose) = &start.ignored {
        warn(&Error::new(
            format!("--write-dir and --write-repo {whose} have no effect: the session writes the whole workspace"),
            Obelus("idle trellis"),
        ));
    }
    let home = std::env::var_os("HOME");
    let mut env = shell::forwarded_env(&|name| std::env::var_os(name), home.as_deref());
    if let Some(s) = &synced {
        env.push(s.session_env());
    }
    // --pbcopy=decline: the stand-in pbcopy fails, so a program that falls
    // back to OSC 52 when pbcopy fails copies through the terminal to the
    // user's clipboard (#445). A definition's wrapper can set it too.
    if pbcopy_decline {
        env.push("SV_PBCOPY_DECLINE=1".into());
    }
    // What sv-browser needs to start the profile's browser. For tests: a
    // browser's install script then does not run.
    let mut browser_env: Vec<OsString> = browser
        .as_ref()
        .map(|(b, program)| b.session_env(program))
        .unwrap_or_default();
    if browser.is_some() && std::env::var_os("SV_NO_BROWSER_INSTALL").is_some() {
        browser_env.push("SV_NO_BROWSER_INSTALL=1".into());
    }
    if ios && std::env::var_os("SV_NO_IOSEF_INSTALL").is_some() {
        env.push("SV_NO_IOSEF_INSTALL=1".into());
    }
    // How many simulators sv-simulator may use at once, in every session of
    // the profile. Only where the policy gives the simulator: without it,
    // sv-simulator says why there is none.
    if ios {
        // SIMULATORS has a default, so this is always there.
        if let Some(limit) = set.get(&settings::SIMULATORS) {
            env.push(shell::simulators_env(limit));
        }
        // Absent, the launcher deletes Xcode's preference.
        if let Some(limit) = set.get(&settings::TEST_SIMULATORS) {
            env.push(shell::test_simulators_env(limit));
        }
    }
    // What the definition sets for its agent, beside the terminal's.
    if let Some(def) = &def {
        env.extend(def.env_pairs());
    }
    // The user's git identity, for a sandbox home with no git
    // configuration; the launcher decides, and takes it out of the
    // environment.
    env.extend(identity::seed_env(agent::brew_prefix()).map(OsString::from));
    // The session's ID with the command: the session that sv2 execs into
    // gets a recorder of its denials (audit::recorder), started just before.
    let launch = |kind: &shell::Kind, args: &[OsString]| -> (Command, String) {
        // The browser, iosef and the directories it may write are for the
        // session itself, not for the one before it that unpacks the
        // user's configuration into the home and the workspace: that one
        // writes the whole workspace, as sv2's own sessions do.
        let (browser, ios, write_dirs, own) = match kind {
            shell::Kind::Unpack(_) => (&[][..], false, &[][..], true),
            _ => (&browser_env[..], ios, &start.writes[..], false),
        };
        let env: Vec<OsString> = env.iter().chain(browser).cloned().collect();
        // sv2's own sessions never get a recorder (audit::recorder), so
        // only the user's says it had none.
        let session = audit::begin_with(
            profile,
            &kind.label(),
            no_recorder.filter(|_| !own),
            write_dirs,
        );
        let mut cmd = launch_session(profile, &session);
        // The words tell the helper which directories of the workspace the
        // session may write.
        for d in write_dirs {
            cmd.args([LAUNCH_WRITE, d]);
        }
        cmd.arg("--").args(shell::argv_with(
            &env,
            OsStr::new(&start.dir),
            ios,
            kind,
            args,
        ));
        (cmd, session)
    };
    // The session: its recorder started, unless --audit-recorder=off, then sv2
    // becomes sudo; or waits for it, when there is work to fetch after it.
    let exec = |(mut cmd, session): (Command, String), obelus: Obelus| -> ExitCode {
        if recorder {
            audit::recorder::start(profile, &session);
        }
        let err = match &synced {
            None => cmd.exec(),
            Some(s) => match sync::wait_for(&mut cmd) {
                Ok(status) => {
                    s.after();
                    return exit_code(status);
                }
                Err(e) => e,
            },
        };
        fail(&Error::new(format!("cannot run {SUDO}: {err}"), obelus))
    };
    // Before the session, in sessions of their own: the user's files, for
    // the sandbox home and for the workspace.
    home::sync(profile, &p.account, &|target| {
        launch(&shell::Kind::Unpack(target), &[]).0
    });
    let Some(def) = def else {
        return exec(
            launch(&shell::Kind::Shell, agent_args),
            Obelus("plucky snorkel"),
        );
    };

    let home = sv2_common::home_path(&p.account);
    let brew = agent::brew_prefix();
    // One install or the other, never whichever happens to be there.
    let paths = if native {
        def.guest_paths(&home)
    } else {
        if let Err(e) = ensure_installed(&def, brew) {
            return fail(&e);
        }
        def.host_paths(brew)
    };
    if paths.is_empty() {
        return fail(&Error::new(
            format!("the definition of {agent} names no place for it that exists on this Mac"),
            Obelus("whimsical figurine"),
        ));
    }
    // What sv2 tells the agent about its session, through the definition's
    // system_prompt: that it has a browser, and how to use it.
    let mut told: Vec<String> = browser.iter().map(|(b, _)| b.told()).collect();
    if ios {
        told.push(shell::IOS_TOLD.to_string());
    }
    let told = (!told.is_empty()).then(|| told.join("\n"));
    let args = def.final_args(agent_args, told.as_deref());
    let kind = shell::Kind::Agent {
        name: agent,
        native,
        install_script: def.guest_install.as_deref().unwrap_or(""),
        wrapper: def.wrapper.as_ref().map_or("", |(_, text)| text.as_str()),
        paths: &paths,
    };
    exec(launch(&kind, &args), Obelus("sluggish gumdrop"))
}

/// A token's lifetime in days, as `--days` gave it: 90 if it did not.
fn token_days(days: Option<&str>) -> Result<u32, ExitCode> {
    match days.map(str::parse::<u32>) {
        None => Ok(90),
        Some(Ok(n)) if (1..=366).contains(&n) => Ok(n),
        Some(_) => Err(fail(&Error::new(
            "--days must be a number from 1 to 366",
            Obelus("smug hornpipe"),
        ))),
    }
}

fn main() -> ExitCode {
    if accounts::uid() == 0 || accounts::euid() == 0 {
        return fail(&Error::new(
            "do not run sv2 as root or with sudo; it asks for sudo itself when needed",
            Obelus("glum hedgehog"),
        ));
    }
    let argv: Vec<OsString> = std::env::args_os().skip(1).collect();
    // git runs this program by this name for an address sv2::PROFILE/NAME.
    if std::env::args_os()
        .next()
        .is_some_and(|a| repo::is_remote_helper(&a))
    {
        color::set(color::When::Auto);
        return repo::remote_helper(&argv);
    }
    // A session's recorder, which sv2 starts before it execs.
    if argv.first().is_some_and(|a| a == audit::recorder::ARG) {
        return audit::recorder::main(&argv[1..]);
    }
    // Color is settled first, so that every message, a usage error too,
    // follows --color.
    let argv = match args::take_color(&argv) {
        Ok((argv, when)) => {
            color::set(when);
            argv
        }
        Err(e) => {
            color::set(color::When::Auto);
            return usage_error(&e);
        }
    };
    // --no-policy-warnings: no caveats when a profile is given a policy.
    let (argv, warnings) = args::take_policy_warnings(argv);
    policies::set_policy_warnings(warnings);
    // An old name (`gh-token`) is its new one (`github token`); it says so,
    // and goes on.
    let (argv, moved) = args::take_moved(argv);
    if let Some(w) = &moved {
        warn(w);
    }
    let sources = agent::Sources::locate(agent::DefKind::Agent);
    let names = agent_names(&sources);
    let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let cmd = match args::parse(&argv, &name_refs) {
        Ok(c) => c,
        Err(e) => return usage_error(&e),
    };
    match cmd {
        Cmd::Help(topic) => {
            let browsers = agent::Sources::locate(agent::DefKind::Browser).names();
            let color = color::enabled(report::Stream::Out);
            print!("{}", help::page(topic, &names, &browsers, color));
            ExitCode::SUCCESS
        }
        Cmd::Completions(shell) => {
            print!("{}", shell.script());
            ExitCode::SUCCESS
        }
        Cmd::Complete { before, current } => {
            let live = completions::Live { agents: &names };
            print!("{}", completions::complete(&before, &current, &live).text());
            ExitCode::SUCCESS
        }
        Cmd::Version => {
            println!("sv2 {VERSION}");
            // What the installed helper and its files must match.
            println!("install-version {}", install_version());
            ExitCode::SUCCESS
        }
        Cmd::Install => admin("install", &[]),
        Cmd::Uninstall { all_profiles, loss } => uninstall(all_profiles, loss),
        Cmd::UserAllow(user) => admin("user-allow", &[&user]),
        Cmd::UserDeny(user) => admin("user-deny", &[&user]),
        // After the helper has done its part, `sv2` itself (the host user,
        // not root) puts the files of a kept workspace right.
        Cmd::ProfileAdd {
            name,
            policy,
            settings,
            browser,
            toggles,
            scope,
            writes,
        } => {
            // A browser that cannot be had should not leave a profile
            // made on the way to saying so.
            if let Some(Some(b)) = &browser {
                if let Err(e) = browser_ready(b, agent::brew_prefix()) {
                    return fail(&e);
                }
            }
            // A new profile keeps git repositories apart. One that exists
            // already is left as it is.
            let mut toggles = toggles;
            if !toggles.iter().any(|(t, _)| *t == &settings::GIT_SEPARATE)
                && !profile_names_quietly().contains(&name)
            {
                toggles.push((&settings::GIT_SEPARATE, true));
            }
            let added = match &policy {
                None => call("profile-add", &[&name]).map(|blocks| (blocks, None)),
                Some(policy) => policies::profile_add(&name, policy),
            };
            let (blocks, caveats) = match added {
                Ok(added) => added,
                Err(code) => return code,
            };
            let mut block = first_block(blocks, "Add workspace", &name);
            let kept = repair::after_profile_add(&name);
            let c = settings::Changes {
                settings,
                browser,
                toggles,
                scope,
                writes,
            };
            let set = profile_settings(&name, &c, false);
            // The profile is there whether or not its settings could be
            // kept: say so, then the settings' error.
            for (key, value) in set.as_ref().map_or(&[][..], Vec::as_slice) {
                block.push(key, value.clone());
            }
            kept.say_with(block);
            if let Some(c) = &caveats {
                said::say(c);
            }
            match set {
                Ok(_) => ExitCode::SUCCESS,
                Err(code) => code,
            }
        }
        Cmd::ProfileSet {
            name,
            policy,
            settings,
            browser,
            toggles,
            scope,
            writes,
        } => {
            let mut block = said::Block::new("Change settings", name.as_str())
                .note("(sessions started from now on)");
            // The policy first, so that what is said of the settings is
            // said of the policy the profile has now.
            let mut running = None;
            let mut caveats = None;
            if let Some(policy) = policy {
                match policies::profile_set(&name, &policy) {
                    Ok(set) => {
                        block.fields.extend(set.fields);
                        running = set.running;
                        caveats = set.caveats;
                    }
                    Err(code) => return code,
                }
            }
            let c = settings::Changes {
                settings,
                browser,
                toggles,
                scope,
                writes,
            };
            let set = profile_settings(&name, &c, true);
            for (key, value) in set.as_ref().map_or(&[][..], Vec::as_slice) {
                block.push(key, value.clone());
            }
            if let Some((p, n)) = &running {
                block.fields.push(policies::running_field(p, *n));
            }
            if !block.fields.is_empty() {
                said::say(&block);
            }
            // After what was done, and before the question of the processes
            // that run under the policy the profile had.
            if let Some(c) = &caveats {
                said::say(c);
            }
            if let Err(code) = set {
                return code;
            }
            match running {
                Some((p, n)) => policies::offer_to_stop(&p, n),
                None => ExitCode::SUCCESS,
            }
        }
        Cmd::PolicyList(what) => policies::list(what),
        Cmd::PolicyShow { name, expanded } => policies::show(&name, expanded),
        Cmd::PolicyCheck(name) => policies::check(&name),
        Cmd::PolicyReplay { name, file } => policies::check_replay(&name, &file),
        Cmd::PolicyEdit(name) => policies::edit(&name),
        Cmd::PolicyNew { name, from } => policies::new(&name, from.as_deref()),
        Cmd::PolicyNewAgain(name) => policies::new_again(&name),
        Cmd::PolicyRename { old, new } => policies::rename(&old, &new),
        Cmd::PolicyRemove(name) => policies::remove(&name),
        Cmd::ProfileRemove(name, loss) => profile_remove(&name, loss),
        Cmd::Repo { profile, verb } => repo_command(&profile, &verb),
        Cmd::ProfileList => profile_list(),
        Cmd::ProfileShow(name) => profile_show(&name),
        Cmd::Run {
            profile,
            native,
            browser,
            ios,
            pbcopy_decline,
            audit_off,
            writes,
            agent,
            args,
        } => run(
            &sources,
            &profile,
            RunOptions {
                native,
                browser,
                ios,
                pbcopy_decline,
                audit_off,
                writes,
            },
            &agent,
            &args,
        ),
        Cmd::Repair(path) => match repair::run(&path) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::FAILURE,
            Err(e) => fail(&e),
        },
        Cmd::Migrate(req) => migrate::run(&req),
        Cmd::Def(kind, verb) => {
            let browsers;
            let sources = match kind {
                agent::DefKind::Agent => &sources,
                agent::DefKind::Browser => {
                    browsers = agent::Sources::locate(agent::DefKind::Browser);
                    &browsers
                }
            };
            match (kind, verb) {
                (_, args::DefVerb::List) => {
                    print!("{}", defs::list(sources));
                    ExitCode::SUCCESS
                }
                (agent::DefKind::Agent, args::DefVerb::Describe(name)) => {
                    match defs::describe_agent(sources, &name) {
                        Ok(text) => {
                            print!("{text}");
                            ExitCode::SUCCESS
                        }
                        Err(e) => fail(&e),
                    }
                }
                (agent::DefKind::Browser, args::DefVerb::Describe(name)) => {
                    match defs::describe_browser(sources, &name) {
                        Ok(text) => {
                            print!("{text}");
                            ExitCode::SUCCESS
                        }
                        Err(e) => fail(&e),
                    }
                }
                (agent::DefKind::Agent, args::DefVerb::New { name, from }) => {
                    agent_new(sources, &name, from.as_deref())
                }
                (agent::DefKind::Browser, args::DefVerb::New { name, from }) => {
                    browser_new(sources, &name, from.as_deref())
                }
            }
        }
        Cmd::Doctor => doctor::run(&sources),
        Cmd::Audit(request) => audit::run(&request),
        Cmd::DeployKey {
            profile,
            repo,
            write,
        } => {
            let repo = match credentials::Repo::parse(&repo) {
                Ok(r) => r,
                Err(e) => return fail(&e),
            };
            let p = match ensure_profile(&profile) {
                Ok(p) => p,
                Err(code) => return code,
            };
            let session =
                own_session_command(&p, DEPLOY_KEY_SESSION, &credentials::deploy_key_args(&repo));
            credentials::deploy_key(&p, session, &repo, write)
        }
        Cmd::Clipboard { profile, verb } => {
            let p = match ensure_profile(&profile) {
                Ok(p) => p,
                Err(code) => return code,
            };
            let kind = shell::Kind::Clipboard(verb.guest_name());
            clipboard::run(&p, launcher_command(&p, &kind, &[]), verb)
        }
        Cmd::GhTokenUrl { repo, days } => {
            let days = match token_days(days.as_deref()) {
                Ok(n) => n,
                Err(code) => return code,
            };
            let repo = match repo {
                Some(r) => credentials::Repo::parse(&r),
                None => std::env::current_dir()
                    .ok()
                    .and_then(|dir| credentials::repo_around(&dir))
                    .ok_or_else(|| {
                        Error::new("this directory is not a checkout of a GitHub repository; name one: sv2 github token url OWNER/REPO", Obelus("haphazard squid"))
                    }),
            };
            match repo {
                Ok(r) => credentials::print_token_url(&r, days),
                Err(e) => fail(&e),
            }
        }
        Cmd::GhToken {
            profile,
            verb,
            owner,
            days,
            open_browser,
            classic,
        } => {
            let days = match token_days(days.as_deref()) {
                Ok(n) => n,
                Err(code) => return code,
            };
            if owner
                .as_deref()
                .is_some_and(|o| !credentials::valid_owner(o))
            {
                return fail(&Error::new(
                    "--owner must be a GitHub user or organization name",
                    Obelus("crestfallen ocelot"),
                ));
            }
            let p = match ensure_profile(&profile) {
                Ok(p) => p,
                Err(code) => return code,
            };
            // Not when --owner names someone else: the form would then
            // not have the repository to select.
            let repo = std::env::current_dir()
                .ok()
                .and_then(|dir| credentials::repo_around(&dir))
                .filter(|r| {
                    owner
                        .as_deref()
                        .is_none_or(|o| o.eq_ignore_ascii_case(&r.owner))
                });
            let opts = credentials::TokenOptions {
                verb,
                owner,
                repo,
                days,
                open_browser,
                classic,
            };
            credentials::gh_token(
                &p,
                &|args| own_session_command(&p, GITHUB_TOKEN_SESSION, args),
                &opts,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// --ios is refused, with the command that gives the profile the
    /// simulator instead; and the line said before a session of such a
    /// profile names the policy and what it grants.
    #[test]
    fn the_ios_option_names_the_policy_command() {
        let e = ios_option_gone("work");
        assert!(
            e.message()
                .ends_with("run: sv2 profile set work --policy sv2/default-ios"),
            "{}",
            e.message()
        );
        assert!(e.message().starts_with("--ios is gone"));
    }

    /// Without Homebrew a profile with the simulator gets no uv, and so no
    /// iosef: that is said, as a warning, and no install is tried.
    #[test]
    fn without_homebrew_uv_is_a_warning() {
        let e = uv_ready(None, |_, _, _| panic!("no Homebrew to install with")).unwrap_err();
        assert_eq!(e.obelus(), "stranded tapir");
        assert!(
            e.message().starts_with("uv, with which a session installs iosef, is installed with Homebrew, which is not installed"),
            "{}",
            e.message()
        );
        assert!(e.message().contains("iosef cannot be installed"));
    }

    /// With Homebrew and no uv, uv is installed; a failed install is a
    /// warning that says the session goes on.
    #[test]
    fn a_missing_uv_is_installed_with_homebrew() {
        // A prefix with no bin/uv.
        let prefix = "/nonexistent/sv2-test-homebrew";
        let mut asked = None;
        uv_ready(Some(prefix), |b, _, p| {
            asked = Some((b.to_string(), p.clone()));
            Ok(())
        })
        .unwrap();
        assert_eq!(
            asked,
            Some((prefix.to_string(), agent::Brew::Formula("uv".into())))
        );
        let e = uv_ready(Some(prefix), |_, _, _| {
            Err(test_error("Homebrew could not install uv"))
        })
        .unwrap_err();
        assert!(
            e.message().ends_with("; going on without it"),
            "{}",
            e.message()
        );
    }

    /// -b and --browser are refused, with the command that gives the
    /// profile the browser that was named, or a stand-in for one.
    #[test]
    fn the_browser_option_names_the_profile_command() {
        let e = browser_option_gone("work", "moli");
        assert!(e.message().starts_with("-b and --browser are gone"));
        assert!(e.message().contains("sv-browser run COMMAND"));
        assert!(
            e.message()
                .ends_with("run: sv2 profile set work --browser=moli"),
            "{}",
            e.message()
        );
        for odd in ["", "../x", "a b"] {
            assert!(browser_option_gone("p", odd)
                .message()
                .ends_with("sv2 profile set p --browser=BROWSER"));
        }
    }

    fn builtin(name: &str) -> agent::Definition {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../agents")
            .join(name);
        let text = std::fs::read_to_string(dir.join("agent.toml")).unwrap();
        agent::Definition::parse(name, &dir, &text, &|f| {
            std::fs::read_to_string(dir.join(f)).map_err(|e| test_error(e.to_string()))
        })
        .unwrap()
    }

    /// A built-in browser definition, read as `browser::load` would but
    /// without its check for a directory a sandbox could write.
    fn builtin_browser(name: &str) -> browser::Browser {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../browsers")
            .join(name);
        let text = std::fs::read_to_string(dir.join("browser.toml")).unwrap();
        browser::Browser::parse(name, &dir, &text, &|f| {
            std::fs::read_to_string(dir.join(f)).map_err(|e| test_error(e.to_string()))
        })
        .unwrap()
    }

    /// Every built-in browser definition can be read.
    #[test]
    fn the_builtin_browsers_parse() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../browsers");
        // Only directories, as sv2 reads them: not a .DS_Store.
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["chrome", "lightpanda", "moli", "moli-lite"]);
        for name in &names {
            assert!(agent::valid_agent_name(name), "{name}");
            builtin_browser(name);
        }
    }

    fn os(v: &[&str]) -> Vec<OsString> {
        v.iter().map(OsString::from).collect()
    }

    /// The agent is told how to start the profile's browser and reach
    /// it; without one it is told nothing.
    #[test]
    fn the_agent_is_told_about_its_browser() {
        let (chrome, lightpanda, moli) = (
            builtin_browser("chrome"),
            builtin_browser("lightpanda"),
            builtin_browser("moli"),
        );
        for b in [&chrome, &lightpanda, &moli] {
            let t = b.told();
            assert!(t.contains("$SV_BROWSER_ENDPOINT"), "{t}");
            assert!(t.contains("sv-browser run COMMAND"), "{t}");
            assert!(t.contains("Do not launch a browser"), "{t}");
            // No line of the text could be taken for an option.
            assert!(!t.starts_with('-'), "{t}");
        }
        assert!(chrome.told().contains("last page"));
        assert!(!lightpanda.told().contains("last page"));
        assert!(lightpanda.told().contains("--browser=chrome"));
        assert!(moli.told().contains("--browser=chrome"));
        let lite = builtin_browser("moli-lite").told();
        assert!(lite.contains("screenshots fail"), "{lite}");
        assert!(lite.contains("--browser=moli`"), "{lite}");
        for b in ["chrome", "lightpanda", "moli", "moli-lite"] {
            let t = builtin_browser(b).told();
            assert!(!t.contains("-b="), "{b}: {t}");
        }

        let claude = builtin("claude");
        let told = lightpanda.told();
        let with = claude.final_args(&os(&["-p", "hi"]), Some(&told));
        assert_eq!(
            with,
            [
                "--dangerously-skip-permissions",
                "--append-system-prompt",
                told.as_str(),
                "-p",
                "hi"
            ]
            .map(OsString::from)
        );
        // muse gets it as one setting, whose value is a JSON string.
        let muse = builtin("muse").final_args(&[], Some(&told));
        assert_eq!(muse[1], "--config");
        let value = muse[2].to_str().unwrap();
        assert!(
            value.starts_with("run.system_prompt_append=\"# Browser\\n"),
            "{value}"
        );
        assert!(!value.contains('\n'), "{value}");
        // Without a browser run() has no text, and nothing is added.
        assert_eq!(
            claude.final_args(&os(&["-p", "hi"]), None),
            os(&["--dangerously-skip-permissions", "-p", "hi"])
        );
    }

    #[test]
    fn the_short_help_stays_short_and_help_all_names_every_command() {
        let names: Vec<String> = ["shell", "claude", "codex"].map(String::from).to_vec();
        let browsers: Vec<String> = ["chrome", "moli"].map(String::from).to_vec();
        let short = help::page(args::Topic::Short, &names, &browsers, false);
        assert!(
            short.lines().count() <= 30,
            "the short help has grown: {} lines",
            short.lines().count()
        );
        let all = help::page(args::Topic::All, &names, &browsers, false);
        for name in args::SUBCOMMANDS
            .iter()
            .filter(|n| !["help", "run"].contains(n))
        {
            let lines = all
                .lines()
                .filter(|l| l.trim_start().split([' ', '[']).next() == Some(*name))
                .count();
            assert!(lines >= 1, "help all has no line for {name}");
        }
        assert!(all.contains("sv2 [run] [OPTIONS] AGENT [ARGS...]"));
    }

    fn row(
        name: &str,
        state: &str,
        keys: usize,
        token: Option<&'static str>,
    ) -> (ProfileLine, ProfileDetails) {
        (
            ProfileLine {
                name: name.into(),
                state: state.into(),
                account: format!("sv2-pat-{name}"),
                workspace: format!("/Users/sandvault/pat/{name}"),
                policy: "sv2/default".into(),
            },
            ProfileDetails {
                disk: "1.5G".into(),
                deploy_keys: keys,
                gh_token: token,
                browser: (keys > 0).then(|| "moli-lite".into()),
                options: if keys > 0 {
                    "--native --write-dir=my lib".into()
                } else {
                    "-".into()
                },
            },
        )
    }

    #[test]
    fn profile_table_columns_fit_their_content() {
        assert_eq!(
            format_profile_table(&[row("default", "active", 0, None)]),
            "PROFILE  STATE   POLICY       BROWSER\n\
             default  active  sv2/default  -\n"
        );
        // A cell longer than its heading widens the column for every row.
        assert_eq!(
            format_profile_table(&[
                row("a", "active", 2, Some("classic")),
                row("abcdefghijklmnop", "removing", 1, Some("fine-grained")),
            ]),
            "PROFILE           STATE     POLICY       BROWSER\n\
             a                 active    sv2/default  moli-lite\n\
             abcdefghijklmnop  removing  sv2/default  moli-lite\n"
        );
    }

    #[test]
    fn profile_show_says_the_rest() {
        let (p, d) = row("work", "active", 2, Some("classic"));
        assert_eq!(
            said::lines(&[profile_block(&p, &d)], false).join("\n"),
            "sv2: Show profile work\n\
             \x20 state:       active\n\
             \x20 account:     sv2-pat-work\n\
             \x20 workspace:   /Users/sandvault/pat/work (1.5G)\n\
             \x20 policy:      sv2/default\n\
             \x20 browser:     moli-lite\n\
             \x20 deploy keys: 2\n\
             \x20 gh token:    classic\n\
             \x20 options:     --native --write-dir=my lib"
        );
        let (p, d) = row("work", "active", 0, None);
        let text = said::lines(&[profile_block(&p, &d)], false).join("\n");
        assert!(text.contains("  browser:     none\n  deploy keys: none\n  gh token:    none\n  options:     none"), "{text}");
    }

    #[test]
    fn disk_use_reads_like_du_h() {
        assert_eq!(human_size(0), "0K");
        assert_eq!(human_size(512), "512K");
        assert_eq!(human_size(1023), "1023K");
        assert_eq!(human_size(1024), "1.0M");
        assert_eq!(human_size(1536), "1.5M");
        assert_eq!(human_size(10 * 1024), "10M");
        assert_eq!(human_size(12 * 1024 * 1024), "12G");
        assert_eq!(human_size(3 * 1024 * 1024 * 1024), "3.0T");
        assert_eq!(
            disk_cell("1536\t/Users/sandvault/pat/default\n", true),
            "1.5M"
        );
        // du could not read every file: at least this much.
        assert_eq!(
            disk_cell("1536\t/Users/sandvault/pat/default\n", false),
            "1.5M+"
        );
        assert_eq!(disk_cell("", false), "-");
        assert_eq!(disk_cell("du: x: No such file\n", false), "-");
    }

    #[test]
    fn parses_helper_profile_list() {
        let text = "profile default active sv2-pat-default /Users/sandvault/pat/default default\n\
                    profile work adding sv2-pat-work /Users/sandvault/pat/work mine\n";
        let v = parse_profile_list(text).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].name, "default");
        assert_eq!(v[0].state, "active");
        assert_eq!(v[1].account, "sv2-pat-work");
        assert_eq!(v[1].workspace, "/Users/sandvault/pat/work");
        assert_eq!(v[1].policy, "mine");
        assert_eq!(parse_profile_list("").unwrap(), vec![]);
    }

    /// Anything else on stdout is an error, not "no profiles".
    #[test]
    fn rejects_unexpected_helper_output() {
        for bad in [
            "garbage\n",
            "profile default active\n",
            "profile default active a b c d\n",
            // From a helper before policies.
            "profile default active sv2-pat-default /Users/sandvault/pat/default\n",
            "\n",
        ] {
            assert!(parse_profile_list(bad).is_err(), "{bad:?}");
        }
    }
}

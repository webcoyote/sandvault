//! Policies, as the host user has them: the files in
//! `~/.config/sandvault2/policies/`, the built-in ones, and the commands
//! that set a profile's policy and manage the files
//! (docs/SANDVAULT2-POLICIES.md).
//!
//! The parser is sv2_common::policy, which the helper uses too: here it
//! reports the line of a mistake, there it decides. The helper never opens
//! a file of the host user's: `sv2` reads the policy, replaces includes of
//! the user's own policies, and sends the text on standard input.

use std::io::{IsTerminal, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use sv2_common::policy::{
    self, builtin, expand_user_includes, valid_policy_name, Item, Kept, Vars, BUILTINS,
    MAX_POLICY_BYTES,
};
use sv2_common::{
    account_name, home_path, kept_policy_file, workspace_path, workspace_user_dir, Obelus,
    PROFILE_PARAM_IOS, WORKSPACE_ROOT,
};

use crate::agent::{refuse_if_sandbox_writable_as, Guarded};
use crate::{call_command, explain_call_failure, fail, list_profiles, ProfileLine, SUDO};

/// Where the user's policies are. `SV2_POLICIES_DIR` puts them elsewhere,
/// for the integration suite, which must not touch the configuration of
/// whoever runs it.
pub fn dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("SV2_POLICIES_DIR") {
        let d = PathBuf::from(d);
        return d.is_absolute().then_some(d);
    }
    crate::passwd_home().map(|h| h.join(".config/sandvault2/policies"))
}

const SHOWN_DIR: &str = "~/.config/sandvault2/policies";

fn file_in(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.sb"))
}

fn check_name(name: &str) -> Result<(), String> {
    if valid_policy_name(name) {
        Ok(())
    } else {
        Err(format!(
            "invalid policy name '{name}': use 1-32 characters from a-z, 0-9 and -, starting with a letter or digit"
        ))
    }
}

/// The policies directory, resolved, once it is known that no sandbox can
/// change it or anything in it. None when there is no such directory.
fn trusted_dir() -> Result<Option<PathBuf>, String> {
    let Some(dir) = dir() else {
        return Ok(None);
    };
    match dir.canonicalize() {
        Ok(resolved) => {
            refuse_if_sandbox_writable_as(&resolved, &Guarded::POLICY)?;
            Ok(Some(resolved))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", dir.display())),
    }
}

/// The text of the user's policy `name` in `dir`; None when there is none.
/// A file over the size a policy may be is refused unread.
fn read_in(dir: &Path, name: &str) -> Result<Option<String>, String> {
    let path = file_in(dir, name);
    let meta = match path.symlink_metadata() {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    if !meta.file_type().is_file() {
        return Err(format!("{} is not a plain file", path.display()));
    }
    if meta.len() > MAX_POLICY_BYTES as u64 {
        return Err(format!(
            "{} is larger than a policy may be ({} KiB)",
            path.display(),
            MAX_POLICY_BYTES / 1024
        ));
    }
    std::fs::read_to_string(&path)
        .map(Some)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// The names of the user's policies, sorted.
fn user_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let stem = name.strip_suffix(".sb")?;
            valid_policy_name(stem).then(|| stem.to_string())
        })
        .collect();
    names.sort();
    names
}

/// A policy as the helper is to keep it: a built-in one as an include of
/// its name, so that it follows the helper at every upgrade; one of the
/// user's with includes of the user's other policies replaced.
pub fn resolve(name: &str) -> Result<Kept, String> {
    policy::check_settable(name)?;
    resolve_any(name)
}

/// `resolve`, also for a built-in component: for showing what it renders.
fn resolve_any(name: &str) -> Result<Kept, String> {
    check_name(name)?;
    if builtin(name).is_some() {
        return Ok(Kept {
            name: name.to_string(),
            items: vec![Item::Include {
                name: name.to_string(),
                line: 1,
            }],
        });
    }
    let Some(dir) = trusted_dir()? else {
        return Err(no_such_policy(name));
    };
    if read_in(&dir, name)?.is_none() {
        return Err(no_such_policy(name));
    }
    expand(&dir, name, None)
}

/// `expand_user_includes` over the files in `dir`, with `replacing` (a
/// name and a text) read in place of that policy's file.
fn expand(dir: &Path, name: &str, replacing: Option<(&str, &str)>) -> Result<Kept, String> {
    let read = |n: &str| -> Result<Option<String>, String> {
        match replacing {
            Some((r, text)) if r == n => Ok(Some(text.to_string())),
            _ => read_in(dir, n),
        }
    };
    let items = expand_user_includes(name, &read).map_err(|e| e.to_string())?;
    Ok(Kept {
        name: name.to_string(),
        items,
    })
}

fn no_such_policy(name: &str) -> String {
    format!(
        "no policy named '{name}': it is not built in, and there is no {SHOWN_DIR}/{name}.sb; see: sv2 policy list"
    )
}

// ---------------------------------------------------------------------------
// Setting a profile's policy
// ---------------------------------------------------------------------------

/// Run a helper verb that takes a policy on standard input.
fn call_with_policy(verb: &str, args: &[&str], kept: &Kept) -> Result<(), ExitCode> {
    crate::check_installed().map_err(|e| fail(&e))?;
    let mut child = call_command(verb)
        .args(args)
        .arg(&kept.name)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| fail(&format!("cannot run {SUDO}: {e}")))?;
    let text = policy::to_text(&kept.items);
    // A helper that has stopped reading (it refused the arguments) closes
    // the pipe; what it says then is the error, not the write's.
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(text.as_bytes());
    }
    match child.wait() {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => {
            explain_call_failure(s);
            Err(crate::exit_code(s))
        }
        Err(e) => Err(fail(&format!("cannot wait for {SUDO}: {e}"))),
    }
}

/// `sv2 profile add NAME --policy POLICY`.
pub fn profile_add(profile: &str, policy_name: &str) -> Result<(), ExitCode> {
    let kept = resolve(policy_name).map_err(|e| fail(&e))?;
    call_with_policy("profile-add", &[profile], &kept)
}

/// `sv2 profile set NAME --policy POLICY`, and then what still runs under
/// the policy the profile had.
pub fn profile_set(profile: &str, policy_name: &str) -> ExitCode {
    let kept = match resolve(policy_name) {
        Ok(k) => k,
        Err(e) => return fail(&e),
    };
    if let Err(code) = call_with_policy("profile-set", &[profile], &kept) {
        return code;
    }
    let Ok(profiles) = list_profiles() else {
        return ExitCode::SUCCESS;
    };
    let Some(p) = profiles.iter().find(|p| p.name == profile) else {
        return ExitCode::SUCCESS;
    };
    offer_to_stop(p)
}

/// The processes of an account, as `PID COMMAND` lines.
fn processes_of(account: &str) -> Vec<String> {
    let out = Command::new("/bin/ps")
        .args(["-U", account, "-o", "pid=,command="])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    out.map(|o| {
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect()
    })
    .unwrap_or_default()
}

/// A process keeps the rules it started under, and a tmux server outlives
/// its session: name what still runs, and on a terminal offer to end it.
fn offer_to_stop(p: &ProfileLine) -> ExitCode {
    let running = processes_of(&p.account);
    if running.is_empty() {
        return ExitCode::SUCCESS;
    }
    eprintln!(
        "sv2: {} process{} of profile '{}' still run{} under the policy it had before:",
        running.len(),
        if running.len() == 1 { "" } else { "es" },
        p.name,
        if running.len() == 1 { "s" } else { "" }
    );
    for line in running.iter().take(20) {
        eprintln!("    {line}");
    }
    if running.len() > 20 {
        eprintln!("    ... and {} more", running.len() - 20);
    }
    if !(std::io::stdin().is_terminal() && std::io::stderr().is_terminal()) {
        eprintln!(
            "sv2: they keep it until they end; sessions started from now on have the new one"
        );
        return ExitCode::SUCCESS;
    }
    if !ask(&format!(
        "End every process of profile '{}' now? [y/N] ",
        p.name
    )) {
        eprintln!("sv2: left running; sessions started from now on have the new policy");
        return ExitCode::SUCCESS;
    }
    match crate::call("profile-stop", &[&p.name]) {
        Ok(()) => ExitCode::SUCCESS,
        Err(code) => code,
    }
}

/// A yes or no from the terminal; no unless the answer starts with y.
fn ask(question: &str) -> bool {
    eprint!("{question}");
    let _ = std::io::stderr().flush();
    let mut answer = String::new();
    if std::io::stdin().read_line(&mut answer).is_err() {
        return false;
    }
    answer.trim_start().to_ascii_lowercase().starts_with('y')
}

// ---------------------------------------------------------------------------
// Whether a profile has what the file says
// ---------------------------------------------------------------------------

/// The policy the helper keeps for a profile: `default` for one from before
/// policies.
fn kept_for(p: &ProfileLine) -> Result<Kept, String> {
    let user = host_user_of(p).ok_or("its account has an unexpected name")?;
    let path = kept_policy_file(&user, &p.name);
    match std::fs::read_to_string(&path) {
        Ok(text) => Kept::parse(&text).map_err(|e| format!("{path}: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Kept::default_policy()),
        Err(e) => Err(format!("{path}: {e}")),
    }
}

/// `sv2-USER-PROFILE` without its ends.
fn host_user_of(p: &ProfileLine) -> Option<String> {
    p.account
        .strip_prefix("sv2-")?
        .strip_suffix(&format!("-{}", p.name))
        .map(str::to_string)
}

/// When the policy file of a profile's policy no longer says what was
/// applied to the profile: what to say, with the command that applies it.
/// None when they agree, or the policy is a built-in one.
pub fn drift(p: &ProfileLine) -> Option<String> {
    let kept = match kept_for(p) {
        Ok(k) => k,
        Err(e) => {
            return Some(format!(
                "the policy of profile '{}' cannot be read: {e}",
                p.name
            ))
        }
    };
    if builtin(&kept.name).is_some() {
        return None;
    }
    match resolve(&kept.name) {
        Ok(now) if now.text() == kept.text() => None,
        Ok(_) => Some(format!(
            "policy {0} has changed since it was set on profile '{1}', which still has it as it was; to apply it: sv2 profile set {1} --policy {0}",
            kept.name, p.name
        )),
        Err(e) => Some(format!(
            "profile '{}' has policy {}, and the file no longer gives one ({e}); the profile keeps it as it was set",
            p.name, kept.name
        )),
    }
}

// ---------------------------------------------------------------------------
// sv2 policy ...
// ---------------------------------------------------------------------------

/// The profiles that have `name`, or a policy that includes it.
fn users_of(name: &str, profiles: &[ProfileLine], dir: Option<&Path>) -> Vec<String> {
    profiles
        .iter()
        .filter(|p| {
            let Ok(kept) = kept_for(p) else {
                return false;
            };
            kept.name == name || dir.is_some_and(|d| includes(d, &kept.name, name))
        })
        .map(|p| p.name.clone())
        .collect()
}

/// Whether the user's policy `from` includes `name`, directly or through
/// another of the user's policies, as its file says now.
fn includes(dir: &Path, from: &str, name: &str) -> bool {
    if builtin(from).is_some() {
        return false;
    }
    let mut seen = vec![from.to_string()];
    let mut queue = vec![from.to_string()];
    while let Some(next) = queue.pop() {
        let Ok(Some(text)) = read_in(dir, &next) else {
            continue;
        };
        let Ok(items) = policy::parse(&text) else {
            continue;
        };
        for item in items {
            if let Item::Include { name: inc, .. } = item {
                if inc == name {
                    return true;
                }
                if !seen.contains(&inc) && builtin(&inc).is_none() {
                    seen.push(inc.clone());
                    queue.push(inc);
                }
            }
        }
    }
    false
}

/// The user's policies that include `name` directly.
fn includers(dir: &Path, name: &str) -> Vec<String> {
    user_names(dir)
        .into_iter()
        .filter(|n| n != name)
        .filter(|n| {
            read_in(dir, n)
                .ok()
                .flatten()
                .and_then(|t| policy::parse(&t).ok())
                .is_some_and(|items| {
                    items
                        .iter()
                        .any(|i| matches!(i, Item::Include { name: inc, .. } if inc == name))
                })
        })
        .collect()
}

/// The profiles, or nothing when the helper cannot be asked: what uses a
/// policy is then not known, which the caller says when it matters.
fn profiles_or_none() -> Option<Vec<ProfileLine>> {
    if crate::check_installed().is_err() {
        return Some(Vec::new());
    }
    list_profiles().ok()
}

/// The description of a built-in: its first line, `;; NAME: DESCRIPTION`,
/// at most 60 characters (a unit test holds every built-in to that).
fn summary(text: &str) -> String {
    text.lines()
        .next()
        .and_then(|l| l.trim_start_matches(';').trim().split_once(": "))
        .map(|(_, what)| what.trim_end_matches(['.', ',']).to_string())
        .unwrap_or_default()
}

/// `sv2 policy list`.
pub fn list() -> ExitCode {
    let dir = match trusted_dir() {
        Ok(d) => d,
        Err(e) => return fail(&e),
    };
    let mut policies = vec![[
        "POLICY".to_string(),
        "FROM".to_string(),
        "DESCRIPTION".to_string(),
    ]];
    for b in BUILTINS.iter().filter(|b| !b.is_component()) {
        policies.push([b.name.to_string(), "built-in".to_string(), summary(b.text)]);
    }
    if let Some(dir) = &dir {
        for name in user_names(dir) {
            if builtin(&name).is_some() {
                continue;
            }
            policies.push([name.clone(), "yours".to_string(), String::new()]);
        }
    }
    let mut components = vec![["COMPONENT".to_string(), "DESCRIPTION".to_string()]];
    for b in BUILTINS.iter().filter(|b| b.is_component()) {
        components.push([b.name.to_string(), summary(b.text)]);
    }
    print!("{}", format_list(&policies, &components));
    ExitCode::SUCCESS
}

/// The two tables of `policy list`: the policies a profile can have, and
/// the components a policy of the user's can include.
fn format_list(policies: &[[String; 3]], components: &[[String; 2]]) -> String {
    let width = |cells: Vec<&String>| cells.iter().map(|c| c.len()).max().unwrap_or(0);
    let w0 = width(policies.iter().map(|r| &r[0]).collect());
    let w1 = width(policies.iter().map(|r| &r[1]).collect());
    let c0 = width(components.iter().map(|r| &r[0]).collect());
    let mut out = String::new();
    for r in policies {
        out.push_str(format!("{:<w0$}  {:<w1$}  {}", r[0], r[1], r[2]).trim_end());
        out.push('\n');
    }
    out.push('\n');
    for r in components {
        out.push_str(format!("{:<c0$}  {}", r[0], r[1]).trim_end());
        out.push('\n');
    }
    out
}

/// The paths a policy is filled in with for one of this user's profiles.
fn vars_for(profile: &str) -> Result<Vars, String> {
    let me = crate::accounts::by_uid(crate::accounts::uid()).ok_or("who am I?")?;
    let user = me.name.to_string_lossy().into_owned();
    Ok(Vars {
        workspace_root: WORKSPACE_ROOT.to_string(),
        workspace_user_dir: workspace_user_dir(&user),
        workspace: workspace_path(&user, profile),
        home: home_path(&account_name(&user, profile)),
    })
}

/// `sv2 policy show NAME [--expanded]`.
pub fn show(name: &str, expanded: bool) -> ExitCode {
    if let Err(e) = check_name(name) {
        return fail(&e);
    }
    if expanded {
        let rendered = resolve_any(name)
            .and_then(|kept| policy::render(&kept, &vars_for(sv2_common::DEFAULT_PROFILE)?, &[]));
        return match rendered {
            Ok(text) => {
                print!("{text}");
                eprintln!(
                    "sv2: as for profile '{}'; the helper also closes every SSH port it finds this Mac's sshd to have",
                    sv2_common::DEFAULT_PROFILE
                );
                ExitCode::SUCCESS
            }
            Err(e) => fail(&e),
        };
    }
    if let Some(b) = builtin(name) {
        print!("{}", b.text);
        return ExitCode::SUCCESS;
    }
    let text = trusted_dir().and_then(|d| match d {
        Some(d) => read_in(&d, name),
        None => Ok(None),
    });
    match text {
        Ok(Some(t)) => {
            print!("{t}");
            ExitCode::SUCCESS
        }
        Ok(None) => fail(&no_such_policy(name)),
        Err(e) => fail(&e),
    }
}

/// `sandbox-exec` loads a profile in well under a second.
const LOAD_LIMIT: Duration = Duration::from_secs(10);

/// Parse and expand a policy, render it for this user's default profile,
/// and load it under `sandbox-exec` as this user, as the helper will.
fn check_kept(kept: &Kept) -> Result<(), String> {
    let text = policy::render(kept, &vars_for(sv2_common::DEFAULT_PROFILE)?, &[])?;
    let scratch = tempdir("sv2-policy-check")?;
    let path = scratch.join("profile.sb");
    let result = (|| {
        std::fs::write(&path, &text).map_err(|e| format!("{}: {e}", path.display()))?;
        for ios in ["0", "1"] {
            load(&path, ios)?;
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&scratch);
    result
}

fn load(path: &Path, ios: &str) -> Result<(), String> {
    let mut child = Command::new("/usr/bin/sandbox-exec")
        .arg("-D")
        .arg(format!("{PROFILE_PARAM_IOS}={ios}"))
        .arg("-f")
        .arg(path)
        .arg("/usr/bin/true")
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run sandbox-exec: {e}"))?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut err = String::new();
                if let Some(mut e) = child.stderr.take() {
                    let _ = e.read_to_string(&mut err);
                }
                return if status.success() {
                    Ok(())
                } else {
                    Err(format!("sandbox-exec does not load it: {}", err.trim()))
                };
            }
            Ok(None) if start.elapsed() < LOAD_LIMIT => {
                std::thread::sleep(Duration::from_millis(20))
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "sandbox-exec did not load it within {} seconds",
                    LOAD_LIMIT.as_secs()
                ));
            }
            Err(e) => return Err(format!("cannot wait for sandbox-exec: {e}")),
        }
    }
}

/// A new directory of this user's own, in its temporary directory.
fn tempdir(prefix: &str) -> Result<PathBuf, String> {
    let base = std::env::temp_dir();
    for n in 0..100u32 {
        let dir = base.join(format!("{prefix}.{}.{n}", std::process::id()));
        match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{}: {e}", dir.display())),
        }
    }
    Err(format!("cannot make a directory in {}", base.display()))
}

/// `sv2 policy check NAME`.
pub fn check(name: &str) -> ExitCode {
    match resolve(name).and_then(|k| check_kept(&k)) {
        Ok(()) => {
            println!("policy {name} parses and loads");
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e),
    }
}

/// Refuse a built-in policy where only the user's own will do.
fn refuse_builtin(name: &str, verb: &str) -> Result<(), String> {
    match builtin(name) {
        Some(b) if b.is_component() => Err(format!(
            "{name} is a built-in component and cannot be {verb}; a policy of your own can include it, and add rules after it: sv2 policy new NAME, then (include \"{name}\")"
        )),
        Some(_) => Err(format!(
            "policy {name} is built in and cannot be {verb}; to start one of your own from it: sv2 policy new NAME --from {name}"
        )),
        None => Ok(()),
    }
}

/// `sv2 policy edit NAME`: as `visudo`. The editor gets a copy, the copy is
/// checked, and only a copy that passes replaces the file. No profile
/// changes: the `profile set` command is printed for each that has it.
pub fn edit(name: &str) -> ExitCode {
    match edit_inner(name) {
        Ok(code) => code,
        Err(e) => fail(&e),
    }
}

fn edit_inner(name: &str) -> Result<ExitCode, String> {
    check_name(name)?;
    refuse_builtin(name, "edited")?;
    let dir = trusted_dir()?.ok_or_else(|| no_such_policy(name))?;
    let original = read_in(&dir, name)?
        .ok_or_else(|| format!("no policy named '{name}'; to write one: sv2 policy new {name}"))?;
    let copy = dir.join(format!(".{name}.sb.edit-{}", std::process::id()));
    write_new(&copy, &original)?;
    let result = (|| -> Result<ExitCode, String> {
        loop {
            run_editor(&copy)?;
            let text =
                std::fs::read_to_string(&copy).map_err(|e| format!("{}: {e}", copy.display()))?;
            if text == original {
                eprintln!(
                    "sv2: no change; {} is as it was",
                    file_in(&dir, name).display()
                );
                return Ok(ExitCode::SUCCESS);
            }
            let checked = if text.len() > MAX_POLICY_BYTES {
                Err(format!(
                    "a policy may be at most {} KiB",
                    MAX_POLICY_BYTES / 1024
                ))
            } else {
                expand(&dir, name, Some((name, &text))).and_then(|k| check_kept(&k))
            };
            match checked {
                Ok(()) => {
                    std::fs::rename(&copy, file_in(&dir, name)).map_err(|e| {
                        format!(
                            "cannot replace {name}.sb with the edited copy: {e} {}",
                            Obelus("quizzical marmot")
                        )
                    })?;
                    eprintln!("sv2: policy {name} saved; no profile has changed");
                    print_set_commands(name, &dir);
                    return Ok(ExitCode::SUCCESS);
                }
                Err(e) => {
                    eprintln!("sv2: the edited policy was not saved: {e}");
                    let interactive =
                        std::io::stdin().is_terminal() && std::io::stderr().is_terminal();
                    if !(interactive && ask("Edit it again? [y/N] ")) {
                        eprintln!("sv2: {} is as it was", file_in(&dir, name).display());
                        return Ok(ExitCode::FAILURE);
                    }
                }
            }
        }
    })();
    let _ = std::fs::remove_file(&copy);
    result
}

/// Create `path` with `text`; it must not exist.
fn write_new(path: &Path, text: &str) -> Result<(), String> {
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    f.write_all(text.as_bytes())
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// `$VISUAL`, then `$EDITOR`, then vi, on `path`. Words in the variable are
/// split by the shell, as other tools do.
fn run_editor(path: &Path) -> Result<(), String> {
    let status = Command::new("/bin/sh")
        .args(["-c", "exec ${VISUAL:-${EDITOR:-vi}} \"$1\"", "sh"])
        .arg(path)
        .status()
        .map_err(|e| format!("cannot run an editor: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "the editor did not finish well ({status}); nothing was saved"
        ))
    }
}

/// The command that applies a changed policy, for each profile that has it
/// or a policy that includes it.
fn print_set_commands(name: &str, dir: &Path) {
    let Some(profiles) = profiles_or_none() else {
        eprintln!("sv2: to apply it to a profile: sv2 profile set PROFILE --policy {name}");
        return;
    };
    for p in &profiles {
        let Ok(kept) = kept_for(p) else { continue };
        if kept.name == name || includes(dir, &kept.name, name) {
            eprintln!(
                "sv2: profile '{}' has it as it was; to apply it: sv2 profile set {} --policy {}",
                p.name, p.name, kept.name
            );
        }
    }
}

/// Why `name` cannot be removed or renamed: what uses it.
fn in_use(name: &str, dir: &Path) -> Result<(), String> {
    let profiles = profiles_or_none().ok_or_else(|| {
        format!("cannot tell which profiles have policy {name}, so it is left as it is")
    })?;
    let profiles = users_of(name, &profiles, Some(dir));
    let policies = includers(dir, name);
    if profiles.is_empty() && policies.is_empty() {
        return Ok(());
    }
    let mut what = Vec::new();
    if !profiles.is_empty() {
        what.push(format!(
            "profile{} {} ha{} it",
            if profiles.len() == 1 { "" } else { "s" },
            profiles.join(", "),
            if profiles.len() == 1 { "s" } else { "ve" }
        ));
    }
    if !policies.is_empty() {
        what.push(format!(
            "polic{} {} include{} it",
            if policies.len() == 1 { "y" } else { "ies" },
            policies.join(", "),
            if policies.len() == 1 { "s" } else { "" }
        ));
    }
    Err(format!(
        "policy {name} is in use: {}. Give {} another policy first",
        what.join("; and "),
        if profiles.is_empty() {
            "those policies"
        } else {
            "those profiles"
        }
    ))
}

/// `sv2 policy rename OLD NEW`.
pub fn rename(old: &str, new: &str) -> ExitCode {
    let result = (|| -> Result<(), String> {
        check_name(old)?;
        check_name(new)?;
        refuse_builtin(old, "renamed")?;
        if builtin(new).is_some() {
            return Err(format!("{new} is the name of a built-in policy"));
        }
        let dir = trusted_dir()?.ok_or_else(|| no_such_policy(old))?;
        if read_in(&dir, old)?.is_none() {
            return Err(no_such_policy(old));
        }
        in_use(old, &dir)?;
        // link refuses a name that exists, so nothing is overwritten.
        let (from, to) = (file_in(&dir, old), file_in(&dir, new));
        std::fs::hard_link(&from, &to).map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => format!("there is a policy named {new} already"),
            _ => format!(
                "cannot rename {}: {e} {}",
                from.display(),
                Obelus("wandering lectern")
            ),
        })?;
        std::fs::remove_file(&from).map_err(|e| format!("{}: {e}", from.display()))?;
        println!("policy {old} is now {new}");
        Ok(())
    })();
    result.map_or_else(|e| fail(&e), |()| ExitCode::SUCCESS)
}

/// `sv2 policy remove NAME`.
pub fn remove(name: &str) -> ExitCode {
    let result = (|| -> Result<(), String> {
        check_name(name)?;
        refuse_builtin(name, "removed")?;
        let dir = trusted_dir()?.ok_or_else(|| no_such_policy(name))?;
        if read_in(&dir, name)?.is_none() {
            return Err(no_such_policy(name));
        }
        in_use(name, &dir)?;
        let path = file_in(&dir, name);
        std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("removed policy {name}");
        Ok(())
    })();
    result.map_or_else(|e| fail(&e), |()| ExitCode::SUCCESS)
}

// ---------------------------------------------------------------------------
// sv2 policy new
// ---------------------------------------------------------------------------

/// What `policy new NAME` writes without `--from`: `default`, with a
/// comment on each line and examples of what can follow.
const TEMPLATE: &str = r#";; NAME: a policy of your own (docs/SANDVAULT2-POLICIES.md).
;;
;; A policy holds three forms, and later rules win over earlier ones:
;;   (include "POLICY")            the rules of another policy, here
;;   (allow OPERATION... FILTER...)
;;   (deny OPERATION... FILTER...)
;; Filters: literal, subpath, prefix (paths), global-name,
;; global-name-prefix (Mach services), remote, local (the network).
;; A path is absolute, or starts with $HOME or $WORKSPACE (the sandbox's).
;;
;; Check it with: sv2 policy check NAME
;; Give it to a profile with: sv2 profile set PROFILE --policy NAME

;; Everything a profile has by default; see: sv2 policy show default
(include "default")

;; For example, let the sandbox read a directory of yours:
;; (allow file-read* (subpath "/Users/you/reference"))
;;
;; Or keep it from writing somewhere in its workspace:
;; (deny file-write* (subpath "$WORKSPACE/vendor"))
"#;

/// The text `policy new` writes.
fn new_text(name: &str, from: Option<&str>, from_items: Option<&[Item]>) -> String {
    match (from, from_items) {
        (Some(from), Some(items)) => {
            let mut text = format!(
                ";; {name}: made from {from} by sv2 policy new, as includes, so that\n\
                 ;; the built-in policies in it follow sv2 at every upgrade.\n\
                 ;; Check it with: sv2 policy check {name}\n"
            );
            text.push_str(&policy::to_text(items));
            text
        }
        _ => TEMPLATE.replace("NAME", name),
    }
}

/// The includes a policy made `--from` another starts with: a built-in one
/// as an include of its name; one of the user's as its own includes and
/// rules, which are already includes where they name a built-in policy.
fn from_items(dir: Option<&Path>, from: &str) -> Result<Vec<Item>, String> {
    // From a component alone would be no policy; include it in one instead.
    policy::check_settable(from)?;
    if builtin(from).is_some() {
        return Ok(vec![Item::Include {
            name: from.to_string(),
            line: 1,
        }]);
    }
    let text = dir
        .map(|d| read_in(d, from))
        .transpose()?
        .flatten()
        .ok_or_else(|| no_such_policy(from))?;
    let _ = policy::parse(&text).map_err(|e| format!("policy {from}, {e}"))?;
    // An include of the user's own policy, so that it too is followed.
    Ok(vec![Item::Include {
        name: from.to_string(),
        line: 1,
    }])
}

/// `sv2 policy new NAME [--from POLICY]`.
pub fn new(name: &str, from: Option<&str>) -> ExitCode {
    let result = (|| -> Result<PathBuf, String> {
        check_name(name)?;
        if builtin(name).is_some() {
            return Err(format!(
                "{name} is the name of a built-in policy; choose another name"
            ));
        }
        let dir = dir().ok_or("cannot find your home directory")?;
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let dir = trusted_dir()?.ok_or("the policies directory vanished")?;
        if read_in(&dir, name)?.is_some() {
            return Err(format!(
                "there is a policy named {name} already; to change it: sv2 policy edit {name}"
            ));
        }
        let items = from.map(|f| from_items(Some(&dir), f)).transpose()?;
        let text = new_text(name, from, items.as_deref());
        // What is written passes the check, or is not written.
        expand(&dir, name, Some((name, &text)))?;
        let path = file_in(&dir, name);
        write_new(&path, &text).map_err(|e| {
            if Path::new(&path).exists() {
                format!("there is a policy named {name} already")
            } else {
                e
            }
        })?;
        Ok(path)
    })();
    match result {
        Ok(path) => {
            println!("{}", path.display());
            eprintln!("sv2: edit it with: sv2 policy edit {name}; apply it with: sv2 profile set PROFILE --policy {name}");
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e),
    }
}

#[cfg(test)]
mod tests;

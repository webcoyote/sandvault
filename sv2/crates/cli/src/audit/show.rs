//! `sv2 audit`: what each session was refused (decision-0002).
//!
//! It runs on the host as the host user and needs no sudo: the system log
//! keeps a session's denials after it ends, and `log show` reads them. Every
//! denial of a session ends with its tag (`sv2:HOSTUSER-PROFILE-SESSIONID/
//! SOURCE`, sv2_common::deny_message); the session records (audit.rs) say
//! which session is which. The log is read with a predicate on the sender,
//! Sandbox, and the tag in the message: a predicate on the subsystem alone
//! finds nothing in `log stream`, and one on the denied process matches
//! nothing, as the kernel writes the lines (TASK-0072).
//!
//! What it reads is saved (store.rs) and shown again from there once macOS
//! has dropped it. It never changes a policy, writes nothing under
//! `~/.config/sandvault2/`, and reads nothing from a workspace or a sandbox
//! home: the policy files it reads to name a rule's line are the user's
//! own, in `~/.config/sandvault2/policies`, as `sv2 policy` reads them.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, Read, Write};
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};

use serde::Deserialize;
use sv2_common::policy::{self, last_part, rendered_policy, to_text, Kept, BUILTINS};
use sv2_common::{
    account_name, home_path, kept_policy_file, sandbox_profile_file, stamped_version,
    valid_session_id, workspace_path, Error, Obelus, LOAD_TEST_SESSION_ID, SANDBOX_PROFILE_STAMP,
    SANDBOX_PROFILE_VERSION, TAG_PREFIX,
};

use super::parse::{clean, denial, log_line, tagged, Denial, Event, LogLine, Source, MAX_LOG_LINE};
use super::recorder;
use super::render::{self, Changed, Kind};
use super::store::{self, Saved, Stop, KEEP_SECONDS};
use super::suggest;
use super::{records, this_terminal, unix_now, Record};
use crate::report::{Stream, Text};

/// A line on standard output. One that cannot be written (a reader such as
/// `head` that has gone) is dropped, not a panic.
macro_rules! say {
    ($($t:tt)*) => {{
        let _ = writeln!(std::io::stdout(), $($t)*);
    }};
}

/// `log`, by its path: the shell may have a `log` of its own.
pub const LOG: &str = "/usr/bin/log";

/// The first version of a profile's sandbox file whose denials are tagged
/// (TASK-0116). A session that started under an older one logged its
/// denials without a tag.
pub const FIRST_TAGGED_VERSION: u32 = 33;

/// How many sessions `sv2 audit` lists.
const LISTED: usize = 20;
/// How many lines of the log are read at most, at a time.
const MAX_EVENTS: usize = 500_000;
/// How many bytes of messages are read at most, at a time: what the
/// events kept in memory hold.
const MAX_EVENT_BYTES: usize = 128 * 1024 * 1024;
/// How many distinct denials a session is shown at most.
const MAX_DISTINCT: usize = 10_000;
/// How many process names a denial lists.
const MAX_PROCESSES: usize = 5;
/// How far back `-p PROFILE` looks without `--last`.
pub const DEFAULT_LAST: i64 = 60 * 60;
/// A little before a session started, and before the log was last read:
/// what is logged arrives a moment late.
const SLACK: i64 = 60;

/// What `sv2 audit` was asked.
#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    /// `sv2 audit [--all]`: the recent sessions; with --all, every one.
    List { all: bool, json: bool },
    /// `sv2 audit --session ID`: one session's denials. ID may be the
    /// start of one.
    Session { id: String, all: bool, json: bool },
    /// `sv2 audit [-p PROFILE] --last DURATION`: the denials of a time.
    Recent {
        profile: Option<String>,
        last: i64,
        all: bool,
        json: bool,
    },
    /// `sv2 audit suggest [--session ID | [-p PROFILE] [--last DURATION]]`:
    /// rules a policy could have for what sessions were refused. Without
    /// --session, the sessions of the time, as `Recent`.
    Suggest {
        profile: Option<String>,
        session: Option<String>,
        last: i64,
    },
    /// `sv2 audit watch [-p PROFILE | --session ID | --every-session]`:
    /// each new denial as it happens. Without one of them, of the sessions
    /// of this terminal and those started from then on (`Watched`).
    Watch {
        profile: Option<String>,
        session: Option<String>,
        every: bool,
        all: bool,
        json: bool,
    },
    /// `sv2 audit --session ID --save FILE [--force] [--all]`: one
    /// session's distinct denials, written to FILE for `sv2 policy check
    /// NAME --replay FILE`. A FILE that is there is replaced only with
    /// --force.
    Save {
        id: String,
        file: PathBuf,
        all: bool,
        force: bool,
    },
}

/// `30s`, `15m`, `2h`, `7d`: seconds, up to the 30 days that are kept.
pub fn duration(s: &str) -> Option<i64> {
    let unit = match s.chars().last()? {
        's' => 1,
        'm' => 60,
        'h' => 3600,
        'd' => 86400,
        _ => return None,
    };
    let n = &s[..s.len() - 1];
    if n.is_empty() || n.len() > 7 || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let seconds = n.parse::<i64>().ok()?.checked_mul(unit)?;
    (1..=KEEP_SECONDS).contains(&seconds).then_some(seconds)
}

// ---------------------------------------------------------------------------
// Known noise and remedies (known.toml)
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Known {
    #[serde(default)]
    noise: Vec<Entry>,
    #[serde(default)]
    remedy: Vec<Entry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Entry {
    operation: String,
    target: Option<String>,
    target_prefix: Option<String>,
    why: Option<String>,
    text: Option<String>,
}

impl Entry {
    fn fits(&self, operation: &str, target: &str) -> bool {
        let op = match self.operation.strip_suffix('*') {
            Some(start) => operation.starts_with(start),
            None => operation == self.operation,
        };
        op && match (&self.target, &self.target_prefix) {
            (Some(t), None) => target == t,
            (None, Some(p)) => target.starts_with(p.as_str()),
            _ => false,
        }
    }
}

const KNOWN: &str = include_str!("known.toml");

fn known() -> Known {
    toml::from_str(KNOWN).unwrap_or_default()
}

impl Known {
    fn noise(&self, operation: &str, target: &str) -> bool {
        self.noise.iter().any(|e| e.fits(operation, target))
    }

    /// Why a denial is noise.
    fn why_noise(&self, operation: &str, target: &str) -> Option<&str> {
        self.noise
            .iter()
            .find(|e| e.fits(operation, target))
            .and_then(|e| e.why.as_deref())
    }

    fn remedy(&self, operation: &str, target: &str, profile: &str) -> Option<String> {
        self.remedy
            .iter()
            .find(|e| e.fits(operation, target))
            .and_then(|e| e.text.as_ref())
            .map(|t| t.replace("PROFILE", profile))
    }
}

// ---------------------------------------------------------------------------
// Reading the log
// ---------------------------------------------------------------------------

/// What one read of the log gave.
#[derive(Debug, Default)]
struct Read_ {
    events: Vec<Event>,
    not_understood: usize,
    /// Stopped at `MAX_EVENTS` or `MAX_EVENT_BYTES`.
    cut: bool,
}

/// The predicate: the sender, and each of `needles` in the message. The
/// needles are tags or their start, which hold none of `"` and `\`.
fn predicate(needles: &[String]) -> Result<String, Error> {
    let mut p = "sender == \"Sandbox\"".to_string();
    for n in needles {
        if n.is_empty()
            || !n
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._:/-".contains(&b))
        {
            return Err(Error::new(
                format!("cannot search the log for '{}'", clean(n)),
                Obelus("skittish periscope"),
            ));
        }
        p.push_str(&format!(" AND eventMessage CONTAINS \"{n}\""));
    }
    Ok(p)
}

/// The next line of `r` into `buf`, without its line break: Some(true), or
/// Some(false) for a line longer than `MAX_LOG_LINE`, which is skipped;
/// None at the end.
pub(super) fn next_line(r: &mut impl BufRead, buf: &mut Vec<u8>) -> std::io::Result<Option<bool>> {
    buf.clear();
    let limit = u64::try_from(MAX_LOG_LINE).unwrap_or(u64::MAX) + 1;
    let n = r.by_ref().take(limit).read_until(b'\n', buf)?;
    if n == 0 {
        return Ok(None);
    }
    if buf.last() == Some(&b'\n') {
        buf.pop();
        return Ok(Some(true));
    }
    if buf.len() <= MAX_LOG_LINE {
        // The last line, without a line break.
        return Ok(Some(true));
    }
    // Too long: skip to its end.
    let mut rest = Vec::new();
    loop {
        rest.clear();
        let n = r.by_ref().take(limit).read_until(b'\n', &mut rest)?;
        if n == 0 || rest.last() == Some(&b'\n') {
            return Ok(Some(false));
        }
    }
}

/// `log show` from `start` (seconds since the epoch) to now.
fn log_show(start: i64, needles: &[String]) -> Result<Read_, Error> {
    let failed = |e: String| {
        Error::new(
            format!("cannot read the system log with {LOG} show: {e}"),
            Obelus("muffled foghorn"),
        )
    };
    let mut child = Command::new(LOG)
        .args(["show", "--style", "ndjson", "--start"])
        .arg(format!("@{start}"))
        .arg("--predicate")
        .arg(predicate(needles)?)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| failed(e.to_string()))?;
    let stderr = child.stderr.take().map(|mut e| {
        std::thread::spawn(move || {
            let mut s = Vec::new();
            let _ = e.by_ref().take(64 * 1024).read_to_end(&mut s);
            String::from_utf8_lossy(&s).into_owned()
        })
    });
    let mut out = Read_::default();
    let mut bytes = 0usize;
    if let Some(stdout) = child.stdout.take() {
        let mut r = std::io::BufReader::new(stdout);
        let mut buf = Vec::new();
        while let Some(ok) = next_line(&mut r, &mut buf).map_err(|e| failed(e.to_string()))? {
            let line = String::from_utf8_lossy(&buf);
            match (ok, log_line(&line, false)) {
                (true, LogLine::Event(e)) => {
                    bytes += e.message.len() + e.timestamp.len();
                    out.events.push(e);
                }
                (true, LogLine::Other) => {}
                _ => out.not_understood += 1,
            }
            if out.events.len() >= MAX_EVENTS || bytes >= MAX_EVENT_BYTES {
                out.cut = true;
                let _ = child.kill();
                break;
            }
        }
    }
    let status = child.wait().map_err(|e| failed(e.to_string()))?;
    let said = stderr.and_then(|t| t.join().ok()).unwrap_or_default();
    if !status.success() && !out.cut {
        let said = clean(said.trim());
        return Err(failed(if said.is_empty() {
            status.to_string()
        } else {
            said
        }));
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// What a session's sandbox file was, and is now
// ---------------------------------------------------------------------------

/// What is installed now for a profile: its sandbox file's version and
/// policy, and the policy the helper keeps. Both files are root's and
/// readable by everyone.
#[derive(Debug, Default)]
struct Installed {
    version: Option<u32>,
    policy: Option<(String, u64)>,
    kept: Option<Kept>,
    /// There is no sandbox file: the profile was removed (or never was).
    removed: bool,
}

fn installed(host_user: &str, profile: &str) -> Installed {
    let read = std::fs::read_to_string(sandbox_profile_file(host_user, profile));
    let removed = matches!(&read, Err(e) if e.kind() == std::io::ErrorKind::NotFound);
    let text = read.ok();
    // A profile from before policies keeps none: it has sv2/default.
    let kept = match std::fs::read_to_string(kept_policy_file(host_user, profile)) {
        Ok(t) => Kept::parse(&t).ok(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Kept::default_policy()),
        Err(_) => None,
    };
    Installed {
        version: text
            .as_deref()
            .and_then(|t| stamped_version(t, SANDBOX_PROFILE_STAMP)),
        policy: text.as_deref().and_then(rendered_policy),
        kept,
        removed,
    }
}

/// Whether `profile` of `host_user` is installed: its sandbox file, which
/// the helper writes when it adds a profile and removes with it, is there.
fn profile_exists(host_user: &str, profile: &str) -> bool {
    std::path::Path::new(&sandbox_profile_file(host_user, profile))
        .symlink_metadata()
        .is_ok()
}

/// Why the rules of a session are named and not quoted, or None when they
/// are as they were. A removed profile is said whether or not there is a
/// record of the session: `sv2 profile remove` removes its records.
fn why_changed(record: Option<&Record>, now: &Installed) -> Option<Changed> {
    if !changed(record, now) {
        return None;
    }
    Some(match record {
        _ if now.removed => Changed::ProfileRemoved,
        None => Changed::NoRecord,
        Some(_) if now.version.is_none() => Changed::ProfileUnreadable,
        Some(_) => Changed::Policy,
    })
}

/// Whether the rules may have changed since the session: what the record
/// says it ran under is not what is installed, or not what this sv2 has.
/// Without a record it cannot be told, so it may have.
fn changed(record: Option<&Record>, now: &Installed) -> bool {
    let Some(r) = record else {
        return true;
    };
    r.profile_version != Some(SANDBOX_PROFILE_VERSION)
        || now.version != r.profile_version
        || now.policy.as_ref().map(|p| p.1) != r.policy.as_ref().map(|p| p.1)
        || now.kept.as_ref().map(Kept::fingerprint) != r.policy.as_ref().map(|p| p.1)
}

/// Whether a session's denials have no tag: its sandbox file is older than
/// the tags.
fn untagged(r: &Record) -> bool {
    r.profile_version.is_none_or(|v| v < FIRST_TAGGED_VERSION)
}

/// The rule that starts at `line` of `text`, on one line: up to where its
/// parentheses close, comments left out. None when no deny starts there.
fn rule_at(text: &str, line: u32) -> Option<String> {
    let start = usize::try_from(line).ok()?.checked_sub(1)?;
    let mut out = String::new();
    let mut depth = 0i32;
    for l in text.lines().skip(start).take(12) {
        let mut in_string = false;
        let mut code = String::new();
        for c in l.chars() {
            if c == '"' {
                in_string = !in_string;
            }
            if c == ';' && !in_string {
                break;
            }
            if !in_string {
                depth += match c {
                    '(' => 1,
                    ')' => -1,
                    _ => 0,
                };
            }
            code.push(c);
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(code.trim());
        if depth <= 0 {
            break;
        }
    }
    (out.starts_with("(deny") && depth == 0).then_some(out)
}

/// Which of sv2's fixed denies is at `line` of the last part, to follow
/// what is said of it: the rule that closes this Mac's SSH ports, or the
/// rule's text; nothing when there is no deny there.
fn required_rule(line: u32) -> String {
    let text = last_part();
    if ssh_port_rule(line) {
        " (the rule that closes this Mac's SSH ports)".to_string()
    } else if let Some(r) = rule_at(text, line) {
        format!("; line {line} of its last part: {r}")
    } else {
        String::new()
    }
}

/// Whether `line` of the last part is where the rules that close this
/// Mac's SSH ports go.
fn ssh_port_rule(line: u32) -> bool {
    last_part()
        .lines()
        .nth(
            usize::try_from(line)
                .unwrap_or(usize::MAX)
                .saturating_sub(1),
        )
        .is_some_and(|l| l.contains("__SSH_PORT_RULES__"))
}

/// What to say of the rule that refused: which it is, and, when the rules
/// are as they were in the session, its line and text.
fn rule(source: &Source, policy: Option<&str>, changed: bool, now: &Installed) -> String {
    match source {
        Source::Unlisted => {
            "no rule allowed it (unlisted); a rule in the profile's policy can".to_string()
        }
        // The SSH ports are the one fixed deny a policy can lift, by
        // including a mark that also lets sshd take a login as the account.
        Source::Required(line) if !changed && ssh_port_rule(*line) => format!(
            "one of sv2's fixed denies{}; only a policy that includes {} or {} opens them, and with them a login outside the sandbox (sv2 policy show {} has its caveats)",
            required_rule(*line),
            policy::SSH_TO_SELF_COMPONENT,
            policy::SSH_REMOTE_COMPONENT,
            policy::SSH_TO_SELF_COMPONENT,
        ),
        Source::Required(line) => {
            let mut s = "one of sv2's fixed denies: no policy can undo this, by design".to_string();
            if !changed {
                s.push_str(&required_rule(*line));
            }
            s
        }
        Source::Builtin { name, line } => {
            let Some(b) = BUILTINS.iter().find(|b| b.name == *name) else {
                return format!("a deny of sv2's {name}");
            };
            let mut s = format!("a deny of {}, on purpose", b.reference);
            if !changed {
                if let Some(r) = rule_at(b.text, *line) {
                    s.push_str(&format!("; line {line}: {r}"));
                }
            }
            s
        }
        Source::Policy(line) => {
            let name = policy.unwrap_or("of the profile");
            let mut s = format!("a deny of the policy {name}");
            if changed {
                return s;
            }
            let Some(kept) = &now.kept else {
                return s;
            };
            let Some(item) = kept.items.iter().find(|i| match i {
                sv2_common::policy::Item::Include { line: l, .. } => l == line,
                sv2_common::policy::Item::Rule(r) => r.line == *line,
            }) else {
                return s;
            };
            let text = to_text(std::slice::from_ref(item));
            match crate::policies::written_at(kept, *line) {
                Some((policy, at)) => s.push_str(&format!(
                    "; written in {policy} at line {at}: {}",
                    text.trim()
                )),
                None => s.push_str(&format!(
                    "; rule {line} of it as it was set: {}",
                    text.trim()
                )),
            }
            s
        }
    }
}

/// The port of a target such as `remote:*:22`.
fn port_of(target: &str) -> Option<u16> {
    let (_, p) = target.rsplit_once(':')?;
    (!p.is_empty() && p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit()))
        .then(|| p.parse().ok())?
}

/// The rule that refused, as `sv2 audit --session` and `watch` show it
/// and `--json` writes it: its short name, and, when the rules are as they
/// were in the session, its line and text.
fn rule_info(
    source: &Source,
    policy: Option<&str>,
    changed: bool,
    now: &Installed,
    operation: &str,
    target: &str,
) -> render::Rule {
    let mut r = render::Rule::unlisted();
    r.kind = Kind::of(source);
    match source {
        // A rule could allow it, but its target is one sv2 says to leave
        // denied: not with those a rule could allow.
        Source::Unlisted => {
            if let Some(why) = suggest::danger(operation, target) {
                r.kind = Kind::Dangerous;
                r.note = Some(why.to_string());
            }
        }
        Source::Required(line) => {
            r.part = Some("last");
            r.line = Some(*line);
            r.short = if changed {
                "last".to_string()
            } else {
                format!("last:{line}")
            };
            if !changed && ssh_port_rule(*line) {
                r.ssh = true;
                r.note = Some("closes this Mac's SSH ports".to_string());
                r.text = port_of(target)
                    .map(|p| format!("(deny network-outbound (remote tcp \"localhost:{p}\"))"));
            } else if !changed {
                r.text = rule_at(last_part(), *line);
            }
        }
        Source::Builtin { name, line } => {
            r.line = Some(*line);
            r.short = if changed {
                (*name).to_string()
            } else {
                format!("{name}:{line}")
            };
            if let Some(b) = BUILTINS.iter().find(|b| b.name == *name) {
                r.component = Some(b.reference.to_string());
                if !changed {
                    r.text = rule_at(b.text, *line);
                }
            }
        }
        Source::Policy(line) => {
            r.line = Some(*line);
            r.short = if changed {
                "policy".to_string()
            } else {
                format!("policy:{line}")
            };
            let kept = now.kept.as_ref().filter(|_| !changed);
            let item = kept.and_then(|k| {
                k.items.iter().find(|i| match i {
                    sv2_common::policy::Item::Include { line: l, .. } => l == line,
                    sv2_common::policy::Item::Rule(rule) => rule.line == *line,
                })
            });
            if let (Some(kept), Some(item)) = (kept, item) {
                let text = to_text(std::slice::from_ref(item));
                r.text = Some(text.split_whitespace().collect::<Vec<_>>().join(" "));
                r.note = Some(match crate::policies::written_at(kept, *line) {
                    Some((p, at)) => format!("written in {p} at line {at}"),
                    None => format!(
                        "rule {line} of {} as it was set",
                        policy.map_or("the policy".to_string(), clean)
                    ),
                });
            }
        }
    }
    r
}

// ---------------------------------------------------------------------------
// Grouping
// ---------------------------------------------------------------------------

/// One distinct denial: the same operation on the same target, refused by
/// the same rule.
#[derive(Debug)]
struct Group {
    operation: String,
    target: String,
    source: Source,
    processes: Vec<String>,
    more_processes: bool,
    count: u64,
    first: String,
    last: String,
    noise: bool,
}

/// What a session was refused, from its messages.
#[derive(Debug, Default)]
struct View {
    groups: Vec<Group>,
    /// Messages that are not a denial of this session.
    not_understood: usize,
    /// Distinct denials past `MAX_DISTINCT`, not shown.
    over: usize,
}

impl View {
    fn of(events: &[Event], session: &str, host_user: &str, known: &Known) -> View {
        let mut v = View::default();
        let mut index: HashMap<(String, String, Source), usize> = HashMap::new();
        let mut sorted: Vec<&Event> = events.iter().collect();
        // By the time, not its text, whose offset changes with summer time.
        sorted.sort_by(|a, b| {
            time_key(&a.timestamp)
                .cmp(&time_key(&b.timestamp))
                .then_with(|| a.cmp(b))
        });
        for e in sorted {
            let Some(d) = denial(&e.message)
                .filter(|d| d.tag.session == session && d.tag.host_user == host_user)
            else {
                v.not_understood += 1;
                continue;
            };
            v.add(d, &e.timestamp, known, &mut index);
        }
        v
    }

    fn add(
        &mut self,
        d: Denial,
        timestamp: &str,
        known: &Known,
        index: &mut HashMap<(String, String, Source), usize>,
    ) {
        let key = (d.operation.clone(), d.target.clone(), d.tag.source.clone());
        let at = match index.get(&key) {
            Some(at) => *at,
            None if self.groups.len() >= MAX_DISTINCT => {
                self.over += 1;
                return;
            }
            None => {
                self.groups.push(Group {
                    noise: known.noise(&d.operation, &d.target),
                    operation: d.operation,
                    target: d.target,
                    source: d.tag.source,
                    processes: Vec::new(),
                    more_processes: false,
                    count: 0,
                    first: timestamp.to_string(),
                    last: timestamp.to_string(),
                });
                index.insert(key, self.groups.len() - 1);
                self.groups.len() - 1
            }
        };
        let g = &mut self.groups[at];
        g.count = g.count.saturating_add(d.count);
        if time_key(timestamp) > time_key(&g.last) {
            g.last = timestamp.to_string();
        }
        if !g.processes.contains(&d.process) {
            if g.processes.len() < MAX_PROCESSES {
                g.processes.push(d.process);
            } else {
                g.more_processes = true;
            }
        }
    }

    /// Distinct denials shown, those hidden as noise, and every report.
    fn counts(&self, all: bool) -> (usize, usize, u64) {
        let shown = self.groups.iter().filter(|g| all || !g.noise).count();
        let total = self.groups.iter().map(|g| g.count).sum();
        (shown, self.groups.len() - shown, total)
    }
}

// ---------------------------------------------------------------------------
// The command
// ---------------------------------------------------------------------------

/// Whether sv2 audit can read the system log here: on the host, not in a
/// sandbox (which has `SV_SESSION_ID`), as an administrator, the only
/// users macOS lets read it. One clear error when not.
fn can_audit() -> Result<(), Error> {
    if std::env::var_os("SV_SESSION_ID").is_some() {
        return Err(Error::new(
            "sv2 audit reads your Mac's system log, which a sandbox cannot: run it on your Mac, in a terminal outside the sandbox",
            Obelus("marooned stethoscope"),
        ));
    }
    if !super::can_read_log() {
        return Err(Error::new(
            "sv2 audit reads the system log, which macOS lets only administrators read: run it as a user in the admin group, or ask an administrator to",
            Obelus("velvet drawbridge"),
        ));
    }
    Ok(())
}

struct Ctx {
    user: String,
    home: PathBuf,
    logs: PathBuf,
    records: Vec<Record>,
    now: i64,
    known: Known,
    installed: HashMap<String, Installed>,
    warned: bool,
    /// The recorders running now, by pid and session: read once, when
    /// needed.
    recorders: Option<Vec<(i32, String)>>,
    /// Session records that could not be read.
    unreadable_records: usize,
    /// `sv2 audit suggest` has said how to use what it prints.
    told_how: bool,
}

impl Ctx {
    fn open() -> Result<Ctx, Error> {
        can_audit()?;
        let (_, user) = crate::repair::current_user()?;
        let home = crate::passwd_home().ok_or_else(|| {
            Error::new(
                "cannot find your home directory",
                Obelus("wandering almanac"),
            )
        })?;
        let now = unix_now();
        store::prune(&home, now);
        let logs = store::dir(&home)?;
        let (records, unreadable_records) = records(&home, &user);
        Ok(Ctx {
            user,
            home,
            logs,
            records,
            now,
            known: known(),
            installed: HashMap::new(),
            warned: false,
            recorders: None,
            unreadable_records,
            told_how: false,
        })
    }

    fn record(&self, session: &str) -> Option<&Record> {
        self.records.iter().find(|r| r.session == session)
    }

    /// The record of `session`, read again when it was not there before:
    /// a session that started since.
    fn record_now(&mut self, session: &str) -> Option<&Record> {
        if self.record(session).is_none() && valid_session_id(session) {
            let path = self
                .home
                .join(super::SESSIONS)
                .join(format!("{session}.session"));
            let r = super::read_record(&path)
                .filter(|r| r.session == session && r.host_user == self.user)?;
            self.records.push(r);
        }
        self.record(session)
    }

    fn tag_of(&self, profile: &str, session: &str) -> String {
        format!("{TAG_PREFIX}{}-{profile}-{session}/", self.user)
    }

    /// What is installed now for `profile`, read once.
    fn installed(&mut self, profile: &str) -> Installed {
        let user = self.user.clone();
        self.installed
            .remove(profile)
            .unwrap_or_else(|| installed(&user, profile))
    }

    fn keep_installed(&mut self, profile: &str, now: Installed) {
        self.installed.insert(profile.to_string(), now);
    }

    /// A saved log, or none, said once when it cannot be read.
    fn load(&mut self, session: &str) -> Saved {
        match store::load(&self.logs, session) {
            Ok(s) => s,
            Err(e) => {
                self.warn(&e);
                Saved::default()
            }
        }
    }

    fn save(
        &mut self,
        session: &str,
        saved: &mut Saved,
        new: &[Event],
        read_until: Option<i64>,
        ended: Option<i64>,
    ) {
        if let Err(e) = store::append(&self.logs, session, saved, new, read_until, ended) {
            self.warn(&e);
        }
    }

    /// Mark the saved log of `r`, a session that should have had a
    /// recorder, as stopped when its recorder is gone without having said
    /// it finished: no end in the file, no stop, and no recorder running.
    /// At the time the file was last written, or the session started.
    fn check_finished(&mut self, r: &Record, saved: &mut Saved, running: bool) {
        let expected =
            r.no_recorder.is_none() && r.own().is_none() && !untagged(r) && r.writes.is_some();
        // A recorder that is still starting is given a moment.
        let settled = !running || r.started + 10 < self.now;
        if !expected || !settled || saved.ended.is_some() || saved.stopped.is_some() {
            return;
        }
        let recorders = self.recorders.get_or_insert_with(recorder::running);
        if recorders.iter().any(|(_, s)| *s == r.session) {
            return;
        }
        // It may have finished since the file was read.
        let again = self.load(&r.session);
        if again.ended.is_some() || again.stopped.is_some() {
            *saved = again;
            return;
        }
        let at = store::written(&self.logs, &r.session).unwrap_or(r.started);
        if let Err(e) = store::mark_stopped(&self.logs, &r.session, saved, at, Stop::Unfinished) {
            self.warn(&e);
            saved.stopped = Some((at, Stop::Unfinished));
        }
    }

    fn warn(&mut self, e: &Error) {
        if !self.warned {
            self.warned = true;
            crate::warn(
                &e.clone()
                    .context(|m| format!("{m}; what sv2 audit read is not all saved")),
            );
        }
    }
}

/// What was gathered for some sessions: each one's messages, saved and new.
#[derive(Default)]
struct Gathered {
    saved: HashMap<String, Saved>,
    running: HashMap<String, bool>,
    /// Sessions with tagged denials and no record: by ID, the profile.
    unrecorded: BTreeMap<String, String>,
    not_understood: usize,
    cut: bool,
}

/// Read the log for `sessions` from where it was last read for them, save
/// what is new, and give all that is saved.
fn gather(ctx: &mut Ctx, sessions: &[Record]) -> Result<Gathered, Error> {
    let mut g = Gathered::default();
    let started_reading = ctx.now;
    let mut unfinished = Vec::new();
    let mut ended = HashMap::new();
    for r in sessions {
        let mut saved = ctx.load(&r.session);
        let running = r.running();
        ctx.check_finished(r, &mut saved, running);
        g.running.insert(r.session.clone(), running);
        if !running && saved.ended.is_none() {
            ended.insert(r.session.clone(), started_reading);
        }
        if !untagged(r) && !saved.complete() {
            unfinished.push(r);
        }
        g.saved.insert(r.session.clone(), saved);
    }
    let mut new: HashMap<String, Vec<Event>> = HashMap::new();
    let mut others: HashMap<String, Vec<Event>> = HashMap::new();
    if !unfinished.is_empty() {
        let from = unfinished
            .iter()
            .map(|r| {
                let read = g.saved.get(&r.session).and_then(|s| s.read_until);
                read.map_or(r.started, |t| t.max(r.started))
            })
            .min()
            .unwrap_or(ctx.now)
            - SLACK;
        let from = from.max(ctx.now - KEEP_SECONDS);
        let needle = match unfinished.as_slice() {
            [one] => ctx.tag_of(&one.profile, &one.session),
            [first, rest @ ..] if rest.iter().all(|r| r.profile == first.profile) => {
                format!("{TAG_PREFIX}{}-{}-", ctx.user, first.profile)
            }
            _ => format!("{TAG_PREFIX}{}-", ctx.user),
        };
        let read = log_show(from, &[needle])?;
        g.not_understood += read.not_understood;
        g.cut = read.cut;
        for e in read.events {
            // A session's by its tag, the message's last line, exactly.
            let mine = tagged(&e.message).filter(|t| {
                t.host_user == ctx.user
                    && sessions
                        .iter()
                        .any(|r| r.session == t.session && r.profile == t.profile)
            });
            if let Some(t) = mine {
                new.entry(t.session).or_default().push(e);
                continue;
            }
            match denial(&e.message).filter(|d| d.tag.host_user == ctx.user) {
                // A profile loaded only to test it (`sv2 policy check`, the
                // helper's check of a new one): no session's.
                Some(d) if d.tag.session == LOAD_TEST_SESSION_ID => {}
                // A session not asked about: saved, not shown.
                Some(d) if ctx.record(&d.tag.session).is_some() => {
                    others.entry(d.tag.session).or_default().push(e);
                }
                Some(d) => {
                    g.unrecorded
                        .insert(d.tag.session.clone(), d.tag.profile.clone());
                    new.entry(d.tag.session).or_default().push(e);
                }
                None => g.not_understood += 1,
            }
        }
    }
    for (id, events) in others {
        let mut saved = ctx.load(&id);
        ctx.save(&id, &mut saved, &events, None, None);
    }
    let read: HashSet<&str> = unfinished.iter().map(|r| r.session.as_str()).collect();
    let mut ids: Vec<String> = g.saved.keys().cloned().collect();
    ids.extend(g.unrecorded.keys().cloned());
    for id in ids {
        let mut saved = g.saved.remove(&id).unwrap_or_else(|| ctx.load(&id));
        let events = new.remove(&id).unwrap_or_default();
        let until = (read.contains(id.as_str()) && !g.cut).then_some(started_reading);
        ctx.save(&id, &mut saved, &events, until, ended.get(&id).copied());
        g.saved.insert(id, saved);
    }
    Ok(g)
}

pub fn run(req: &Request) -> ExitCode {
    let mut ctx = match Ctx::open() {
        Ok(c) => c,
        Err(e) => return crate::fail(&e),
    };
    let shown = |json: bool| if json { Mode::Json } else { Mode::Show };
    let done = match req {
        Request::List { all, json } => list(&mut ctx, *all, *json),
        Request::Session { id, all, json } => session(&mut ctx, id, *all, shown(*json)),
        Request::Recent {
            profile,
            last,
            all,
            json,
        } => recent(&mut ctx, profile.as_deref(), *last, *all, shown(*json)),
        Request::Suggest {
            session: Some(id), ..
        } => session(&mut ctx, id, false, Mode::Suggest),
        Request::Suggest {
            profile,
            session: None,
            last,
        } => recent(&mut ctx, profile.as_deref(), *last, false, Mode::Suggest),
        Request::Watch {
            profile,
            session,
            every,
            all,
            json,
        } => watch(
            &mut ctx,
            profile.as_deref(),
            session.as_deref(),
            *every,
            *all,
            *json,
        ),
        Request::Save {
            id,
            file,
            all,
            force,
        } => save(&mut ctx, id, file, *all, *force),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => crate::fail(&e),
    }
}

/// `YYYY-MM-DD HH:MM:SS` in local time.
pub(super) fn local(seconds: i64) -> String {
    let t: libc::time_t = seconds;
    // SAFETY: tm is plain integers (and a pointer that may be null), for
    // which all zeroes is a valid value.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are to live locals of the right types.
    if unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
        return "-".to_string();
    }
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

/// Seconds since the epoch of a time as the log writes it
/// (`parse::valid_timestamp`).
pub(super) fn timestamp_seconds(t: &str) -> Option<i64> {
    if !super::parse::valid_timestamp(t) {
        return None;
    }
    let n = |a: usize, b: usize| t[a..b].parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let (hh, mm, ss) = (n(11, 13)?, n(14, 16)?, n(17, 19)?);
    let (zh, zm) = (n(27, 29)?, n(29, 31)?);
    let sign = if &t[26..27] == "-" { -1 } else { 1 };
    // Days from 1970-01-01 to y-m-d, in the proleptic Gregorian calendar.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86400 + hh * 3600 + mm * 60 + ss - sign * (zh * 3600 + zm * 60))
}

/// What orders times as the log writes them: seconds since the epoch, and
/// the microseconds. Their text does not: it is local time, and its offset
/// changes with summer time, so an hour can come twice. A time that is not
/// one comes first.
pub(super) fn time_key(t: &str) -> (i64, u32) {
    let micros = t.get(20..26).and_then(|m| m.parse().ok()).unwrap_or(0);
    timestamp_seconds(t).map_or((i64::MIN, 0), |s| (s, micros))
}

/// `/dev/ttys003` as `ttys003`; None when the session ran on none.
fn tty_name(r: &Record) -> Option<String> {
    r.tty
        .as_deref()
        .map(|t| clean(t.strip_prefix("/dev/").unwrap_or(t)))
}

/// Whether a record is of a session of the terminal this runs in: the same
/// device and the same session leader.
fn of_this_terminal(r: &Record, tty: Option<&str>, leader: Option<i32>) -> bool {
    tty.is_some() && r.tty.as_deref() == tty && r.tty_session_leader == leader
}

/// The sessions in the order they are listed: those of this terminal
/// first, then the rest, each newest first.
fn ordered(records: &[Record], tty: Option<&str>, leader: Option<i32>) -> Vec<Record> {
    let (mut mine, rest): (Vec<Record>, Vec<Record>) = records
        .iter()
        .cloned()
        .partition(|r| of_this_terminal(r, tty, leader));
    mine.extend(rest);
    mine
}

/// How wide the terminal is that standard output is, or
/// `render::DEFAULT_WIDTH` when it is not one.
fn width() -> usize {
    // SAFETY: winsize is plain integers, for which all zeroes is valid.
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    // SAFETY: TIOCGWINSZ writes a winsize into ws, which is valid for one.
    let ok = unsafe { libc::ioctl(1, libc::TIOCGWINSZ, &mut ws) } == 0;
    if ok && ws.ws_col >= 20 {
        usize::from(ws.ws_col)
    } else {
        render::DEFAULT_WIDTH
    }
}

/// Lines on standard output, in color when it is to have color.
fn print_lines(lines: &[Text]) {
    let color = crate::color::enabled(Stream::Out);
    let mut out = std::io::stdout().lock();
    for l in lines {
        let _ = writeln!(out, "{}", l.render(color));
    }
}

fn print_json(v: &super::json::Value) {
    let _ = write!(std::io::stdout().lock(), "{}", v.pretty());
}

/// Which sessions `sv2 audit` looks at, in the order they are listed: the
/// first `LISTED` of the user's (all with `all`), and among them sv2's own
/// sessions (Record::own) of the same time, which are listed only when
/// they were refused something. How many of the user's are left out.
fn looked_at(ordered: Vec<Record>, all: bool) -> (Vec<Record>, usize) {
    if all {
        return (ordered, 0);
    }
    let users: Vec<&Record> = ordered.iter().filter(|r| r.own().is_none()).collect();
    let rest = users.len().saturating_sub(LISTED);
    // The oldest of the user's sessions looked at; when none is left out,
    // sv2's own sessions of any time.
    let since = if rest == 0 {
        i64::MIN
    } else {
        users[..LISTED]
            .iter()
            .map(|r| r.started)
            .min()
            .unwrap_or(i64::MIN)
    };
    let mut taken = 0;
    let head = ordered
        .into_iter()
        .filter(|r| {
            if r.own().is_some() {
                return r.started >= since && !untagged(r);
            }
            taken += 1;
            taken <= LISTED
        })
        .collect();
    (head, rest)
}

fn list(ctx: &mut Ctx, all: bool, json: bool) -> Result<(), Error> {
    let (tty, leader) = this_terminal();
    let ordered = ordered(&ctx.records, tty.as_deref(), leader);
    let (head, rest) = looked_at(ordered, all);
    let head = &head[..];
    let g = gather(ctx, head)?;
    let mut l = render::List {
        host_user: ctx.user.clone(),
        sessions: Vec::new(),
        more: rest,
        without: 0,
        not_understood: g.not_understood,
        cut: g.cut,
        unreadable_records: ctx.unreadable_records,
        unreadable_lines: 0,
    };
    for r in head {
        let saved = g.saved.get(&r.session);
        let stopped = saved.and_then(|s| s.stopped);
        l.unreadable_lines += saved.map_or(0, |s| s.not_understood);
        let (denials, reports) = if untagged(r) {
            (None, 0)
        } else {
            let events = g.saved.get(&r.session).map_or(&[][..], |s| &s.events[..]);
            let (n, _, total) = View::of(events, &r.session, &ctx.user, &ctx.known).counts(false);
            (Some(n), total)
        };
        let this = of_this_terminal(r, tty.as_deref(), leader);
        // One of sv2's own sessions is listed only when it was refused
        // something, and is not counted: it is not one the user ran.
        if !all && r.own().is_some() && denials.unwrap_or(0) == 0 {
            continue;
        }
        // A session without a denial is counted, not listed; but one of
        // this terminal is what the user just ran, and one whose recording
        // stopped early may have had denials that were not recorded.
        if !all && denials == Some(0) && !this && stopped.is_none() {
            l.more += 1;
            l.without += 1;
            continue;
        }
        l.sessions.push(render::Listed {
            session: r.session.clone(),
            profile: r.profile.clone(),
            started: Some(r.started),
            running: g.running.get(&r.session).copied(),
            terminal: tty_name(r),
            this_terminal: this,
            command: Some(render::command_words(&r.command)),
            own: r.own().map(str::to_string),
            denials,
            reports,
            stopped,
        });
    }
    let max = if all { usize::MAX } else { LISTED };
    for (id, profile) in g.unrecorded.iter().take(max) {
        let events = g.saved.get(id).map_or(&[][..], |s| &s.events[..]);
        let (n, _, total) = View::of(events, id, &ctx.user, &ctx.known).counts(false);
        l.sessions.push(render::Listed {
            session: id.clone(),
            profile: profile.clone(),
            started: None,
            running: None,
            terminal: None,
            this_terminal: false,
            command: None,
            own: None,
            denials: Some(n),
            reports: total,
            stopped: g.saved.get(id).and_then(|s| s.stopped),
        });
    }
    l.more += g.unrecorded.len().saturating_sub(max);
    if json {
        print_json(&render::list_json(&l));
    } else if l.sessions.is_empty() && l.more == 0 {
        say!("sv2: no session records; sv2 writes one as each session starts");
    } else {
        print_lines(&render::list_text(&l, unix_now(), width()));
    }
    Ok(())
}

/// `sv2: 1 line of the log was not understood, and not shown`.
fn not_understood_text(n: usize) -> String {
    format!(
        "sv2: {n} line{} of the log {} not understood, and not shown",
        if n == 1 { "" } else { "s" },
        if n == 1 { "was" } else { "were" }
    )
}

fn say_not_understood(n: usize) {
    if n > 0 {
        say!("{}", not_understood_text(n));
    }
}

/// What is said of session records that could not be read.
fn say_unreadable_records(n: usize) {
    if n > 0 {
        say!(
            "sv2: {n} session record{} not understood (written by a newer sv2?)",
            if n == 1 { " was" } else { "s were" }
        );
    }
}

/// The session `id` stands for: a whole ID, or the start of exactly one
/// of the sessions there are records or saved logs of.
fn resolve_session(ctx: &Ctx, id: &str) -> Result<String, Error> {
    let id = id.to_ascii_uppercase();
    if valid_session_id(&id) {
        return Ok(id);
    }
    let ok =
        id.len() >= 4 && id.len() < 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
    if !ok {
        return Err(Error::new(
            format!("'{}' is not a session ID: give the ID, or at least its first 4 characters, as sv2 audit lists them", clean(&id)),
            Obelus("puzzled tollbooth"),
        ));
    }
    let mut known: Vec<String> = ctx.records.iter().map(|r| r.session.clone()).collect();
    known.extend(store::sessions(&ctx.logs));
    known.sort();
    known.dedup();
    let fits: Vec<&String> = known.iter().filter(|s| s.starts_with(&id)).collect();
    match fits.as_slice() {
        [one] => Ok((*one).clone()),
        [] => Err(Error::new(
            format!("no session starts with {id}; sv2 audit lists the recent ones"),
            Obelus("vanished doorbell"),
        )),
        many => Err(Error::new(
            format!(
                "{id} is the start of {} sessions; give more of the ID",
                many.len()
            ),
            Obelus("crowded turnstile"),
        )),
    }
}

/// What is said of a session: its denials as text (`sv2 audit`) or JSON
/// (`--json`), or rules for them (`sv2 audit suggest`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Show,
    Json,
    Suggest,
}

/// The error of a session whose denials cannot be found: it started
/// before the tags.
fn untagged_error(id: &str) -> Error {
    Error::new(
        format!("session {id} started before sv2 tagged denials, so sv2 audit cannot find them; start the session again"),
        Obelus("untagged parcel"),
    )
}

/// What a session's saved log says of it besides its events.
#[derive(Clone, Copy, Debug, Default)]
struct Marks {
    ended: Option<i64>,
    stopped: Option<(i64, Stop)>,
    /// Lines of the file not understood.
    unreadable: usize,
}

impl Marks {
    fn of(s: &Saved) -> Marks {
        Marks {
            ended: s.ended,
            stopped: s.stopped,
            unreadable: s.not_understood,
        }
    }
}

/// What is known of session `id` and its distinct denials, as `sv2 audit
/// --session` shows them and `--json` and `--save` write them: known
/// noise left out unless `all`.
#[allow(clippy::too_many_arguments)]
fn session_view(
    ctx: &mut Ctx,
    id: &str,
    profile: &str,
    record: Option<&Record>,
    running: Option<bool>,
    marks: Marks,
    events: &[Event],
    all: bool,
) -> render::Session {
    let now = ctx.installed(profile);
    let why = why_changed(record, &now);
    let changed = why.is_some();
    let policy = record.and_then(|r| r.policy.as_ref().map(|p| p.0.clone()));
    let v = View::of(events, id, &ctx.user, &ctx.known);
    let (_, hidden, total) = v.counts(all);
    let mut groups: Vec<&Group> = v.groups.iter().filter(|g| all || !g.noise).collect();
    groups.sort_by_key(|g| time_key(&g.first));
    let denials = groups
        .iter()
        .map(|g| render::Denial {
            operation: g.operation.clone(),
            target: g.target.clone(),
            source: g.source.clone(),
            count: g.count,
            processes: g.processes.clone(),
            more_processes: g.more_processes,
            first_seen: g.first.clone(),
            last_seen: g.last.clone(),
            rule: rule_info(
                &g.source,
                policy.as_deref(),
                changed,
                &now,
                &g.operation,
                &g.target,
            ),
            remedy: ctx.known.remedy(&g.operation, &g.target, profile),
            noise: g.noise.then(|| {
                ctx.known
                    .why_noise(&g.operation, &g.target)
                    .unwrap_or("known noise")
                    .to_string()
            }),
        })
        .collect();
    ctx.keep_installed(profile, now);
    render::Session {
        session: id.to_string(),
        host_user: ctx.user.clone(),
        profile: profile.to_string(),
        policy,
        changed: why,
        started: record.map(|r| r.started),
        running,
        ended: marks.ended.filter(|_| running != Some(true)),
        terminal: record.and_then(tty_name),
        command: record.map(|r| render::command_words(&r.command)),
        own: record.and_then(Record::own).map(str::to_string),
        untagged: record.is_some_and(untagged),
        no_recorder: record.and_then(|r| r.no_recorder),
        stopped: marks.stopped,
        unreadable: marks.unreadable,
        writes: record.and_then(|r| r.writes.clone()),
        reports: total,
        hidden_noise: hidden,
        not_understood: v.not_understood,
        over: v.over,
        denials,
    }
}

/// One session, as text or JSON.
fn show(s: &render::Session, mode: Mode) {
    if mode == Mode::Json {
        print_json(&s.json());
    } else {
        print_lines(&render::session_text(s, unix_now(), width()));
    }
}

/// The lines of `sv2 audit suggest` about one session: rules for its
/// denials. Every line is a comment of a policy or a rule, so that what is
/// printed can be read as one.
fn suggest_session(
    ctx: &mut Ctx,
    id: &str,
    profile: &str,
    record: Option<&Record>,
    running: Option<bool>,
    stopped: Option<(i64, Stop)>,
    events: &[Event],
) {
    let c = ";; ";
    let (tty, leader) = this_terminal();
    let mut head = format!("{c}Session {id}, profile {profile}");
    if let Some(r) = record {
        head.push_str(&format!(", started {}", local(r.started)));
        head.push_str(match running {
            Some(true) => ", running",
            Some(false) => ", ended",
            None => "",
        });
        if let Some(t) = tty_name(r) {
            head.push_str(&format!(", on {t}"));
        }
        if of_this_terminal(r, tty.as_deref(), leader) {
            head.push_str(" (this terminal)");
        }
    }
    say!("{head}");
    let policy = record.and_then(|r| r.policy.as_ref().map(|p| p.0.clone()));
    match record {
        Some(r) => {
            let words = render::command_words(&r.command);
            say!(
                "{c}  command: {}",
                render::cut(&clean(&render::shell_words(&words)), 200)
            );
            if let Some(p) = &policy {
                say!("{c}  policy:  {}", clean(p));
            }
        }
        None => say!(
            "{c}  sv2 has no record of this session, so it cannot say whether its rules have changed since; no rule is quoted by line"
        ),
    }
    if record.is_some_and(untagged) {
        say!("{c}  This session started before sv2 tagged denials, so sv2 audit cannot find them; start the session again, and sv2 audit will show what it is refused.");
        return;
    }
    if let Some(n) = record.and_then(|r| r.no_recorder) {
        say!("{c}  {}.", render::not_recorded(n));
    }
    if let Some((at, why)) = stopped {
        say!("{c}  {}.", render::stopped_text(at, why, unix_now()));
    }
    let user = ctx.user.clone();
    let now = ctx.installed(profile);
    let why = why_changed(record, &now);
    let changed = why.is_some();
    match why {
        Some(Changed::ProfileRemoved) => say!(
            "{c}  Profile {profile} was removed since the session, so no rule is quoted by line."
        ),
        Some(Changed::ProfileUnreadable) => say!(
            "{c}  The profile's sandbox file cannot be read, so no rule is quoted by line."
        ),
        Some(Changed::Policy) => say!(
            "{c}  The policy or the profile has changed since the session, so no rule is quoted by line."
        ),
        Some(Changed::NoRecord) | None => {}
    }
    let v = View::of(events, id, &user, &ctx.known);
    let (shown, hidden, total) = v.counts(false);
    let mut summary = format!(
        "{c}  {shown} distinct denial{} ({total} report{} in all)",
        if shown == 1 { "" } else { "s" },
        if total == 1 { "" } else { "s" }
    );
    if hidden > 0 {
        summary.push_str(&format!(
            "; {hidden} more {} known noise, hidden",
            if hidden == 1 { "is" } else { "are" },
        ));
    }
    say!("{summary}");
    if v.not_understood > 0 {
        say!(
            "{c}  {} line{} of its log not understood, and not shown",
            v.not_understood,
            if v.not_understood == 1 {
                " was"
            } else {
                "s were"
            }
        );
    }
    if v.over > 0 {
        say!(
            "{c}  {} more distinct denials are not shown (at most {MAX_DISTINCT})",
            v.over
        );
    }
    let mut groups: Vec<&Group> = v.groups.iter().filter(|g| !g.noise).collect();
    groups.sort_by_key(|g| time_key(&g.first));
    if !groups.is_empty() && !ctx.told_how {
        ctx.told_how = true;
        say_how_to_use(profile, policy.as_deref());
    }
    let paths = suggest::Paths {
        home: home_path(&account_name(&user, profile)),
        workspace: workspace_path(&user, profile),
    };
    for g in groups {
        say!();
        let advice = suggest::advise(&g.operation, &g.target, &g.source, &paths);
        let refused_by = rule(&g.source, policy.as_deref(), changed, &now);
        let mut lines = suggest::lines(&g.operation, &advice, &seen(g), &refused_by);
        if let Some(r) = ctx.known.remedy(&g.operation, &g.target, profile) {
            lines.insert(1, format!(";; remedy: {}", suggest::shown(&r)));
        }
        for l in lines {
            say!("{l}");
        }
    }
    ctx.keep_installed(profile, now);
}

/// What was seen of a distinct denial, for `sv2 audit suggest`: on one
/// line, what the session chose written as escapes.
fn seen(g: &Group) -> String {
    let target = if g.target.is_empty() {
        String::new()
    } else {
        format!(" {}", suggest::shown(&g.target))
    };
    let times = match g.count {
        1 => "once".to_string(),
        n => format!("{n} times"),
    };
    let mut by: Vec<String> = g.processes.iter().map(|p| suggest::shown(p)).collect();
    if g.more_processes {
        by.push("...".to_string());
    }
    format!(
        "{}{target}, {times}, by {}",
        suggest::shown(&g.operation),
        by.join(", ")
    )
}

/// How to use what `sv2 audit suggest` prints, said once a session.
fn say_how_to_use(profile: &str, policy: Option<&str>) {
    let own = policy.filter(|p| sv2_common::policy::valid_policy_name(p));
    let name = own.unwrap_or("NAME");
    say!(";;");
    say!(";; Rules a policy could have, for what the session was refused. sv2 writes");
    say!(";; none of them: copy those you agree with into a policy of your own");
    match (own, policy) {
        (Some(p), _) => say!(";; (sv2 policy edit {p}), check it (sv2 policy check {p})"),
        (None, Some(p)) => say!(
            ";; (sv2 policy new NAME --from {}), check it (sv2 policy check NAME)",
            clean(p)
        ),
        (None, None) => say!(";; (sv2 policy new NAME), check it (sv2 policy check NAME)"),
    }
    say!(";; and set it (sv2 profile set {profile} --policy {name}). A count shows that a");
    say!(";; denial happens, never that allowing it is safe.");
}

/// The profile of the session `id` sv2 has no record of, from its saved
/// denials and the last day of the log; and the messages of it there are,
/// with how many lines of the log were not understood.
fn unrecorded(ctx: &mut Ctx, id: &str) -> Result<(Option<String>, Saved, usize), Error> {
    let mut saved = ctx.load(id);
    let needles = [format!("{TAG_PREFIX}{}-", ctx.user), format!("-{id}/")];
    let read = log_show(ctx.now - 86400, &needles)?;
    let user = ctx.user.clone();
    let new: Vec<Event> = read
        .events
        .into_iter()
        .filter(|e| tagged(&e.message).is_some_and(|t| t.session == id && t.host_user == user))
        .collect();
    ctx.save(id, &mut saved, &new, None, None);
    let profile = saved
        .events
        .iter()
        .find_map(|e| denial(&e.message).filter(|d| d.tag.session == id))
        .map(|d| d.tag.profile);
    Ok((profile, saved, read.not_understood))
}

fn session(ctx: &mut Ctx, id: &str, all: bool, mode: Mode) -> Result<(), Error> {
    let id = resolve_session(ctx, id)?;
    if let Some(r) = ctx.record(&id).cloned() {
        if mode == Mode::Json && untagged(&r) {
            return Err(untagged_error(&id));
        }
        let g = gather(ctx, std::slice::from_ref(&r))?;
        let saved = g.saved.get(&id);
        let events = saved.map_or(&[][..], |s| &s.events[..]);
        let running = g.running.get(&id).copied();
        if mode == Mode::Suggest {
            let stopped = saved.and_then(|s| s.stopped);
            suggest_session(ctx, &id, &r.profile, Some(&r), running, stopped, events);
            say_not_understood(g.not_understood);
            return Ok(());
        }
        let marks = saved.map(Marks::of).unwrap_or_default();
        let mut s = session_view(ctx, &id, &r.profile, Some(&r), running, marks, events, all);
        s.not_understood += g.not_understood;
        show(&s, mode);
        return Ok(());
    }
    // No record: what was saved, and the last day of the log.
    let (profile, saved, not_understood) = unrecorded(ctx, &id)?;
    match profile {
        Some(p) if mode == Mode::Suggest => {
            suggest_session(ctx, &id, &p, None, None, saved.stopped, &saved.events);
            say_not_understood(not_understood);
        }
        Some(p) => {
            let marks = Marks::of(&saved);
            let mut s = session_view(ctx, &id, &p, None, None, marks, &saved.events, all);
            s.not_understood += not_understood;
            show(&s, mode);
        }
        None if mode == Mode::Json => {
            return Err(Error::new(
                format!("no record of session {id} and no tagged denial of it in the last day, so there is nothing to write"),
                Obelus("blank telegram"),
            ))
        }
        None => {
            say!("sv2: no record of session {id} and no tagged denial of it in the last day; a session started before sv2 tagged denials has neither: start it again, and sv2 audit will show what it is refused");
            say_not_understood(not_understood);
        }
    }
    Ok(())
}

fn recent(
    ctx: &mut Ctx,
    profile: Option<&str>,
    last: i64,
    all: bool,
    mode: Mode,
) -> Result<(), Error> {
    let from = ctx.now - last;
    let needle = match profile {
        Some(p) => format!("{TAG_PREFIX}{}-{p}-", ctx.user),
        None => format!("{TAG_PREFIX}{}-", ctx.user),
    };
    let read = log_show(from, std::slice::from_ref(&needle))?;
    let mut not_understood = read.not_understood;
    let mut by_session: BTreeMap<String, (String, Vec<Event>)> = BTreeMap::new();
    for e in read.events {
        match denial(&e.message).filter(|d| d.tag.host_user == ctx.user) {
            // A profile loaded only to test it: no session's.
            Some(d) if d.tag.session == LOAD_TEST_SESSION_ID => {}
            Some(d) if profile.is_none_or(|p| p == d.tag.profile) => {
                by_session
                    .entry(d.tag.session)
                    .or_insert_with(|| (d.tag.profile, Vec::new()))
                    .1
                    .push(e);
            }
            _ => not_understood += 1,
        }
    }
    // What was saved of the sessions of the time, which the log may no
    // longer have.
    let in_time: Vec<Record> = ctx
        .records
        .iter()
        .filter(|r| profile.is_none_or(|p| p == r.profile))
        .filter(|r| r.started >= from - KEEP_SECONDS)
        .cloned()
        .collect();
    let mut sessions: Vec<(String, String, Vec<Event>, Marks)> = Vec::new();
    let mut ids: Vec<String> = by_session.keys().cloned().collect();
    ids.extend(in_time.iter().map(|r| r.session.clone()));
    ids.sort();
    ids.dedup();
    for id in ids {
        let (p, new) = by_session.remove(&id).unwrap_or_else(|| {
            let p = ctx
                .record(&id)
                .map(|r| r.profile.clone())
                .unwrap_or_default();
            (p, Vec::new())
        });
        let mut saved = ctx.load(&id);
        ctx.save(&id, &mut saved, &new, None, None);
        let marks = Marks::of(&saved);
        let events: Vec<Event> = saved
            .events
            .into_iter()
            .filter(|e| timestamp_seconds(&e.timestamp).is_some_and(|t| t >= from))
            .collect();
        if !events.is_empty() {
            sessions.push((id, p, events, marks));
        }
    }
    let started = |id: &str| ctx.record(id).map_or(i64::MAX, |r| r.started);
    sessions.sort_by_key(|(id, _, _, _)| std::cmp::Reverse(started(id)));
    if sessions.is_empty() {
        if let Some(p) = profile {
            if !profile_exists(&ctx.user, p) && !ctx.records.iter().any(|r| r.profile == p) {
                return Err(Error::new(
                    format!("no profile named '{p}', and no record of one; sv2 profile list lists yours"),
                    Obelus("phantom turnstile"),
                ));
            }
        }
    }
    if sessions.is_empty() && mode != Mode::Json {
        say!("{}", nothing_in_time(profile, last, mode));
    }
    let mut docs = Vec::new();
    for (i, (id, p, events, marks)) in sessions.iter().enumerate() {
        if i > 0 && mode != Mode::Json {
            say!();
        }
        let record = ctx.record(id).cloned();
        let running = record.as_ref().map(Record::running);
        if mode == Mode::Suggest {
            suggest_session(ctx, id, p, record.as_ref(), running, marks.stopped, events);
            continue;
        }
        let s = session_view(ctx, id, p, record.as_ref(), running, *marks, events, all);
        if mode == Mode::Json {
            docs.push(s.json());
        } else {
            show(&s, mode);
        }
    }
    let old = ctx
        .records
        .iter()
        .filter(|r| {
            profile.is_none_or(|p| p == r.profile)
                && r.started >= from
                && untagged(r)
                && r.own().is_none()
        })
        .count();
    if mode == Mode::Json {
        use super::json::Value;
        print_json(&Value::Object(vec![
            ("sv2-recent", Value::Number(1)),
            ("host-user", Value::text(ctx.user.as_str())),
            ("profile", Value::maybe(profile)),
            (
                "since",
                super::json::local_time(from, None).map_or(Value::Null, Value::Text),
            ),
            ("untagged", Value::Number(old as u64)),
            ("not-understood", Value::Number(not_understood as u64)),
            ("sessions", Value::List(docs)),
        ]));
        return Ok(());
    }
    if old > 0 {
        say!("sv2: {old} session{} of the time started before sv2 tagged denials, whose denials it cannot find; start them again", if old == 1 { "" } else { "s" });
    }
    say_not_understood(not_understood);
    say_unreadable_records(ctx.unreadable_records);
    if read.cut {
        say!("sv2: the log had more lines than sv2 reads at once; this is the first of them");
    }
    Ok(())
}

/// What `sv2 audit [-p PROFILE] --last DURATION` says when it found no
/// denial: and, but at the longest time, how to look further back.
fn nothing_in_time(profile: Option<&str>, last: i64, mode: Mode) -> String {
    let whose = match profile {
        Some(p) => format!("profile {p}"),
        None => "your sessions".to_string(),
    };
    let mut line = format!(
        "sv2: no tagged denials of {whose} in the last {}",
        span(last)
    );
    let longer = [7 * 86400, KEEP_SECONDS].into_iter().find(|t| *t > last);
    if let Some(longer) = longer {
        line.push_str(&format!(
            "; sv2 audit{}{} --last {} looks further back",
            if mode == Mode::Suggest {
                " suggest"
            } else {
                ""
            },
            profile.map_or(String::new(), |p| format!(" -p {p}")),
            span(longer)
        ));
    }
    line
}

/// `3600` as `1h`.
fn span(seconds: i64) -> String {
    for (unit, n) in [("d", 86400), ("h", 3600), ("m", 60)] {
        if seconds % n == 0 {
            return format!("{}{unit}", seconds / n);
        }
    }
    format!("{seconds}s")
}

/// Which sessions `sv2 audit watch` shows.
#[derive(Debug, PartialEq, Eq)]
enum Watched {
    /// Those of the terminal it runs in (none when it runs in none), and
    /// those that started after it: whose record was not there when it
    /// began. A session's record is written before the session starts, so
    /// this tells the two apart where the start times, in whole seconds,
    /// cannot: a session that started in the second watch began.
    Default {
        tty: Option<String>,
        leader: Option<i32>,
        before: HashSet<String>,
    },
    Profile(String),
    Session(String),
    Every,
}

impl Watched {
    /// Whether the session of `record`, of `profile`, is shown. A session
    /// without a record is shown only when every session, or its profile,
    /// is.
    fn shows(&self, session: &str, profile: &str, record: Option<&Record>) -> bool {
        match self {
            Watched::Every => true,
            Watched::Profile(p) => p == profile,
            Watched::Session(s) => s == session,
            Watched::Default {
                tty,
                leader,
                before,
            } => record.is_some_and(|r| {
                !before.contains(session) || of_this_terminal(r, tty.as_deref(), *leader)
            }),
        }
    }

    /// What it says as it starts.
    fn said(&self) -> Vec<String> {
        let whose = match self {
            Watched::Every => "every session of yours".to_string(),
            Watched::Profile(p) => format!("the sessions of profile {p}"),
            Watched::Session(s) => format!("session {}", &s[..s.len().min(8)]),
            Watched::Default { tty: Some(_), .. } => {
                "this terminal's sessions and new ones".to_string()
            }
            Watched::Default { tty: None, .. } => "new sessions".to_string(),
        };
        let mut lines = vec![format!(
            "watching {whose}, each new denial once a profile, ^C to stop"
        )];
        if matches!(self, Watched::Default { .. }) {
            lines.push("(-p PROFILE or --every-session for others)".to_string());
        }
        lines
    }

    /// What it watches, for the first line of `--json`.
    fn label(&self) -> String {
        match self {
            Watched::Every => "every-session".to_string(),
            Watched::Profile(p) => format!("profile:{p}"),
            Watched::Session(s) => format!("session:{s}"),
            Watched::Default { tty: Some(_), .. } => "this-terminal-and-new".to_string(),
            Watched::Default { tty: None, .. } => "new".to_string(),
        }
    }
}

/// What tells one denial `sv2 audit watch` shows from another: the same
/// operation on the same target, refused by the same rule, in a session
/// of the same profile. A denial every new session meets is shown once.
type WatchKey = (String, String, String, Source);

fn watch_key(d: &Denial) -> WatchKey {
    (
        d.tag.profile.clone(),
        d.operation.clone(),
        d.target.clone(),
        d.tag.source.clone(),
    )
}

/// How many events watch keeps the identity of, of all sessions, before it
/// forgets them (a hash each, `store::Saved`) and reads them again.
const MAX_WATCH_KNOWN: usize = 1_000_000;
/// How many bytes of the denials it has shown watch keeps, to show each
/// once; past it, it shows no new one.
const MAX_WATCH_SEEN_BYTES: usize = 16 * 1024 * 1024;

/// How long after the first denial of a burst `sv2 audit watch` waits for
/// more of it before it prints the burst's one line.
const BURST_WINDOW: std::time::Duration = std::time::Duration::from_secs(1);
/// How often watch looks whether it was told to stop.
const POLL: std::time::Duration = std::time::Duration::from_millis(200);

/// What makes denials one burst for watch: one process of one session
/// refused one operation by one rule, as a process that tries to open
/// each /dev/disk* and /dev/bpf* in turn is refused each of them.
type BurstKey = (String, String, String, Source);

/// Denials watch shows on one line: those of one `BurstKey` that arrive
/// within `BURST_WINDOW` of the first, each target not shown before.
#[derive(Debug)]
struct Burst {
    key: BurstKey,
    first: std::time::Instant,
    /// Whether the rules changed since the session started.
    changed: bool,
    line: render::Watched,
}

/// The bursts watch has not printed yet, in the order they began.
#[derive(Debug, Default)]
struct Bursts {
    open: Vec<Burst>,
}

impl Bursts {
    /// Add a denial to its open burst, or begin one with it.
    fn add(
        &mut self,
        key: BurstKey,
        now: std::time::Instant,
        changed: bool,
        line: render::Watched,
    ) {
        match self
            .open
            .iter_mut()
            .find(|b| b.key == key && now.duration_since(b.first) < BURST_WINDOW)
        {
            Some(b) => {
                b.line.targets.extend(line.targets);
                for r in line.remedies {
                    if !b.line.remedies.contains(&r) {
                        b.line.remedies.push(r);
                    }
                }
            }
            None => self.open.push(Burst {
                key,
                first: now,
                changed,
                line,
            }),
        }
    }

    /// When the first open burst is due.
    fn next_due(&self) -> Option<std::time::Instant> {
        self.open.iter().map(|b| b.first + BURST_WINDOW).min()
    }

    /// The bursts due at `now` (all of them when None), taken out, in the
    /// order they began.
    fn take(&mut self, now: Option<std::time::Instant>) -> Vec<Burst> {
        let (due, open) = std::mem::take(&mut self.open)
            .into_iter()
            .partition(|b| now.is_none_or(|n| n >= b.first + BURST_WINDOW));
        self.open = open;
        due
    }
}

/// What watch has printed, and how.
struct Printer {
    json: bool,
    color: bool,
    width: usize,
    /// The rules whose text watch has quoted: it quotes each once.
    quoted: HashSet<Source>,
    lines: usize,
    sessions: Vec<String>,
}

impl Printer {
    fn print(&mut self, due: Vec<Burst>) {
        let mut out = std::io::stdout().lock();
        for b in due {
            let w = &b.line;
            if !self.sessions.contains(&w.session) {
                self.sessions.push(w.session.clone());
            }
            self.lines += 1;
            if self.json {
                let _ = writeln!(out, "{}", render::watch_json(w).compact());
            } else {
                let quote = !b.changed && self.quoted.insert(w.source.clone());
                for l in render::watch_text(w, quote, self.width) {
                    let _ = writeln!(out, "{}", l.render(self.color));
                }
            }
        }
        let _ = out.flush();
    }
}

/// The signal that told watch to stop, or 0.
static STOPPED: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

extern "C" fn on_stop(signal: libc::c_int) {
    STOPPED.store(signal, std::sync::atomic::Ordering::SeqCst);
}

/// ^C, SIGTERM and SIGHUP stop watch, which then says what it showed
/// (and stops its log stream).
fn catch_stop() {
    let handler: extern "C" fn(libc::c_int) = on_stop;
    for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        // SAFETY: the handler only stores to an atomic, which is safe in a
        // signal handler.
        unsafe { libc::signal(signal, handler as libc::sighandler_t) };
    }
}

fn watch(
    ctx: &mut Ctx,
    profile: Option<&str>,
    session: Option<&str>,
    every: bool,
    all: bool,
    json: bool,
) -> Result<(), Error> {
    use std::os::unix::process::ExitStatusExt;
    use std::sync::atomic::Ordering;
    let session = session.map(|s| resolve_session(ctx, s)).transpose()?;
    // A profile that is not there has no session to watch: say so, rather
    // than wait for what cannot come.
    if let Some(p) = profile.filter(|p| !profile_exists(&ctx.user, p)) {
        return Err(Error::new(
            format!(
                "no profile named '{p}', so nothing of it to watch; sv2 profile list lists yours"
            ),
            Obelus("phantom periscope"),
        ));
    }
    let watched = match (&session, profile) {
        (Some(id), _) => Watched::Session(id.clone()),
        (None, Some(p)) => Watched::Profile(p.to_string()),
        (None, None) if every => Watched::Every,
        (None, None) => {
            let (tty, leader) = this_terminal();
            Watched::Default {
                tty,
                leader,
                before: ctx.records.iter().map(|r| r.session.clone()).collect(),
            }
        }
    };
    let needle = match &watched {
        Watched::Session(id) => match ctx.record(id) {
            Some(r) => ctx.tag_of(&r.profile, id),
            None => format!("-{id}/"),
        },
        Watched::Profile(p) => format!("{TAG_PREFIX}{}-{p}-", ctx.user),
        _ => format!("{TAG_PREFIX}{}-", ctx.user),
    };
    let mut needles = vec![needle];
    if !needles[0].starts_with(TAG_PREFIX) {
        needles.insert(0, format!("{TAG_PREFIX}{}-", ctx.user));
    }
    let failed = |e: String| {
        Error::new(
            format!("cannot follow the system log with {LOG} stream: {e}"),
            Obelus("restless foghorn"),
        )
    };
    catch_stop();
    let mut child = Command::new(LOG)
        .args(["stream", "--style", "ndjson", "--predicate"])
        .arg(predicate(&needles)?)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| failed(e.to_string()))?;
    let err_color = crate::color::enabled(Stream::Err);
    if json {
        let header = render::watch_header_json(&watched.label(), unix_now());
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{}", header.compact());
        let _ = out.flush();
    } else {
        for l in watched.said() {
            eprintln!("{}", Text::new().dim(l).render(err_color));
        }
    }
    let Some(stdout) = child.stdout.take() else {
        return Err(failed("no output".to_string()));
    };
    // Lines are read on a thread of their own, so a burst is printed when
    // it is due though no other line comes.
    let (lines, read) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut r = std::io::BufReader::new(stdout);
        let mut buf = Vec::new();
        loop {
            let got = next_line(&mut r, &mut buf).map(|ok| ok.map(|ok| (ok, buf.clone())));
            let end = !matches!(got, Ok(Some(_)));
            if lines.send(got).is_err() || end {
                return;
            }
        }
    });
    let mut first = true;
    let mut seen: HashSet<WatchKey> = HashSet::new();
    let mut seen_bytes = 0usize;
    let mut saved: HashMap<String, Saved> = HashMap::new();
    // By session: whether it is shown, whether the rules changed since it
    // started, its policy, and what it was for when it is one of sv2's own.
    type Shown = (bool, bool, Option<String>, Option<String>);
    let mut shown: HashMap<String, Shown> = HashMap::new();
    let mut not_understood = 0usize;
    let mut bursts = Bursts::default();
    let mut printer = Printer {
        json,
        color: crate::color::enabled(Stream::Out),
        width: width(),
        quoted: HashSet::new(),
        lines: 0,
        sessions: Vec::new(),
    };
    let ended = loop {
        if STOPPED.load(Ordering::SeqCst) != 0 {
            break Ok(());
        }
        let now = std::time::Instant::now();
        printer.print(bursts.take(Some(now)));
        let wait = bursts
            .next_due()
            .map_or(POLL, |due| due.saturating_duration_since(now).min(POLL));
        let got = match read.recv_timeout(wait) {
            Ok(got) => got,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Ok(None),
        };
        let (ok, buf) = match got {
            Ok(Some(got)) => got,
            Ok(None) => break Ok(()),
            Err(e) => break Err(failed(e.to_string())),
        };
        let line = String::from_utf8_lossy(&buf).into_owned();
        let event = match (ok, log_line(&line, first)) {
            (true, LogLine::Event(e)) => Some(e),
            (true, LogLine::Other) => None,
            _ => {
                not_understood += 1;
                eprintln!("{}", not_understood_text(not_understood));
                None
            }
        };
        first = false;
        let Some(e) = event else { continue };
        let d = denial(&e.message).filter(|d| d.tag.host_user == ctx.user);
        if d.as_ref()
            .is_some_and(|d| d.tag.session == LOAD_TEST_SESSION_ID)
        {
            continue;
        }
        let Some(d) = d else {
            not_understood += 1;
            eprintln!("{}", not_understood_text(not_understood));
            continue;
        };
        let id = d.tag.session.clone();
        // Saved, whether it is shown or not, as sv2 audit saves what it
        // reads of every session.
        // Of each, what tells its events apart, not the events: and that
        // only up to a bound, past which it is read again when needed.
        if !saved.contains_key(&id) {
            if saved.values().map(Saved::known).sum::<usize>() > MAX_WATCH_KNOWN {
                saved.clear();
            }
            let mut s = ctx.load(&id);
            s.events = Vec::new();
            saved.insert(id.clone(), s);
        }
        if let Some(mut s) = saved.remove(&id) {
            ctx.save(&id, &mut s, std::slice::from_ref(&e), None, None);
            s.events.clear();
            saved.insert(id.clone(), s);
        }
        let (show, changed, policy, own) = match shown.get(&id) {
            Some(v) => v.clone(),
            None => {
                let record = ctx.record_now(&id).cloned();
                let show = watched.shows(&id, &d.tag.profile, record.as_ref());
                let now = ctx.installed(&d.tag.profile);
                let v = (
                    show,
                    changed(record.as_ref(), &now),
                    record.as_ref().and_then(|r| r.policy.clone().map(|p| p.0)),
                    record.as_ref().and_then(Record::own).map(str::to_string),
                );
                ctx.keep_installed(&d.tag.profile, now);
                shown.insert(id.clone(), v.clone());
                v
            }
        };
        if !show {
            continue;
        }
        let noise = ctx.known.noise(&d.operation, &d.target);
        let key = watch_key(&d);
        if (noise && !all)
            || seen.contains(&key)
            || seen.len() >= MAX_DISTINCT
            || seen_bytes >= MAX_WATCH_SEEN_BYTES
        {
            continue;
        }
        seen_bytes += key.0.len() + key.1.len() + key.2.len();
        seen.insert(key);
        let installed = ctx.installed(&d.tag.profile);
        let rule = rule_info(
            &d.tag.source,
            policy.as_deref(),
            changed,
            &installed,
            &d.operation,
            &d.target,
        );
        ctx.keep_installed(&d.tag.profile, installed);
        let remedy = ctx.known.remedy(&d.operation, &d.target, &d.tag.profile);
        bursts.add(
            (
                id.clone(),
                d.process.clone(),
                d.operation.clone(),
                d.tag.source.clone(),
            ),
            std::time::Instant::now(),
            changed,
            render::Watched {
                time: e.timestamp.clone(),
                session: id,
                profile: d.tag.profile.clone(),
                operation: d.operation.clone(),
                targets: vec![d.target.clone()],
                process: d.process.clone(),
                source: d.tag.source.clone(),
                rule,
                remedies: remedy.into_iter().collect(),
                noise,
                own,
            },
        );
    };
    printer.print(bursts.take(None));
    let signal = STOPPED.load(Ordering::SeqCst);
    if signal != 0 {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|e| failed(e.to_string()));
    let child_stopped = status
        .as_ref()
        .is_ok_and(|s| matches!(s.signal(), Some(libc::SIGINT | libc::SIGTERM)));
    if signal != 0 || child_stopped {
        let summary = render::watch_summary(printer.lines, &printer.sessions);
        let tty = std::io::IsTerminal::is_terminal(&std::io::stderr());
        let line = if signal == libc::SIGINT && tty {
            // Over the ^C the terminal wrote, which then begins the line.
            Text::new().plain("\r").dim(format!("^C: {summary}"))
        } else {
            Text::new().dim(summary)
        };
        eprintln!("{}", line.render(err_color));
        return Ok(());
    }
    ended?;
    let status = status?;
    if status.success() {
        Ok(())
    } else {
        Err(failed(status.to_string()))
    }
}

// ---------------------------------------------------------------------------
// `sv2 audit --session ID --save FILE`
// ---------------------------------------------------------------------------

/// Write the distinct denials of session `id` to `file` (denials.rs), for
/// `sv2 policy check NAME --replay FILE`: what `sv2 audit --session ID
/// --json` prints, known noise left out unless `all`. A file that is
/// there is replaced only with `force`.
fn save(
    ctx: &mut Ctx,
    id: &str,
    file: &std::path::Path,
    all: bool,
    force: bool,
) -> Result<(), Error> {
    // Said before the log is read; the write refuses it again, should one
    // appear meanwhile.
    if !force {
        super::denials::nothing_at(file)?;
    }
    let id = resolve_session(ctx, id)?;
    let record = ctx.record(&id).cloned();
    let (profile, events, running, marks) = match &record {
        Some(r) if untagged(r) => return Err(untagged_error(&id)),
        Some(r) => {
            let mut g = gather(ctx, std::slice::from_ref(r))?;
            say_not_understood(g.not_understood);
            let saved = g.saved.remove(&id).unwrap_or_default();
            let marks = Marks::of(&saved);
            (
                r.profile.clone(),
                saved.events,
                g.running.get(&id).copied(),
                marks,
            )
        }
        // No record: only what sv2 audit saved of it.
        None => {
            let saved = ctx.load(&id);
            let profile = saved
                .events
                .iter()
                .find_map(|e| denial(&e.message).filter(|d| d.tag.session == id))
                .map(|d| d.tag.profile)
                .ok_or_else(|| {
                    Error::new(
                        format!("no record of session {id} and no denial of it saved; sv2 audit --session {id} reads the log for it"),
                        Obelus("empty dovecote"),
                    )
                })?;
            let marks = Marks::of(&saved);
            (profile, saved.events, None, marks)
        }
    };
    let s = session_view(
        ctx,
        &id,
        &profile,
        record.as_ref(),
        running,
        marks,
        &events,
        all,
    );
    let replaced = force && file.symlink_metadata().is_ok();
    super::denials::write(file, &s.json().pretty(), force)?;
    let n = s.denials.len();
    let mut line = format!(
        "sv2: saved {n} distinct denial{} of session {id} to {}{}",
        if n == 1 { "" } else { "s" },
        clean(&file.display().to_string()),
        if replaced {
            ", replacing what was there"
        } else {
            ""
        }
    );
    let noise = s.hidden_noise;
    if noise > 0 {
        line.push_str(&format!(
            "; {noise} more {} known noise, left out (--all keeps {})",
            if noise == 1 { "is" } else { "are" },
            if noise == 1 { "it" } else { "them" }
        ));
    }
    say!("{line}");
    if s.over > 0 {
        say!(
            "sv2: {} more distinct denials are not saved (at most {MAX_DISTINCT})",
            s.over
        );
    }
    let own = s
        .policy
        .as_deref()
        .filter(|p| sv2_common::policy::valid_policy_name(p))
        .unwrap_or("NAME");
    say!(
        "sv2: after you edit the policy, sv2 policy check {own} --replay {} says which it allows",
        clean(&file.display().to_string())
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// The self-test of `sv2 doctor`
// ---------------------------------------------------------------------------

/// Whether one denial of `pid`, the self-test's, is among `events`: None
/// when none of its lines is there yet; Some(false) when there are lines of
/// it that are not understood.
fn self_test_found(events: &[Event], host_user: &str, pid: u32) -> Option<bool> {
    let mut seen = false;
    for e in events {
        let tagged = format!("({pid}) deny(");
        if !e.message.contains(&tagged) {
            continue;
        }
        seen = true;
        let ok = denial(&e.message).is_some_and(|d| {
            d.pid == pid
                && d.tag.host_user == host_user
                && d.tag.session == LOAD_TEST_SESSION_ID
                && d.tag.source == Source::Unlisted
                && d.operation == "file-read-data"
                && d.target == recorder::PROBE_FILE
        });
        if ok {
            return Some(true);
        }
    }
    seen.then_some(false)
}

/// `sv2 doctor`'s self-test: a denial made under `sandbox-exec`, as the
/// host user, with a tag, comes through `log stream` as each session's
/// recorder reads it (recorder.rs), and is parsed. Then whether `log show`
/// finds it too, which it does where macOS keeps the denials (not on
/// every Mac): what it says.
pub fn self_test() -> Result<bool, Error> {
    let (_, user) = crate::repair::current_user()?;
    let start = unix_now() - 5;
    let tag = recorder::probe_tag(&user, "doctor");
    let mut follow = recorder::Follow::start(&[&tag], false)?;
    let (events, pids) = follow
        .ready(&user, "doctor", SELF_TEST_WITHIN, &mut |_| {})
        .map_err(recorder::NotReady::error)?;
    follow.stop();
    if !pids
        .iter()
        .any(|p| self_test_found(&events, &user, *p) == Some(true))
    {
        return Err(Error::new(
            "the test denial is in the system log, and sv2 audit does not understand the log format",
            Obelus("baffled cartographer"),
        ));
    }
    let deadline = std::time::Instant::now() + SELF_TEST_KEPT_WITHIN;
    loop {
        let read = log_show(start, std::slice::from_ref(&tag))?;
        if pids
            .iter()
            .any(|p| self_test_found(&read.events, &user, *p).is_some())
        {
            return Ok(true);
        }
        if std::time::Instant::now() >= deadline {
            return Ok(false);
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

/// How long the self-test waits for its denial to come through `log
/// stream`, and then for `log show` to have it.
const SELF_TEST_WITHIN: std::time::Duration = std::time::Duration::from_secs(15);
const SELF_TEST_KEPT_WITHIN: std::time::Duration = std::time::Duration::from_secs(5);

#[cfg(test)]
mod tests {
    use super::*;

    const SID: &str = "0A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D";

    fn event(n: u32, first: &str, source: &str) -> Event {
        Event {
            timestamp: format!("2026-12-24 03:30:{n:02}.000000+0000"),
            message: format!("{first}\nsv2:pat-work-{SID}/{source}"),
            mach: None,
        }
    }

    fn record(session: &str, started: i64, tty: Option<&str>, leader: Option<i32>) -> Record {
        Record {
            session: session.to_string(),
            host_user: "pat".to_string(),
            profile: "work".to_string(),
            kind: "shell".to_string(),
            command: "sv2 shell".to_string(),
            started,
            tty: tty.map(str::to_string),
            tty_session_leader: leader,
            pid: 1,
            policy: Some(("sv2/default".to_string(), 7)),
            profile_version: Some(SANDBOX_PROFILE_VERSION),
            writes: None,
            no_recorder: None,
        }
    }

    #[test]
    fn not_understood_is_said_in_one_or_many() {
        assert_eq!(
            not_understood_text(1),
            "sv2: 1 line of the log was not understood, and not shown"
        );
        assert_eq!(
            not_understood_text(3),
            "sv2: 3 lines of the log were not understood, and not shown"
        );
    }

    #[test]
    fn the_list_looks_at_the_users_sessions_and_sv2s_own_of_their_time() {
        let id = |n: usize| format!("0A1B2C3D-4E5F-4A6B-8C7D-{n:012X}");
        let own = |n: usize, started: i64| Record {
            kind: if n.is_multiple_of(2) {
                "unpack home"
            } else {
                "prune"
            }
            .to_string(),
            ..record(&id(n), started, None, None)
        };
        // Newest first: the user's sessions at 1000, 990, ..., each with
        // one of sv2's own just before it.
        let mut ordered = Vec::new();
        for i in 0..(LISTED + 5) {
            let t = 1000 - 10 * i64::try_from(i).unwrap();
            ordered.push(record(&id(i), t, None, None));
            ordered.push(own(1000 + i, t - 1));
        }
        let (head, rest) = looked_at(ordered.clone(), false);
        assert_eq!(rest, 5);
        let users = head.iter().filter(|r| r.own().is_none()).count();
        assert_eq!(users, LISTED);
        // sv2's own of the time of the listed ones: not those older than
        // the oldest listed.
        let oldest = 1000 - 10 * i64::try_from(LISTED - 1).unwrap();
        let owns: Vec<&Record> = head.iter().filter(|r| r.own().is_some()).collect();
        assert_eq!(owns.len(), LISTED - 1);
        assert!(owns.iter().all(|r| r.started >= oldest));
        // In their order.
        let started: Vec<i64> = head.iter().map(|r| r.started).collect();
        assert!(started.windows(2).all(|w| w[0] > w[1]), "{started:?}");
        // With every user session listed, sv2's own of any time; with
        // --all, everything.
        let few: Vec<Record> = ordered[..6].to_vec();
        let mut few_more = few.clone();
        few_more.push(own(2000, 1));
        let (head, rest) = looked_at(few_more, false);
        assert_eq!((head.len(), rest), (7, 0));
        let (head, rest) = looked_at(ordered.clone(), true);
        assert_eq!((head.len(), rest), (ordered.len(), 0));
        // One from before the tags is not looked at: its denials cannot be
        // found.
        let old = Record {
            profile_version: Some(FIRST_TAGGED_VERSION - 1),
            ..own(3000, 999)
        };
        let (head, _) = looked_at(vec![old], false);
        assert!(head.is_empty());
    }

    #[test]
    fn the_known_denials_read() {
        let k: Known = toml::from_str(KNOWN).expect("known.toml");
        assert!(!k.noise.is_empty() && !k.remedy.is_empty());
        for e in k.noise.iter().chain(&k.remedy) {
            assert!(e.target.is_some() != e.target_prefix.is_some(), "{e:?}");
        }
        assert!(k.noise.iter().all(|e| e.why.is_some() && e.text.is_none()));
        assert!(k.remedy.iter().all(|e| e.text.is_some() && e.why.is_none()));
        assert!(k.noise("system-info", "vfs.disk-space"));
        // What every session met in the report of TASK-0121.
        assert!(k.noise("mach-lookup", "com.apple.logd"));
        assert!(k.noise("system-info", "net.link.addr"));
        // What ssh met on 2026-12-24; the note on DNS says to look again.
        assert!(k.noise("mach-lookup", "com.apple.usymptomsd"));
        assert!(k
            .why_noise("mach-lookup", "com.apple.dnssd.service")
            .is_some_and(|w| w.contains("Network.framework") && w.contains("--all")));
        assert!(k
            .why_noise("mach-lookup", "com.apple.diagnosticd")
            .is_some_and(|w| w.contains("log stream") && w.contains("sv2 audit watch")));
        assert!(k.noise("file-write-data", "/dev/dtracehelper"));
        assert!(!k.noise("file-write-data", "/dev/dtracehelper2"));
        assert!(!k.noise("file-read-data", "/dev/dtracehelper"));
        assert_eq!(
            k.remedy("process-exec*", "/bin/ps", "work").as_deref(),
            Some("ps needs sv2/component/process-list, which sv2/default-ps has: sv2 profile set work --policy=sv2/default-ps")
        );
        assert!(k
            .remedy("file-write-create", "/opt/homebrew/var/x", "w")
            .is_some());
        assert!(k
            .remedy("file-read-data", "/opt/homebrew/var/x", "w")
            .is_none());
    }

    #[test]
    fn groups_each_distinct_denial_once_with_its_count() {
        let k = known();
        let events = vec![
            event(1, "Sandbox: cat(10) deny(1) file-read-data /Users/x", "builtin:basic-read:20"),
            event(2, "Sandbox: python3(11) deny(1) file-read-data /Users/x", "builtin:basic-read:20"),
            event(3, "4 duplicate reports for Sandbox: python3(11) deny(1) file-read-data /Users/x", "builtin:basic-read:20"),
            // The same target, refused by another rule: another denial.
            event(4, "Sandbox: cat(12) deny(1) file-read-data /Users/x", "policy:2"),
            event(5, "Sandbox: true(13) deny(1) file-write-data /dev/dtracehelper", "unlisted"),
            event(6, "Sandbox: true(14) deny(1) file-write-data /dev/dtracehelper", "unlisted"),
            // Not this session's, and not a denial.
            Event {
                timestamp: "2026-12-24 03:30:07.000000+0000".to_string(),
                message: "Sandbox: cat(1) deny(1) file-read-data /x\nsv2:pat-work-1A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D/unlisted".to_string(),
                mach: None,
            },
            event(8, "Sandbox: cat(1) deny(1) file-read-data /a\nsv2:other-work-x/unlisted", "unlisted"),
        ];
        let v = View::of(&events, SID, "pat", &k);
        assert_eq!(v.not_understood, 2);
        assert_eq!(v.groups.len(), 3);
        let g = &v.groups[0];
        assert_eq!(
            (g.operation.as_str(), g.target.as_str(), g.count),
            ("file-read-data", "/Users/x", 6)
        );
        assert_eq!(g.processes, vec!["cat", "python3"]);
        assert_eq!(v.groups[1].source, Source::Policy(2));
        assert!(v.groups[2].noise);
        assert_eq!(v.groups[2].count, 2);
        // Noise hidden, but counted; --all shows it.
        assert_eq!(v.counts(false), (2, 1, 9));
        assert_eq!(v.counts(true), (3, 0, 9));
    }

    /// When summer time ends, 01:30 -0700 comes before 01:10 -0800, which
    /// the text of the times says the other way round (TASK-0127).
    #[test]
    fn events_are_ordered_by_time_across_a_change_of_summer_time() {
        let at = |t: &str, first: &str| Event {
            timestamp: t.to_string(),
            message: format!("{first}\nsv2:pat-work-{SID}/unlisted"),
            mach: None,
        };
        let pdt = "2026-11-01 01:30:00.000000-0700";
        let pst = "2026-11-01 01:10:00.000000-0800";
        assert!(pst < pdt);
        assert!(time_key(pdt) < time_key(pst));
        assert!(time_key("2026-11-01 01:10:00.000001-0800") > time_key(pst));
        let events = vec![
            at(pst, "Sandbox: cat(1) deny(1) file-read-data /a"),
            at(pst, "Sandbox: cat(1) deny(1) mach-lookup com.x"),
            at(pdt, "Sandbox: cat(1) deny(1) mach-lookup com.x"),
        ];
        let v = View::of(&events, SID, "pat", &known());
        // The Mach lookup was first, by an hour less twenty minutes.
        assert_eq!(v.groups[0].operation, "mach-lookup");
        assert_eq!(v.groups[0].first, pdt);
        assert_eq!(v.groups[0].last, pst);
        assert_eq!(v.groups[1].operation, "file-read-data");
    }

    #[test]
    fn lists_up_to_five_process_names() {
        let events: Vec<Event> = (0..8)
            .map(|n| {
                event(
                    n,
                    &format!("Sandbox: p{n}(1) deny(1) mach-lookup com.x"),
                    "unlisted",
                )
            })
            .collect();
        let v = View::of(&events, SID, "pat", &known());
        assert_eq!(v.groups[0].processes.len(), 5);
        assert!(v.groups[0].more_processes);
        assert_eq!(v.groups[0].count, 8);
    }

    #[test]
    fn the_sessions_of_this_terminal_come_first() {
        let id = |n: usize| format!("{n:08X}-4E5F-4A6B-8C7D-9E0F1A2B3C4D");
        let mut records: Vec<Record> = (0..30)
            .map(|n| {
                record(
                    &id(n),
                    1000 - i64::try_from(n).unwrap(),
                    Some("/dev/ttys001"),
                    Some(50),
                )
            })
            .collect();
        // Of this terminal: the same device and the same session leader.
        records[25] = record(&id(25), 1, Some("/dev/ttys003"), Some(80));
        records[28] = record(&id(28), 0, Some("/dev/ttys003"), Some(80));
        // The same device, another session leader: a terminal since closed.
        records[3] = record(&id(3), 997, Some("/dev/ttys003"), Some(81));
        let shown = ordered(&records, Some("/dev/ttys003"), Some(80));
        assert_eq!(shown.len(), 30);
        assert_eq!(shown[0].session, id(25));
        assert_eq!(shown[1].session, id(28));
        assert_eq!(shown[2].session, id(0));
        assert!(of_this_terminal(&shown[0], Some("/dev/ttys003"), Some(80)));
        assert!(!of_this_terminal(
            &records[3],
            Some("/dev/ttys003"),
            Some(80)
        ));
        // Not on a terminal: none is this terminal's.
        let none = record(&id(1), 0, None, None);
        assert!(!of_this_terminal(&none, None, None));
        let shown = ordered(&records, None, None);
        assert_eq!(shown[0].session, id(0));
    }

    #[test]
    fn nothing_in_the_time_says_how_to_look_further_back() {
        assert_eq!(
            nothing_in_time(Some("work"), 3600, Mode::Show),
            "sv2: no tagged denials of profile work in the last 1h; sv2 audit -p work --last 7d looks further back"
        );
        assert_eq!(
            nothing_in_time(None, 7 * 86400, Mode::Suggest),
            "sv2: no tagged denials of your sessions in the last 7d; sv2 audit suggest --last 30d looks further back"
        );
        assert_eq!(
            nothing_in_time(Some("work"), KEEP_SECONDS, Mode::Show),
            "sv2: no tagged denials of profile work in the last 30d"
        );
    }

    #[test]
    fn a_rule_is_quoted_only_while_the_rules_are_as_they_were() {
        let r = record(SID, 0, None, None);
        let same = Installed {
            version: Some(SANDBOX_PROFILE_VERSION),
            policy: Some(("sv2/default".to_string(), 7)),
            kept: None,
            removed: false,
        };
        // The kept policy's fingerprint is 7 only in a test's record.
        assert!(changed(Some(&r), &same));
        let kept = Kept::default_policy();
        let r = Record {
            policy: Some(("sv2/default".to_string(), kept.fingerprint())),
            ..r
        };
        let now = Installed {
            version: Some(SANDBOX_PROFILE_VERSION),
            policy: Some(("sv2/default".to_string(), kept.fingerprint())),
            kept: Some(kept.clone()),
            removed: false,
        };
        assert!(!changed(Some(&r), &now));
        assert!(changed(None, &now));
        let older = Record {
            profile_version: Some(SANDBOX_PROFILE_VERSION - 1),
            ..r.clone()
        };
        assert!(changed(Some(&older), &now));
        // Why (TASK-0127): a removed profile is said as such, with a
        // record of the session or without; not as a changed policy.
        assert_eq!(why_changed(Some(&r), &now), None);
        assert_eq!(why_changed(None, &now), Some(Changed::NoRecord));
        assert_eq!(why_changed(Some(&older), &now), Some(Changed::Policy));
        let removed = Installed {
            removed: true,
            ..Installed::default()
        };
        assert_eq!(
            why_changed(Some(&r), &removed),
            Some(Changed::ProfileRemoved)
        );
        assert_eq!(why_changed(None, &removed), Some(Changed::ProfileRemoved));
        assert_eq!(
            why_changed(Some(&r), &Installed::default()),
            Some(Changed::ProfileUnreadable)
        );

        let line = sv2_common::policy::builtin("sv2/component/basic-read")
            .unwrap()
            .text
            .lines()
            .position(|l| l.starts_with("(deny file-read*"))
            .unwrap();
        let line = u32::try_from(line + 1).unwrap();
        let src = Source::Builtin {
            name: "basic-read",
            line,
        };
        let said = rule(&src, None, false, &now);
        assert!(
            said.starts_with(&format!(
                "a deny of sv2/component/basic-read, on purpose; line {line}: (deny file-read*"
            )),
            "{said}"
        );
        assert_eq!(
            rule(&src, None, true, &now),
            "a deny of sv2/component/basic-read, on purpose"
        );

        let keychains = last_part()
            .lines()
            .position(|l| l == "(deny file-read*")
            .unwrap();
        let keychains = u32::try_from(keychains + 1).unwrap();
        let said = rule(&Source::Required(keychains), None, false, &now);
        assert!(
            said.starts_with("one of sv2's fixed denies: no policy can undo this, by design; line"),
            "{said}"
        );
        assert!(
            said.ends_with("(deny file-read* (subpath \"/Library/Keychains\"))"),
            "{said}"
        );
        assert_eq!(
            rule(&Source::Required(keychains), None, true, &now),
            "one of sv2's fixed denies: no policy can undo this, by design"
        );
        let ssh = last_part()
            .lines()
            .position(|l| l.contains("__SSH_PORT_RULES__"))
            .unwrap();
        let ssh = u32::try_from(ssh + 1).unwrap();
        let said = rule(&Source::Required(ssh), None, false, &now);
        assert!(
            said.starts_with("one of sv2's fixed denies (the rule that closes this Mac's SSH ports); only a policy that includes sv2/component/ssh-to-self or sv2/component/ssh-remote opens them"),
            "{said}"
        );
        assert!(!said.contains("no policy can undo"), "{said}");
        // What sv2 audit --session, watch and --json say of them.
        let info = |source: &Source, changed: bool, target: &str| {
            rule_info(
                source,
                Some("mine"),
                changed,
                &now,
                "network-outbound",
                target,
            )
        };
        let r = info(&Source::Required(ssh), false, "remote:*:22");
        assert!(r.ssh);
        assert_eq!(r.kind, Kind::Required);
        assert_eq!(r.short, format!("last:{ssh}"));
        assert_eq!(r.note.as_deref(), Some("closes this Mac's SSH ports"));
        assert_eq!(
            r.text.as_deref(),
            Some("(deny network-outbound (remote tcp \"localhost:22\"))")
        );
        assert_eq!(info(&Source::Required(ssh), false, "x").text, None);
        let r = info(&Source::Required(keychains), false, "/Library/Keychains/x");
        assert_eq!(
            (r.short.as_str(), r.part, r.line, r.text.as_deref(), r.ssh),
            (
                format!("last:{keychains}").as_str(),
                Some("last"),
                Some(keychains),
                Some("(deny file-read* (subpath \"/Library/Keychains\"))"),
                false
            )
        );
        // The rules have changed since: named, not quoted by line.
        for source in [Source::Required(ssh), Source::Required(keychains)] {
            let r = info(&source, true, "remote:*:22");
            assert_eq!(
                (r.short.as_str(), r.text, r.note, r.ssh),
                ("last", None, None, false)
            );
        }
        let r = info(&src, false, "/Users/x");
        assert_eq!(r.short, format!("basic-read:{line}"));
        assert_eq!(r.component.as_deref(), Some("sv2/component/basic-read"));
        assert!(r
            .text
            .as_deref()
            .is_some_and(|t| t.starts_with("(deny file-read*")));
        let r = info(&src, true, "/Users/x");
        assert_eq!((r.short.as_str(), r.text), ("basic-read", None));
        assert_eq!(
            info(&Source::Unlisted, false, "x"),
            render::Rule::unlisted()
        );
        let r = info(&Source::Policy(3), true, "x");
        assert_eq!(
            (r.kind, r.short.as_str(), r.line),
            (Kind::Policy, "policy", Some(3))
        );
        // The default policy has no rule 3 of its own: named only.
        let r = info(&Source::Policy(3), false, "x");
        assert_eq!((r.short.as_str(), r.text), ("policy:3", None));
        assert_eq!(port_of("remote:*:22"), Some(22));
        assert_eq!(port_of("remote:*:99999"), None);
        assert_eq!(port_of("/a"), None);
        assert!(rule(&Source::Unlisted, None, false, &now)
            .contains("a rule in the profile's policy can"));
        assert_eq!(
            rule(&Source::Policy(3), Some("mine"), true, &now),
            "a deny of the policy mine"
        );
    }

    /// sv2 audit watch, by default: the sessions of its terminal and those
    /// that start after it, not the others running (TASK-0121).
    #[test]
    fn watch_shows_this_terminal_and_new_sessions_by_default() {
        // Watch began in second 1000, with the records of A, C, D and F
        // there: F started in that second, before it; B after it.
        let before: HashSet<String> = ["A", "C", "D", "F"].map(String::from).into();
        let watched = Watched::Default {
            tty: Some("/dev/ttys003".to_string()),
            leader: Some(40),
            before: before.clone(),
        };
        let mine = record("A", 10, Some("/dev/ttys003"), Some(40));
        let new = record("B", 1000, Some("/dev/ttys009"), Some(90));
        let other = record("C", 999, Some("/dev/ttys009"), Some(90));
        let earlier_leader = record("D", 10, Some("/dev/ttys003"), Some(41));
        let same_second = record("F", 1000, Some("/dev/ttys009"), Some(90));
        assert!(watched.shows("A", "work", Some(&mine)));
        assert!(watched.shows("B", "work", Some(&new)));
        assert!(!watched.shows("C", "work", Some(&other)));
        assert!(!watched.shows("D", "work", Some(&earlier_leader)));
        assert!(!watched.shows("F", "work", Some(&same_second)));
        assert!(!watched.shows("E", "work", None));
        assert_eq!(
            watched.said(),
            vec![
                "watching this terminal's sessions and new ones, each new denial once a profile, ^C to stop",
                "(-p PROFILE or --every-session for others)"
            ]
        );
        assert_eq!(watched.label(), "this-terminal-and-new");
        let no_tty = Watched::Default {
            tty: None,
            leader: None,
            before,
        };
        assert!(!no_tty.shows("A", "work", Some(&mine)));
        assert!(no_tty.shows("B", "work", Some(&new)));
        assert!(!no_tty.shows("F", "work", Some(&same_second)));
        assert!(no_tty.said()[0].starts_with("watching new sessions, "));
        assert_eq!(no_tty.label(), "new");
        assert!(Watched::Every.shows("C", "work", Some(&other)));
        assert!(Watched::Every.shows("E", "work", None));
        assert!(Watched::Profile("work".into()).shows("C", "work", None));
        assert!(!Watched::Profile("home".into()).shows("C", "work", Some(&other)));
        assert!(Watched::Session("C".into()).shows("C", "work", Some(&other)));
        assert!(!Watched::Session("C".into()).shows("B", "work", Some(&new)));
        assert_eq!(Watched::Every.said().len(), 1);
        assert_eq!(Watched::Every.label(), "every-session");
        assert_eq!(Watched::Profile("work".into()).label(), "profile:work");
    }

    /// The same denial in two sessions of a profile is one for watch; in
    /// two profiles, two.
    #[test]
    fn watch_shows_a_denial_once_a_profile() {
        let d = |profile: &str, session: &str| {
            denial(&format!(
                "Sandbox: ssh(7) deny(1) network-outbound 127.0.0.1:22\nsv2:pat-{profile}-{session}/required:12"
            ))
            .unwrap()
        };
        let one = "0A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D";
        let two = "1A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D";
        assert_eq!(watch_key(&d("work", one)), watch_key(&d("work", two)));
        assert_ne!(watch_key(&d("work", one)), watch_key(&d("home", one)));
    }

    /// The /dev targets a process is refused as it tries to open each raw
    /// disk and bpf device in turn: 54 in one burst.
    fn dev_burst() -> Vec<String> {
        let mut t: Vec<String> = (0..4).map(|n| format!("/dev/bpf{n}")).collect();
        for d in 0..17 {
            t.push(format!("/dev/disk{d}"));
            t.push(format!("/dev/rdisk{d}"));
        }
        for d in 1..9 {
            t.push(format!("/dev/disk{d}s1"));
            t.push(format!("/dev/rdisk{d}s1"));
        }
        assert_eq!(t.len(), 54);
        t
    }

    fn dev_line() -> u32 {
        let line = last_part()
            .lines()
            .position(|l| l.contains("^/dev/r?disk"))
            .unwrap();
        // The deny begins the line before its first regex.
        u32::try_from(line).unwrap()
    }

    /// The denials of one process, operation and rule that arrive together
    /// are one line: the first target, how many more, and what they are
    /// (TASK-0121).
    #[test]
    fn watch_folds_a_burst_into_one_line() {
        let line = dev_line();
        let t0 = std::time::Instant::now();
        let key = |process: &str, op: &str| {
            (
                SID.to_string(),
                process.to_string(),
                op.to_string(),
                Source::Required(line),
            )
        };
        let now = Installed::default();
        let watched = |process: &str, target: &str| render::Watched {
            time: "2026-12-24 06:00:00.000000+0000".to_string(),
            session: SID.to_string(),
            profile: "work".to_string(),
            operation: "file-read-data".to_string(),
            targets: vec![target.to_string()],
            process: process.to_string(),
            source: Source::Required(line),
            rule: rule_info(
                &Source::Required(line),
                None,
                false,
                &now,
                "file-read-data",
                target,
            ),
            remedies: Vec::new(),
            noise: false,
            own: None,
        };
        let mut bursts = Bursts::default();
        let add = |b: &mut Bursts, k: BurstKey, ms: u64, process: &str, target: &str| {
            b.add(
                k,
                t0 + std::time::Duration::from_millis(ms),
                false,
                watched(process, target),
            );
        };
        for (i, t) in dev_burst().iter().enumerate() {
            add(
                &mut bursts,
                key("python3", "file-read-data"),
                i as u64 * 10,
                "python3",
                t,
            );
            if i == 2 {
                // Another process's denial in the midst: a burst of its own.
                add(
                    &mut bursts,
                    key("ssh", "file-read-data"),
                    25,
                    "ssh",
                    "/dev/disk0",
                );
            }
        }
        // Past the window: the next one begins a burst of its own.
        add(
            &mut bursts,
            key("python3", "file-read-data"),
            1500,
            "python3",
            "/dev/bpf9",
        );
        assert!(bursts
            .take(Some(t0 + std::time::Duration::from_millis(900)))
            .is_empty());
        assert_eq!(bursts.next_due(), Some(t0 + BURST_WINDOW),);
        let due = bursts.take(Some(t0 + std::time::Duration::from_millis(1100)));
        assert_eq!(due.len(), 2);
        assert_eq!(due[0].line.targets.len(), 54);
        assert_eq!(due[1].key.1, "ssh");
        let first = render::watch_text(&due[0].line, true, 100);
        assert_eq!(first.len(), 2);
        let plain = first[0].to_plain();
        assert!(
            plain.contains(&format!(
                " 0A1B2C3D × file-read-data     /dev/bpf0 +53 (bpf*, disk*, rdisk*)      python3 last:{line}"
            )),
            "{plain}"
        );
        assert!(
            first[1]
                .to_plain()
                .starts_with("                     └ (deny file-read-data file-read-xattr file-write* (regex #\"^/dev/r?disk\")"),
            "{}",
            first[1].to_plain()
        );
        // The same rule again: named, not quoted.
        let again = render::watch_text(&due[1].line, false, 100);
        assert_eq!(again.len(), 1);
        assert!(
            again[0].to_plain().ends_with(&format!(
                "/dev/disk0                               ssh    last:{line}"
            )),
            "{}",
            again[0].to_plain()
        );
        let rest = bursts.take(None);
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].line.targets, vec!["/dev/bpf9".to_string()]);
        assert!(bursts.take(None).is_empty());
        assert_eq!(bursts.next_due(), None);
    }

    #[test]
    fn a_rule_is_read_up_to_where_it_closes() {
        let text = ";; x\n(deny mach-lookup ; why\n  (global-name \"a;b\")\n  (global-name \"c\"))\n(allow default)\n";
        assert_eq!(
            rule_at(text, 2).as_deref(),
            Some("(deny mach-lookup (global-name \"a;b\") (global-name \"c\"))")
        );
        assert_eq!(rule_at(text, 1), None);
        assert_eq!(rule_at(text, 5), None);
        assert_eq!(rule_at(text, 0), None);
        assert_eq!(rule_at(text, 99), None);
    }

    #[test]
    fn durations_and_times() {
        assert_eq!(duration("30s"), Some(30));
        assert_eq!(duration("15m"), Some(900));
        assert_eq!(duration("2h"), Some(7200));
        assert_eq!(duration("30d"), Some(KEEP_SECONDS));
        for bad in [
            "",
            "h",
            "0h",
            "31d",
            "1w",
            "-1h",
            "1.5h",
            "99999999d",
            "1 h",
        ] {
            assert_eq!(duration(bad), None, "{bad}");
        }
        assert_eq!(span(3600), "1h");
        assert_eq!(span(90), "90s");
        assert_eq!(
            timestamp_seconds("2026-12-24 03:30:25.562205+0000"),
            Some(1_798_083_025)
        );
        assert_eq!(
            timestamp_seconds("2026-12-23 19:30:25.000000-0800"),
            Some(1_798_083_025)
        );
        assert_eq!(timestamp_seconds("2026-12-24"), None);
    }

    #[test]
    fn the_predicate_takes_only_tag_characters() {
        assert_eq!(
            predicate(&["sv2:pat.s-work-".to_string()]).unwrap(),
            "sender == \"Sandbox\" AND eventMessage CONTAINS \"sv2:pat.s-work-\""
        );
        for bad in ["", "a\"b", "a\\b", "a b", "x' OR 1"] {
            assert!(predicate(&[bad.to_string()]).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_long_line_is_skipped_whole() {
        let long = "x".repeat(MAX_LOG_LINE + 10);
        let text = format!("a\n{long}\nb");
        let mut r = std::io::BufReader::new(text.as_bytes());
        let mut buf = Vec::new();
        assert_eq!(next_line(&mut r, &mut buf).unwrap(), Some(true));
        assert_eq!(buf, b"a");
        assert_eq!(next_line(&mut r, &mut buf).unwrap(), Some(false));
        assert_eq!(next_line(&mut r, &mut buf).unwrap(), Some(true));
        assert_eq!(buf, b"b");
        assert_eq!(next_line(&mut r, &mut buf).unwrap(), None);
    }

    #[test]
    fn the_self_test_finds_its_own_denial_and_no_other() {
        let tag = format!("sv2:pat-doctor-{LOAD_TEST_SESSION_ID}/unlisted");
        let e = |m: String| Event {
            timestamp: "2026-12-24 03:30:01.000000+0000".to_string(),
            message: m,
            mach: None,
        };
        let own = e(format!(
            "Sandbox: cat(42) deny(1) file-read-data /private/etc/hosts\n{tag}"
        ));
        let other = e(format!(
            "Sandbox: cat(43) deny(1) file-read-data /private/etc/hosts\n{tag}"
        ));
        let garbled = e(format!(
            "Sandbox: cat(42) deny(1) file-read-data /private/etc/hosts\nx\n{tag}"
        ));
        assert_eq!(
            self_test_found(&[other.clone(), own], "pat", 42),
            Some(true)
        );
        assert_eq!(
            self_test_found(std::slice::from_ref(&other), "pat", 42),
            None
        );
        assert_eq!(self_test_found(&[other, garbled], "pat", 42), Some(false));
        assert!(recorder::probe_profile().contains("(deny file-read-data (with message"));
    }

    #[test]
    fn an_untagged_session_is_one_from_before_the_tags() {
        let r = record(SID, 0, None, None);
        assert!(!untagged(&r));
        assert!(untagged(&Record {
            profile_version: Some(FIRST_TAGGED_VERSION - 1),
            ..r.clone()
        }));
        assert!(untagged(&Record {
            profile_version: None,
            ..r
        }));
    }
}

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
use sv2_common::policy::{last_part, rendered_policy, to_text, Kept, BUILTINS};
use sv2_common::{
    account_name, home_path, kept_policy_file, sandbox_profile_file, stamped_version,
    valid_session_id, workspace_path, Error, Obelus, LOAD_TEST_SESSION_ID, SANDBOX_PROFILE_STAMP,
    SANDBOX_PROFILE_VERSION, TAG_PREFIX,
};

use super::parse::{clean, denial, log_line, Denial, Event, LogLine, Source, MAX_LOG_LINE};
use super::store::{self, Saved, KEEP_SECONDS};
use super::suggest;
use super::{records, this_terminal, unix_now, Record};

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
    /// `sv2 audit`: the recent sessions.
    List,
    /// `sv2 audit --session ID`: one session's denials. ID may be the
    /// start of one.
    Session { id: String, all: bool },
    /// `sv2 audit [-p PROFILE] --last DURATION`: the denials of a time.
    Recent {
        profile: Option<String>,
        last: i64,
        all: bool,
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
    },
    /// `sv2 audit --session ID --save FILE [--all]`: one session's distinct
    /// denials, written to FILE for `sv2 policy check NAME --replay FILE`.
    Save {
        id: String,
        file: PathBuf,
        all: bool,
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
    /// Stopped at `MAX_EVENTS`.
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
fn next_line(r: &mut impl BufRead, buf: &mut Vec<u8>) -> std::io::Result<Option<bool>> {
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
    if let Some(stdout) = child.stdout.take() {
        let mut r = std::io::BufReader::new(stdout);
        let mut buf = Vec::new();
        while let Some(ok) = next_line(&mut r, &mut buf).map_err(|e| failed(e.to_string()))? {
            let line = String::from_utf8_lossy(&buf);
            match (ok, log_line(&line, false)) {
                (true, LogLine::Event(e)) => out.events.push(e),
                (true, LogLine::Other) => {}
                _ => out.not_understood += 1,
            }
            if out.events.len() >= MAX_EVENTS {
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
}

fn installed(host_user: &str, profile: &str) -> Installed {
    let text = std::fs::read_to_string(sandbox_profile_file(host_user, profile)).ok();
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
    }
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
        sorted.sort();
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
                });
                index.insert(key, self.groups.len() - 1);
                self.groups.len() - 1
            }
        };
        let g = &mut self.groups[at];
        g.count = g.count.saturating_add(d.count);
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

struct Ctx {
    user: String,
    home: PathBuf,
    logs: PathBuf,
    records: Vec<Record>,
    now: i64,
    known: Known,
    installed: HashMap<String, Installed>,
    warned: bool,
    /// `sv2 audit suggest` has said how to use what it prints.
    told_how: bool,
}

impl Ctx {
    fn open() -> Result<Ctx, Error> {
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
        let (records, _) = records(&home, &user);
        Ok(Ctx {
            user,
            home,
            logs,
            records,
            now,
            known: known(),
            installed: HashMap::new(),
            warned: false,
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
        let saved = ctx.load(&r.session);
        let running = r.running();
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
        let tags: Vec<(String, String)> = sessions
            .iter()
            .map(|r| (r.session.clone(), ctx.tag_of(&r.profile, &r.session)))
            .collect();
        for e in read.events {
            let mine: Vec<&String> = tags
                .iter()
                .filter(|(_, t)| e.message.contains(t.as_str()))
                .map(|(s, _)| s)
                .collect();
            if !mine.is_empty() {
                for s in mine {
                    new.entry(s.clone()).or_default().push(e.clone());
                }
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
    let done = match req {
        Request::List => list(&mut ctx),
        Request::Session { id, all } => session(&mut ctx, id, *all, Mode::Show),
        Request::Recent { profile, last, all } => {
            recent(&mut ctx, profile.as_deref(), *last, *all, Mode::Show)
        }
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
        } => watch(
            &mut ctx,
            profile.as_deref(),
            session.as_deref(),
            *every,
            *all,
        ),
        Request::Save { id, file, all } => save(&mut ctx, id, file, *all),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => crate::fail(&e),
    }
}

/// `YYYY-MM-DD HH:MM:SS` in local time.
fn local(seconds: i64) -> String {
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
fn timestamp_seconds(t: &str) -> Option<i64> {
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

/// `/dev/ttys003` as `ttys003`.
fn tty_name(r: &Record) -> String {
    r.tty.as_deref().map_or("-".to_string(), |t| {
        clean(t.strip_prefix("/dev/").unwrap_or(t))
    })
}

fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(3)).collect();
        out.push_str("...");
        out
    }
}

/// Whether a record is of a session of the terminal this runs in: the same
/// device and the same session leader.
fn of_this_terminal(r: &Record, tty: Option<&str>, leader: Option<i32>) -> bool {
    tty.is_some() && r.tty.as_deref() == tty && r.tty_session_leader == leader
}

/// The sessions to list: those of this terminal first, then the rest,
/// each newest first; at most `LISTED`, and how many more there are.
fn listed(records: &[Record], tty: Option<&str>, leader: Option<i32>) -> (Vec<Record>, usize) {
    let (mut mine, rest): (Vec<Record>, Vec<Record>) = records
        .iter()
        .cloned()
        .partition(|r| of_this_terminal(r, tty, leader));
    mine.extend(rest);
    let more = mine.len().saturating_sub(LISTED);
    mine.truncate(LISTED);
    (mine, more)
}

fn list(ctx: &mut Ctx) -> Result<(), Error> {
    let (tty, leader) = this_terminal();
    let (shown, more) = listed(&ctx.records, tty.as_deref(), leader);
    if shown.is_empty() {
        say!("sv2: no session records; sv2 writes one as each session starts");
        return Ok(());
    }
    let g = gather(ctx, &shown)?;
    say!(
        "  {:<8}  {:<19}  {:<7}  {:<16}  {:<8}  {:>7}  COMMAND",
        "SESSION",
        "STARTED",
        "STATE",
        "PROFILE",
        "TERMINAL",
        "DENIALS"
    );
    for r in &shown {
        let mark = if of_this_terminal(r, tty.as_deref(), leader) {
            "*"
        } else {
            " "
        };
        let state = if g.running.get(&r.session).copied().unwrap_or(false) {
            "running"
        } else {
            "ended"
        };
        let denials = if untagged(r) {
            "untagged".to_string()
        } else {
            let events = g.saved.get(&r.session).map_or(&[][..], |s| &s.events[..]);
            let v = View::of(events, &r.session, &ctx.user, &ctx.known);
            v.counts(false).0.to_string()
        };
        say!(
            "{mark} {:<8}  {:<19}  {:<7}  {:<16}  {:<8}  {:>7}  {}",
            &r.session[..8],
            local(r.started),
            state,
            r.profile,
            tty_name(r),
            denials,
            shorten(&clean(&r.command), 60)
        );
    }
    for (id, profile) in g.unrecorded.iter().take(LISTED) {
        let events = g.saved.get(id).map_or(&[][..], |s| &s.events[..]);
        let v = View::of(events, id, &ctx.user, &ctx.known);
        say!(
            "  {:<8}  {:<19}  {:<7}  {:<16}  {:<8}  {:>7}  (no record of this session)",
            &id[..8],
            "-",
            "-",
            profile,
            "-",
            v.counts(false).0
        );
    }
    if g.unrecorded.len() > LISTED {
        say!(
            "sv2: {} more sessions without a record are not listed",
            g.unrecorded.len() - LISTED
        );
    }
    if shown
        .iter()
        .any(|r| of_this_terminal(r, tty.as_deref(), leader))
    {
        say!("* a session of this terminal");
    }
    if more > 0 {
        say!(
            "sv2: {more} older session{} not listed; sv2 audit --session ID shows any one",
            if more == 1 { " is" } else { "s are" }
        );
    }
    say_not_understood(g.not_understood);
    if g.cut {
        say!("sv2: the log had more than {MAX_EVENTS} lines; the counts are of the first");
    }
    say!("sv2: DENIALS counts distinct denials, known noise left out; to see them: sv2 audit --session ID");
    Ok(())
}

fn say_not_understood(n: usize) {
    if n > 0 {
        say!(
            "sv2: {n} line{} of the log not understood, and not shown",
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

/// What is said of a session: its denials (`sv2 audit`), or rules for them
/// (`sv2 audit suggest`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Show,
    Suggest,
}

/// The lines about one session, and its denials, or rules for them. In
/// `Mode::Suggest` every line is a comment of a policy or a rule, so that
/// what is printed can be read as one.
#[allow(clippy::too_many_arguments)]
fn show_session(
    ctx: &mut Ctx,
    id: &str,
    profile: &str,
    record: Option<&Record>,
    running: Option<bool>,
    events: &[Event],
    all: bool,
    mode: Mode,
) {
    let c = if mode == Mode::Suggest { ";; " } else { "" };
    let (tty, leader) = this_terminal();
    let mut head = format!("{c}Session {id}, profile {profile}");
    if let Some(r) = record {
        head.push_str(&format!(", started {}", local(r.started)));
        head.push_str(match running {
            Some(true) => ", running",
            Some(false) => ", ended",
            None => "",
        });
        if r.tty.is_some() {
            head.push_str(&format!(", on {}", tty_name(r)));
        }
        if of_this_terminal(r, tty.as_deref(), leader) {
            head.push_str(" (this terminal)");
        }
    }
    say!("{head}");
    let policy = record.and_then(|r| r.policy.as_ref().map(|p| p.0.clone()));
    match record {
        Some(r) => {
            say!("{c}  command: {}", shorten(&clean(&r.command), 200));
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
    let user = ctx.user.clone();
    let now = ctx.installed(profile);
    let changed = changed(record, &now);
    if changed && record.is_some() {
        if now.version.is_none() {
            say!("{c}  The profile is gone, or its sandbox file cannot be read, so no rule is quoted by line.");
        } else {
            say!("{c}  The policy or the profile has changed since the session, so no rule is quoted by line.");
        }
    }
    let v = View::of(events, id, &user, &ctx.known);
    let (shown, hidden, total) = v.counts(all);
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
        if mode == Mode::Show {
            summary.push_str(&format!(
                " (--all shows {})",
                if hidden == 1 { "it" } else { "them" }
            ));
        }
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
    let mut groups: Vec<&Group> = v.groups.iter().filter(|g| all || !g.noise).collect();
    groups.sort_by(|a, b| a.first.cmp(&b.first));
    if mode == Mode::Suggest {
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
        return;
    }
    for g in groups {
        say!();
        let target = if g.target.is_empty() {
            String::new()
        } else {
            format!(" {}", shorten(&clean(&g.target), 400))
        };
        say!(
            "  {}{target}  (x{}{})",
            clean(&g.operation),
            g.count,
            if g.noise { ", known noise" } else { "" }
        );
        let mut by: Vec<String> = g.processes.iter().map(|p| clean(p)).collect();
        if g.more_processes {
            by.push("...".to_string());
        }
        say!("    by:     {}", by.join(", "));
        say!(
            "    rule:   {}",
            rule(&g.source, policy.as_deref(), changed, &now)
        );
        if let Some(r) = ctx.known.remedy(&g.operation, &g.target, profile) {
            say!("    remedy: {r}");
        }
        if let Some(why) = ctx.known.why_noise(&g.operation, &g.target) {
            say!("    noise:  {why}");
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

fn session(ctx: &mut Ctx, id: &str, all: bool, mode: Mode) -> Result<(), Error> {
    let id = resolve_session(ctx, id)?;
    if let Some(r) = ctx.record(&id).cloned() {
        let g = gather(ctx, std::slice::from_ref(&r))?;
        let events = g.saved.get(&id).map_or(&[][..], |s| &s.events[..]);
        show_session(
            ctx,
            &id,
            &r.profile,
            Some(&r),
            g.running.get(&id).copied(),
            events,
            all,
            mode,
        );
        say_not_understood(g.not_understood);
        return Ok(());
    }
    // No record: what was saved, and the last day of the log.
    let mut saved = ctx.load(&id);
    let needles = [format!("{TAG_PREFIX}{}-", ctx.user), format!("-{id}/")];
    let read = log_show(ctx.now - 86400, &needles)?;
    let tag_end = format!("-{id}/");
    let new: Vec<Event> = read
        .events
        .into_iter()
        .filter(|e| e.message.contains(&tag_end))
        .collect();
    ctx.save(&id, &mut saved, &new, None, None);
    let profile = saved
        .events
        .iter()
        .find_map(|e| denial(&e.message).filter(|d| d.tag.session == id))
        .map(|d| d.tag.profile);
    match profile {
        Some(p) => {
            let events = saved.events.clone();
            show_session(ctx, &id, &p, None, None, &events, all, mode);
        }
        None => say!("sv2: no record of session {id} and no tagged denial of it in the last day; a session started before sv2 tagged denials has neither: start it again, and sv2 audit will show what it is refused"),
    }
    say_not_understood(read.not_understood);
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
    let mut sessions: Vec<(String, String, Vec<Event>)> = Vec::new();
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
        let events: Vec<Event> = saved
            .events
            .into_iter()
            .filter(|e| timestamp_seconds(&e.timestamp).is_some_and(|t| t >= from))
            .collect();
        if !events.is_empty() {
            sessions.push((id, p, events));
        }
    }
    let started = |id: &str| ctx.record(id).map_or(i64::MAX, |r| r.started);
    sessions.sort_by_key(|(id, _, _)| std::cmp::Reverse(started(id)));
    let whose = match profile {
        Some(p) => format!("profile {p}"),
        None => "your sessions".to_string(),
    };
    if sessions.is_empty() {
        say!(
            "sv2: no tagged denials of {whose} in the last {}",
            span(last)
        );
    }
    for (i, (id, p, events)) in sessions.iter().enumerate() {
        if i > 0 {
            say!();
        }
        let record = ctx.record(id).cloned();
        let running = record.as_ref().map(Record::running);
        show_session(ctx, id, p, record.as_ref(), running, events, all, mode);
    }
    let old: Vec<&Record> = ctx
        .records
        .iter()
        .filter(|r| profile.is_none_or(|p| p == r.profile) && r.started >= from && untagged(r))
        .collect();
    if !old.is_empty() {
        say!("sv2: {} session{} of the time started before sv2 tagged denials, whose denials it cannot find; start them again", old.len(), if old.len() == 1 { "" } else { "s" });
    }
    say_not_understood(not_understood);
    if read.cut {
        say!("sv2: the log had more than {MAX_EVENTS} lines; this is the first of them");
    }
    Ok(())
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

/// A short name of the rule, for `watch`; for one of sv2's fixed denies,
/// which, as `sv2 audit --session` says, when the rules are as they were.
/// `again`: watch has quoted this rule before, so it names it only: its
/// line, without its text; the rule that closes the SSH ports is named so
/// each time.
fn rule_short(source: &Source, profile: &str, changed: bool, again: bool) -> String {
    match source {
        Source::Unlisted => "unlisted: no rule allowed it".to_string(),
        Source::Required(line) if again && !changed && !ssh_port_rule(*line) => {
            format!("required: last part, line {line}")
        }
        Source::Required(line) => {
            let mut s = "required: no policy can undo this, by design".to_string();
            if !changed {
                s.push_str(&required_rule(*line));
            }
            s
        }
        Source::Builtin { name, line } => {
            let reference = BUILTINS
                .iter()
                .find(|b| b.name == *name)
                .map_or(*name, |b| b.reference);
            format!("{reference}, line {line}")
        }
        Source::Policy(line) => format!("the policy of profile {profile}, rule {line}"),
    }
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
    fn said(&self) -> String {
        let whose = match self {
            Watched::Every => "of every session of yours".to_string(),
            Watched::Profile(p) => format!("of profile {p}"),
            Watched::Session(s) => format!("of session {}", &s[..s.len().min(8)]),
            Watched::Default { tty: Some(_), .. } => {
                "of the sessions of this terminal and of those started from now on".to_string()
            }
            Watched::Default { tty: None, .. } => "of the sessions started from now on".to_string(),
        };
        let others = if matches!(self, Watched::Default { .. }) {
            "; -p PROFILE or --every-session shows others"
        } else {
            ""
        };
        format!("sv2: each new denial {whose}, once a profile, until ^C{others}")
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

/// How long after the first denial of a burst `sv2 audit watch` waits for
/// more of it before it prints the burst's one line.
const BURST_WINDOW: std::time::Duration = std::time::Duration::from_secs(1);
/// How many names a burst's line lists of the rest of its targets.
const BURST_NAMES: usize = 6;

/// What makes denials one burst for watch: one process of one session
/// refused one operation by one rule, as zsh is refused a stat of each
/// /dev/disk* and /dev/bpf* as ttyname() looks for its terminal.
type BurstKey = (String, String, String, Source);

/// Denials watch shows on one line: those of one `BurstKey` that arrive
/// within `BURST_WINDOW` of the first, each target not shown before.
#[derive(Debug)]
struct Burst {
    key: BurstKey,
    first: std::time::Instant,
    /// The first denial's time, as watch shows it.
    when: String,
    profile: String,
    /// Whether the rules changed since the session started.
    changed: bool,
    targets: Vec<String>,
    remedies: Vec<String>,
}

/// The bursts watch has not printed yet, in the order they began.
#[derive(Debug, Default)]
struct Bursts {
    open: Vec<Burst>,
}

impl Bursts {
    /// Add a denial to its open burst, or begin one.
    #[allow(clippy::too_many_arguments)]
    fn add(
        &mut self,
        key: BurstKey,
        now: std::time::Instant,
        when: String,
        profile: &str,
        changed: bool,
        target: String,
        remedy: Option<String>,
    ) {
        let i = match self
            .open
            .iter()
            .position(|b| b.key == key && now.duration_since(b.first) < BURST_WINDOW)
        {
            Some(i) => i,
            None => {
                self.open.push(Burst {
                    key,
                    first: now,
                    when,
                    profile: profile.to_string(),
                    changed,
                    targets: Vec::new(),
                    remedies: Vec::new(),
                });
                self.open.len() - 1
            }
        };
        let b = &mut self.open[i];
        b.targets.push(target);
        if let Some(r) = remedy {
            if !b.remedies.contains(&r) {
                b.remedies.push(r);
            }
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

/// The name a target's file starts with, up to its first digit, with `*`
/// when there is more: `rdisk0s1` as `rdisk*`.
fn stem(name: &str) -> String {
    match name.find(|c: char| c.is_ascii_digit()) {
        Some(0) | None => name.to_string(),
        Some(i) => format!("{}*", &name[..i]),
    }
}

/// What a burst's line says after its first target: how many more, and
/// what they are. For paths, the directory they share and the stems of
/// the names in it (`and 53 more in /dev (bpf*, disk*, rdisk*)`); for
/// other targets, their names.
fn burst_rest(targets: &[String]) -> String {
    let more = targets.len().saturating_sub(1);
    if more == 0 {
        return String::new();
    }
    let listed = |names: Vec<String>| {
        let mut names = names;
        if names.len() > BURST_NAMES {
            names.truncate(BURST_NAMES);
            names.push("...".to_string());
        }
        names.join(", ")
    };
    if targets.iter().all(|t| t.starts_with('/')) {
        // The directory every target is in: what their parents share.
        let parts = |t: &str| -> Vec<String> {
            let mut p: Vec<String> = t
                .split('/')
                .filter(|c| !c.is_empty())
                .map(str::to_string)
                .collect();
            p.pop();
            p
        };
        let mut dir = parts(&targets[0]);
        for t in &targets[1..] {
            let p = parts(t);
            let n = dir.iter().zip(&p).take_while(|(a, b)| a == b).count();
            dir.truncate(n);
        }
        let mut stems: Vec<String> = Vec::new();
        for t in targets {
            let below: Vec<&str> = t
                .split('/')
                .filter(|c| !c.is_empty())
                .skip(dir.len())
                .collect();
            let Some(name) = below.first() else { continue };
            let mut s = shorten(&stem(name), 80);
            if below.len() > 1 && !s.ends_with('*') {
                s.push_str("/*");
            }
            if !stems.contains(&s) {
                stems.push(s);
            }
        }
        stems.sort();
        let dir = format!("/{}", dir.join("/"));
        return format!(
            " and {more} more in {} ({})",
            shorten(&dir, 200),
            listed(stems)
        );
    }
    let names = targets[1..].iter().map(|t| shorten(t, 80)).collect();
    format!(" and {more} more: {}", listed(names))
}

/// The line watch prints for a burst; then the remedy of each target that
/// has one. Names the rule only, without its text, when `quoted` holds it:
/// watch has quoted it before.
fn burst_lines(b: &Burst, quoted: &mut HashSet<Source>) -> Vec<String> {
    let (session, process, operation, source) = &b.key;
    let first = b.targets.first().map_or("", String::as_str);
    let target = if first.is_empty() {
        String::new()
    } else {
        format!(" {}", shorten(first, 400))
    };
    let rest = burst_rest(&b.targets);
    let said = rule_short(source, &b.profile, b.changed, quoted.contains(source));
    if !b.changed {
        quoted.insert(source.clone());
    }
    let mut lines = vec![format!(
        "{} {} {} {operation}{target}{rest}  by {process}; {said}",
        b.when,
        &session[..session.len().min(8)],
        b.profile,
    )];
    for r in &b.remedies {
        lines.push(format!("    remedy: {r}"));
    }
    lines
}

fn watch(
    ctx: &mut Ctx,
    profile: Option<&str>,
    session: Option<&str>,
    every: bool,
    all: bool,
) -> Result<(), Error> {
    let session = session.map(|s| resolve_session(ctx, s)).transpose()?;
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
    let mut child = Command::new(LOG)
        .args(["stream", "--style", "ndjson", "--predicate"])
        .arg(predicate(&needles)?)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| failed(e.to_string()))?;
    eprintln!("{}", watched.said());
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
    let mut saved: HashMap<String, Saved> = HashMap::new();
    // By session: whether it is shown, and whether the rules changed since
    // it started.
    let mut shown: HashMap<String, (bool, bool)> = HashMap::new();
    let mut not_understood = 0usize;
    let mut bursts = Bursts::default();
    let mut quoted: HashSet<Source> = HashSet::new();
    let mut out = std::io::stdout();
    let mut print = |due: Vec<Burst>, quoted: &mut HashSet<Source>| {
        for b in due {
            for l in burst_lines(&b, quoted) {
                let _ = writeln!(out, "{l}");
            }
        }
        let _ = out.flush();
    };
    let ended = loop {
        let now = std::time::Instant::now();
        print(bursts.take(Some(now)), &mut quoted);
        let got = match bursts.next_due() {
            Some(due) => match read.recv_timeout(due.saturating_duration_since(now)) {
                Ok(got) => got,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Ok(None),
            },
            None => read.recv().unwrap_or(Ok(None)),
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
                eprintln!("sv2: {not_understood} line(s) of the log not understood, and not shown");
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
            eprintln!("sv2: {not_understood} line(s) of the log not understood, and not shown");
            continue;
        };
        let id = d.tag.session.clone();
        // Saved, whether it is shown or not, as sv2 audit saves what it
        // reads of every session.
        if !saved.contains_key(&id) {
            let s = ctx.load(&id);
            saved.insert(id.clone(), s);
        }
        if let Some(mut s) = saved.remove(&id) {
            ctx.save(&id, &mut s, std::slice::from_ref(&e), None, None);
            saved.insert(id.clone(), s);
        }
        let (show, changed) = match shown.get(&id) {
            Some(v) => *v,
            None => {
                let record = ctx.record_now(&id).cloned();
                let show = watched.shows(&id, &d.tag.profile, record.as_ref());
                let now = ctx.installed(&d.tag.profile);
                let v = (show, changed(record.as_ref(), &now));
                ctx.keep_installed(&d.tag.profile, now);
                shown.insert(id.clone(), v);
                v
            }
        };
        if !show {
            continue;
        }
        let noise = ctx.known.noise(&d.operation, &d.target);
        let key = watch_key(&d);
        if (noise && !all) || seen.contains(&key) || seen.len() >= MAX_DISTINCT {
            continue;
        }
        seen.insert(key);
        let when = timestamp_seconds(&e.timestamp).map_or("-".to_string(), |t| {
            local(t).get(11..).unwrap_or("-").to_string()
        });
        bursts.add(
            (
                id,
                clean(&d.process),
                clean(&d.operation),
                d.tag.source.clone(),
            ),
            std::time::Instant::now(),
            when,
            &d.tag.profile,
            changed,
            clean(&d.target),
            ctx.known.remedy(&d.operation, &d.target, &d.tag.profile),
        );
    };
    print(bursts.take(None), &mut quoted);
    ended?;
    let status = child.wait().map_err(|e| failed(e.to_string()))?;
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
/// `sv2 policy check NAME --replay FILE`: what `sv2 audit --session ID`
/// shows, known noise left out unless `all`.
fn save(ctx: &mut Ctx, id: &str, file: &std::path::Path, all: bool) -> Result<(), Error> {
    let id = resolve_session(ctx, id)?;
    let record = ctx.record(&id).cloned();
    let (profile, events) = match &record {
        Some(r) if untagged(r) => {
            return Err(Error::new(
                format!("session {id} started before sv2 tagged denials, so sv2 audit cannot find them; start the session again, then save its denials"),
                Obelus("untagged parcel"),
            ))
        }
        Some(r) => {
            let mut g = gather(ctx, std::slice::from_ref(r))?;
            say_not_understood(g.not_understood);
            let events = g.saved.remove(&id).map(|s| s.events).unwrap_or_default();
            (r.profile.clone(), events)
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
            (profile, saved.events)
        }
    };
    let v = View::of(&events, &id, &ctx.user, &ctx.known);
    let kept: Vec<&Group> = v.groups.iter().filter(|g| all || !g.noise).collect();
    let noise = v.groups.len() - kept.len();
    let saved = super::denials::Denials {
        session: id.clone(),
        host_user: ctx.user.clone(),
        profile,
        policy: record.and_then(|r| r.policy.map(|p| p.0)),
        denials: kept
            .iter()
            .map(|g| super::denials::Denial {
                operation: g.operation.clone(),
                target: g.target.clone(),
                source: g.source.clone(),
                count: g.count,
            })
            .collect(),
    };
    super::denials::write(file, &saved)?;
    let n = saved.denials.len();
    let mut line = format!(
        "sv2: saved {n} distinct denial{} of session {id} to {}",
        if n == 1 { "" } else { "s" },
        clean(&file.display().to_string())
    );
    if noise > 0 {
        line.push_str(&format!(
            "; {noise} more {} known noise, left out (--all keeps {})",
            if noise == 1 { "is" } else { "are" },
            if noise == 1 { "it" } else { "them" }
        ));
    }
    say!("{line}");
    if v.over > 0 {
        say!(
            "sv2: {} more distinct denials are not saved (at most {MAX_DISTINCT})",
            v.over
        );
    }
    let own = saved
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

/// The file the self-test is refused: one every Mac has, readable by all.
const SELF_TEST_FILE: &str = "/private/etc/hosts";

/// A profile loaded only to test it (the nil session ID, which `sv2 audit`
/// leaves out) whose one deny refuses a read of `SELF_TEST_FILE`, with the
/// tag.
fn self_test_profile() -> String {
    format!(
        "(version 1)\n(allow default)\n(deny file-read-data {} (literal \"{SELF_TEST_FILE}\"))\n",
        sv2_common::deny_message("unlisted")
    )
}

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
                && d.target == SELF_TEST_FILE
        });
        if ok {
            return Some(true);
        }
    }
    seen.then_some(false)
}

/// `sv2 doctor`'s self-test: a denial made under `sandbox-exec`, as the
/// host user, with a tag, is found in the system log and parsed.
pub fn self_test() -> Result<(), Error> {
    let (_, user) = crate::repair::current_user()?;
    let start = unix_now() - 5;
    let child = Command::new("/usr/bin/sandbox-exec")
        .args(sv2_common::tag_params(
            &user,
            "doctor",
            LOAD_TEST_SESSION_ID,
        ))
        .arg("-p")
        .arg(self_test_profile())
        .args(["/bin/cat", SELF_TEST_FILE])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let mut child = child.map_err(|e| {
        Error::new(
            format!("cannot run sandbox-exec: {e}"),
            Obelus("bashful harpsichord"),
        )
    })?;
    let pid = child.id();
    let status = child.wait().map_err(|e| {
        Error::new(
            format!("cannot run sandbox-exec: {e}"),
            Obelus("sulky tuningfork"),
        )
    })?;
    if status.success() {
        return Err(Error::new(
            "a read the test profile denies was not refused",
            Obelus("lenient turnstile"),
        ));
    }
    let needle = sv2_common::session_tag(&user, "doctor", LOAD_TEST_SESSION_ID);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        let read = log_show(start, &[format!("{TAG_PREFIX}{needle}/")])?;
        match self_test_found(&read.events, &user, pid) {
            Some(true) => return Ok(()),
            Some(false) => {
                return Err(Error::new(
                    "the test denial is in the system log, and sv2 audit does not understand the log format",
                    Obelus("baffled cartographer"),
                ))
            }
            None if std::time::Instant::now() >= deadline => {
                return Err(Error::new(
                    "the test denial did not reach the system log within 15 seconds, so sv2 audit cannot read this Mac's log format",
                    Obelus("dawdling courier"),
                ))
            }
            None => std::thread::sleep(std::time::Duration::from_millis(500)),
        }
    }
}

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
        }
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
    fn the_sessions_of_this_terminal_come_first_and_the_list_is_capped() {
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
        let (shown, more) = listed(&records, Some("/dev/ttys003"), Some(80));
        assert_eq!(more, 10);
        assert_eq!(shown.len(), LISTED);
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
        let (shown, _) = listed(&records, None, None);
        assert_eq!(shown[0].session, id(0));
    }

    #[test]
    fn a_rule_is_quoted_only_while_the_rules_are_as_they_were() {
        let r = record(SID, 0, None, None);
        let same = Installed {
            version: Some(SANDBOX_PROFILE_VERSION),
            policy: Some(("sv2/default".to_string(), 7)),
            kept: None,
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
        };
        assert!(!changed(Some(&r), &now));
        assert!(changed(None, &now));
        let older = Record {
            profile_version: Some(SANDBOX_PROFILE_VERSION - 1),
            ..r.clone()
        };
        assert!(changed(Some(&older), &now));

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
        assert!(rule(&Source::Required(ssh), None, false, &now)
            .ends_with("(the rule that closes this Mac's SSH ports)"));
        // sv2 audit watch says the same of it, each time.
        let ssh_said =
            "required: no policy can undo this, by design (the rule that closes this Mac's SSH ports)";
        assert_eq!(
            rule_short(&Source::Required(ssh), "work", false, false),
            ssh_said
        );
        assert_eq!(
            rule_short(&Source::Required(ssh), "work", false, true),
            ssh_said
        );
        assert!(
            rule_short(&Source::Required(keychains), "work", false, false)
                .ends_with("(deny file-read* (subpath \"/Library/Keychains\"))")
        );
        // Quoted before: named only.
        assert_eq!(
            rule_short(&Source::Required(keychains), "work", false, true),
            format!("required: last part, line {keychains}")
        );
        assert_eq!(
            rule_short(&Source::Required(ssh), "work", true, false),
            "required: no policy can undo this, by design"
        );
        assert_eq!(
            rule_short(&Source::Required(keychains), "work", true, true),
            "required: no policy can undo this, by design"
        );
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
        assert!(watched
            .said()
            .contains("of the sessions of this terminal and of those started from now on"));
        assert!(watched.said().contains("-p PROFILE or --every-session"));
        let no_tty = Watched::Default {
            tty: None,
            leader: None,
            before,
        };
        assert!(!no_tty.shows("A", "work", Some(&mine)));
        assert!(no_tty.shows("B", "work", Some(&new)));
        assert!(!no_tty.shows("F", "work", Some(&same_second)));
        assert!(no_tty
            .said()
            .contains("of the sessions started from now on"));
        assert!(Watched::Every.shows("C", "work", Some(&other)));
        assert!(Watched::Every.shows("E", "work", None));
        assert!(Watched::Profile("work".into()).shows("C", "work", None));
        assert!(!Watched::Profile("home".into()).shows("C", "work", Some(&other)));
        assert!(Watched::Session("C".into()).shows("C", "work", Some(&other)));
        assert!(!Watched::Session("C".into()).shows("B", "work", Some(&new)));
        assert!(!Watched::Every.said().contains("--every-session"));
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

    /// The /dev targets zsh is refused as ttyname() looks for its
    /// terminal: 54 in one burst.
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
        let mut bursts = Bursts::default();
        let add = |b: &mut Bursts, k: BurstKey, ms: u64, target: &str| {
            b.add(
                k,
                t0 + std::time::Duration::from_millis(ms),
                "06:00:00".to_string(),
                "work",
                false,
                target.to_string(),
                None,
            );
        };
        for (i, t) in dev_burst().iter().enumerate() {
            add(
                &mut bursts,
                key("zsh", "file-read-metadata"),
                i as u64 * 10,
                t,
            );
            if i == 2 {
                // Another process's denial in the midst: a burst of its own.
                add(
                    &mut bursts,
                    key("ssh", "file-read-metadata"),
                    25,
                    "/dev/disk0",
                );
            }
        }
        // Past the window: the next one begins a burst of its own.
        add(
            &mut bursts,
            key("zsh", "file-read-metadata"),
            1500,
            "/dev/bpf9",
        );
        assert!(bursts
            .take(Some(t0 + std::time::Duration::from_millis(900)))
            .is_empty());
        assert_eq!(bursts.next_due(), Some(t0 + BURST_WINDOW),);
        let due = bursts.take(Some(t0 + std::time::Duration::from_millis(1100)));
        assert_eq!(due.len(), 2);
        assert_eq!(due[0].targets.len(), 54);
        assert_eq!(due[1].key.1, "ssh");
        let mut quoted = HashSet::new();
        let first = burst_lines(&due[0], &mut quoted);
        assert_eq!(first.len(), 1);
        assert!(
            first[0].starts_with(&format!(
                "06:00:00 0A1B2C3D work file-read-metadata /dev/bpf0 and 53 more in /dev (bpf*, disk*, rdisk*)  by zsh; required: no policy can undo this, by design; line {line} of its last part: (deny file-read* file-write* (regex #\"^/dev/r?disk\")"
            )),
            "{}",
            first[0]
        );
        // The same rule again: named, not quoted.
        assert_eq!(
            burst_lines(&due[1], &mut quoted),
            vec![format!(
                "06:00:00 0A1B2C3D work file-read-metadata /dev/disk0  by ssh; required: last part, line {line}"
            )]
        );
        let rest = bursts.take(None);
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].targets, vec!["/dev/bpf9".to_string()]);
        assert!(bursts.take(None).is_empty());
        assert_eq!(bursts.next_due(), None);
    }

    #[test]
    fn a_burst_says_what_the_rest_of_its_targets_are() {
        let s = |t: &[&str]| burst_rest(&t.iter().map(|t| t.to_string()).collect::<Vec<_>>());
        assert_eq!(s(&["/dev/bpf0"]), "");
        assert_eq!(s(&[]), "");
        assert_eq!(s(&["/dev/bpf0", "/dev/bpf1"]), " and 1 more in /dev (bpf*)");
        assert_eq!(
            s(&["/a/b/x1", "/a/c/y", "/a/c/d/z"]),
            " and 2 more in /a (b/*, c/*)"
        );
        assert_eq!(s(&["/x", "/y2"]), " and 1 more in / (x, y*)");
        assert_eq!(s(&["/dev/9", "/dev/null"]), " and 1 more in /dev (9, null)");
        assert_eq!(
            s(&["com.apple.a", "com.apple.b", "*:22"]),
            " and 2 more: com.apple.b, *:22"
        );
        let many: Vec<String> = (0..9)
            .map(|n| format!("/t/{}{n}", char::from(b'a' + n)))
            .collect();
        assert_eq!(
            burst_rest(&many),
            " and 8 more in /t (a*, b*, c*, d*, e*, f*, ...)"
        );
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
        assert!(self_test_profile().contains("(deny file-read-data (with message"));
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

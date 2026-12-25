//! How `sv2 audit` lays out what it found: the list of sessions, one
//! session's denials grouped by what the user can do about them, the lines
//! of `sv2 audit watch`, and the JSON of each (`--json`, and the file of
//! `--save`).
//!
//! Everything here is a function of what it is given: show.rs reads the
//! log and the records, works out each rule, and hands the result over.
//! The text is in pieces with their looks (report::Text), so the same
//! lines are printed with color on a terminal and without it in a pipe
//! (color.rs decides). Whatever came from a session (a target, a process
//! name, a command) is shown through `clean`, and written to JSON through
//! json::quoted.

use crate::report::{Look, Text};

use super::json::{local_time, log_time, Value};
use super::parse::{clean, Source};
use super::store::Stop;
use super::NoRecorder;

/// The version of the file `--save` writes, and of `--session --json`.
pub const DENIALS_VERSION: u64 = 2;
/// The version of `sv2 audit --json` and of `sv2 audit watch --json`.
pub const SESSIONS_VERSION: u64 = 1;
pub const WATCH_VERSION: u64 = 1;

/// How far apart, in milliseconds, denials of one rule, process and
/// operation may begin to be one line of `sv2 audit --session`.
pub const FOLD_MILLIS: i64 = 1000;
/// How many names a folded line lists of the rest of its targets.
const FOLD_NAMES: usize = 6;
/// The widest a terminal is taken to be when output is not one.
pub const DEFAULT_WIDTH: usize = 100;

// ---------------------------------------------------------------------------
// The rule that refused
// ---------------------------------------------------------------------------

/// What a user can do about a denial: whom the rule that refused it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// No rule allowed it: a rule in the user's policy can.
    Unlisted,
    /// No rule allowed it, and its target is on sv2's danger list
    /// (suggest::danger): a rule could allow it, and should not.
    Dangerous,
    /// A deny of a built-in, on purpose.
    Builtin,
    /// A deny of the user's own policy.
    Policy,
    /// One of sv2's fixed denies: no policy can undo it.
    Required,
}

impl Kind {
    pub fn of(source: &Source) -> Kind {
        match source {
            Source::Unlisted => Kind::Unlisted,
            Source::Builtin { .. } => Kind::Builtin,
            Source::Policy(_) => Kind::Policy,
            Source::Required(_) => Kind::Required,
        }
    }

    fn word(self) -> &'static str {
        match self {
            // The kind of the rule that refused it, as the tag names it.
            Kind::Unlisted | Kind::Dangerous => "unlisted",
            Kind::Builtin => "builtin",
            Kind::Policy => "policy",
            Kind::Required => "required",
        }
    }

    /// The look of its title and mark: green, yellow or red.
    fn look(self) -> Look {
        match self {
            Kind::Unlisted => Look::GoodBold,
            Kind::Dangerous | Kind::Builtin | Kind::Policy => Look::WarnBold,
            Kind::Required => Look::BadBold,
        }
    }

    /// The mark of `sv2 audit watch`.
    fn mark(self) -> &'static str {
        match self {
            Kind::Unlisted => "+",
            Kind::Dangerous => "!",
            Kind::Builtin | Kind::Policy => "~",
            Kind::Required => "×",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Kind::Unlisted => "Could be allowed by a rule in your policy",
            Kind::Dangerous => "Best left denied: on sv2's danger list",
            Kind::Builtin => "Refused on purpose by a built-in",
            Kind::Policy => "Refused on purpose by your policy",
            Kind::Required => "Can't be undone by any policy, by design",
        }
    }
}

/// What is said of the rule that refused a denial.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub kind: Kind,
    /// Its short name: `last:50`, `basic-read:20`, `policy:2`, `unlisted`;
    /// without the line (`last`) when the rules have changed since.
    pub short: String,
    /// `last`, for one of sv2's fixed denies.
    pub part: Option<&'static str>,
    /// The built-in it is a deny of: `sv2/component/basic-read`.
    pub component: Option<String>,
    pub line: Option<u32>,
    /// Its text, on one line, when the rules are as they were.
    pub text: Option<String>,
    /// What else is known of it: that it closes this Mac's SSH ports, or
    /// where the user wrote it.
    pub note: Option<String>,
    /// The rule that closes this Mac's SSH ports.
    pub ssh: bool,
}

impl Rule {
    pub fn unlisted() -> Rule {
        Rule {
            kind: Kind::Unlisted,
            short: "unlisted".to_string(),
            part: None,
            component: None,
            line: None,
            text: None,
            note: None,
            ssh: false,
        }
    }

    fn json(&self) -> Value {
        let mut f = vec![("kind", Value::text(self.kind.word()))];
        if let Some(p) = self.part {
            f.push(("part", Value::text(p)));
        }
        if let Some(c) = &self.component {
            f.push(("component", Value::text(c.as_str())));
        }
        if let Some(l) = self.line {
            f.push(("line", Value::Number(u64::from(l))));
        }
        if let Some(t) = &self.text {
            f.push(("text", Value::text(t.as_str())));
        }
        if let Some(n) = &self.note {
            f.push(("note", Value::text(n.as_str())));
        }
        Value::Object(f)
    }

    /// What `sv2 audit watch` names it by.
    fn watch_name(&self) -> String {
        if self.ssh {
            self.note.clone().unwrap_or_else(|| self.short.clone())
        } else {
            self.short.clone()
        }
    }
}

// ---------------------------------------------------------------------------
// A session's denials
// ---------------------------------------------------------------------------

/// One distinct denial: one operation on one target, refused by one rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Denial {
    pub operation: String,
    pub target: String,
    pub source: Source,
    pub count: u64,
    pub processes: Vec<String>,
    pub more_processes: bool,
    /// As the log writes a time.
    pub first_seen: String,
    pub last_seen: String,
    pub rule: Rule,
    pub remedy: Option<String>,
    /// Why it is known noise, when it is (shown only with --all).
    pub noise: Option<String>,
}

/// Why the rules are named and not quoted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Changed {
    /// sv2 has no record of the session.
    NoRecord,
    /// The profile was removed: its sandbox file is not there.
    ProfileRemoved,
    /// The profile's sandbox file cannot be read.
    ProfileUnreadable,
    /// The policy or the profile has changed since the session.
    Policy,
}

/// What is known of a session, and its distinct denials: what `sv2 audit
/// --session` shows and `--json` and `--save` write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub session: String,
    pub host_user: String,
    pub profile: String,
    pub policy: Option<String>,
    pub changed: Option<Changed>,
    /// Seconds since the epoch.
    pub started: Option<i64>,
    pub running: Option<bool>,
    /// When it was first seen ended.
    pub ended: Option<i64>,
    /// `ttys004`.
    pub terminal: Option<String>,
    /// The words of the command sv2 was given, after its own name.
    pub command: Option<Vec<String>>,
    /// What it was for, when it is one of sv2's own sessions
    /// (audit::own_kind): `unpack home`.
    pub own: Option<String>,
    /// It started before sv2 tagged denials: they cannot be found.
    pub untagged: bool,
    /// It had no recorder, and why (`--audit-recorder=off`, or no
    /// administrator): what is shown is what macOS kept in its log.
    pub no_recorder: Option<NoRecorder>,
    /// Its recording stopped at this time, before the session's end, and
    /// why: denials after it are missing.
    pub stopped: Option<(i64, Stop)>,
    /// Lines of its saved log that sv2 does not understand.
    pub unreadable: usize,
    pub reports: u64,
    pub hidden_noise: usize,
    pub not_understood: usize,
    /// Distinct denials past the most that are kept.
    pub over: usize,
    /// The directories of the workspace it could write, from its record:
    /// for `sv2 policy check --replay`. None when the record has none.
    pub writes: Option<Vec<String>>,
    /// In the order they were first seen.
    pub denials: Vec<Denial>,
}

impl Session {
    fn state(&self) -> Option<&'static str> {
        self.running.map(|r| if r { "running" } else { "ended" })
    }

    /// Version 2 of the file of denials (denials.rs): version 1's keys,
    /// and what else `sv2 audit --session` knows.
    pub fn json(&self) -> Value {
        let at = |t: Option<i64>| {
            t.and_then(|t| local_time(t, None))
                .map_or(Value::Null, Value::Text)
        };
        let denials = self
            .denials
            .iter()
            .map(|d| {
                let mut f = vec![
                    ("operation", Value::text(d.operation.as_str())),
                    ("target", Value::text(d.target.as_str())),
                    ("source", Value::text(d.source.text())),
                    ("count", Value::Number(d.count)),
                    ("processes", Value::texts(&d.processes)),
                    ("first-seen", Value::maybe(log_time(&d.first_seen))),
                    ("last-seen", Value::maybe(log_time(&d.last_seen))),
                    ("allowable", Value::Bool(d.rule.kind == Kind::Unlisted)),
                    ("rule", d.rule.json()),
                ];
                if let (Kind::Dangerous, Some(why)) = (d.rule.kind, &d.rule.note) {
                    f.push(("danger", Value::text(why.as_str())));
                }
                if let Some(r) = &d.remedy {
                    f.push(("remedy", Value::text(r.as_str())));
                }
                if d.noise.is_some() {
                    f.push(("noise", Value::Bool(true)));
                }
                Value::Object(f)
            })
            .collect();
        let mut top = vec![
            ("sv2-denials", Value::Number(DENIALS_VERSION)),
            ("session", Value::text(self.session.as_str())),
            ("host-user", Value::text(self.host_user.as_str())),
            ("profile", Value::text(self.profile.as_str())),
            ("policy", Value::maybe(self.policy.clone())),
            ("policy-changed", Value::Bool(self.changed.is_some())),
            ("started", at(self.started)),
            ("state", Value::maybe(self.state())),
            ("ended", at(self.ended)),
            ("terminal", Value::maybe(self.terminal.clone())),
            (
                "command",
                self.command
                    .as_ref()
                    .map_or(Value::Null, |c| Value::texts(c)),
            ),
            ("reports", Value::Number(self.reports)),
            ("hidden-noise", Value::Number(self.hidden_noise as u64)),
            ("not-understood", Value::Number(self.not_understood as u64)),
        ];
        if let Some(k) = &self.own {
            top.push(("sv2-itself", Value::text(k.as_str())));
        }
        if let Some(n) = self.no_recorder {
            top.push((RECORDER_KEY, Value::text(n.word())));
        }
        if let Some((at, why)) = self.stopped {
            top.push((STOPPED_KEY, stopped_json(at, why)));
        }
        if self.unreadable > 0 {
            top.push(("unreadable-lines", Value::Number(self.unreadable as u64)));
        }
        if let Some(w) = &self.writes {
            top.push(("write-dirs", Value::texts(w)));
        }
        top.push(("denials", Value::List(denials)));
        Value::Object(top)
    }
}

/// The key `--json` has for a session that had no recorder, whose value
/// says why (`NoRecorder::word`); and what the text says of it.
pub const RECORDER_KEY: &str = "recorder";

/// What is said of a session that had no recorder.
pub fn not_recorded(why: NoRecorder) -> &'static str {
    match why {
        NoRecorder::Off => {
            "not recorded (audit-recorder=off): this is only what macOS kept of the session"
        }
        NoRecorder::NotAdmin => {
            "not recorded (you were not an administrator then): this is only what macOS kept of the session"
        }
    }
}

/// The key `--json` has for a session whose recording stopped early.
pub const STOPPED_KEY: &str = "recording-stopped";

/// `{"at": TIME, "why": WORD}`.
fn stopped_json(at: i64, why: Stop) -> Value {
    Value::Object(vec![
        ("at", local_time(at, None).map_or(Value::Null, Value::Text)),
        ("why", Value::text(why.word())),
    ])
}

/// What is said of a session whose recording stopped at `at`, and why.
pub fn stopped_text(at: i64, why: Stop, now: i64) -> String {
    format!(
        "recording stopped at {} ({}): later denials are missing",
        when(at, now),
        why.text()
    )
}

/// What the command column, or line, says of one of sv2's own sessions.
pub fn own_text(kind: &str) -> String {
    format!("sv2 itself: {}", clean(kind))
}

/// One line of a session's denials: one denial, or several of one rule,
/// process and operation that began within `FOLD_MILLIS`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row<'a> {
    pub first: &'a Denial,
    pub targets: Vec<&'a str>,
    pub count: u64,
}

/// The rows of `denials`, by what the user can do (`Kind`); in each, the
/// operations in the order each was first seen, and of one operation the
/// most frequent first. A denial no rule allowed is never folded: each is
/// something a rule could allow.
pub fn rows<'a>(denials: &'a [Denial], millis: impl Fn(&str) -> Option<i64>) -> Vec<Row<'a>> {
    let mut rows: Vec<(Row<'a>, Option<i64>)> = Vec::new();
    for d in denials {
        let at = millis(&d.first_seen);
        let fold = (d.rule.kind != Kind::Unlisted)
            .then(|| {
                rows.iter().position(|(r, start)| {
                    r.first.operation == d.operation
                        && r.first.source == d.source
                        && r.first.processes == d.processes
                        && r.first.remedy == d.remedy
                        && r.first.noise.is_some() == d.noise.is_some()
                        && matches!((start, at), (Some(s), Some(a)) if (a - s).abs() <= FOLD_MILLIS)
                })
            })
            .flatten();
        match fold {
            Some(i) => {
                rows[i].0.targets.push(&d.target);
                rows[i].0.count = rows[i].0.count.saturating_add(d.count);
            }
            None => rows.push((
                Row {
                    first: d,
                    targets: vec![&d.target],
                    count: d.count,
                },
                at,
            )),
        }
    }
    let mut first_op: Vec<&str> = Vec::new();
    for (r, _) in &rows {
        if !first_op.contains(&r.first.operation.as_str()) {
            first_op.push(&r.first.operation);
        }
    }
    let mut rows: Vec<Row<'a>> = rows.into_iter().map(|(r, _)| r).collect();
    rows.sort_by_key(|r| {
        (
            r.first.rule.kind,
            first_op.iter().position(|o| *o == r.first.operation),
            std::cmp::Reverse(r.count),
        )
    });
    rows
}

/// `1,014`.
pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// At most `max` characters of `s`, with `…` at the end when cut.
pub fn cut(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// `s` padded with spaces to `width` characters.
fn pad(s: &str, width: usize) -> String {
    let n = s.chars().count();
    format!("{s}{}", " ".repeat(width.saturating_sub(n)))
}

/// A rule's text in at most `max` characters: its first forms, then ` …)`.
pub fn fit_rule(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    // The forms at the top level of the rule: `(deny`, its operations,
    // then each filter, whole.
    let inner = text.strip_prefix('(').and_then(|t| t.strip_suffix(')'));
    let Some(inner) = inner else {
        return cut(text, max);
    };
    let mut parts: Vec<String> = Vec::new();
    let (mut depth, mut in_string, mut word) = (0i32, false, String::new());
    let mut prev = '\0';
    for c in inner.chars() {
        if c == '"' && prev != '\\' {
            in_string = !in_string;
        }
        if !in_string {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
        }
        if c == ' ' && depth == 0 && !in_string {
            if !word.is_empty() {
                parts.push(std::mem::take(&mut word));
            }
        } else {
            word.push(c);
        }
        prev = c;
    }
    if !word.is_empty() {
        parts.push(word);
    }
    let mut out = "(".to_string();
    for (i, p) in parts.iter().enumerate() {
        let next = if i == 0 { p.clone() } else { format!(" {p}") };
        if i > 0 && out.chars().count() + next.chars().count() + 3 > max {
            out.push_str(" …)");
            return out;
        }
        out.push_str(&next);
    }
    cut(text, max)
}

/// The name a target's file starts with, up to its first digit, with `*`
/// when there is more: `rdisk0s1` as `rdisk*`.
fn stem(name: &str) -> String {
    match name.find(|c: char| c.is_ascii_digit()) {
        Some(0) | None => name.to_string(),
        Some(i) => format!("{}*", &name[..i]),
    }
}

/// The targets of a folded line: the first, then how many more and what
/// they are (`/dev/rdisk0 +53 (bpf*, disk*, rdisk*)`). For paths, the
/// stems of the names in the directory they share, which is named when it
/// is not the first one's; for other targets, their names.
pub fn folded(targets: &[&str]) -> String {
    let Some(first) = targets.first() else {
        return String::new();
    };
    let first = cut(&clean(first), 400);
    let more = targets.len() - 1;
    if more == 0 {
        return first;
    }
    let listed = |mut names: Vec<String>| {
        if names.len() > FOLD_NAMES {
            names.truncate(FOLD_NAMES);
            names.push("…".to_string());
        }
        names.join(", ")
    };
    if !targets.iter().all(|t| t.starts_with('/')) {
        let names = targets[1..].iter().map(|t| cut(&clean(t), 80)).collect();
        return format!("{first} +{more} ({})", listed(names));
    }
    let parts = |t: &str| -> Vec<String> {
        let mut p: Vec<String> = t
            .split('/')
            .filter(|c| !c.is_empty())
            .map(str::to_string)
            .collect();
        p.pop();
        p
    };
    let mut dir = parts(targets[0]);
    let first_dir = dir.clone();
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
        let mut s = cut(&stem(&clean(name)), 80);
        if below.len() > 1 && !s.ends_with('*') {
            s.push_str("/*");
        }
        if !stems.contains(&s) {
            stems.push(s);
        }
    }
    stems.sort();
    let place = if dir == first_dir {
        String::new()
    } else {
        format!(" in {}", cut(&clean(&format!("/{}", dir.join("/"))), 200))
    };
    format!("{first} +{more}{place} ({})", listed(stems))
}

/// The targets of a row of `sv2 audit --session`: up to three by name.
fn row_targets(targets: &[&str]) -> String {
    if targets.len() <= 3 {
        targets
            .iter()
            .map(|t| cut(&clean(t), 400))
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        folded(targets)
    }
}

fn processes(d: &Denial) -> String {
    let mut by: Vec<String> = d.processes.iter().map(|p| clean(p)).collect();
    if d.more_processes {
        by.push("…".to_string());
    }
    by.join(", ")
}

/// `HH:MM:SS` of `seconds`, today; else `YYYY-MM-DD HH:MM:SS`.
pub fn when(seconds: i64, now: i64) -> String {
    let t = super::show::local(seconds);
    if t.get(..10) == super::show::local(now).get(..10) {
        t.get(11..).unwrap_or("-").to_string()
    } else {
        t
    }
}

/// The text of `sv2 audit --session`.
pub fn session_text(s: &Session, now: i64, width: usize) -> Vec<Text> {
    let mut out = Vec::new();
    let mut head = Text::new().bold(&s.session[..s.session.len().min(8)]);
    head = head.plain(format!(" · {}", s.profile));
    if let Some(t) = s.started {
        head = head.plain(format!(" · {}", when(t, now)));
        if let Some(state) = s.state() {
            head = head.plain(" ").dim(format!("({state})"));
        }
    }
    if let Some(t) = &s.terminal {
        head = head.plain(format!(" · {}", clean(t)));
    }
    if let Some(p) = &s.policy {
        head = head.plain(format!(" · {}", clean(p)));
    }
    out.push(head);
    if let Some(k) = &s.own {
        out.push(Text::new().dim(own_text(k)));
    }
    if let Some(c) = &s.command {
        out.push(Text::new().dim(cut(&clean(&shell_words(c)), 400)));
    }
    if s.untagged {
        out.push(Text::new().add(
            Look::Warn,
            "! this session started before sv2 tagged denials, so sv2 audit cannot find them: start it again",
        ));
        return out;
    }
    if let Some(n) = s.no_recorder {
        out.push(Text::new().add(Look::Warn, format!("! {}", not_recorded(n))));
    }
    if let Some((at, why)) = s.stopped {
        out.push(Text::new().add(Look::Warn, format!("! {}", stopped_text(at, why, now))));
    }
    let warning = match s.changed {
        None => None,
        Some(Changed::NoRecord) => Some("sv2 has no record of this session"),
        Some(Changed::ProfileRemoved) => Some("the profile was removed since this session"),
        Some(Changed::ProfileUnreadable) => Some("the profile's sandbox file cannot be read"),
        Some(Changed::Policy) => Some("the policy has changed since this session"),
    };
    if let Some(w) = warning {
        out.push(Text::new().add(
            Look::Warn,
            format!("! {w}: rules are named, not quoted by line"),
        ));
    }
    let rows = rows(&s.denials, super::json::log_millis);
    let mut kind = None;
    for r in &rows {
        let k = r.first.rule.kind;
        if kind != Some(k) {
            kind = Some(k);
            let n = rows.iter().filter(|o| o.first.rule.kind == k).count();
            out.push(Text::new());
            let mut title = Text::new().add(k.look(), format!("{} ({n})", k.title()));
            if k == Kind::Unlisted {
                title = title.plain("   ").dim("sv2 audit suggest");
            }
            out.push(title);
        }
        out.extend(row_text(r, width));
    }
    if rows.is_empty() {
        out.push(Text::new());
        out.push(Text::new().dim("nothing refused"));
    }
    out.push(Text::new());
    let mut foot = vec![format!(
        "{} report{}",
        thousands(s.reports),
        if s.reports == 1 { "" } else { "s" }
    )];
    if s.hidden_noise > 0 {
        foot.push(format!(
            "{} known-noise denial{} hidden (--all shows them)",
            s.hidden_noise,
            if s.hidden_noise == 1 { "" } else { "s" }
        ));
    }
    let shown_noise = s.denials.iter().filter(|d| d.noise.is_some()).count();
    if shown_noise > 0 {
        foot.push(format!("{shown_noise} known noise shown"));
    }
    if s.not_understood > 0 {
        foot.push(format!(
            "{} line{} of the log not understood, not shown",
            s.not_understood,
            if s.not_understood == 1 { "" } else { "s" }
        ));
    }
    if s.unreadable > 0 {
        foot.push(format!(
            "{} line{} of its saved log not understood (written by a newer sv2?)",
            s.unreadable,
            if s.unreadable == 1 { "" } else { "s" }
        ));
    }
    if s.over > 0 {
        foot.push(format!("{} more distinct denials not shown", s.over));
    }
    out.push(Text::new().dim(foot.join(" · ")));
    out
}

/// Where the line under a row starts.
const UNDER: &str = "          ";

fn row_text(r: &Row<'_>, width: usize) -> Vec<Text> {
    let d = r.first;
    let count = format!("{:>6}", thousands(r.count));
    let mut line = Text::new().plain("  ");
    line = if r.count >= 10 {
        line.bold(count)
    } else {
        line.plain(count)
    };
    line = line.plain(format!("  {} ", pad(&clean(&d.operation), 18)));
    let targets = row_targets(&r.targets);
    let by = processes(d);
    if by.is_empty() {
        line = line.path(targets);
    } else {
        line = line.path(pad(&targets, 44)).plain(" ").dim(by);
    }
    if d.noise.is_some() {
        line = line.dim(" (known noise)");
    }
    let mut out = vec![line];
    let under = |t: Text| Text::new().plain(UNDER).dim("└ ").append(t);
    let rule = &d.rule;
    if rule.ssh {
        out.push(under(Text::new().dim(format!(
            "the rule that {}",
            rule.note.as_deref().unwrap_or("closes this Mac's SSH ports")
        ))));
    } else if rule.kind == Kind::Dangerous {
        if let Some(n) = &rule.note {
            out.push(under(Text::new().dim(clean(n))));
        }
    } else if rule.kind != Kind::Unlisted {
        let mut said = rule.short.clone();
        if let Some(t) = &rule.text {
            let room = width
                .saturating_sub(UNDER.len() + 2 + said.chars().count() + 2)
                .max(40);
            said.push_str(&format!("  {}", fit_rule(t, room)));
        }
        if let Some(n) = &rule.note {
            said.push_str(&format!("  ({n})"));
        }
        out.push(under(Text::new().dim(said)));
    }
    if let Some(r) = &d.remedy {
        out.push(under(Text::new().add(Look::Warn, clean(r))));
    }
    if let Some(why) = &d.noise {
        out.push(under(
            Text::new().dim(format!("known noise: {}", clean(why))),
        ));
    }
    out
}

/// The words of a command, each quoted for a shell when it has anything
/// but plain characters, joined with spaces.
pub fn shell_words(words: &[String]) -> String {
    super::command_line(words.iter().map(std::ffi::OsString::from))
}

/// The words of a command as a record has it (audit::command_line): the
/// arguments, quoted for a shell, joined with spaces. Its first, the path
/// sv2 was run by, is left out.
pub fn command_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let (mut quoted, mut any) = (false, false);
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                quoted = !quoted;
                any = true;
            }
            '\\' if !quoted && chars.peek() == Some(&'\'') => {
                word.push('\'');
                chars.next();
            }
            ' ' if !quoted => {
                if any || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                any = false;
            }
            c => word.push(c),
        }
    }
    if any || !word.is_empty() {
        words.push(word);
    }
    if !words.is_empty() {
        words.remove(0);
    }
    words
}

// ---------------------------------------------------------------------------
// The list of sessions
// ---------------------------------------------------------------------------

/// One session of `sv2 audit`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub session: String,
    pub profile: String,
    /// None for a session sv2 has no record of.
    pub started: Option<i64>,
    pub running: Option<bool>,
    pub terminal: Option<String>,
    pub this_terminal: bool,
    pub command: Option<Vec<String>>,
    /// What it was for, when it is one of sv2's own sessions: listed in
    /// place of the command.
    pub own: Option<String>,
    /// Distinct denials, known noise left out; None when they cannot be
    /// found (a session from before the tags).
    pub denials: Option<usize>,
    pub reports: u64,
    /// Its recording stopped at this time, before the session's end.
    pub stopped: Option<(i64, Stop)>,
}

/// What `sv2 audit` lists, and what it does not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List {
    pub host_user: String,
    pub sessions: Vec<Listed>,
    /// Sessions not listed: older ones, and those without denials.
    pub more: usize,
    /// Of them, those known to have had no denial.
    pub without: usize,
    pub not_understood: usize,
    pub cut: bool,
    /// Session records that could not be read (written by a newer sv2?).
    pub unreadable_records: usize,
    /// Lines of the listed sessions' saved logs that could not be read.
    pub unreadable_lines: usize,
}

/// `today 07:51`, or the date.
fn started(t: i64, now: i64) -> String {
    let at = super::show::local(t);
    if at.get(..10) == super::show::local(now).get(..10) {
        format!("today {}", at.get(11..16).unwrap_or("-"))
    } else {
        at.get(..10).unwrap_or("-").to_string()
    }
}

/// How wide the STARTED column is: `today 07:51`, or a date.
const STARTED_WIDTH: usize = 11;
/// The narrowest COMMAND column shown.
const MIN_COMMAND: usize = 20;

/// The columns of the list that fit: SESSION, PROFILE and DENIALS always;
/// as the terminal narrows, TTY goes first, then COMMAND, then STARTED.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Columns {
    started: bool,
    tty: bool,
    command: bool,
}

impl Columns {
    fn fit(profile_width: usize, width: usize) -> Columns {
        let base = 8 + 2 + profile_width + 2 + 7;
        let (started, tty, command) = (2 + STARTED_WIDTH, 2 + 8, 2 + MIN_COMMAND);
        let fits = |n: usize| n <= width;
        Columns {
            started: fits(base + started),
            command: fits(base + started + command),
            tty: fits(base + started + command + tty),
        }
    }

    /// Where COMMAND starts.
    fn lead(self, profile_width: usize) -> usize {
        8 + usize::from(self.started) * (2 + STARTED_WIDTH)
            + 2
            + profile_width
            + usize::from(self.tty) * (2 + 8)
            + 2
            + 7
            + 2
    }
}

pub fn list_text(l: &List, now: i64, width: usize) -> Vec<Text> {
    let mut out = Vec::new();
    let pw = l
        .sessions
        .iter()
        .map(|s| s.profile.chars().count())
        .max()
        .unwrap_or(0)
        .max(8);
    let cols = Columns::fit(pw, width);
    let mut head = pad("SESSION", 8);
    if cols.started {
        head.push_str(&format!("  {}", pad("STARTED", STARTED_WIDTH)));
    }
    head.push_str(&format!("  {}", pad("PROFILE", pw)));
    if cols.tty {
        head.push_str(&format!("  {}", pad("TTY", 8)));
    }
    head.push_str(&format!("  {:>7}", "DENIALS"));
    if cols.command {
        head.push_str("  COMMAND");
    }
    out.push(Text::new().bold(head));
    let room = width.saturating_sub(cols.lead(pw)).max(MIN_COMMAND);
    for s in &l.sessions {
        let id = &s.session[..s.session.len().min(8)];
        let mut line = if s.this_terminal {
            Text::new().bold(id)
        } else {
            Text::new().plain(id)
        };
        let mut middle = String::new();
        if cols.started {
            let at = s.started.map_or("-".to_string(), |t| started(t, now));
            middle.push_str(&format!("  {}", pad(&at, STARTED_WIDTH)));
        }
        middle.push_str(&format!("  {}", pad(&s.profile, pw)));
        if cols.tty {
            let tty = s.terminal.as_deref().map_or("-".to_string(), clean);
            middle.push_str(&format!("  {}", pad(&tty, 8)));
        }
        middle.push_str("  ");
        line = line.plain(middle);
        let mut n = s.denials.map_or("-".to_string(), |n| thousands(n as u64));
        if s.stopped.is_some() {
            n.push('!');
        }
        let n = format!("{n:>7}");
        line = if s.this_terminal {
            line.bold(n)
        } else {
            line.plain(n)
        };
        if cols.command {
            line = line.plain("  ");
            line = match (&s.own, &s.command) {
                (Some(k), _) => line.dim(cut(&own_text(k), room)),
                (None, Some(c)) => line.plain(cut(&clean(&shell_words(c)), room)),
                (None, None) => line.dim(cut("(no record of this session)", room)),
            };
        }
        out.push(line);
    }
    // Under STARTED, where there is room for it.
    let indent = " ".repeat(if cols.command { 10 } else { 0 });
    if l.more > 0 {
        let older = format!(
            "{} older session{}",
            thousands(l.more as u64),
            if l.more == 1 { "" } else { "s" }
        );
        let said = if l.without > 0 {
            format!(
                "… {older}; {} with no denials {} not listed (--all lists them)",
                thousands(l.without as u64),
                if l.without == 1 { "is" } else { "are" }
            )
        } else {
            format!(
                "… {older} {} not listed (--all lists them)",
                if l.more == 1 { "is" } else { "are" }
            )
        };
        out.push(Text::new().plain(&indent).dim(said));
    }
    if l.not_understood > 0 {
        out.push(Text::new().plain(&indent).dim(format!(
            "… {} line{} of the log not understood, not shown",
            l.not_understood,
            if l.not_understood == 1 { "" } else { "s" }
        )));
    }
    if l.cut {
        out.push(
            Text::new()
                .plain(&indent)
                .dim("… the log had more lines than sv2 reads: the counts are of the first"),
        );
    }
    let stopped = l.sessions.iter().filter(|s| s.stopped.is_some()).count();
    if stopped > 0 {
        out.push(Text::new().plain(&indent).add(
            Look::Warn,
            format!(
                "! the recording of {stopped} session{} stopped early (marked !): sv2 audit --session ID says when",
                if stopped == 1 { "" } else { "s" }
            ),
        ));
    }
    if l.unreadable_records > 0 {
        out.push(Text::new().plain(&indent).add(
            Look::Warn,
            format!(
                "! {} session record{} not understood (written by a newer sv2?)",
                l.unreadable_records,
                if l.unreadable_records == 1 { "" } else { "s" }
            ),
        ));
    }
    if l.unreadable_lines > 0 {
        out.push(Text::new().plain(&indent).add(
            Look::Warn,
            format!(
                "! {} line{} of saved logs not understood (written by a newer sv2?)",
                l.unreadable_lines,
                if l.unreadable_lines == 1 { "" } else { "s" }
            ),
        ));
    }
    let hint = if l.sessions.iter().any(|s| s.this_terminal) {
        "▸ this terminal's sessions come first; sv2 audit --session ID for one"
    } else {
        "▸ sv2 audit --session ID for one session's denials"
    };
    out.push(Text::new().plain(&indent).dim(hint));
    out
}

pub fn list_json(l: &List) -> Value {
    let sessions = l
        .sessions
        .iter()
        .map(|s| {
            let mut f = vec![
                ("session", Value::text(s.session.as_str())),
                ("profile", Value::text(s.profile.as_str())),
                (
                    "started",
                    s.started
                        .and_then(|t| local_time(t, None))
                        .map_or(Value::Null, Value::Text),
                ),
                (
                    "state",
                    Value::maybe(s.running.map(|r| if r { "running" } else { "ended" })),
                ),
                ("terminal", Value::maybe(s.terminal.clone())),
                ("this-terminal", Value::Bool(s.this_terminal)),
                (
                    "command",
                    s.command.as_ref().map_or(Value::Null, |c| Value::texts(c)),
                ),
                ("sv2-itself", Value::maybe(s.own.clone())),
                (
                    "denials",
                    s.denials.map_or(Value::Null, |n| Value::Number(n as u64)),
                ),
                ("reports", Value::Number(s.reports)),
            ];
            if let Some((at, why)) = s.stopped {
                f.push((STOPPED_KEY, stopped_json(at, why)));
            }
            Value::Object(f)
        })
        .collect();
    let mut top = vec![
        ("sv2-sessions", Value::Number(SESSIONS_VERSION)),
        ("host-user", Value::text(l.host_user.as_str())),
        ("sessions", Value::List(sessions)),
        ("more", Value::Number(l.more as u64)),
    ];
    if l.unreadable_records > 0 {
        top.push((
            "unreadable-records",
            Value::Number(l.unreadable_records as u64),
        ));
    }
    Value::Object(top)
}

// ---------------------------------------------------------------------------
// sv2 audit watch
// ---------------------------------------------------------------------------

/// A line of `sv2 audit watch`: one new denial, or a burst of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Watched {
    /// The first denial's time, as the log writes it.
    pub time: String,
    pub session: String,
    pub profile: String,
    pub operation: String,
    pub targets: Vec<String>,
    pub process: String,
    pub source: Source,
    pub rule: Rule,
    pub remedies: Vec<String>,
    pub noise: bool,
    /// What its session was for, when it is one of sv2's own.
    pub own: Option<String>,
}

/// Where the lines under a line of watch start: under its mark.
const WATCH_UNDER: usize = 21;

/// The lines of `w`; its rule's text only when `quote`: the first time
/// watch shows the rule.
pub fn watch_text(w: &Watched, quote: bool, width: usize) -> Vec<Text> {
    let k = w.rule.kind;
    let time = super::json::log_millis(&w.time)
        .map(|ms| super::show::local(ms.div_euclid(1000)))
        .and_then(|t| t.get(11..).map(str::to_string))
        .unwrap_or_else(|| "--:--:--".to_string());
    let targets: Vec<&str> = w.targets.iter().map(String::as_str).collect();
    let mut line = Text::new()
        .dim(time)
        .plain(" ")
        .dim(&w.session[..w.session.len().min(8)])
        .plain(" ")
        .add(k.look(), k.mark())
        .plain(format!(" {} ", pad(&clean(&w.operation), 18)))
        .path(pad(&folded(&targets), 40))
        .plain(" ")
        .dim(pad(&clean(&w.process), 6))
        .plain(" ")
        .add(k.look(), w.rule.watch_name());
    if w.noise {
        line = line.dim(" (known noise)");
    }
    if let Some(k) = &w.own {
        line = line.dim(format!(" ({})", own_text(k)));
    }
    let mut out = vec![line];
    let under = |t: Text| {
        Text::new()
            .plain(" ".repeat(WATCH_UNDER))
            .dim("└ ")
            .append(t)
    };
    if quote && !w.rule.ssh {
        if let Some(t) = &w.rule.text {
            let room = width.saturating_sub(WATCH_UNDER + 2).max(40);
            out.push(under(Text::new().dim(fit_rule(t, room))));
        }
    }
    for r in &w.remedies {
        out.push(under(Text::new().add(Look::Warn, clean(r))));
    }
    out
}

/// What watch shows, for its first line of JSON.
pub fn watch_header_json(watching: &str, started: i64) -> Value {
    Value::Object(vec![
        ("sv2-watch", Value::Number(WATCH_VERSION)),
        ("watching", Value::text(watching)),
        (
            "started",
            local_time(started, None).map_or(Value::Null, Value::Text),
        ),
    ])
}

/// A line of `sv2 audit watch --json`: a burst is one, its other targets
/// in `also`. No rule text: `source` names the rule.
pub fn watch_json(w: &Watched) -> Value {
    let mut f = vec![
        ("time", Value::maybe(log_time(&w.time))),
        ("session", Value::text(w.session.as_str())),
        ("profile", Value::text(w.profile.as_str())),
        ("operation", Value::text(w.operation.as_str())),
        (
            "target",
            Value::text(w.targets.first().map_or("", String::as_str)),
        ),
    ];
    if w.targets.len() > 1 {
        f.push(("also", Value::texts(&w.targets[1..])));
    }
    f.push(("process", Value::text(w.process.as_str())));
    f.push(("source", Value::text(w.source.text())));
    f.push(("allowable", Value::Bool(w.rule.kind == Kind::Unlisted)));
    if let Some(r) = w.remedies.first() {
        f.push(("remedy", Value::text(r.as_str())));
    }
    if w.noise {
        f.push(("noise", Value::Bool(true)));
    }
    if let Some(k) = &w.own {
        f.push(("sv2-itself", Value::text(k.as_str())));
    }
    Value::Object(f)
}

/// The line watch prints as it stops.
pub fn watch_summary(lines: usize, sessions: &[String]) -> String {
    if lines == 0 {
        return "no new denials".to_string();
    }
    let which = match sessions {
        [one] => format!(
            "sv2 audit --session {} for the summary",
            &one[..one.len().min(8)]
        ),
        _ => "sv2 audit --session ID for the summary".to_string(),
    };
    format!(
        "{lines} new denial{} from {} session{}; {which}",
        if lines == 1 { "" } else { "s" },
        sessions.len(),
        if sessions.len() == 1 { "" } else { "s" }
    )
}

#[cfg(test)]
mod tests;

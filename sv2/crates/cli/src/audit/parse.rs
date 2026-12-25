//! What `log show` and `log stream` print, read strictly.
//!
//! The log is partly written by what a session does: a path, a process
//! name and a Mach service name come from it. So nothing here guesses. A
//! line is a denial when it has exactly the shape below, and anything else
//! is counted as not understood:
//!
//! ```text
//! [N duplicate report[s] for ]Sandbox: PROCESS(PID) deny(N) OPERATION[ TARGET]
//! sv2:HOSTUSER-PROFILE-SESSIONID/SOURCE
//! ```
//!
//! The tag is the last line, and the message has no other: a path with a
//! line break can put a line that reads like a tag before it (TASK-0116),
//! so a message of more than two lines is not understood.

use sv2_common::policy::BUILTINS;
use sv2_common::{valid_host_user, valid_profile, valid_session_id, TAG_PREFIX};

/// The longest line of `log`'s ndjson read; a longer one is not understood.
pub const MAX_LOG_LINE: usize = 64 * 1024;
/// The longest message read; a longer one is not understood.
pub const MAX_MESSAGE: usize = 8 * 1024;
/// The longest process name and target kept.
const MAX_PROCESS: usize = 64;
const MAX_TARGET: usize = 4096;
/// How deep a JSON value may nest.
const MAX_DEPTH: usize = 16;

// ---------------------------------------------------------------------------
// JSON, as much as `log --style ndjson` prints
// ---------------------------------------------------------------------------

/// A JSON value. Numbers are kept as written: none is used.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(String),
    Text(String),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    /// The text of `key` in an object; None for anything else.
    pub fn text(&self, key: &str) -> Option<&str> {
        let Json::Object(fields) = self else {
            return None;
        };
        match fields.iter().find(|(k, _)| k == key) {
            Some((_, Json::Text(t))) => Some(t),
            _ => None,
        }
    }

    /// The value of `key` in an object.
    pub fn get(&self, key: &str) -> Option<&Json> {
        let Json::Object(fields) = self else {
            return None;
        };
        fields.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    fn has(&self, key: &str) -> bool {
        matches!(self, Json::Object(f) if f.iter().any(|(k, _)| k == key))
    }
}

/// One JSON value, the whole of `text` but for white space around it.
pub fn json(text: &str) -> Option<Json> {
    let mut r = Reader {
        b: text.as_bytes(),
        at: 0,
    };
    let v = r.value(0)?;
    r.space();
    (r.at == r.b.len()).then_some(v)
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn space(&mut self) {
        while self.b.get(self.at).is_some_and(|c| b" \t\r\n".contains(c)) {
            self.at += 1;
        }
    }

    fn eat(&mut self, c: u8) -> bool {
        self.space();
        if self.b.get(self.at) == Some(&c) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn word(&mut self, w: &str) -> bool {
        if self.b[self.at..].starts_with(w.as_bytes()) {
            self.at += w.len();
            true
        } else {
            false
        }
    }

    fn value(&mut self, depth: usize) -> Option<Json> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.space();
        match *self.b.get(self.at)? {
            b'{' => {
                self.at += 1;
                let mut fields = Vec::new();
                if self.eat(b'}') {
                    return Some(Json::Object(fields));
                }
                loop {
                    self.space();
                    let key = self.string()?;
                    if !self.eat(b':') {
                        return None;
                    }
                    fields.push((key, self.value(depth + 1)?));
                    if self.eat(b'}') {
                        return Some(Json::Object(fields));
                    }
                    if !self.eat(b',') {
                        return None;
                    }
                }
            }
            b'[' => {
                self.at += 1;
                let mut items = Vec::new();
                if self.eat(b']') {
                    return Some(Json::List(items));
                }
                loop {
                    items.push(self.value(depth + 1)?);
                    if self.eat(b']') {
                        return Some(Json::List(items));
                    }
                    if !self.eat(b',') {
                        return None;
                    }
                }
            }
            b'"' => self.string().map(Json::Text),
            b't' => self.word("true").then_some(Json::Bool(true)),
            b'f' => self.word("false").then_some(Json::Bool(false)),
            b'n' => self.word("null").then_some(Json::Null),
            _ => self.number(),
        }
    }

    fn number(&mut self) -> Option<Json> {
        let start = self.at;
        if self.b.get(self.at) == Some(&b'-') {
            self.at += 1;
        }
        let digits = |r: &mut Self| {
            let s = r.at;
            while r.b.get(r.at).is_some_and(u8::is_ascii_digit) {
                r.at += 1;
            }
            r.at > s
        };
        if !digits(self) {
            return None;
        }
        if self.b.get(self.at) == Some(&b'.') {
            self.at += 1;
            if !digits(self) {
                return None;
            }
        }
        if matches!(self.b.get(self.at), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.b.get(self.at), Some(b'+' | b'-')) {
                self.at += 1;
            }
            if !digits(self) {
                return None;
            }
        }
        let text = std::str::from_utf8(&self.b[start..self.at]).ok()?;
        Some(Json::Number(text.to_string()))
    }

    fn hex4(&mut self) -> Option<u32> {
        let h = self.b.get(self.at..self.at + 4)?;
        let h = std::str::from_utf8(h).ok()?;
        self.at += 4;
        u32::from_str_radix(h, 16).ok()
    }

    fn string(&mut self) -> Option<String> {
        if self.b.get(self.at) != Some(&b'"') {
            return None;
        }
        self.at += 1;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let c = *self.b.get(self.at)?;
            self.at += 1;
            match c {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let e = *self.b.get(self.at)?;
                    self.at += 1;
                    let ch = match e {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let hi = self.hex4()?;
                            let code = if (0xD800..0xDC00).contains(&hi) {
                                if !self.word("\\u") {
                                    return None;
                                }
                                let lo = self.hex4()?;
                                if !(0xDC00..0xE000).contains(&lo) {
                                    return None;
                                }
                                0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00)
                            } else {
                                hi
                            };
                            char::from_u32(code)?
                        }
                        _ => return None,
                    };
                    let mut buf = [0u8; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                }
                // A control character must be escaped.
                0..=0x1f => return None,
                _ => out.push(c),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// A line of `log --style ndjson`
// ---------------------------------------------------------------------------

/// A message of the log, with when it was written.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Event {
    /// As the log writes it: `2026-12-24 03:30:25.562205+0000`.
    pub timestamp: String,
    pub message: String,
    /// The log's `machTimestamp`, when it gave one. `log stream` and `log
    /// show` give one event the same, where their `timestamp` can differ by
    /// some milliseconds (TASK-0121), so it tells one event from another.
    pub mach: Option<u64>,
}

impl Event {
    /// What tells this event from another: its mach time and message when
    /// it has a mach time, else its time and message.
    pub fn id(&self) -> EventId {
        match self.mach {
            Some(m) => EventId::Mach(m, self.message.clone()),
            None => EventId::At(self.timestamp.clone(), self.message.clone()),
        }
    }
}

/// What tells one event from another (`Event::id`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum EventId {
    Mach(u64, String),
    At(String, String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum LogLine {
    Event(Event),
    /// What is not a message: `log show`'s last line (`{"count":N,
    /// "finished":1}`), or `log stream`'s first (`Filtering the log data
    /// using ...`).
    Other,
    NotUnderstood,
}

/// A line of `log show` or `log stream` in ndjson. `first`: the stream's
/// first line, which may say what it filters on.
pub fn log_line(line: &str, first: bool) -> LogLine {
    let line = line.strip_suffix('\n').unwrap_or(line);
    if first && line.starts_with("Filtering the log data using ") {
        return LogLine::Other;
    }
    // `log stream` stopped by ^C prints an empty line before its last.
    if line.is_empty() {
        return LogLine::Other;
    }
    if line.len() > MAX_LOG_LINE {
        return LogLine::NotUnderstood;
    }
    let Some(v) = json(line) else {
        return LogLine::NotUnderstood;
    };
    if v.has("finished") && !v.has("eventMessage") {
        return LogLine::Other;
    }
    let mach = match v.get("machTimestamp") {
        None => None,
        Some(Json::Number(n)) => match mach_time(n) {
            Some(m) => Some(m),
            None => return LogLine::NotUnderstood,
        },
        Some(_) => return LogLine::NotUnderstood,
    };
    match (v.text("timestamp"), v.text("eventMessage")) {
        (Some(t), Some(m)) if valid_timestamp(t) && m.len() <= MAX_MESSAGE => {
            LogLine::Event(Event {
                timestamp: t.to_string(),
                message: m.to_string(),
                mach,
            })
        }
        _ => LogLine::NotUnderstood,
    }
}

/// A mach time, as the log writes it: digits only, as a u64 holds them.
pub fn mach_time(n: &str) -> Option<u64> {
    (!n.is_empty() && n.len() <= 20 && n.bytes().all(|b| b.is_ascii_digit()))
        .then(|| n.parse().ok())?
}

/// `YYYY-MM-DD HH:MM:SS.ffffff+zzzz`, as the log writes a time.
pub fn valid_timestamp(t: &str) -> bool {
    let b = t.as_bytes();
    b.len() == 31
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            10 => *c == b' ',
            13 | 16 => *c == b':',
            19 => *c == b'.',
            26 => *c == b'+' || *c == b'-',
            _ => c.is_ascii_digit(),
        })
}

// ---------------------------------------------------------------------------
// The tag and the denial
// ---------------------------------------------------------------------------

/// Where the rule that refused is: the SOURCE of a tag.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    /// No rule allowed it.
    Unlisted,
    /// A deny of the built-in NAME (a policy or a component), at a line of
    /// its text.
    Builtin { name: &'static str, line: u32 },
    /// A deny of the profile's policy, at a line of it as the helper keeps
    /// it.
    Policy(u32),
    /// A fixed deny of the last part, at a line of it.
    Required(u32),
}

impl Source {
    pub fn parse(s: &str) -> Option<Source> {
        if s == "unlisted" {
            return Some(Source::Unlisted);
        }
        if let Some(n) = s.strip_prefix("policy:") {
            return line_number(n).map(Source::Policy);
        }
        if let Some(n) = s.strip_prefix("required:") {
            return line_number(n).map(Source::Required);
        }
        let (name, n) = s.strip_prefix("builtin:")?.split_once(':')?;
        let name = BUILTINS.iter().find(|b| b.name == name)?.name;
        Some(Source::Builtin {
            name,
            line: line_number(n)?,
        })
    }

    /// As in the tag.
    pub fn text(&self) -> String {
        match self {
            Source::Unlisted => "unlisted".to_string(),
            Source::Builtin { name, line } => format!("builtin:{name}:{line}"),
            Source::Policy(n) => format!("policy:{n}"),
            Source::Required(n) => format!("required:{n}"),
        }
    }
}

/// A line number: 1 to 99999, no leading zero.
fn line_number(s: &str) -> Option<u32> {
    if s.is_empty() || s.len() > 5 || s.starts_with('0') || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// `sv2:HOSTUSER-PROFILE-SESSIONID/SOURCE`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    pub host_user: String,
    pub profile: String,
    pub session: String,
    pub source: Source,
}

/// A tag, the whole of `s`. A profile has no dash and a session ID has a
/// fixed length, so the host user, which may have dashes, is what is left.
pub fn tag(s: &str) -> Option<Tag> {
    let (who, source) = s.strip_prefix(TAG_PREFIX)?.split_once('/')?;
    let source = Source::parse(source)?;
    let cut = who.len().checked_sub(37)?;
    if !who.is_char_boundary(cut) || who.as_bytes()[cut] != b'-' {
        return None;
    }
    let (rest, session) = (&who[..cut], &who[cut + 1..]);
    let (host_user, profile) = rest.rsplit_once('-')?;
    (valid_host_user(host_user) && valid_profile(profile) && valid_session_id(session)).then(|| {
        Tag {
            host_user: host_user.to_string(),
            profile: profile.to_string(),
            session: session.to_string(),
            source,
        }
    })
}

/// The tag of a message: its last line, read as a tag. A message is
/// attributed to a session only by this, never by a tag found anywhere in
/// its text.
pub fn tagged(message: &str) -> Option<Tag> {
    tag(message.rsplit_once('\n')?.1)
}

/// Whether `message`'s tag is that of `session` of `profile` of
/// `host_user`, exactly.
pub fn tagged_for(message: &str, host_user: &str, profile: &str, session: &str) -> bool {
    tagged(message)
        .is_some_and(|t| t.host_user == host_user && t.profile == profile && t.session == session)
}

/// What one message says was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Denial {
    pub tag: Tag,
    pub process: String,
    pub pid: u32,
    pub operation: String,
    /// Empty for an operation without one.
    pub target: String,
    /// How many times: 1, or the N of `N duplicate reports for`, which
    /// stands for that many more after one reported before.
    pub count: u64,
}

/// The denial a message is, or None when it is not exactly one.
pub fn denial(message: &str) -> Option<Denial> {
    if message.len() > MAX_MESSAGE {
        return None;
    }
    let (first, last) = message.split_once('\n')?;
    if last.contains('\n') {
        return None;
    }
    let tag = tag(last)?;
    let (count, rest) = match first.split_once(" duplicate report") {
        Some((n, rest)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => {
            let rest = rest
                .strip_prefix("s for ")
                .or_else(|| rest.strip_prefix(" for "))?;
            let n: u64 = n.parse().ok().filter(|n| (1..=1_000_000_000).contains(n))?;
            (n, rest)
        }
        _ => (1, first),
    };
    let rest = rest.strip_prefix("Sandbox: ")?;
    // The process name is the session's to choose, and may hold ") deny("
    // itself: each place it is found is tried, and the message is a denial
    // only when exactly one of them reads as one, of a known operation. A
    // macOS of another release may name an operation this list lacks: when
    // no place gives a known one, exactly one that reads as one, with an
    // operation shaped as the sandbox's are, is taken.
    const DENY: &str = ") deny(";
    let one = |known: bool| {
        let mut found = None;
        for (at, _) in rest.match_indices(DENY) {
            if let Some(fields) = fields(&rest[..at], &rest[at + DENY.len()..], known) {
                if found.replace(fields).is_some() {
                    return Err(());
                }
            }
        }
        Ok(found)
    };
    let (process, pid, operation, target) = match one(true).ok()? {
        Some(f) => f,
        None => one(false).ok()??,
    };
    Some(Denial {
        tag,
        process: process.to_string(),
        pid,
        operation: operation.to_string(),
        target: target.to_string(),
        count,
    })
}

/// The fields of a denial split at one `) deny(`: `who` is
/// `PROCESS(PID`, `after` is `N) OPERATION[ TARGET]`. None unless each is
/// as it must be, the operation one of the sandbox's
/// (`operations::known`), or with `known` false, shaped as one
/// (`operation_shaped`).
fn fields<'a>(
    who: &'a str,
    after: &'a str,
    known: bool,
) -> Option<(&'a str, u32, &'a str, &'a str)> {
    let (process, pid) = who.rsplit_once('(')?;
    if process.is_empty() || process.len() > MAX_PROCESS || pid.is_empty() || pid.len() > 10 {
        return None;
    }
    let pid: u32 = pid
        .bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| pid.parse().ok())??;
    let (n, after) = after.split_once(") ")?;
    if n.is_empty() || n.len() > 9 || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (operation, target) = after.split_once(' ').unwrap_or((after, ""));
    let operation_ok = if known {
        super::operations::known(operation)
    } else {
        operation_shaped(operation)
    };
    if !operation_ok || target.len() > MAX_TARGET || (after.contains(' ') && target.is_empty()) {
        return None;
    }
    Some((process, pid, operation, target))
}

/// Whether `op` is shaped as the sandbox's operations are: lower-case
/// words of letters and digits joined by '-', '*' at the end at most
/// (`file-read*`), as every one of `operations::OPERATIONS` is.
fn operation_shaped(op: &str) -> bool {
    let body = op.strip_suffix('*').unwrap_or(op);
    !body.is_empty()
        && body.len() <= 64
        && body.split('-').all(|w| {
            !w.is_empty()
                && w.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

/// `s` with what a terminal would act on taken out: control characters,
/// and the characters that turn text around or hide it.
pub fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(c,
                    '\u{200B}'..='\u{200F}'
                    | '\u{202A}'..='\u{202E}'
                    | '\u{2060}'..='\u{2069}'
                    | '\u{FEFF}')
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SID: &str = "0A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D";

    fn ndjson(message: &str) -> String {
        let escaped: String = message
            .chars()
            .map(|c| match c {
                '\n' => "\\n".to_string(),
                '"' => "\\\"".to_string(),
                '\\' => "\\\\".to_string(),
                '/' => "\\/".to_string(),
                c => c.to_string(),
            })
            .collect();
        // The shape `log show --style ndjson` prints, nested values too.
        format!(
            "{{\"timezoneName\":\"\",\"messageType\":\"Error\",\"source\":null,\"userID\":0,\"subsystem\":\"com.apple.sandbox.reporting\",\"backtrace\":{{\"frames\":[{{\"imageOffset\":177424,\"imageUUID\":\"3DB87BED\"}}]}},\"senderImagePath\":\"\\/System\\/Library\\/Extensions\\/Sandbox.kext\\/Contents\\/MacOS\\/Sandbox\",\"timestamp\":\"2026-12-24 03:30:25.562205+0000\",\"machTimestamp\":210365749003,\"eventMessage\":\"{escaped}\",\"processID\":0}}"
        )
    }

    #[test]
    fn reads_a_line_of_log_show() {
        let m = format!("Sandbox: cat(21103) deny(1) file-read-data /private/tmp/s\nsv2:pat-work-{SID}/required:9");
        assert_eq!(
            log_line(&ndjson(&m), false),
            LogLine::Event(Event {
                timestamp: "2026-12-24 03:30:25.562205+0000".to_string(),
                message: m,
                mach: Some(210_365_749_003),
            })
        );
        // Without a mach time; with one that is not a whole number, or
        // not a number, not understood.
        assert_eq!(
            log_line(
                "{\"timestamp\":\"2026-12-24 03:30:25.562205+0000\",\"eventMessage\":\"x\"}",
                false
            ),
            LogLine::Event(Event {
                timestamp: "2026-12-24 03:30:25.562205+0000".to_string(),
                message: "x".to_string(),
                mach: None,
            })
        );
        for bad in ["-1", "1.5", "1e3", "\"7\"", "99999999999999999999999"] {
            let line = format!("{{\"timestamp\":\"2026-12-24 03:30:25.562205+0000\",\"machTimestamp\":{bad},\"eventMessage\":\"x\"}}");
            assert_eq!(log_line(&line, false), LogLine::NotUnderstood, "{line}");
        }
        assert_eq!(
            log_line("{\"count\":3,\"finished\":1}", false),
            LogLine::Other
        );
        assert_eq!(
            log_line(
                "Filtering the log data using \"sender == \"Sandbox\"\"",
                true
            ),
            LogLine::Other
        );
        // Only as the stream's first line.
        assert_eq!(
            log_line("Filtering the log data using \"x\"", false),
            LogLine::NotUnderstood
        );
        // The empty line `log stream` prints when ^C stops it.
        assert_eq!(log_line("", false), LogLine::Other);
        assert_eq!(log_line("\n", false), LogLine::Other);
        for bad in [
            " ",
            "{",
            "not json",
            "{\"timestamp\":\"2026-12-24 03:30:25.562205+0000\"}",
            "{\"timestamp\":\"yesterday\",\"eventMessage\":\"x\"}",
            "{\"timestamp\":\"2026-12-24 03:30:25.562205+0000\",\"eventMessage\":\"a\nb\"}",
            "{\"timestamp\":\"2026-12-24 03:30:25.562205+0000\",\"eventMessage\":\"x\"} trailing",
            "{\"timestamp\":\"2026-12-24 03:30:25.562205+0000\",\"eventMessage\":\"\\ud800\"}",
        ] {
            assert_eq!(log_line(bad, false), LogLine::NotUnderstood, "{bad}");
        }
        let deep = format!("{}{}", "[".repeat(100), "]".repeat(100));
        assert!(json(&deep).is_none());
        assert_eq!(
            json("{\"a\":\"\\u00e9\\ud83d\\ude00\",\"b\":[1,-2.5e3,true,null]}"),
            Some(Json::Object(vec![
                ("a".to_string(), Json::Text("é😀".to_string())),
                (
                    "b".to_string(),
                    Json::List(vec![
                        Json::Number("1".to_string()),
                        Json::Number("-2.5e3".to_string()),
                        Json::Bool(true),
                        Json::Null
                    ])
                ),
            ]))
        );
        let long = ndjson(&"x".repeat(MAX_MESSAGE + 1));
        assert_eq!(log_line(&long, false), LogLine::NotUnderstood);
    }

    #[test]
    fn reads_a_tag() {
        let t = tag(&format!("sv2:pat.s-x-work-{SID}/builtin:basic-read:20")).unwrap();
        assert_eq!(
            t,
            Tag {
                host_user: "pat.s-x".to_string(),
                profile: "work".to_string(),
                session: SID.to_string(),
                source: Source::Builtin {
                    name: "basic-read",
                    line: 20
                },
            }
        );
        for (s, source) in [
            ("unlisted", Source::Unlisted),
            ("policy:3", Source::Policy(3)),
            ("required:38", Source::Required(38)),
            (
                "builtin:default:7",
                Source::Builtin {
                    name: "default",
                    line: 7,
                },
            ),
        ] {
            let t = tag(&format!("sv2:pat-work-{SID}/{s}")).unwrap();
            assert_eq!(t.source, source);
            assert_eq!(t.source.text(), s);
        }
        for bad in [
            format!("sv2:pat-work-{SID}"),
            format!("sv2:pat-work-{SID}/"),
            format!("sv2:pat-work-{SID}/default"),
            format!("sv2:pat-work-{SID}/policy:0"),
            format!("sv2:pat-work-{SID}/policy:07"),
            format!("sv2:pat-work-{SID}/policy:123456"),
            format!("sv2:pat-work-{SID}/builtin:nonesuch:3"),
            format!("sv2:pat-work-{SID}/unlisted "),
            format!("sv2:pat-Work-{SID}/unlisted"),
            format!("sv2:work-{SID}/unlisted"),
            format!("sv2:-work-{SID}/unlisted"),
            format!("sv2:pat-work-{}/unlisted", SID.to_lowercase()),
            format!("sv2:pat-work-{SID}x/unlisted"),
            format!("sv2:pat work-{SID}/unlisted"),
            format!(" sv2:pat-work-{SID}/unlisted"),
            "sv2:pat-me-p-JKL/required:1".to_string(),
        ] {
            assert_eq!(tag(&bad), None, "{bad}");
        }
    }

    #[test]
    fn a_message_is_a_sessions_only_by_its_last_line() {
        let mine =
            format!("Sandbox: cat(1) deny(1) file-read-data /x\nsv2:pat-work-{SID}/unlisted");
        assert!(tagged_for(&mine, "pat", "work", SID));
        assert!(!tagged_for(&mine, "pat", "home", SID));
        assert!(!tagged_for(&mine, "pa", "work", SID));
        // The tag in the path, and another as the last line: not this one.
        let other = "1A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D";
        let planted = format!(
            "Sandbox: cat(1) deny(1) file-read-data /sv2:pat-work-{SID}/x\nsv2:pat-work-{other}/unlisted"
        );
        assert!(!tagged_for(&planted, "pat", "work", SID));
        assert!(tagged_for(&planted, "pat", "work", other));
        // A tag with more after it, or none at all.
        assert!(!tagged_for(&format!("{mine} "), "pat", "work", SID));
        assert!(!tagged_for(
            &format!("sv2:pat-work-{SID}/unlisted"),
            "pat",
            "work",
            SID
        ));
    }

    fn message(first: &str) -> String {
        format!("{first}\nsv2:pat-work-{SID}/unlisted")
    }

    #[test]
    fn reads_a_denial() {
        let d = denial(&message(
            "Sandbox: Google Chrome He(812) deny(1) file-read-data /Users/x/a b(1) deny(1) c",
        ))
        .unwrap();
        assert_eq!(d.process, "Google Chrome He");
        assert_eq!(d.pid, 812);
        assert_eq!(d.operation, "file-read-data");
        assert_eq!(d.target, "/Users/x/a b(1) deny(1) c");
        assert_eq!(d.count, 1);
        assert_eq!(d.tag.session, SID);

        let d = denial(&message("Sandbox: true(9) deny(1) process-fork")).unwrap();
        assert_eq!(
            (d.operation.as_str(), d.target.as_str()),
            ("process-fork", "")
        );
    }

    /// A process name that holds ") deny(" cannot move the fields
    /// (TASK-0127): only the split with a known operation is a denial, and
    /// a message that reads as two is none.
    #[test]
    fn a_process_name_cannot_shift_the_fields() {
        let d = denial(&message(
            "Sandbox: a(1) deny(1) x (812) deny(1) file-read-data /etc/x",
        ))
        .unwrap();
        assert_eq!(d.process, "a(1) deny(1) x ");
        assert_eq!(d.pid, 812);
        assert_eq!(d.operation, "file-read-data");
        assert_eq!(d.target, "/etc/x");
        // Two splits that each read as a denial: not understood.
        assert_eq!(
            denial(&message(
                "Sandbox: a(1) deny(1) mach-lookup x(812) deny(1) file-read-data /etc/x"
            )),
            None
        );
        // An operation this list lacks, as another macOS may name one, is
        // taken when it is shaped as one and the only reading.
        for op in [
            "x",
            "file-read",
            "file-read-nonesuch",
            "network",
            "file-read2*",
        ] {
            let m = message(&format!("Sandbox: cat(1) deny(1) {op} /x"));
            let d = denial(&m).unwrap_or_else(|| panic!("{op}"));
            assert_eq!((d.operation.as_str(), d.target.as_str()), (op, "/x"));
        }
        // But not one shaped otherwise.
        for op in ["File-read", "file_read", "file--read", "-x", "x*y", "a.b"] {
            let m = message(&format!("Sandbox: cat(1) deny(1) {op} /x"));
            assert_eq!(denial(&m), None, "{op}");
        }
        // A known operation wins over a split with an unknown one; two
        // unknown ones are not understood.
        let d = denial(&message(
            "Sandbox: a(1) deny(1) zz (812) deny(1) file-read-data /etc/x",
        ))
        .unwrap();
        assert_eq!((d.pid, d.operation.as_str()), (812, "file-read-data"));
        assert_eq!(
            denial(&message(
                "Sandbox: a(1) deny(1) zz x(812) deny(1) yy /etc/x"
            )),
            None
        );
        // Every operation of the list is shaped as one.
        for op in super::super::operations::OPERATIONS {
            assert!(operation_shaped(op), "{op}");
        }
        // Real messages, as macOS 27 writes them.
        for (line, process, op, target) in [
            (
                "Sandbox: ps(4402) deny(1) process-info-pidinfo 1",
                "ps",
                "process-info-pidinfo",
                "1",
            ),
            (
                "Sandbox: pgrep(4403) deny(1) mach-lookup com.apple.sysmond",
                "pgrep",
                "mach-lookup",
                "com.apple.sysmond",
            ),
            (
                "Sandbox: nc(4398) deny(1) network-outbound 127.0.0.1:22",
                "nc",
                "network-outbound",
                "127.0.0.1:22",
            ),
            (
                "Sandbox: diskutil(77) deny(1) iokit-open-user-client IOMediaBSDClient",
                "diskutil",
                "iokit-open-user-client",
                "IOMediaBSDClient",
            ),
            (
                "Sandbox: touch(9) deny(1) file-write-create /Users/Shared/new",
                "touch",
                "file-write-create",
                "/Users/Shared/new",
            ),
            (
                "Sandbox: sysctl(5) deny(1) sysctl-write kern.x",
                "sysctl",
                "sysctl-write",
                "kern.x",
            ),
        ] {
            let d = denial(&message(line)).unwrap_or_else(|| panic!("{line}"));
            assert_eq!(
                (d.process.as_str(), d.operation.as_str(), d.target.as_str()),
                (process, op, target)
            );
        }
    }

    #[test]
    fn duplicate_report_lines_count_their_repeats() {
        for (first, count) in [
            (
                "1 duplicate report for Sandbox: nc(4398) deny(1) mach-lookup com.apple.x",
                1,
            ),
            (
                "4 duplicate reports for Sandbox: nc(4398) deny(1) mach-lookup com.apple.x",
                4,
            ),
        ] {
            let d = denial(&message(first)).unwrap();
            assert_eq!((d.count, d.operation.as_str()), (count, "mach-lookup"));
        }
        for bad in [
            "0 duplicate reports for Sandbox: nc(1) deny(1) mach-lookup x",
            "x duplicate reports for Sandbox: nc(1) deny(1) mach-lookup x",
            "4 duplicate reports Sandbox: nc(1) deny(1) mach-lookup x",
            "99999999999 duplicate reports for Sandbox: nc(1) deny(1) mach-lookup x",
        ] {
            assert_eq!(denial(&message(bad)), None, "{bad}");
        }
    }

    #[test]
    fn a_malformed_message_is_not_a_denial() {
        let tagline = format!("sv2:pat-work-{SID}/unlisted");
        let forged = format!("sv2:victim-work-{SID}/unlisted");
        for bad in [
            // No tag, or not as the last line.
            "Sandbox: cat(1) deny(1) file-read-data /x".to_string(),
            format!("{tagline}\nSandbox: cat(1) deny(1) file-read-data /x"),
            // A path with a line break: three lines.
            format!("Sandbox: cat(1) deny(1) file-read-data /x\n{forged}\n{tagline}"),
            format!("Sandbox: cat(1) deny(1) file-read-data /x\n{tagline} "),
            message("Sandbox: cat(1) allow file-read-data /x"),
            message("Sandbox: cat deny(1) file-read-data /x"),
            message("Sandbox: (1) deny(1) file-read-data /x"),
            message("Sandbox: cat(x) deny(1) file-read-data /x"),
            message("Sandbox: cat(1) deny() file-read-data /x"),
            message("Sandbox: cat(1) deny(1) File-Read /x"),
            message("Sandbox: cat(1) deny(1) file-read-data "),
            message("Sandbox: cat(1) deny(1) "),
            message("sandbox: cat(1) deny(1) file-read-data /x"),
            message(&format!(
                "Sandbox: {}(1) deny(1) file-read-data /x",
                "c".repeat(65)
            )),
            message(&format!(
                "Sandbox: cat(1) deny(1) file-read-data /{}",
                "x".repeat(MAX_TARGET)
            )),
        ] {
            assert_eq!(denial(&bad), None, "{bad:?}");
        }
    }

    #[test]
    fn printing_drops_control_and_direction_characters() {
        assert_eq!(
            clean("a\u{1b}[31mb\u{7}\r\n\u{202E}c\u{2066}d\tz"),
            "a[31mbcdz"
        );
        assert_eq!(clean("/Users/é x"), "/Users/é x");
    }
}

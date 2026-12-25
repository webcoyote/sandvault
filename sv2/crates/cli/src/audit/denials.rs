//! The file of a session's distinct denials: what `sv2 audit --session ID
//! --save FILE` writes (and `--json` prints), and `sv2 policy check NAME
//! --replay FILE` reads (TASK-0120).
//!
//! Version 1, which sv2 wrote before, has these keys:
//!
//! ```json
//! {
//!   "sv2-denials": 1,
//!   "session": "0A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D",
//!   "host-user": "pat",
//!   "profile": "work",
//!   "policy": "mine",
//!   "denials": [
//!     {"operation": "file-read-data", "target": "/opt/x", "source": "unlisted", "count": 3}
//!   ]
//! }
//! ```
//!
//! Each denial is one operation on one target refused by one rule (the
//! SOURCE of its tag), as `sv2 audit` groups them; `count` is how many
//! times. `policy` is the policy the session had, or null when sv2 has no
//! record of it.
//!
//! Version 2, which sv2 writes now (render.rs, `Session::json`), has the
//! same keys and more: `policy-changed`, `started`, `state`, `ended`,
//! `terminal`, `command`, `reports`, `hidden-noise` and `not-understood`;
//! and for each denial `processes`, `first-seen`, `last-seen`,
//! `allowable`, `rule` (an object of `kind`, and `part`, `component`,
//! `line`, `text` and `note` as they apply), and, when there is one,
//! `remedy`, and `noise` for known noise kept with --all; at the top, when
//! the session was one of sv2's own (unpacking files into the sandbox
//! home, say), `sv2-itself`, what it was for; and when the session had no
//! recorder, `recorder`, which is `"off"` (`--audit-recorder=off`) or
//! `"not-admin"`; when its recording stopped before its end,
//! `recording-stopped`, an object of `at` (a time) and `why` (`full`,
//! `lost`, `signal`, `unsaved` or `unfinished`); when lines of its saved log
//! could not be read, `unreadable-lines`; when its record kept them,
//! `write-dirs`, the directories of the workspace it could write (the
//! whole workspace being one); and for a denial whose target is on sv2's
//! danger list, `danger`, why. Replay uses version 1's keys and
//! `write-dirs`, so both versions are read the same; the keys of
//! version 2 must still be exactly these, each of the type it has, and a
//! version this sv2 does not know is refused.
//!
//! What is in it came from a session: a target is a path or a name the
//! session chose, and the file may have been edited, or written by
//! anything, since. So it is read strictly, as `sv2 audit` reads the log:
//! the exact keys, each once, every value checked, within size limits, and
//! anything else is refused whole, never guessed at.

use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use sv2_common::{valid_host_user, valid_profile, valid_session_id, Error, Obelus};

use super::json::quoted;
pub use super::parse::Source;
use super::parse::{json, Json};

/// The first key, and the versions of the format this sv2 reads.
pub const FORMAT_KEY: &str = "sv2-denials";
pub const FORMAT_VERSIONS: [u32; 2] = [1, 2];

/// The keys of version 1, at the top and of each denial.
const TOP_KEYS: [&str; 6] = [
    FORMAT_KEY,
    "session",
    "host-user",
    "profile",
    "policy",
    "denials",
];
const DENIAL_KEYS: [&str; 4] = ["operation", "target", "source", "count"];
/// What version 2 adds.
const TOP_KEYS_2: [&str; 9] = [
    "policy-changed",
    "started",
    "state",
    "ended",
    "terminal",
    "command",
    "reports",
    "hidden-noise",
    "not-understood",
];
const TOP_OPTIONAL_2: [&str; 5] = [
    "sv2-itself",
    "recorder",
    "recording-stopped",
    "unreadable-lines",
    "write-dirs",
];
const DENIAL_KEYS_2: [&str; 5] = ["processes", "first-seen", "last-seen", "allowable", "rule"];
const DENIAL_OPTIONAL_2: [&str; 3] = ["remedy", "noise", "danger"];
const RULE_KEYS: [&str; 6] = ["kind", "part", "component", "line", "text", "note"];

/// The largest file read.
pub const MAX_FILE: u64 = 4 * 1024 * 1024;
/// The most denials a file has: as many distinct denials as `sv2 audit`
/// keeps of a session.
pub const MAX_DENIALS: usize = 10_000;
/// The longest operation and target, as `sv2 audit` reads them in the log.
const MAX_OPERATION: usize = 64;
const MAX_TARGET: usize = 4096;
/// The longest policy name: `sv2/component/` and a name.
const MAX_POLICY: usize = 64;

/// One distinct denial.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Denial {
    pub operation: String,
    /// Empty for an operation without one.
    pub target: String,
    pub source: Source,
    pub count: u64,
}

/// The distinct denials of a session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Denials {
    pub session: String,
    pub host_user: String,
    pub profile: String,
    pub policy: Option<String>,
    /// The directories of the workspace the session could write
    /// (`write-dirs`), when the file says.
    pub write_dirs: Option<Vec<String>>,
    pub denials: Vec<Denial>,
}

impl Denials {
    /// The text of version 1 of the file: one denial a line. sv2 writes
    /// version 2 (render.rs); this is what an older sv2 wrote.
    #[cfg(test)]
    pub fn text(&self) -> String {
        let policy = self.policy.as_deref().map_or("null".to_string(), quoted);
        let mut out = format!(
            "{{\n  {}: 1,\n  \"session\": {},\n  \"host-user\": {},\n  \"profile\": {},\n  \"policy\": {policy},\n  \"denials\": [",
            quoted(FORMAT_KEY),
            quoted(&self.session),
            quoted(&self.host_user),
            quoted(&self.profile),
        );
        for (i, d) in self.denials.iter().enumerate() {
            out.push_str(if i == 0 { "\n    " } else { ",\n    " });
            out.push_str(&format!(
                "{{\"operation\": {}, \"target\": {}, \"source\": {}, \"count\": {}}}",
                quoted(&d.operation),
                quoted(&d.target),
                quoted(&d.source.text()),
                d.count
            ));
        }
        out.push_str(if self.denials.is_empty() {
            "]\n}\n"
        } else {
            "\n  ]\n}\n"
        });
        out
    }

    /// A file's text read back, or what is wrong with it. Exactly the keys
    /// of its version, each once, in any order.
    pub fn parse(text: &str) -> Result<Denials, Error> {
        if text.len() as u64 > MAX_FILE {
            return Err(malformed(format!(
                "it is larger than {} MiB",
                MAX_FILE / 1024 / 1024
            )));
        }
        let Some(Json::Object(fields)) = json(text) else {
            return Err(malformed("it is not one JSON object"));
        };
        let version = fields
            .iter()
            .find(|(k, _)| k == FORMAT_KEY)
            .and_then(|(_, v)| match v {
                Json::Number(n) => FORMAT_VERSIONS.iter().find(|v| v.to_string() == *n),
                _ => None,
            })
            .copied();
        let Some(version) = version else {
            return Err(malformed(format!(
                "\"{FORMAT_KEY}\" is not 1 or 2, the versions this sv2 reads"
            )));
        };
        let mut keys: Vec<&str> = TOP_KEYS.to_vec();
        let mut optional: Vec<&str> = Vec::new();
        if version >= 2 {
            keys.extend(TOP_KEYS_2);
            optional.extend(TOP_OPTIONAL_2);
        }
        let top = Fields::of(&fields, &keys, &optional, "the file")?;
        if version >= 2 {
            top.version_2()?;
        }
        let session = top.text("session", valid_session_id, "a session ID")?;
        let host_user = top.text("host-user", valid_host_user, "a user name")?;
        let profile = top.text("profile", valid_profile, "a profile name")?;
        let policy = match top.get("policy") {
            Json::Null => None,
            _ => Some(top.text("policy", valid_policy, "a policy name")?),
        };
        let Json::List(items) = top.get("denials") else {
            return Err(malformed("\"denials\" is not a list"));
        };
        if items.len() > MAX_DENIALS {
            return Err(malformed(format!(
                "it has {} denials, more than the {MAX_DENIALS} sv2 reads",
                items.len()
            )));
        }
        let mut denials = Vec::with_capacity(items.len());
        for (i, item) in items.iter().enumerate() {
            denials.push(denial(item, i + 1, version)?);
        }
        let write_dirs = match fields.iter().find(|(k, _)| k == "write-dirs") {
            None => None,
            Some((_, Json::List(dirs)))
                if (1..=sv2_common::MAX_WRITE_DIRS).contains(&dirs.len()) =>
            {
                let dirs: Option<Vec<String>> = dirs
                    .iter()
                    .map(|d| match d {
                        Json::Text(t) if t.starts_with('/') && valid_target(t) => Some(t.clone()),
                        _ => None,
                    })
                    .collect();
                Some(
                    dirs.ok_or_else(|| {
                        malformed("\"write-dirs\" is not a list of absolute paths")
                    })?,
                )
            }
            Some(_) => {
                return Err(malformed(format!(
                    "\"write-dirs\" is not a list of 1 to {} paths",
                    sv2_common::MAX_WRITE_DIRS
                )))
            }
        };
        Ok(Denials {
            session,
            host_user,
            profile,
            policy,
            write_dirs,
            denials,
        })
    }
}

/// The error of a file that is not one of denials: one place, so one
/// obelus, whatever is wrong with it.
fn malformed(why: impl Into<String>) -> Error {
    Error::new(
        format!(
            "not a file of denials as sv2 audit --save writes them: {}",
            why.into()
        ),
        Obelus("crumpled almanac"),
    )
}

/// The fields of an object, which must be exactly `keys`, each once.
struct Fields<'a> {
    fields: &'a [(String, Json)],
    what: String,
}

impl<'a> Fields<'a> {
    /// The fields, which must have each of `keys` and may have each of
    /// `optional`, once, and nothing else.
    fn of(
        fields: &'a [(String, Json)],
        keys: &[&str],
        optional: &[&str],
        what: &str,
    ) -> Result<Fields<'a>, Error> {
        for (i, (k, _)) in fields.iter().enumerate() {
            if !keys.contains(&k.as_str()) && !optional.contains(&k.as_str()) {
                return Err(malformed(format!(
                    "{what} has a key sv2 does not know: {}",
                    quoted(&super::parse::clean(&shortened(k)))
                )));
            }
            if fields[..i].iter().any(|(o, _)| o == k) {
                return Err(malformed(format!("{what} has \"{k}\" twice")));
            }
        }
        if let Some(k) = keys.iter().find(|k| !fields.iter().any(|(f, _)| f == *k)) {
            return Err(malformed(format!("{what} has no \"{k}\"")));
        }
        Ok(Fields {
            fields,
            what: what.to_string(),
        })
    }

    fn get(&self, key: &str) -> &'a Json {
        // `of` made sure every key is there.
        self.fields
            .iter()
            .find(|(k, _)| k == key)
            .map_or(&Json::Null, |(_, v)| v)
    }

    fn text(&self, key: &str, valid: impl Fn(&str) -> bool, is: &str) -> Result<String, Error> {
        match self.get(key) {
            Json::Text(t) if valid(t) => Ok(t.clone()),
            _ => Err(malformed(format!("\"{key}\" of {} is not {is}", self.what))),
        }
    }

    /// That `key`, when it is there, is what `fits` takes.
    fn check(&self, key: &str, fits: impl Fn(&Json) -> bool, is: &str) -> Result<(), Error> {
        match self.fields.iter().find(|(k, _)| k == key) {
            Some((_, v)) if !fits(v) => {
                Err(malformed(format!("\"{key}\" of {} is not {is}", self.what)))
            }
            _ => Ok(()),
        }
    }

    /// The keys version 2 adds at the top, each of its type. sv2 reads
    /// none of them, but a file that has them otherwise is not one it
    /// wrote.
    fn version_2(&self) -> Result<(), Error> {
        self.check("policy-changed", is_bool, "true or false")?;
        for key in ["started", "state", "ended", "terminal"] {
            self.check(key, |v| short_text(v) || *v == Json::Null, "text or null")?;
        }
        self.check("sv2-itself", short_text, "text")?;
        self.check(
            "recorder",
            |v| matches!(v, Json::Text(t) if super::NoRecorder::parse(t).is_some()),
            "\"off\" or \"not-admin\"",
        )?;
        self.check(
            "recording-stopped",
            |v| match v {
                Json::Object(f) => {
                    f.len() == 2
                        && matches!(v.get("at"), Some(t) if short_text(t) || *t == Json::Null)
                        && matches!(v.get("why"), Some(Json::Text(w)) if super::store::Stop::parse(w).is_some())
                }
                _ => false,
            },
            "an object of \"at\" and \"why\"",
        )?;
        self.check("unreadable-lines", whole, "a whole number")?;
        self.check(
            "command",
            |v| *v == Json::Null || texts(v),
            "a list of texts or null",
        )?;
        for key in ["reports", "hidden-noise", "not-understood"] {
            self.check(key, whole, "a whole number")?;
        }
        Ok(())
    }
}

fn is_bool(v: &Json) -> bool {
    matches!(v, Json::Bool(_))
}

/// Text of at most `MAX_TARGET` bytes, as every value of a file is.
fn short_text(v: &Json) -> bool {
    matches!(v, Json::Text(t) if valid_target(t))
}

fn texts(v: &Json) -> bool {
    matches!(v, Json::List(items) if items.len() <= MAX_DENIALS && items.iter().all(short_text))
}

/// A whole number from 0, as JSON writes it.
fn whole(v: &Json) -> bool {
    matches!(v, Json::Number(n) if n == "0") || count(v).is_some()
}

/// At most 64 characters of `s`, for a message.
fn shortened(s: &str) -> String {
    match s.char_indices().nth(64) {
        Some((at, _)) => format!("{}...", &s[..at]),
        None => s.to_string(),
    }
}

/// A policy name as a session record has it: a reference to a policy, a
/// built-in or the user's.
fn valid_policy(s: &str) -> bool {
    s.len() <= MAX_POLICY && sv2_common::policy::Ref::parse(s).is_some()
}

/// An operation as the sandbox names it.
fn valid_operation(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_OPERATION
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'*')
}

/// A target: a path or a name, which may hold anything but NUL.
fn valid_target(s: &str) -> bool {
    s.len() <= MAX_TARGET && !s.contains('\0')
}

/// A count: a whole number from 1, as JSON writes it.
fn count(v: &Json) -> Option<u64> {
    let Json::Number(n) = v else {
        return None;
    };
    if n.is_empty() || n.len() > 19 || n.starts_with('0') || !n.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    n.parse().ok()
}

fn denial(item: &Json, n: usize, version: u32) -> Result<Denial, Error> {
    let what = format!("denial {n}");
    let Json::Object(fields) = item else {
        return Err(malformed(format!("{what} is not an object")));
    };
    let mut keys: Vec<&str> = DENIAL_KEYS.to_vec();
    let mut optional: Vec<&str> = Vec::new();
    if version >= 2 {
        keys.extend(DENIAL_KEYS_2);
        optional.extend(DENIAL_OPTIONAL_2);
    }
    let f = Fields::of(fields, &keys, &optional, &what)?;
    if version >= 2 {
        f.check("processes", texts, "a list of texts")?;
        for key in ["first-seen", "last-seen"] {
            f.check(key, |v| short_text(v) || *v == Json::Null, "text or null")?;
        }
        f.check("allowable", is_bool, "true or false")?;
        f.check("remedy", short_text, "text")?;
        f.check("noise", |v| *v == Json::Bool(true), "true")?;
        f.check("danger", short_text, "text")?;
        let Json::Object(rule) = f.get("rule") else {
            return Err(malformed(format!("\"rule\" of {what} is not an object")));
        };
        let in_rule = format!("the rule of {what}");
        let r = Fields::of(rule, &["kind"], &RULE_KEYS[1..], &in_rule)?;
        r.check(
            "kind",
            |v| matches!(v, Json::Text(k) if ["unlisted", "builtin", "policy", "required"].contains(&k.as_str())),
            "a kind of rule",
        )?;
        for key in ["part", "component", "text", "note"] {
            r.check(key, short_text, "text")?;
        }
        r.check("line", |v| count(v).is_some(), "a line number")?;
    }
    let operation = f.text("operation", valid_operation, "an operation")?;
    let target = f.text("target", valid_target, "a target of at most 4096 bytes")?;
    let source = match f.get("source") {
        Json::Text(t) => Source::parse(t),
        _ => None,
    }
    .ok_or_else(|| {
        malformed(format!(
            "\"source\" of {what} is not a rule as a tag names it"
        ))
    })?;
    let count = count(f.get("count"))
        .ok_or_else(|| malformed(format!("\"count\" of {what} is not a number from 1")))?;
    Ok(Denial {
        operation,
        target,
        source,
        count,
    })
}

/// Read the file at `path`: a plain file, at most `MAX_FILE` bytes, opened
/// without blocking, so that a FIFO put in its place cannot hold sv2.
pub fn read(path: &Path) -> Result<Denials, Error> {
    let shown = path.display();
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .map_err(|e| {
            Error::new(
                format!("cannot read {shown}: {e}"),
                Obelus("diffident quill"),
            )
        })?;
    let is_file = f.metadata().map(|m| m.is_file()).unwrap_or(false);
    if !is_file {
        return Err(Error::new(
            format!("cannot read {shown}: it is not a file"),
            Obelus("hollow pinecone"),
        ));
    }
    let mut bytes = Vec::new();
    (&mut f)
        .take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| {
            Error::new(
                format!("cannot read {shown}: {e}"),
                Obelus("timid lamplighter"),
            )
        })?;
    let text = String::from_utf8(bytes)
        .map_err(|_| malformed("it is not UTF-8 text"))
        .and_then(|t| Denials::parse(&t));
    text.map_err(|e| e.context(|m| format!("{shown} is {m}")))
}

/// The error of `--save FILE` where FILE is there already, and is not to
/// be replaced.
fn there_already(path: &Path, obelus: Obelus) -> Error {
    Error::new(
        format!(
            "{} is there already: sv2 audit --save replaces a file only with --force",
            path.display()
        ),
        obelus,
    )
}

/// That nothing is at `path` (a file, a link, a directory), for `--save`
/// without `--force` to say before it reads the log; `write` makes sure.
pub fn nothing_at(path: &Path) -> Result<(), Error> {
    match path.symlink_metadata() {
        Ok(_) => Err(there_already(path, Obelus("possessive bookend"))),
        Err(_) => Ok(()),
    }
}

/// Write `text`, the JSON of a session's denials, to `path`, for the host
/// user alone: a new file beside it, so that a reader never sees half of
/// it. Without `replace`, it is linked into place, which never replaces
/// anything there (a file, a link, a directory); with it, renamed into
/// place, so that a link at `path` is replaced, not followed.
pub fn write(path: &Path, text: &str, replace: bool) -> Result<(), Error> {
    let shown = path.display();
    let name = path.file_name().ok_or_else(|| {
        Error::new(
            format!("cannot write {shown}: give the name of a file"),
            Obelus("nameless pelican"),
        )
    })?;
    let tmp = path.with_file_name(format!(
        ".{}.{}.tmp",
        name.to_string_lossy(),
        std::process::id()
    ));
    let written = (|| -> std::io::Result<()> {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        if replace {
            std::fs::rename(&tmp, path)
        } else {
            let linked = std::fs::hard_link(&tmp, path);
            let _ = std::fs::remove_file(&tmp);
            linked
        }
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    match written {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && !replace => {
            Err(there_already(path, Obelus("stubborn bookend")))
        }
        w => w.map_err(|e| {
            Error::new(
                format!("cannot write {shown}: {e}"),
                Obelus("smudged postcard"),
            )
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Denials {
        Denials {
            session: "0A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D".to_string(),
            host_user: "pat".to_string(),
            profile: "work".to_string(),
            policy: Some("mine".to_string()),
            write_dirs: None,
            denials: vec![
                Denial {
                    operation: "file-read-data".to_string(),
                    target: "/Users/pat/odd \"name\"\n\u{1}".to_string(),
                    source: Source::Unlisted,
                    count: 3,
                },
                Denial {
                    operation: "mach-lookup".to_string(),
                    target: "com.apple.pasteboard.1".to_string(),
                    source: Source::Policy(12),
                    count: 1,
                },
                Denial {
                    operation: "file-write-data".to_string(),
                    target: "/dev/disk0".to_string(),
                    source: Source::Required(7),
                    count: 1,
                },
            ],
        }
    }

    #[test]
    fn a_file_reads_back() {
        let d = sample();
        let text = d.text();
        assert!(text.starts_with("{\n  \"sv2-denials\": 1,\n"), "{text}");
        assert!(text.contains(
            "{\"operation\": \"mach-lookup\", \"target\": \"com.apple.pasteboard.1\", \"source\": \"policy:12\", \"count\": 1}"
        ));
        assert_eq!(Denials::parse(&text).unwrap(), d);
        let empty = Denials {
            policy: None,
            write_dirs: None,
            denials: Vec::new(),
            ..sample()
        };
        assert_eq!(Denials::parse(&empty.text()).unwrap(), empty);
    }

    #[test]
    fn anything_else_is_refused_and_says_why() {
        let text = sample().text();
        for (bad, says) in [
            ("", "not one JSON object"),
            ("[]", "not one JSON object"),
            (&text[..text.len() - 3], "not one JSON object"),
            (
                &text.replace("\"sv2-denials\": 1", "\"sv2-denials\": 3"),
                "is not 1 or 2",
            ),
            (
                &text.replace("\"sv2-denials\": 1", "\"sv2-denials\": \"1\""),
                "is not 1 or 2",
            ),
            (
                &text.replace("\"host-user\": \"pat\",", ""),
                "the file has no \"host-user\"",
            ),
            (
                &text.replace(
                    "\"profile\": \"work\",",
                    "\"profile\": \"work\", \"profile\": \"work\",",
                ),
                "has \"profile\" twice",
            ),
            (
                &text.replace(
                    "\"profile\": \"work\",",
                    "\"profile\": \"work\", \"extra\": 1,",
                ),
                "a key sv2 does not know: \"extra\"",
            ),
            (
                &text.replace("\"work\"", "\"Work\""),
                "is not a profile name",
            ),
            (
                &text.replace("0A1B2C3D-", "0a1b2c3d-"),
                "is not a session ID",
            ),
            (
                &text.replace("\"mine\"", "\"../x\""),
                "is not a policy name",
            ),
            (
                &text.replace("\"policy:12\"", "\"policy:012\""),
                "\"source\" of denial 2 is not a rule",
            ),
            (
                &text.replace("\"count\": 3", "\"count\": 0"),
                "\"count\" of denial 1 is not a number",
            ),
            (
                &text.replace("\"count\": 3", "\"count\": 1.5"),
                "\"count\" of denial 1",
            ),
            (
                &text.replace("\"file-write-data\"", "\"File Write\""),
                "\"operation\" of denial 3 is not an operation",
            ),
            (
                &text.replace("\"/dev/disk0\"", "\"/dev/\\u0000\""),
                "\"target\" of denial 3",
            ),
            (
                &text.replace(", \"count\": 1}", "}"),
                "denial 2 has no \"count\"",
            ),
            (
                &text.replace("\"denials\": [", "\"denials\": [1, "),
                "denial 1 is not an object",
            ),
        ] {
            let e = Denials::parse(bad).expect_err(bad);
            assert!(e.message().contains(says), "{bad}\n{}", e.message());
            assert!(
                e.message().starts_with("not a file of denials"),
                "{}",
                e.message()
            );
            assert_eq!(e.obelus(), "crumpled almanac");
        }
        // Too many, and too large.
        let many = Denials {
            denials: vec![sample().denials[1].clone(); MAX_DENIALS + 1],
            ..sample()
        };
        assert!(Denials::parse(&many.text())
            .unwrap_err()
            .message()
            .contains("more than the 10000"));
        let large = format!("{text}{}", " ".repeat(usize::try_from(MAX_FILE).unwrap()));
        assert!(Denials::parse(&large)
            .unwrap_err()
            .message()
            .contains("larger than 4 MiB"));
    }

    /// Version 2, as sv2 audit --save writes it now: version 1's keys and
    /// more, read the same.
    fn sample_2() -> String {
        r#"{
  "sv2-denials": 2,
  "session": "0A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D",
  "host-user": "pat",
  "profile": "work",
  "policy": "mine",
  "policy-changed": false,
  "started": "2026-12-24T07:51:58-08:00",
  "state": "ended",
  "ended": null,
  "terminal": "ttys004",
  "command": ["sh", "-c", "x"],
  "reports": 11,
  "hidden-noise": 0,
  "not-understood": 0,
  "denials": [
    {"operation": "file-read-data", "target": "/Users/pat/odd \"name\"\n\u0001", "source": "unlisted", "count": 3,
     "processes": ["cat"], "first-seen": "2026-12-24T07:51:59.204-08:00", "last-seen": null,
     "allowable": true, "rule": {"kind": "unlisted"}, "remedy": "do x"},
    {"operation": "mach-lookup", "target": "com.apple.pasteboard.1", "source": "policy:12", "count": 1,
     "processes": [], "first-seen": null, "last-seen": null, "allowable": false,
     "rule": {"kind": "policy", "line": 12, "text": "(deny mach-lookup)", "note": "written in mine at line 3"}},
    {"operation": "file-write-data", "target": "/dev/disk0", "source": "required:7", "count": 1,
     "processes": ["dd"], "first-seen": null, "last-seen": null, "allowable": false,
     "rule": {"kind": "required", "part": "last", "line": 7}, "noise": true}
  ]
}"#
        .to_string()
    }

    #[test]
    fn version_2_reads_as_version_1_and_is_as_strict() {
        // The same denials as version 1's sample.
        assert_eq!(Denials::parse(&sample_2()).unwrap(), sample());
        let text = sample_2();
        // One of sv2's own sessions says what it was for.
        let own = text.replace(
            "\"not-understood\": 0,",
            "\"not-understood\": 0, \"sv2-itself\": \"unpack home\",",
        );
        assert_eq!(Denials::parse(&own).unwrap(), sample());
        // A session without a recorder says so.
        let unrecorded = text.replace(
            "\"not-understood\": 0,",
            "\"not-understood\": 0, \"recorder\": \"off\",",
        );
        assert_eq!(Denials::parse(&unrecorded).unwrap(), sample());
        for (bad, says) in [
            (
                unrecorded.replace("\"recorder\": \"off\"", "\"recorder\": \"on\""),
                "\"recorder\" of the file is not \"off\"",
            ),
            (
                unrecorded.replace("\"recorder\": \"off\"", "\"recorder\": false"),
                "\"recorder\" of the file is not \"off\"",
            ),
            (
                unrecorded.replace("\"sv2-denials\": 2", "\"sv2-denials\": 1"),
                "the file has a key sv2 does not know: \"policy-changed\"",
            ),
            (
                own.replace("\"unpack home\"", "null"),
                "\"sv2-itself\" of the file is not text",
            ),
            (
                own.replace("\"sv2-denials\": 2", "\"sv2-denials\": 1"),
                "the file has a key sv2 does not know: \"policy-changed\"",
            ),
            (
                text.replace("\"reports\": 11,", ""),
                "the file has no \"reports\"",
            ),
            (
                text.replace("\"reports\": 11,", "\"reports\": 11, \"extra\": 1,"),
                "a key sv2 does not know: \"extra\"",
            ),
            (
                text.replace("\"reports\": 11", "\"reports\": -1"),
                "\"reports\" of the file is not a whole number",
            ),
            (
                text.replace("\"policy-changed\": false", "\"policy-changed\": 0"),
                "\"policy-changed\" of the file is not true or false",
            ),
            (
                text.replace("[\"sh\", \"-c\", \"x\"]", "[1]"),
                "\"command\" of the file is not a list of texts",
            ),
            (
                text.replace("\"allowable\": true, ", ""),
                "denial 1 has no \"allowable\"",
            ),
            (
                text.replace("\"remedy\": \"do x\"", "\"remedy\": null"),
                "\"remedy\" of denial 1 is not text",
            ),
            (
                text.replace("\"noise\": true", "\"noise\": false"),
                "\"noise\" of denial 3 is not true",
            ),
            (
                text.replace("{\"kind\": \"unlisted\"}", "{\"kind\": \"other\"}"),
                "\"kind\" of the rule of denial 1 is not a kind of rule",
            ),
            (
                text.replace(
                    "{\"kind\": \"unlisted\"}",
                    "{\"kind\": \"unlisted\", \"why\": \"x\"}",
                ),
                "the rule of denial 1 has a key sv2 does not know: \"why\"",
            ),
            (
                text.replace("{\"kind\": \"unlisted\"}", "\"unlisted\""),
                "\"rule\" of denial 1 is not an object",
            ),
            // Version 2's keys in a file that says it is version 1.
            (
                text.replace("\"sv2-denials\": 2", "\"sv2-denials\": 1"),
                "the file has a key sv2 does not know: \"policy-changed\"",
            ),
            // A version 1 file that says it is version 2.
            (
                sample()
                    .text()
                    .replace("\"sv2-denials\": 1", "\"sv2-denials\": 2"),
                "the file has no \"policy-changed\"",
            ),
        ] {
            let e = Denials::parse(&bad).expect_err(&bad);
            assert!(e.message().contains(says), "{says}\n{}", e.message());
            assert_eq!(e.obelus(), "crumpled almanac");
        }
    }

    #[test]
    fn writes_for_the_host_user_alone_and_reads_back() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("sv2-denials-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("saved.json");
        // A link where the file goes is replaced, not followed.
        let target = dir.join("target");
        std::os::unix::fs::symlink(&target, &path).unwrap();
        // Without replace, the link is left as it is, and not followed.
        let e = write(&path, &sample().text(), false).unwrap_err();
        assert_eq!(e.obelus(), "stubborn bookend");
        assert!(e.message().contains("--force"), "{}", e.message());
        assert!(!target.exists());
        assert!(std::fs::symlink_metadata(&path).unwrap().is_symlink());
        write(&path, &sample().text(), true).unwrap();
        assert!(!target.exists());
        let meta = std::fs::symlink_metadata(&path).unwrap();
        assert!(meta.is_file());
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        assert_eq!(read(&path).unwrap(), sample());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        // A file there is not replaced without replace, and nothing is
        // left beside it.
        assert!(write(&path, &sample_2(), false).is_err());
        assert_eq!(read(&path).unwrap(), sample());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        write(&path, &sample_2(), true).unwrap();
        assert_eq!(read(&path).unwrap(), sample());
        // A new file is written without replace.
        let new = dir.join("new.json");
        write(&new, &sample().text(), false).unwrap();
        assert_eq!(read(&new).unwrap(), sample());
        assert_eq!(
            std::fs::symlink_metadata(&new)
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        std::fs::remove_file(&new).unwrap();
        // A directory is not a file; a malformed file names itself.
        assert!(read(&dir).unwrap_err().message().contains("not a file"));
        std::fs::write(&path, "{\"sv2-denials\": 1}").unwrap();
        let e = read(&path).unwrap_err();
        assert!(
            e.message()
                .starts_with(&format!("{} is not a file of denials", path.display())),
            "{}",
            e.message()
        );
        std::fs::write(&path, b"\xff").unwrap();
        assert!(read(&path).unwrap_err().message().contains("not UTF-8"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

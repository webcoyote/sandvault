//! The file of a session's distinct denials: what `sv2 audit --session ID
//! --save FILE` writes, and `sv2 policy check NAME --replay FILE` reads
//! (TASK-0120).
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
//! What is in it came from a session: a target is a path or a name the
//! session chose, and the file may have been edited, or written by
//! anything, since. So it is read strictly, as `sv2 audit` reads the log:
//! the exact keys, each once, every value checked, within size limits, and
//! anything else is refused whole, never guessed at.

use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use sv2_common::{valid_host_user, valid_profile, valid_session_id, Error, Obelus};

pub use super::parse::Source;
use super::parse::{json, Json};

/// The first key, and the format's version.
pub const FORMAT_KEY: &str = "sv2-denials";
pub const FORMAT_VERSION: u32 = 1;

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
    pub denials: Vec<Denial>,
}

/// `s` as a JSON string: quoted, with `"`, `\` and every control
/// character escaped.
fn quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 || c == '\u{7f}' => {
                out.push_str(&format!("\\u{:04x}", u32::from(c)));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

impl Denials {
    /// The file's text: one denial a line.
    pub fn text(&self) -> String {
        let policy = self.policy.as_deref().map_or("null".to_string(), quoted);
        let mut out = format!(
            "{{\n  {}: {FORMAT_VERSION},\n  \"session\": {},\n  \"host-user\": {},\n  \"profile\": {},\n  \"policy\": {policy},\n  \"denials\": [",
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
    /// `text` writes, each once, in any order.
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
        let top = Fields::of(
            &fields,
            &[
                FORMAT_KEY,
                "session",
                "host-user",
                "profile",
                "policy",
                "denials",
            ],
            "the file",
        )?;
        if top.get(FORMAT_KEY) != &Json::Number(FORMAT_VERSION.to_string()) {
            return Err(malformed(format!(
                "\"{FORMAT_KEY}\" is not {FORMAT_VERSION}, the version this sv2 reads"
            )));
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
            denials.push(denial(item, i + 1)?);
        }
        Ok(Denials {
            session,
            host_user,
            profile,
            policy,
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
    fn of(fields: &'a [(String, Json)], keys: &[&str], what: &str) -> Result<Fields<'a>, Error> {
        for (i, (k, _)) in fields.iter().enumerate() {
            if !keys.contains(&k.as_str()) {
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

fn denial(item: &Json, n: usize) -> Result<Denial, Error> {
    let what = format!("denial {n}");
    let Json::Object(fields) = item else {
        return Err(malformed(format!("{what} is not an object")));
    };
    let f = Fields::of(fields, &["operation", "target", "source", "count"], &what)?;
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

/// Write `denials` to `path`, for the host user alone: a new file beside
/// it, renamed into place, so that a link at `path` is replaced, not
/// followed, and a reader never sees half of it.
pub fn write(path: &Path, denials: &Denials) -> Result<(), Error> {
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
        f.write_all(denials.text().as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written.map_err(|e| {
        Error::new(
            format!("cannot write {shown}: {e}"),
            Obelus("smudged postcard"),
        )
    })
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
                &text.replace("\"sv2-denials\": 1", "\"sv2-denials\": 2"),
                "is not 1",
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
        write(&path, &sample()).unwrap();
        assert!(!target.exists());
        let meta = std::fs::symlink_metadata(&path).unwrap();
        assert!(meta.is_file());
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        assert_eq!(read(&path).unwrap(), sample());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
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

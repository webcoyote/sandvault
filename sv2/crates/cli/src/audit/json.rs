//! JSON that `sv2 audit` writes: `--json`, and the file of `--save`.
//!
//! A small writer of its own, as parse.rs is a small reader of its own:
//! what it writes is a handful of shapes, and a target, a process name and
//! a command come from a session, so every string is escaped here, in one
//! place. Quotes, backslashes and every control character are escaped,
//! the C1 controls and the line and paragraph separators too, so that the
//! text is safe to print on a terminal and to read as JavaScript. A string
//! is a Rust string, so valid UTF-8: what the log gave that is not was
//! replaced (U+FFFD) when it was read.

use super::parse::valid_timestamp;

/// A JSON value, to write. Objects keep their keys in the order given.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(u64),
    Text(String),
    List(Vec<Value>),
    Object(Vec<(&'static str, Value)>),
}

impl Value {
    pub fn text(s: impl Into<String>) -> Value {
        Value::Text(s.into())
    }

    /// Text, or null.
    pub fn maybe(s: Option<impl Into<String>>) -> Value {
        s.map_or(Value::Null, |s| Value::Text(s.into()))
    }

    pub fn texts<S: AsRef<str>>(items: &[S]) -> Value {
        Value::List(
            items
                .iter()
                .map(|s| Value::Text(s.as_ref().to_string()))
                .collect(),
        )
    }

    /// Indented by two spaces a level, one key or item a line, with a line
    /// break at the end.
    pub fn pretty(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, Some(0));
        out.push('\n');
        out
    }

    /// On one line, without spaces: a line of JSON Lines (without its line
    /// break).
    pub fn compact(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, None);
        out
    }

    fn write(&self, out: &mut String, indent: Option<usize>) {
        let pad = |out: &mut String, n: usize| {
            out.push('\n');
            out.push_str(&"  ".repeat(n));
        };
        match self {
            Value::Null => out.push_str("null"),
            Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Number(n) => out.push_str(&n.to_string()),
            Value::Text(s) => out.push_str(&quoted(s)),
            Value::List(items) if items.is_empty() => out.push_str("[]"),
            Value::Object(fields) if fields.is_empty() => out.push_str("{}"),
            Value::List(items) => {
                out.push('[');
                for (i, v) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    if let Some(n) = indent {
                        pad(out, n + 1);
                    }
                    v.write(out, indent.map(|n| n + 1));
                }
                if let Some(n) = indent {
                    pad(out, n);
                }
                out.push(']');
            }
            Value::Object(fields) => {
                out.push('{');
                for (i, (k, v)) in fields.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    if let Some(n) = indent {
                        pad(out, n + 1);
                    }
                    out.push_str(&quoted(k));
                    out.push(':');
                    if indent.is_some() {
                        out.push(' ');
                    }
                    v.write(out, indent.map(|n| n + 1));
                }
                if let Some(n) = indent {
                    pad(out, n);
                }
                out.push('}');
            }
        }
    }
}

/// `s` as a JSON string: quoted, with `"`, `\`, every control character
/// (C0, DEL and C1), the line and paragraph separators, and the characters
/// that turn text around or hide it escaped.
pub fn quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            // Controls, and what turns text around or hides it, as
            // parse::clean takes out of text.
            c if c.is_control()
                || matches!(c,
                    '\u{200B}'..='\u{200F}'
                    | '\u{2028}'..='\u{202E}'
                    | '\u{2060}'..='\u{2069}'
                    | '\u{FEFF}') =>
            {
                out.push_str(&format!("\\u{:04x}", u32::from(c)));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A time in seconds since the epoch, and its milliseconds when known, as
/// RFC 3339 in local time with its offset: `2026-12-24T07:51:59.204-08:00`.
pub fn local_time(seconds: i64, millis: Option<u32>) -> Option<String> {
    let t: libc::time_t = seconds;
    // SAFETY: tm is plain integers (and a pointer that may be null), for
    // which all zeroes is a valid value.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are to live locals of the right types.
    if unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
        return None;
    }
    let off = tm.tm_gmtoff / 60;
    let sign = if off < 0 { '-' } else { '+' };
    let fraction = millis.map_or(String::new(), |m| format!(".{:03}", m.min(999)));
    Some(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{fraction}{sign}{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec,
        off.abs() / 60,
        off.abs() % 60
    ))
}

/// A time as the log writes it (`2026-12-24 15:51:59.204123+0000`) as
/// `local_time` writes it, to the millisecond.
pub fn log_time(t: &str) -> Option<String> {
    let seconds = super::show::timestamp_seconds(t)?;
    let millis = t.get(20..23)?.parse().ok()?;
    local_time(seconds, Some(millis))
}

/// Seconds and milliseconds of a time as the log writes it, as one number,
/// to tell how far apart two are.
pub fn log_millis(t: &str) -> Option<i64> {
    if !valid_timestamp(t) {
        return None;
    }
    let seconds = super::show::timestamp_seconds(t)?;
    let millis: i64 = t.get(20..23)?.parse().ok()?;
    Some(seconds * 1000 + millis)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_are_escaped_whatever_a_session_chose() {
        assert_eq!(quoted("plain/é"), "\"plain/é\"");
        assert_eq!(
            quoted("a\"b\\c\nd\re\tf\u{0}\u{1b}[2J\u{7f}\u{9b}\u{2028}\u{2029}"),
            "\"a\\\"b\\\\c\\nd\\re\\tf\\u0000\\u001b[2J\\u007f\\u009b\\u2028\\u2029\""
        );
        // What was not UTF-8 in the log was replaced as it was read.
        let lossy = String::from_utf8_lossy(b"/tmp/\xff\xfe").into_owned();
        assert_eq!(quoted(&lossy), "\"/tmp/\u{fffd}\u{fffd}\"");
        // Whatever it is, the parser of sv2 reads it back as it was.
        for s in [
            "a\"b\\c\nd\u{1}\u{1b}\u{7f}\u{85}\u{2028}x",
            "\u{fffd}",
            "",
            "/a b/'c'",
        ] {
            assert_eq!(
                super::super::parse::json(&quoted(s)),
                Some(super::super::parse::Json::Text(s.to_string())),
                "{s:?}"
            );
        }
    }

    #[test]
    fn pretty_and_compact() {
        let v = Value::Object(vec![
            ("a", Value::Number(1)),
            ("b", Value::List(vec![Value::text("x"), Value::Null])),
            ("c", Value::List(Vec::new())),
            ("d", Value::Object(vec![("e", Value::Bool(false))])),
            ("f", Value::Object(Vec::new())),
        ]);
        assert_eq!(
            v.pretty(),
            "{\n  \"a\": 1,\n  \"b\": [\n    \"x\",\n    null\n  ],\n  \"c\": [],\n  \"d\": {\n    \"e\": false\n  },\n  \"f\": {}\n}\n"
        );
        assert_eq!(
            v.compact(),
            "{\"a\":1,\"b\":[\"x\",null],\"c\":[],\"d\":{\"e\":false},\"f\":{}}"
        );
    }

    #[test]
    fn times_are_local_with_their_offset() {
        let t = local_time(1_798_083_025, Some(204)).unwrap();
        let shape = |t: &str| {
            let b = t.as_bytes();
            b.len() == 29
                && b[4] == b'-'
                && b[10] == b'T'
                && b[19] == b'.'
                && (b[23] == b'+' || b[23] == b'-')
                && b[26] == b':'
        };
        assert!(shape(&t), "{t}");
        assert!(t.contains(".204"), "{t}");
        let whole = local_time(1_798_083_025, None).unwrap();
        assert_eq!(whole.len(), 25, "{whole}");
        let from_log = log_time("2026-12-24 03:30:25.562205+0000").unwrap();
        assert_eq!(
            from_log,
            local_time(1_798_083_025, Some(562)).unwrap(),
            "{from_log}"
        );
        assert_eq!(log_time("2026-12-24"), None);
        assert_eq!(
            log_millis("2026-12-24 03:30:25.562205+0000"),
            Some(1_798_083_025_562)
        );
    }
}

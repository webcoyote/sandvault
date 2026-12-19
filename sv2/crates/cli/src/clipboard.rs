//! `sv2 clipboard copy` and `sv2 clipboard paste`: text between the
//! sandbox's clipboard and the host user's, when the user asks.
//!
//! A session has a clipboard of its own, a file the stand-in pbcopy and
//! pbpaste keep in the sandbox home (`guest/pbcopy.sh`). Nothing joins it to
//! the host user's clipboard: reading that would hand the sandbox whatever
//! was copied last, and writing it at a moment of its choosing would let the
//! sandbox put a command where the user pastes next. These two commands are
//! the only way across, and the user starts each one
//! (docs/SANDVAULT2-CLIPBOARD.md):
//!
//! - `copy`: the sandbox's clipboard onto the host's. What the sandbox
//!   wrote is checked first, as text from an adversary that is about to be
//!   pasted into a terminal: control characters and bidirectional overrides
//!   are refused, and what is copied is described on standard error.
//! - `paste`: the host's clipboard into the sandbox's. An item a password
//!   manager marked concealed is refused, unless the user says `--force`.
//!   Not all mark them: Apple's Passwords app does not (measured
//!   2026-12-01), so its passwords pass.
//!
//! The sandbox user does the file work in the sandbox: the host only sends
//! standard input to, or reads standard output from, the stand-in run as
//! the sandbox user (review-guidelines §1), as `sv2 github token` does. The
//! host's clipboard is read and written by `clipboard.js`, run by osascript
//! as the host user.

use std::ffi::OsString;
use std::io::Write;
use std::process::{Command, ExitCode, Stdio};

use sv2_common::Error;
use sv2_common::Obelus;

use crate::said::{Block, Value};
use crate::ProfileLine;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    /// The sandbox's clipboard onto the host's.
    Copy,
    /// The host's clipboard into the sandbox's; with `force`, a password
    /// too.
    Paste { force: bool },
}

impl Verb {
    /// What the stand-in in the sandbox is run as.
    pub fn guest_name(self) -> &'static str {
        match self {
            Verb::Copy => "pbpaste",
            Verb::Paste { .. } => "pbcopy",
        }
    }
}

/// Reads and writes the host user's clipboard. See the file.
const SCRIPT: &str = include_str!("clipboard.js");

/// For tests: the name of a pasteboard to use in place of the user's
/// clipboard, which a test must not change. It only redirects what the host
/// user's own sv2 does with the host user's own pasteboards.
pub const PASTEBOARD_VAR: &str = "SV_TEST_PASTEBOARD";

/// The most `copy` takes. A clipboard is for a command or a snippet; more
/// than this is a file, which the user can read from the workspace.
pub const MAX_COPY: usize = 1024 * 1024;

/// The script, asked to `read` or `write` the pasteboard.
fn host_command(op: &str, pasteboard: Option<&OsString>) -> Command {
    let mut c = Command::new("/usr/bin/osascript");
    c.args(["-l", "JavaScript", "-e", SCRIPT, op]);
    if let Some(name) = pasteboard {
        c.arg(name);
    }
    c.current_dir("/");
    c
}

/// Characters refused in what `copy` takes: ones a terminal acts on rather
/// than shows (C0 and C1 controls, DEL, and a carriage return that does not
/// end a line), and the bidirectional controls that make text read
/// differently from how it runs ("Trojan Source", CVE-2021-42574). Tab and
/// newline are text.
fn refused(c: char, next: Option<char>) -> bool {
    match c {
        '\t' | '\n' => false,
        '\r' => next != Some('\n'),
        '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' => true,
        '\u{061c}' | '\u{200e}' | '\u{200f}' => true,
        '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => true,
        _ => false,
    }
}

/// Characters that show as nothing. Said, not refused: a zero-width joiner
/// is part of many emoji.
fn invisible(c: char) -> bool {
    matches!(
        c,
        '\u{00ad}' | '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{2060}' | '\u{feff}'
    )
}

/// What `copy` is about to put on the host's clipboard.
#[derive(Debug, PartialEq, Eq)]
pub struct Checked {
    pub text: String,
    pub lines: usize,
    pub invisible: usize,
}

/// Checks what the sandbox's clipboard held, before the host's gets it.
pub fn check_copied(bytes: &[u8]) -> Result<Checked, Error> {
    if bytes.is_empty() {
        return Err(Error::new(
            "the sandbox's clipboard is empty; your clipboard was not changed",
            Obelus("haphazard anvil"),
        ));
    }
    if bytes.len() > MAX_COPY {
        return Err(Error::new(
            format!(
                "the sandbox's clipboard holds {} bytes, more than the {MAX_COPY} that \
             sv2 clipboard copy takes; your clipboard was not changed",
                bytes.len()
            ),
            Obelus("giddy nutmeg"),
        ));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| {
        Error::new(
            "the sandbox's clipboard is not UTF-8 text; your clipboard was not changed",
            Obelus("cheeky croquet"),
        )
    })?;
    let mut chars = text.chars().peekable();
    let mut line = 1;
    let mut hidden = 0;
    while let Some(c) = chars.next() {
        if refused(c, chars.peek().copied()) {
            return Err(Error::new(
                format!(
                    "the sandbox's clipboard holds U+{:04X} on line {line}, a character a \
                 terminal acts on or that changes how text reads; your clipboard was \
                 not changed. To see it in the sandbox: pbpaste | cat -v",
                    c as u32
                ),
                Obelus("bewildered earwig"),
            ));
        }
        if c == '\n' {
            line += 1;
        }
        if invisible(c) {
            hidden += 1;
        }
    }
    let lines = text.lines().count();
    Ok(Checked {
        text: text.to_string(),
        lines,
        invisible: hidden,
    })
}

/// The first line of `text`, as far as `max` characters, for a person to
/// read: what is not printable is shown as an escape.
pub fn first_line(text: &str, max: usize) -> String {
    let line = text.lines().next().unwrap_or("");
    let mut out = String::new();
    for (n, c) in line.chars().enumerate() {
        if n == max {
            out.push('…');
            break;
        }
        if c.is_control() || invisible(c) {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    out
}

/// What is said on standard error once `copy` is done.
pub fn copy_report(c: &Checked, profile: &str) -> Block {
    let lines = if c.lines == 1 { " line" } else { " lines" };
    let mut b = Block::new("Copy from profile", profile).field(
        "copied",
        Value::new()
            .count(c.text.len().to_string())
            .plain(" bytes, ")
            .count(c.lines.to_string())
            .plain(lines),
    );
    b.push("first line", first_line(&c.text, 40));
    if c.lines > 1 || c.text.ends_with('\n') {
        b.more("note", "has line breaks: a terminal may run it on paste");
    }
    if c.invisible > 0 {
        b.more(
            "note",
            Value::new()
                .plain("has ")
                .count(c.invisible.to_string())
                .plain(" invisible characters"),
        );
    }
    b
}

/// `sv2 clipboard copy` or `paste`. `session` runs the stand-in in the
/// profile's sandbox as `guest_name()`.
pub fn run(p: &ProfileLine, session: Command, verb: Verb) -> ExitCode {
    let pasteboard = std::env::var_os(PASTEBOARD_VAR).filter(|v| !v.is_empty());
    let result = match verb {
        Verb::Copy => copy(p, session, pasteboard.as_ref()),
        Verb::Paste { force } => paste(p, session, pasteboard.as_ref(), force),
    };
    match result {
        Ok(block) => {
            crate::said::say(&block);
            ExitCode::SUCCESS
        }
        Err(e) => crate::fail(&e),
    }
}

fn copy(
    p: &ProfileLine,
    mut session: Command,
    pasteboard: Option<&OsString>,
) -> Result<Block, Error> {
    let out = session
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| Error::new(format!("cannot run sudo: {e}"), Obelus("giddy aardvark")))?;
    if !out.status.success() {
        return Err(Error::new(format!("the sandbox could not read its clipboard ({}, see above); your clipboard was not changed", out.status), Obelus("sprightly pancake")));
    }
    let checked = check_copied(&out.stdout)?;
    let mut host = host_command("write", pasteboard)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| {
            Error::new(
                format!("cannot run /usr/bin/osascript: {e}"),
                Obelus("intrepid radish"),
            )
        })?;
    let written = host
        .stdin
        .take()
        .expect("stdin is piped")
        .write_all(checked.text.as_bytes());
    let status = host.wait().map_err(|e| {
        Error::new(
            format!("/usr/bin/osascript did not end cleanly: {e}"),
            Obelus("glum albatross"),
        )
    })?;
    if written.is_err() || !status.success() {
        return Err(Error::new(
            format!("could not put the text on your clipboard ({status}, see above)."),
            Obelus("gilded teaspoon"),
        ));
    }
    Ok(copy_report(&checked, &p.name))
}

fn paste(
    p: &ProfileLine,
    mut session: Command,
    pasteboard: Option<&OsString>,
    force: bool,
) -> Result<Block, Error> {
    let op = if force { "read-concealed" } else { "read" };
    let out = host_command(op, pasteboard)
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| {
            Error::new(
                format!("cannot run /usr/bin/osascript: {e}"),
                Obelus("gleeful aardvark"),
            )
        })?;
    let concealed = match out.status.code() {
        Some(0) => false,
        Some(5) if force => true,
        Some(3) => {
            return Err(Error::new(
                "your clipboard holds a password (marked concealed by a password manager); \
                 not pasted. To paste it anyway: sv2 clipboard paste --force",
                Obelus("woebegone macaroon"),
            ))
        }
        Some(4) => {
            return Err(Error::new(
                "your clipboard has no text; nothing was pasted",
                Obelus("glum narwhal"),
            ))
        }
        _ => {
            return Err(Error::new(
                format!("could not read your clipboard ({}, see above).", out.status),
                Obelus("wistful abacus"),
            ))
        }
    };
    let mut child = session
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| {
            Error::new(
                format!("cannot run sudo: {e}"),
                Obelus("verbose crankshaft"),
            )
        })?;
    let written = child
        .stdin
        .take()
        .expect("stdin is piped")
        .write_all(&out.stdout);
    let status = child.wait().map_err(|e| {
        Error::new(
            format!("sudo did not end cleanly: {e}"),
            Obelus("twitchy nutmeg"),
        )
    })?;
    if written.is_err() || !status.success() {
        return Err(Error::new(
            format!("the sandbox could not keep the text in its clipboard ({status}, see above)"),
            Obelus("hopeful cobbler"),
        ));
    }
    let what = if concealed { "a password of " } else { "" };
    Ok(Block::new("Paste into profile", p.name.as_str()).field(
        "pasted",
        Value::new()
            .plain(what)
            .count(out.stdout.len().to_string())
            .plain(" bytes"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_copy_takes() {
        let c = check_copied("echo hi\tthere\r\nünï 👨‍👩‍👧\n".as_bytes()).unwrap();
        assert_eq!(c.lines, 2);
        // The two zero-width joiners of the family.
        assert_eq!(c.invisible, 2);

        for (bad, what) in [
            (&b""[..], "is empty"),
            (&b"\xff\xfe"[..], "not UTF-8"),
            (b"ls\x1b[2Jrm -rf ~", "U+001B on line 1"),
            (b"a\nb\rc", "U+000D on line 2"),
            (b"x\x7f", "U+007F"),
            ("\u{85}".as_bytes(), "U+0085"),
            ("ok\n\nif x \u{202e} y".as_bytes(), "U+202E on line 3"),
            ("\u{2066}".as_bytes(), "U+2066"),
            (b"\x00", "U+0000"),
        ] {
            let e = check_copied(bad).unwrap_err();
            assert!(e.message().contains(what), "{bad:?}: {e:?}");
            assert!(
                e.message().contains("your clipboard was not changed"),
                "{e:?}"
            );
        }
        let big = vec![b'a'; MAX_COPY + 1];
        assert!(check_copied(&big)
            .unwrap_err()
            .message()
            .contains("more than"));
        assert!(check_copied(&big[1..]).is_ok());
    }

    #[test]
    fn the_report_says_what_was_copied() {
        let one = check_copied(b"git status").unwrap();
        let shown = |b: Block| crate::said::lines(&[b], 80, false).join("\n");
        assert_eq!(
            shown(copy_report(&one, "work")),
            "sv2: Copy from profile work\n  copied:      10 bytes, 1 line\n  first line:  git status"
        );
        let more = check_copied("a\u{200b}b\nc\n".as_bytes()).unwrap();
        let r = shown(copy_report(&more, "work"));
        assert!(r.contains("2 lines"), "{r}");
        assert!(r.contains("first line:  a\\u{200b}b"), "{r}");
        assert!(r.contains("line break"), "{r}");
        assert!(r.contains("1 invisible"), "{r}");
        // Short enough for a narrow terminal, at the longest it gets.
        let long = check_copied(format!("{}\n\u{200b}", "x".repeat(500)).as_bytes()).unwrap();
        for line in crate::said::lines(&[copy_report(&long, "abcdefghijklmnop")], 60, false) {
            assert!(line.chars().count() <= 60, "{line}");
        }
        // One line with Enter at its end still runs when pasted.
        let enter = check_copied(b"make\n").unwrap();
        assert!(shown(copy_report(&enter, "w")).contains("line break"));
    }

    #[test]
    fn the_first_line_is_cut_and_escaped() {
        assert_eq!(first_line("abc\ndef", 72), "abc");
        assert_eq!(first_line("abcdef", 3), "abc…");
        assert_eq!(first_line("a\tb", 72), "a\\u{9}b");
        assert_eq!(first_line("", 72), "");
    }

    #[test]
    fn the_sandbox_runs_the_stand_in_the_right_way_round() {
        assert_eq!(Verb::Copy.guest_name(), "pbpaste");
        assert_eq!(Verb::Paste { force: true }.guest_name(), "pbcopy");
    }

    /// The script against a pasteboard of its own, never the user's
    /// clipboard. Where no pasteboard can be reached (in a sandbox, on a
    /// runner with nobody logged in) that is said, and nothing is checked.
    #[test]
    fn the_host_script_reads_and_writes_a_pasteboard() {
        let name = OsString::from("sv2-test-clipboard");
        let write = |text: &[u8]| {
            let mut c = host_command("write", Some(&name))
                .stdin(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            c.stdin.take().unwrap().write_all(text).unwrap();
            c.wait_with_output().unwrap()
        };
        let read = || host_command("read", Some(&name)).output().unwrap();

        let out = write("a b\nünï\n\n".as_bytes());
        let err = String::from_utf8_lossy(&out.stderr);
        if !out.status.success() && err.contains("cannot reach the pasteboard") {
            eprintln!("SKIPPED the_host_script_reads_and_writes_a_pasteboard: no pasteboard here");
            return;
        }
        assert!(out.status.success(), "{err}");
        let out = read();
        assert_eq!(out.status.code(), Some(0));
        assert_eq!(out.stdout, "a b\nünï\n\n".as_bytes());

        assert!(!write(b"\xff\xfe").status.success());
        assert_eq!(write(b"").status.code(), Some(0));
        assert_eq!(read().status.code(), Some(4));
    }
}

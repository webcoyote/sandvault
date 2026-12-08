//! Tests that read the source of every crate for the messages a user sees
//! (docs/OBELUS.md): every place that makes an error or a warning gives
//! it an obelus, and the obelus is the last thing in it.
//!
//! They read text, not types, so they are a net and not a proof: a message
//! made in a way they do not look for is not checked. What they look for:
//! the argument of `fail(`, `error(`, `warn(`, `err(`, `Err(`, `.ok_or(`,
//! `.ok_or_else(`, `.map_err(`, `.fatal(`, `UsageError::of(`,
//! `UsageError::unknown(` and `bad_use(`, and `eprintln!` of a line that
//! starts `Error:` or `Warning:`. An argument that makes text (a string
//! literal with a letter in it) must hold an obelus; one that passes on an
//! error made elsewhere (`fail(&e)`) is that error's. `.map_err(|e|
//! e.to_string())` passes on the operating system's own text, which has
//! none, so it is refused. A message may end with a parameter that is an
//! obelus (`o: Obelus` ... `format!("... {o}")`): the caller gives it.

use std::path::{Path, PathBuf};

/// Spelled in parts, so that this file does not count as a use.
fn open() -> &'static str {
    concat!("Obel", "us(\"")
}

const CALLS: &[&str] = &[
    "fail(",
    "error(",
    "warn(",
    "Err(",
    ".ok_or(",
    ".ok_or_else(",
    ".map_err(",
    ".fatal(",
    "UsageError::of(",
    "UsageError::unknown(",
    "bad_use(",
    "eprintln!(",
    // The policy parser's errors, with their line: `err(line, "...")`.
    "err(",
];

fn crates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

fn sources() -> Vec<(String, String)> {
    let root = crates();
    let mut files = Vec::new();
    walk(&root, &mut files);
    files.sort();
    files
        .into_iter()
        .filter(|f| {
            // Tests and test data make no messages for a user.
            let s = f.to_string_lossy();
            !s.ends_with("/tests.rs") && !s.contains("/tests/") && !s.ends_with("obelus_check.rs")
        })
        .map(|f| {
            let text = std::fs::read_to_string(&f).unwrap();
            let name = f.strip_prefix(&root).unwrap().display().to_string();
            (name, without_tests(&text).to_string())
        })
        .collect()
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            walk(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The text before the file's test module.
fn without_tests(text: &str) -> &str {
    text.find("#[cfg(test)]\nmod tests")
        .map_or(text, |at| &text[..at])
}

/// The text from `start`, just after an opening bracket, to its closing
/// one; string and character literals are stepped over.
fn balanced(text: &str, start: usize) -> &str {
    let b = text.as_bytes();
    let (mut depth, mut i) = (1usize, start);
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
            }
            b'\'' if i + 2 < b.len() && (b[i + 2] == b'\'' || b[i + 1] == b'\\') => {
                i += if b[i + 1] == b'\\' { 3 } else { 2 };
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return &text[start..i];
                }
            }
            _ => {}
        }
        i += 1;
    }
    &text[start..]
}

/// The string literals in `expr`, raw (escapes left in).
fn literals(expr: &str) -> Vec<&str> {
    let b = expr.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\'' && i + 2 < b.len() && (b[i + 2] == b'\'' || b[i + 1] == b'\\') {
            i += if b[i + 1] == b'\\' { 4 } else { 3 };
            continue;
        }
        if b[i] == b'"' {
            let start = i + 1;
            i += 1;
            while i < b.len() && b[i] != b'"' {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            out.push(&expr[start..i.min(expr.len())]);
        }
        i += 1;
    }
    out
}

/// Whether a literal is text for a user: a letter outside `{...}`.
fn is_text(literal: &str) -> bool {
    let mut depth = 0;
    for c in literal.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            c if depth == 0 && c.is_ascii_alphabetic() => return true,
            _ => {}
        }
    }
    false
}

/// The functions of a file that return a message (`-> String`) written
/// with a `format!` of text, and hold no obelus: a call of one where an
/// error is made passes that text on without one.
fn writers_without_obelus(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for (at, _) in text.match_indices("fn ") {
        let before = text[..at].chars().next_back();
        if before.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
            continue;
        }
        let rest = &text[at + 3..];
        let name_len = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(0);
        let name = &rest[..name_len];
        let Some(open_at) = rest.find('{') else {
            continue;
        };
        if name.is_empty() || !rest[..open_at].contains("-> String") {
            continue;
        }
        let body = balanced(text, at + 3 + open_at + 1);
        let writes = body.contains("format!(") && literals(body).iter().any(|l| is_text(l));
        if writes && !body.contains(open()) {
            out.push(name);
        }
    }
    out
}

/// The name of the call whose argument list `at` is in: `format` for
/// `format!(.., at)`, `bad_use` for `bad_use(.., at)`.
fn enclosing_call(text: &str, at: usize) -> Option<&str> {
    let b = text.as_bytes();
    let mut depth = 0usize;
    let mut i = at;
    while i > 0 {
        i -= 1;
        match b[i] {
            b')' | b']' | b'}' => depth += 1,
            b'(' | b'[' | b'{' if depth > 0 => depth -= 1,
            b'(' => {
                let name = text[..i].trim_end_matches('!');
                let start = name
                    .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                    .map_or(0, |s| s + 1);
                return Some(&name[start..]);
            }
            b'[' | b'{' => return None,
            _ => {}
        }
    }
    None
}

fn line_of(text: &str, at: usize) -> usize {
    text[..at].matches('\n').count() + 1
}

/// Every place that makes an error or a warning gives it an obelus.
#[test]
fn every_error_and_warning_has_an_obelus() {
    let mut missing = Vec::new();
    let mut checked = 0;
    for (name, text) in sources() {
        let writers = writers_without_obelus(&text);
        for call in CALLS {
            for (at, _) in text.match_indices(call) {
                // A whole name: not `is_error(`, not `fn fail(`.
                let first = call.as_bytes()[0];
                if first.is_ascii_alphabetic() {
                    let before = text[..at].chars().next_back();
                    if before.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
                        continue;
                    }
                    if text[..at].ends_with("fn ") {
                        continue;
                    }
                }
                let expr = balanced(&text, at + call.len());
                let mut lits = literals(expr);
                // The first argument of these names a command, not a message.
                if matches!(*call, "UsageError::of(" | "bad_use(")
                    && expr.trim_start().starts_with('"')
                {
                    lits.remove(0);
                }
                if *call == "eprintln!(" {
                    // Only a line that is an error or a warning, and that
                    // has text of its own after the word: "Error: {e}"
                    // passes on an error made elsewhere.
                    let own = lits.first().and_then(|l| {
                        l.strip_prefix("Error: ")
                            .or_else(|| l.strip_prefix("Warning: "))
                    });
                    match own {
                        Some(rest) if is_text(rest) => lits = vec![rest],
                        _ => continue,
                    }
                }
                // Only the other error's text: in .map_err that is the
                // operating system's (or a library's), which has no obelus.
                let bare = |l: &&str| matches!(*l, "{}" | "{e}" | "{err}" | "{error}");
                let passes_os_text = *call == ".map_err("
                    && (lits.iter().any(bare) || (lits.is_empty() && expr.contains("to_string()")));
                // Text of its own, or one value joined to another ("{}: {e}").
                let makes_text = lits
                    .iter()
                    .any(|l| is_text(l) || (!bare(l) && l.contains('{')));
                // A call of a function of this file that writes the text.
                let calls_writer = lits.is_empty()
                    && writers.iter().any(|w| {
                        expr.match_indices(&format!("{w}(")).any(|(i, _)| {
                            let b = expr[..i].chars().next_back();
                            !b.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
                        })
                    });
                if !(makes_text || passes_os_text || calls_writer) {
                    continue;
                }
                checked += 1;
                // Or the caller's obelus, given as a parameter `o: Obelus`
                // and placed last: `format!("... {o}")`.
                let ends_with_param = lits.iter().any(|l| {
                    l.strip_suffix('}')
                        .and_then(|l| l.rsplit_once('{'))
                        .is_some_and(|(_, p)| {
                            !p.is_empty() && text.contains(&format!("{p}: Obelus"))
                        })
                });
                if !expr.contains(open()) && !ends_with_param {
                    let first_line = expr.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
                    missing.push(format!(
                        "{name}:{}: {}{}",
                        line_of(&text, at),
                        call,
                        first_line.trim()
                    ));
                }
            }
        }
    }
    assert!(checked > 100, "only {checked} messages found");
    assert!(
        missing.is_empty(),
        "{} messages without an obelus:\n{}",
        missing.len(),
        missing.join("\n")
    );
}

/// The obelus ends its message: it is the last argument of its `format!`,
/// whose text ends with the `{}` it fills. `help.rs` finds it there to dim.
#[test]
fn every_obelus_ends_its_message() {
    let mut wrong = Vec::new();
    let mut checked = 0;
    for (name, text) in sources() {
        for (at, _) in text.match_indices(open()) {
            // Not a message being written: the type, or report.rs styling it.
            let before = text[..at].trim_end();
            if before.ends_with("struct") || before.ends_with(".obelus(") {
                continue;
            }
            // Only an obelus given to a format! itself; one given to a
            // function, as `bad_use` is given one, is that function's to place.
            if enclosing_call(&text, at) != Some("format") {
                continue;
            }
            let Some(call) = text[..at].rfind("format!(") else {
                continue;
            };
            let body_start = call + "format!(".len();
            let body = balanced(&text, body_start);
            if body_start + body.len() < at {
                continue; // not inside that format!
            }
            checked += 1;
            let format = literals(body).first().copied().unwrap_or("");
            let after = &text[at..body_start + body.len()];
            let close = after.find(')').map_or(after, |c| &after[c + 1..]);
            let last = close.trim().trim_start_matches(',').trim().is_empty();
            if !format.ends_with("{}") || !last {
                wrong.push(format!("{name}:{}", line_of(&text, at)));
            }
        }
    }
    assert!(checked > 10, "only {checked} found");
    assert!(
        wrong.is_empty(),
        "an obelus that does not end its message (its format! must end with {{}} and take it last):\n{}",
        wrong.join("\n")
    );
}

#[test]
fn the_scanner_reads_what_it_should() {
    let text = "f(a, \"x (y)\", g(')'), [1], {2}) tail";
    assert_eq!(balanced(text, 2), "a, \"x (y)\", g(')'), [1], {2}");
    assert_eq!(literals("format!(\"a {b}\", '\"', \"c\")"), ["a {b}", "c"]);
    assert!(is_text("cannot read {}: {e}"));
    assert!(!is_text("{}: {e}"));
    assert!(!is_text("{e}"));
    assert!(!is_text("{}"));
}

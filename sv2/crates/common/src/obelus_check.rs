//! Tests that read the source of every crate for how errors reach a user
//! (docs/OBELUS.md).
//!
//! Most of the rules are the compiler's: an `Error` cannot be made without
//! an `Obelus`, neither has `Display`, so no obelus can be written into a
//! message, and `Error::shown` is the one place the two are joined. What is
//! left for the source to show:
//!
//! - no function returns its errors as a `String`, so every error that can
//!   reach a user is an `Error`, with its obelus;
//! - nothing prints "Error:" or "Warning:" by hand, outside the renderers;
//! - no obelus is written into a `format!`, not even its words (`.0`).
//!
//! They read text, not types: a net, not a proof.

use std::path::{Path, PathBuf};

/// Spelled in parts, so that this file does not count as a use.
fn open() -> &'static str {
    concat!("Obel", "us(")
}

fn crates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

/// Every source file but tests, with its name from `crates/` and its text
/// before its test module.
fn sources() -> Vec<(String, String)> {
    let root = crates();
    let mut files = Vec::new();
    walk(&root, &mut files);
    files.sort();
    files
        .into_iter()
        .filter(|f| {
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

/// Lines that are code: comments are left out.
fn code_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines()
        .enumerate()
        .map(|(i, l)| (i + 1, l))
        .filter(|(_, l)| !l.trim_start().starts_with("//"))
}

/// The text from `start`, just after an opening bracket, to its closing
/// one; string literals are stepped over.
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

/// Strings that are not errors a user sees: what each is, so that a new
/// one is a decision. `file` and a piece of its line.
const NOT_ERRORS: &[(&str, &str)] = &[];

/// No function returns its errors as a `String`: an error a user may see
/// is an `Error`, which cannot be made without its obelus.
#[test]
fn no_error_is_a_string() {
    let mut found = Vec::new();
    for (name, text) in sources() {
        for (n, line) in code_lines(&text) {
            let string_error = (line.contains("Result<") && line.contains(", String>"))
                || line.contains("Res<T> = Result<T, String>");
            let allowed = NOT_ERRORS
                .iter()
                .any(|(f, piece)| name == *f && line.contains(piece));
            if string_error && !allowed {
                found.push(format!("{name}:{n}: {}", line.trim()));
            }
        }
    }
    assert!(
        found.is_empty(),
        "{} errors that are a String, not an Error (or name them in NOT_ERRORS):\n{}",
        found.len(),
        found.join("\n")
    );
}

/// The renderers: the only places that print the word for an error or a
/// warning, from an `Error`.
const RENDERERS: &[&str] = &["cli/src/help.rs", "helper/src/main.rs"];

/// Nothing prints "Error:" or "Warning:" by hand: an error is printed from
/// an `Error`, by a renderer, with its obelus.
#[test]
fn errors_are_printed_only_by_the_renderers() {
    let mut found = Vec::new();
    for (name, text) in sources() {
        if RENDERERS.contains(&name.as_str()) {
            continue;
        }
        for (n, line) in code_lines(&text) {
            if line.contains("\"Error: ") || line.contains("\"Warning: ") {
                found.push(format!("{name}:{n}: {}", line.trim()));
            }
        }
    }
    assert!(found.is_empty(), "printed by hand:\n{}", found.join("\n"));
}

/// An obelus is never written into a message: not given to a `format!`
/// (the compiler refuses its `{}`), and its words not taken out (`.0`)
/// for one.
#[test]
fn an_obelus_is_never_in_a_message() {
    let mut found = Vec::new();
    let mut checked = 0;
    for (name, text) in sources() {
        for (at, _) in text.match_indices("format!(") {
            let body = balanced(&text, at + "format!(".len());
            checked += 1;
            if body.contains(open()) {
                let line = text[..at].matches('\n').count() + 1;
                found.push(format!("{name}:{line}"));
            }
        }
        for (n, line) in code_lines(&text) {
            if line.contains(open()) && line.contains("\").0") {
                found.push(format!("{name}:{n}: {}", line.trim()));
            }
        }
    }
    assert!(checked > 100, "only {checked} format! found");
    assert!(
        found.is_empty(),
        "an obelus in a message:\n{}",
        found.join("\n")
    );
}

#[test]
fn the_scanner_reads_what_it_should() {
    let text = "f(a, \"x (y)\", g(1), [1], {2}) tail";
    assert_eq!(balanced(text, 2), "a, \"x (y)\", g(1), [1], {2}");
    assert_eq!(
        code_lines("a\n  // b\nc").collect::<Vec<_>>(),
        [(1, "a"), (3, "c")]
    );
}

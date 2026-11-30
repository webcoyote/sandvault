//! `sv2 policy new NAME` on a terminal: a few questions, and a policy of
//! the user's written from `sv2/default` with the answers applied
//! (decided with Pat, 2026-11-30; docs/SANDVAULT2-POLICIES.md, "The
//! wizard").
//!
//! `sv2/default` carries markers: `; sv2-ask: KEY` after an include an
//! answer may leave out, and `;; sv2-slot: folders` where the user's
//! folders go. The file written is an ordinary policy, a comment above each
//! line, with the answers recorded at its top and a fingerprint of the rest.
//! `sv2 policy new NAME --again` writes it again from `sv2/default` as it
//! is then, with the recorded answers, so that a component sv2 later adds
//! to `sv2/default` reaches it too; it refuses once the rest was edited by
//! hand, which it would undo.

use std::io::{BufRead, Write};
use std::path::Path;

use sv2_common::policy::{self, builtin, fingerprint, DEFAULT_POLICY};

/// The yes-or-no questions, by the key `sv2/default` marks them with.
pub const ASKED: &[(&str, &str)] = &[
    ("network", "Network: IP networking and host names?"),
    ("chromium", "Playwright's headless Chromium?"),
    ("chrome", "Google Chrome, for sv2 --chrome?"),
    ("ios", "The iOS simulator, for sv2 run --ios?"),
];

const ANSWER: &str = ";; sv2-answer: ";
const MADE: &str = ";; sv2-made: ";
const SLOT: &str = ";; sv2-slot: folders";
const ASK: &str = "; sv2-ask: ";

/// Whether, and how, the sandbox shares a clipboard with the host user.
/// Asked and recorded; nothing applies it yet: sv2 has no clipboard bridge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clipboard {
    /// As today: none.
    None,
    /// The sandbox may write to the host user's clipboard.
    ToHost,
    /// And read it.
    BothWays,
}

impl Clipboard {
    fn word(self) -> &'static str {
        match self {
            Clipboard::None => "none",
            Clipboard::ToHost => "to-host",
            Clipboard::BothWays => "both-ways",
        }
    }
    fn from_word(w: &str) -> Option<Clipboard> {
        [Clipboard::None, Clipboard::ToHost, Clipboard::BothWays]
            .into_iter()
            .find(|c| c.word() == w)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answers {
    /// The yes-or-no answers, by key, in the order of `ASKED`.
    pub yes: Vec<(String, bool)>,
    /// Folders of the user's the sandbox may read.
    pub read: Vec<String>,
    /// And read and write.
    pub write: Vec<String>,
    pub clipboard: Clipboard,
}

impl Default for Answers {
    /// What `sv2/default` has: everything, no folders, no clipboard.
    fn default() -> Answers {
        Answers {
            yes: ASKED
                .iter()
                .map(|(k, _)| ((*k).to_string(), true))
                .collect(),
            read: Vec::new(),
            write: Vec::new(),
            clipboard: Clipboard::None,
        }
    }
}

impl Answers {
    fn get(&self, key: &str) -> bool {
        self.yes
            .iter()
            .find(|(k, _)| k == key)
            .is_none_or(|(_, v)| *v)
    }
    fn set(&mut self, key: &str, value: bool) {
        if let Some(e) = self.yes.iter_mut().find(|(k, _)| k == key) {
            e.1 = value;
        }
    }
}

/// The rule a folder becomes.
fn folder_rule(path: &str, write: bool) -> String {
    let ops = if write {
        "file-read* file-write*"
    } else {
        "file-read*"
    };
    format!("(allow {ops} (subpath \"{path}\"))")
}

/// A folder as the user typed it: `~` is their home, and the rest must make
/// a rule the format accepts (an absolute path, no quote or backslash).
pub fn folder(typed: &str, home: Option<&Path>) -> Result<String, String> {
    let typed = typed.trim();
    let path = match (typed.strip_prefix('~'), home) {
        (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with('/') => {
            format!("{}{rest}", home.display())
        }
        _ => typed.to_string(),
    };
    let path = if path.len() > 1 {
        path.trim_end_matches('/').to_string()
    } else {
        path
    };
    if !path.starts_with('/') {
        return Err(format!("{typed}: write a folder as a path from / or ~"));
    }
    if path.contains('$') {
        return Err(format!("{typed}: a folder of yours has no $ in it"));
    }
    policy::parse(&folder_rule(&path, true))
        .map(|_| path)
        .map_err(|e| format!("{typed}: {}", e.message))
}

/// The policy file for `name` from `default_text` (sv2/default's) and the
/// answers. Errors only when `default_text` lacks its markers.
pub fn render(name: &str, answers: &Answers, default_text: &str) -> Result<String, String> {
    let mut body = String::new();
    let mut slots = 0;
    // sv2/default's own opening comment is about itself: skipped.
    let lines = default_text
        .lines()
        .skip_while(|l| l.starts_with(";;") && !l.starts_with(SLOT));
    for line in lines {
        if line.trim() == SLOT {
            slots += 1;
            body.push_str(&folders_text(answers));
            continue;
        }
        let (code, key) = match line.split_once(ASK) {
            Some((code, key)) => (code.trim_end(), Some(key.trim())),
            None => (line, None),
        };
        let Some(reference) = code
            .trim()
            .strip_prefix("(include \"")
            .and_then(|r| r.strip_suffix("\")"))
        else {
            body.push_str(line);
            body.push('\n');
            continue;
        };
        let what = builtin(reference)
            .map(|b| crate::policies::summary(b.name, b.text))
            .unwrap_or_default();
        match key {
            Some(key) if !ASKED.iter().any(|(k, _)| *k == key) => {
                return Err(format!(
                    "{DEFAULT_POLICY} asks {key}, which this sv2 does not know"
                ))
            }
            Some(key) if !answers.get(key) => {
                body.push_str(&format!(";; Left out ({key}: no): {what}\n;; {code}\n"));
            }
            _ => body.push_str(&format!(";; {what}\n{code}\n")),
        }
    }
    if slots != 1 {
        return Err(format!(
            "{DEFAULT_POLICY} has {slots} places for folders, not one"
        ));
    }
    body.push_str(&format!(
        ";;\n;; Clipboard: {}. Recorded only: sv2 has no clipboard bridge yet, so\n;; the sandbox has no clipboard whatever the answer.\n",
        answers.clipboard.word()
    ));

    let mut head = format!(
        ";; {name}: made by sv2 policy new from {DEFAULT_POLICY}\n\
         ;;\n\
         ;; The answers below made it. `sv2 policy new {name} --again` makes it again\n\
         ;; from {DEFAULT_POLICY} as it is then, with these answers (change one here\n\
         ;; first, or answer again on a terminal). It refuses once the rules below\n\
         ;; are edited by hand, which it would undo.\n"
    );
    for (key, yes) in &answers.yes {
        head.push_str(&format!(
            "{ANSWER}{key} {}\n",
            if *yes { "yes" } else { "no" }
        ));
    }
    head.push_str(&format!("{ANSWER}clipboard {}\n", answers.clipboard.word()));
    for p in &answers.read {
        head.push_str(&format!("{ANSWER}read {p}\n"));
    }
    for p in &answers.write {
        head.push_str(&format!("{ANSWER}write {p}\n"));
    }
    head.push_str(&format!("{MADE}{:016x}\n", fingerprint(&body)));
    Ok(head + &body)
}

fn folders_text(answers: &Answers) -> String {
    if answers.read.is_empty() && answers.write.is_empty() {
        return ";; No folders of yours: none was given to sv2 policy new.\n".to_string();
    }
    let mut out = String::from(
        ";; Folders of yours. File permissions still apply: the sandbox\n\
         ;; account can use only folders it is allowed to open.\n",
    );
    for p in &answers.read {
        out.push_str(&format!(";; Read: {p}\n{}\n", folder_rule(p, false)));
    }
    for p in &answers.write {
        out.push_str(&format!(
            ";; Read and write: {p}\n{}\n",
            folder_rule(p, true)
        ));
    }
    out
}

/// A file the wizard wrote, read back.
#[derive(Debug, PartialEq, Eq)]
pub enum Made {
    /// Not written by the wizard: no answers in it.
    NotMade,
    /// The answers, and whether the rules are as the wizard wrote them.
    Answers { answers: Answers, untouched: bool },
}

pub fn read_back(text: &str) -> Result<Made, String> {
    // The line with the fingerprint, and what follows it.
    let mut at = 0;
    let mut found = None;
    for line in text.split_inclusive('\n') {
        if let Some(hex) = line.strip_prefix(MADE) {
            found = Some((hex.trim_end(), &text[at + line.len()..]));
            break;
        }
        at += line.len();
    }
    let Some((hex, body)) = found else {
        return Ok(Made::NotMade);
    };
    let untouched = hex == format!("{:016x}", fingerprint(body));
    let mut answers = Answers::default();
    for line in text[..at].lines() {
        let Some(rest) = line.strip_prefix(ANSWER) else {
            continue;
        };
        let (key, value) = rest.split_once(' ').unwrap_or((rest, ""));
        match (key, value) {
            ("read", p) => answers.read.push(folder(p, None)?),
            ("write", p) => answers.write.push(folder(p, None)?),
            ("clipboard", w) => {
                answers.clipboard = Clipboard::from_word(w).ok_or_else(|| {
                    format!("clipboard {w}: the answer is none, to-host or both-ways")
                })?
            }
            (k, "yes" | "no") if ASKED.iter().any(|(a, _)| *a == k) => {
                answers.set(k, value == "yes")
            }
            _ => return Err(format!("an answer sv2 does not know: {rest}")),
        }
    }
    Ok(Made::Answers { answers, untouched })
}

// ---------------------------------------------------------------------------
// The questions
// ---------------------------------------------------------------------------

/// One line of input; an error at its end, so that a run without answers
/// does not take every default unasked.
fn line(input: &mut dyn BufRead) -> Result<String, String> {
    let mut s = String::new();
    match input.read_line(&mut s) {
        Ok(0) => Err("no answer: the input ended".to_string()),
        Ok(_) => Ok(s.trim_end_matches(['\n', '\r']).to_string()),
        Err(e) => Err(format!("cannot read the answer: {e}")),
    }
}

fn yes_no(
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    question: &str,
    default: bool,
) -> Result<bool, String> {
    loop {
        let _ = write!(out, "{question} [{}] ", if default { "Y/n" } else { "y/N" });
        let _ = out.flush();
        match line(input)?.trim().to_ascii_lowercase().as_str() {
            "" => return Ok(default),
            "y" | "yes" => return Ok(true),
            "n" | "no" => return Ok(false),
            _ => {
                let _ = writeln!(out, "Answer y or n.");
            }
        }
    }
}

fn folders(
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    what: &str,
    now: &[String],
    home: Option<&Path>,
) -> Result<Vec<String>, String> {
    if !now.is_empty() {
        let _ = writeln!(out, "Folders the sandbox may {what} now:");
        for p in now {
            let _ = writeln!(out, "  {p}");
        }
        if yes_no(input, out, "Keep them?", true)? {
            return Ok(now.to_vec());
        }
    }
    let _ = writeln!(
        out,
        "Folders of yours the sandbox may {what}, one a line; an empty line ends:"
    );
    let mut got = Vec::new();
    loop {
        let _ = write!(out, "  folder: ");
        let _ = out.flush();
        let typed = line(input)?;
        if typed.trim().is_empty() {
            return Ok(got);
        }
        match folder(&typed, home) {
            Ok(p) if got.contains(&p) => {}
            Ok(p) => {
                if !Path::new(&p).is_dir() {
                    let _ = writeln!(out, "  (no folder {p} on this Mac now; kept all the same)");
                }
                got.push(p);
            }
            Err(e) => {
                let _ = writeln!(out, "  {e}");
            }
        }
    }
}

/// Ask every question about the policy `name`, with `now` as the answers
/// given if the user just presses return.
pub fn ask(
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    name: &str,
    now: &Answers,
    home: Option<&Path>,
) -> Result<Answers, String> {
    let _ = writeln!(out, "Creating policy {name} from {DEFAULT_POLICY}:");
    let mut answers = now.clone();
    for (key, question) in ASKED {
        let v = yes_no(input, out, question, now.get(key))?;
        answers.set(key, v);
    }
    let _ = writeln!(
        out,
        "File permissions still apply: the sandbox account can use only folders it is allowed to open."
    );
    answers.read = folders(input, out, "read", &now.read, home)?;
    answers.write = folders(input, out, "read and write", &now.write, home)?;
    let _ = writeln!(
        out,
        "Clipboard (recorded for later: sv2 has no clipboard bridge yet, so nothing changes now):\n  1) copy/paste only within sandbox (keep host clipboard safe from sandbox)\n  2) sandbox may paste to host clipboard (sandbox may write dangerous commands)\n  3) bidirectional (sandbox may copy secrets and paste dangerous commands)"
    );
    let current = match now.clipboard {
        Clipboard::None => "1",
        Clipboard::ToHost => "2",
        Clipboard::BothWays => "3",
    };
    answers.clipboard = loop {
        let _ = write!(out, "Clipboard [{current}] ");
        let _ = out.flush();
        match line(input)?.trim() {
            "" => break now.clipboard,
            "1" => break Clipboard::None,
            "2" => break Clipboard::ToHost,
            "3" => break Clipboard::BothWays,
            _ => {
                let _ = writeln!(out, "Answer 1, 2 or 3.");
            }
        }
    };
    Ok(answers)
}

#[cfg(test)]
mod tests;

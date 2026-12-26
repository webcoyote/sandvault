//! `sv2 policy new NAME` on a terminal: a few questions, and a policy of
//! the user's written from `sv2/default` with the answers applied
//! (decided with Pat, 2026-11-30; "Writing a policy with questions" in
//! website/site/content/docs/sv2/policies.md).
//!
//! `sv2/default` carries markers: `; sv2-ask: KEY` after an include an
//! answer may leave out, and `;; sv2-slot: folders` where the user's
//! folders go. The file written is an ordinary policy, a comment above each
//! line, with the answers recorded at its top and a fingerprint of the rest.
//! `sv2 policy new NAME --again` writes it again from `sv2/default` as it
//! is then, with the recorded answers, so that a component sv2 later adds
//! to `sv2/default` reaches it too; it refuses once the rest was edited by
//! hand, which it would undo.

use std::path::Path;

use sv2_common::policy::{self, builtin, fingerprint, DEFAULT_POLICY};
use sv2_common::Error;
use sv2_common::Obelus;

/// The yes-or-no questions, by the key `sv2/default` marks them with: a
/// label and a description each. All but `localhost` are on the first
/// screen; `localhost` is asked after it, and only when `network` is no.
pub const ASKED: &[(&str, &str, &str)] = &[
    ("network", "Internet", "other hosts and DNS"),
    THIS_MAC,
    ("chromium", "Chromium", "Playwright's headless Chromium"),
    ("chrome", "Google Chrome", "for --browser=chrome"),
];

/// Keys the wizard asked once and no longer does, whose answers files it
/// wrote then still record: read back, and dropped. `ios` was the iOS
/// simulator for `sv2 run --ios`, which sv2/default no longer has (the
/// simulator is in sv2/default-ios, or an include of
/// sv2/component/simulator in a policy of the user's).
const RETIRED: &[&str] = &["ios"];

/// The internet: sv2/component/network.
const NETWORK: &str = "network";
/// This Mac's own addresses: sv2/component/localhost, which the network
/// covers. Asked only when the network is no; with the network, yes.
const LOCALHOST: &str = "localhost";
/// Its question.
const THIS_MAC: (&str, &str, &str) = (
    LOCALHOST,
    "This Mac",
    "servers on localhost, sv-browser, local models",
);

/// What Esc does at it.
const ESC_TO_LIST: &str = "back to the list";

const ANSWER: &str = ";; sv2-answer: ";
const MADE: &str = ";; sv2-made: ";
const SLOT: &str = ";; sv2-slot: folders";
const ASK: &str = "; sv2-ask: ";

// Clipboard: commented out; no policy can apply it, as a session can set
// the host clipboard with OSC 52 (website/site/content/docs/sv2/clipboard.md).
// /// Whether, and how, the sandbox shares a clipboard with the host user.
// /// Asked and recorded; nothing applies it yet: sv2 has no clipboard bridge.
// #[derive(Clone, Copy, Debug, PartialEq, Eq)]
// pub enum Clipboard {
// /// As today: none.
// None,
// /// The sandbox may write to the host user's clipboard.
// ToHost,
// /// And read it.
// BothWays,
// }
//
// impl Clipboard {
// fn word(self) -> &'static str {
// match self {
// Clipboard::None => "none",
// Clipboard::ToHost => "to-host",
// Clipboard::BothWays => "both-ways",
// }
// }
// fn from_word(w: &str) -> Option<Clipboard> {
// [Clipboard::None, Clipboard::ToHost, Clipboard::BothWays]
// .into_iter()
// .find(|c| c.word() == w)
// }
// }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answers {
    /// The yes-or-no answers, by key, in the order of `ASKED`.
    pub yes: Vec<(String, bool)>,
    /// Folders of the user's the sandbox may read.
    pub read: Vec<String>,
    /// And read and write.
    pub write: Vec<String>,
    // Clipboard: commented out; no policy can apply it, as a session can set
    // the host clipboard with OSC 52 (website/site/content/docs/sv2/clipboard.md).
    // pub clipboard: Clipboard,
}

impl Default for Answers {
    /// What `sv2/default` has: everything, no folders, no clipboard.
    fn default() -> Answers {
        Answers {
            yes: ASKED
                .iter()
                .map(|(k, _, _)| ((*k).to_string(), true))
                .collect(),
            read: Vec::new(),
            write: Vec::new(),
            // Clipboard: commented out; no policy can apply it, as a session can set
            // the host clipboard with OSC 52 (website/site/content/docs/sv2/clipboard.md).
            // clipboard: Clipboard::None,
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
pub fn folder(typed: &str, home: Option<&Path>) -> Result<String, Error> {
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
        return Err(Error::new(
            format!("{typed}: write a folder as a path from / or ~"),
            Obelus("impish chinchilla"),
        ));
    }
    if path.contains('$') {
        return Err(Error::new(
            format!("{typed}: a folder of yours has no $ in it"),
            Obelus("sleepy porcupine"),
        ));
    }
    policy::parse(&folder_rule(&path, true))
        .map(|_| path)
        .map_err(|e| e.error.context(|m| format!("{typed}: {m}")))
}

/// The policy file for `name` from `default_text` (sv2/default's) and the
/// answers. Errors only when `default_text` lacks its markers.
pub fn render(name: &str, answers: &Answers, default_text: &str) -> Result<String, Error> {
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
            Some(key) if !ASKED.iter().any(|(k, _, _)| *k == key) => {
                return Err(Error::new(
                    format!("{DEFAULT_POLICY} asks {key}, which this sv2 does not know"),
                    Obelus("stoic figurine"),
                ))
            }
            Some(key) if !answers.get(key) => {
                body.push_str(&format!(";; Left out ({key}: no): {what}\n;; {code}\n"));
            }
            _ => body.push_str(&format!(";; {what}\n{code}\n")),
        }
    }
    if slots != 1 {
        return Err(Error::new(
            format!("{DEFAULT_POLICY} has {slots} places for folders, not one"),
            Obelus("dithering flagon"),
        ));
    }
    // Clipboard: commented out; no policy can apply it, as a session can set
    // the host clipboard with OSC 52 (website/site/content/docs/sv2/clipboard.md).
    // body.push_str(&format!(
    // ";;\n;; Clipboard: {}. Recorded only: sv2 has no clipboard bridge yet, so\n;; the sandbox has no clipboard whatever the answer.\n",
    // answers.clipboard.word()
    // ));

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
    // Clipboard: commented out; no policy can apply it, as a session can set
    // the host clipboard with OSC 52 (website/site/content/docs/sv2/clipboard.md).
    // head.push_str(&format!("{ANSWER}clipboard {}\n", answers.clipboard.word()));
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

pub fn read_back(text: &str) -> Result<Made, Error> {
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
    let mut localhost_answered = false;
    for line in text[..at].lines() {
        let Some(rest) = line.strip_prefix(ANSWER) else {
            continue;
        };
        let (key, value) = rest.split_once(' ').unwrap_or((rest, ""));
        match (key, value) {
            ("read", p) => answers.read.push(folder(p, None)?),
            ("write", p) => answers.write.push(folder(p, None)?),
            // Clipboard: commented out; no policy can apply it, as a session can set
            // the host clipboard with OSC 52 (website/site/content/docs/sv2/clipboard.md).
            // ("clipboard", w) => {
            // answers.clipboard = Clipboard::from_word(w).ok_or_else(|| {
            // Error::new(format!("clipboard {w}: the answer is none, to-host or both-ways"), Obelus("tipsy muffin"))
            // })?
            // }
            (k, "yes" | "no") if ASKED.iter().any(|(a, _, _)| *a == k) => {
                localhost_answered |= k == LOCALHOST;
                answers.set(k, value == "yes");
            }
            (k, "yes" | "no") if RETIRED.contains(&k) => {}
            _ => {
                return Err(Error::new(
                    format!("an answer sv2 does not know: {rest}"),
                    Obelus("drowsy aardvark"),
                ))
            }
        }
    }
    // A file made before localhost was asked has no answer for it. Its
    // network answer said what it had of this Mac's addresses: with the
    // network, all of them; without, none. So that --again does not widen
    // a policy made with the network left out, the missing answer is the
    // network's, not the default yes.
    if !localhost_answered {
        let network = answers.get(NETWORK);
        answers.set(LOCALHOST, network);
    }
    Ok(Made::Answers { answers, untouched })
}

// ---------------------------------------------------------------------------
// The questions
// ---------------------------------------------------------------------------
//
// demand's Wizard: one section a screen, with a breadcrumb along the top
// that this code draws (demand leaves it to the sections). Esc goes back a
// section; at the first, and on Ctrl-C, nothing is written. demand reads
// the terminal itself, so these are not unit tested: what they produce is
// `Answers`, which `render` and `read_back` are tested on.

// Clipboard, for later: Select, which only the clipboard's question uses.
use demand::{Confirm, DemandOption, Input, MultiSelect, Navigation, Theme, Wizard};

// Clipboard: commented out; no policy can apply it, as a session can set
// the host clipboard with OSC 52 (website/site/content/docs/sv2/clipboard.md).
// const SECTIONS: &[&str] = &["Use", "Read", "Write", "Clipboard", "Review"];
const SECTIONS: &[&str] = &["Use", "Read", "Write", "Review"];

// Clipboard: commented out; no policy can apply it, as a session can set
// the host clipboard with OSC 52 (website/site/content/docs/sv2/clipboard.md).
// /// The labels and descriptions of the clipboard's choices.
// const CLIPBOARD: &[(Clipboard, &str, &str)] = &[
// (
// Clipboard::None,
// "Copy/paste only within sandbox",
// "keep host clipboard safe from sandbox",
// ),
// (
// Clipboard::ToHost,
// "Sandbox may paste to host clipboard",
// "sandbox may write dangerous commands",
// ),
// (
// Clipboard::BothWays,
// "Bidirectional",
// "sandbox may copy secrets and paste dangerous commands",
// ),
// ];
//
// impl std::fmt::Display for Clipboard {
// fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
// f.write_str(self.word())
// }
// }

/// The top of each screen: what is being made, and where in it the user is.
fn breadcrumb(name: &str, at: usize) {
    screen_top(name, at, &esc_does(at));
}

/// The same for a second question of screen `at`, where Esc does `esc`.
fn screen_top(name: &str, at: usize, esc: &str) {
    use console::style;
    let term = console::Term::stderr();
    let _ = term.clear_screen();
    let crumbs: Vec<String> = SECTIONS
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let text = format!("{}:{s}", i + 1);
            if i == at {
                style(format!("[{text}]")).bold().magenta().to_string()
            } else {
                style(text).dim().to_string()
            }
        })
        .collect();
    let _ = term.write_line(
        &style(format!("Creating policy {name} from {DEFAULT_POLICY}:"))
            .bold()
            .cyan()
            .to_string(),
    );
    let _ = term.write_line(&crumbs.join(&style(" > ").dim().to_string()));
    let _ = term.write_line(&keys_line(esc));
    let _ = term.write_line("");
}

/// What Esc does on screen `at`: back to the screen before it, by name, or,
/// on the first, cancel.
fn esc_does(at: usize) -> String {
    match at.checked_sub(1).and_then(|i| SECTIONS.get(i)) {
        Some(before) => format!("back to {before}"),
        None => "cancel, writing nothing".to_string(),
    }
}

/// The keys of a screen, said where the user looks.
fn keys_line(esc: &str) -> String {
    use console::style;
    format!(
        "{} {esc}    {} next",
        style("Esc").bold().yellow(),
        style("Enter").bold().yellow()
    )
}

/// The answers in a few lines, for the review.
pub fn summary(a: &Answers) -> String {
    let list = |v: &[String]| {
        if v.is_empty() {
            "none".to_string()
        } else {
            v.join(", ")
        }
    };
    let (yes, no): (Vec<_>, Vec<_>) = a.yes.iter().partition(|(_, v)| *v);
    let keys = |v: &[&(String, bool)]| {
        if v.is_empty() {
            "nothing".to_string()
        } else {
            v.iter()
                .map(|(k, _)| k.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        }
    };
    // Clipboard: commented out; no policy can apply it, as a session can set
    // the host clipboard with OSC 52 (website/site/content/docs/sv2/clipboard.md).
    // let clipboard = CLIPBOARD
    // .iter()
    // .find(|(c, _, _)| *c == a.clipboard)
    // .map_or("", |(_, label, _)| label);
    format!(
        // Clipboard, for later: "...\nClipboard:   {clipboard} (recorded for later)"
        "Uses:        {}\nLeaves out:  {}\nReads:       {}\nReads and writes: {}",
        keys(&yes),
        keys(&no),
        list(&a.read),
        list(&a.write),
    )
}

/// How many folders autocomplete shows at once.
const SUGGESTIONS_SHOWN: usize = 8;

/// The folders that `typed` could go on to name, as the user would write
/// them: `~` kept as typed, `/` at the end so that Tab and more typing go a
/// level deeper. Names are matched without regard to case, as macOS file
/// names usually are; hidden folders only once their `.` is typed. Only
/// names are read, of folders the user can list; nothing is opened.
pub fn folder_suggestions(typed: &str, home: Option<&Path>) -> Vec<String> {
    let typed = typed.trim_start();
    // What the user wrote before the last /, and the start of a name after it.
    let (shown_dir, prefix) = match typed.rfind('/') {
        Some(i) => (&typed[..=i], &typed[i + 1..]),
        None if typed == "~" => return vec!["~/".to_string()],
        None => return Vec::new(),
    };
    let dir = match (shown_dir.strip_prefix('~'), home) {
        (Some(rest), Some(home)) if rest.starts_with('/') => {
            format!("{}{rest}", home.display())
        }
        (Some(_), _) => return Vec::new(),
        _ => shown_dir.to_string(),
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let wanted = prefix.to_lowercase();
    let mut found: Vec<String> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let hidden_ok = !name.starts_with('.') || prefix.starts_with('.');
            (hidden_ok && name.to_lowercase().starts_with(&wanted) && e.path().is_dir())
                .then(|| format!("{shown_dir}{name}/"))
        })
        .collect();
    found.sort_by_key(|s| s.to_lowercase());
    found
}

/// demand's autocompletion of a folder, by `folder_suggestions`.
#[derive(Clone)]
struct FolderCompleter {
    home: Option<std::path::PathBuf>,
}

impl demand::Autocomplete for FolderCompleter {
    fn get_suggestions(&mut self, input: &str) -> Result<Vec<String>, Box<dyn std::error::Error>> {
        Ok(folder_suggestions(input, self.home.as_deref()))
    }

    fn get_completion(
        &mut self,
        input: &str,
        highlighted: Option<&str>,
    ) -> Result<Option<String>, Box<dyn std::error::Error>> {
        // Tab with nothing highlighted takes the only folder there is.
        Ok(highlighted.map(str::to_string).or_else(|| {
            let all = folder_suggestions(input, self.home.as_deref());
            (all.len() == 1).then(|| all[0].clone())
        }))
    }
}

/// The folders the sandbox may `what`: the ones given before as a
/// checklist, all checked, to uncheck what should go; then more, one a
/// prompt, until Enter on an empty line.
fn ask_folders(
    what: &str,
    now: &[String],
    home: Option<&Path>,
    theme: &Theme,
) -> std::io::Result<Vec<String>> {
    let mut got: Vec<String> = if now.is_empty() {
        Vec::new()
    } else {
        let mut m = MultiSelect::new(format!("Folders the sandbox may {what}"))
            .description("Space unchecks a folder to remove it; Enter keeps the checked ones")
            .theme(theme);
        for p in now {
            m = m.option(DemandOption::new(p.clone()).selected(true));
        }
        m.run()?
    };
    loop {
        let added = if got.is_empty() {
            "none".to_string()
        } else {
            got.join(", ")
        };
        let typed = Input::new(format!("Add a folder the sandbox may {what}"))
            .description(&format!(
                "Press Enter on an empty line when done. Tab completes a folder. File permissions still apply: the sandbox account can use only folders it is allowed to open.\nFolders so far: {added}"
            ))
            .placeholder("~/reference")
            .autocomplete(FolderCompleter {
                home: home.map(Path::to_path_buf),
            })
            .max_suggestions_display(SUGGESTIONS_SHOWN)
            .validator({
                // demand keeps the check: it owns its copy of the home.
                let home = home.map(Path::to_path_buf);
                move |s: &str| {
                    if s.trim().is_empty() {
                        Ok(())
                    } else {
                        folder(s, home.as_deref()).map(|_| ()).map_err(|e| e.shown())
                    }
                }
            })
            .theme(theme)
            .run()?;
        if typed.trim().is_empty() {
            return Ok(got);
        }
        if let Ok(p) = folder(&typed, home) {
            if !got.contains(&p) {
                got.push(p);
            }
        }
    }
}

/// The questions of the first screen: all but `localhost`.
fn first_screen() -> impl Iterator<Item = &'static (&'static str, &'static str, &'static str)> {
    ASKED.iter().filter(|(k, _, _)| *k != LOCALHOST)
}

/// Ask every question about the policy `name`, on the terminal, with `now`
/// as the answers shown first. An error when the user cancels.
pub fn ask(name: &str, now: &Answers, home: Option<&Path>) -> Result<Answers, Error> {
    let mut answers = now.clone();
    let result = Wizard::new(format!("sv2 policy new {name}"))
        .section(SECTIONS[0], |a: &mut Answers, theme| {
            breadcrumb(name, 0);
            loop {
                let mut m = MultiSelect::new(format!("What may policy {name} use?"))
                    .description("Space toggles, Enter goes on")
                    .theme(theme);
                for (key, label, description) in first_screen() {
                    m = m.option(
                        DemandOption::new(*key)
                            .label(label)
                            .description(description)
                            .selected(a.get(key)),
                    );
                }
                let chosen = m.run()?;
                for (key, _, _) in first_screen() {
                    a.set(key, chosen.contains(key));
                }
                if a.get(NETWORK) {
                    // The network covers this Mac's addresses.
                    a.set(LOCALHOST, true);
                    break;
                }
                // Esc here goes back to the list, and does not cancel.
                screen_top(name, 0, ESC_TO_LIST);
                let (_, label, description) = THIS_MAC;
                let this_mac = Confirm::new(format!("No internet. May policy {name} use {label}?"))
                    .description(description)
                    .affirmative("Yes")
                    .negative("No")
                    .selected(a.get(LOCALHOST))
                    .theme(theme)
                    .run();
                match this_mac {
                    Ok(yes) => {
                        a.set(LOCALHOST, yes);
                        break;
                    }
                    // Esc: back to the list above, not to the screen before.
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {
                        breadcrumb(name, 0);
                    }
                    Err(e) => return Err(e),
                }
            }
            Ok(Navigation::Next)
        })
        .section(SECTIONS[1], |a: &mut Answers, theme| {
            breadcrumb(name, 1);
            a.read = ask_folders("read", &a.read, home, theme)?;
            Ok(Navigation::Next)
        })
        .section(SECTIONS[2], |a: &mut Answers, theme| {
            breadcrumb(name, 2);
            a.write = ask_folders("read and write", &a.write, home, theme)?;
            Ok(Navigation::Next)
        })
        // Clipboard: commented out; no policy can apply it, as a session can set
        // the host clipboard with OSC 52 (website/site/content/docs/sv2/clipboard.md).
        // .section(SECTIONS[3], |a: &mut Answers, theme| {
        // breadcrumb(name, 3);
        // let mut s = Select::new("Clipboard")
        // .description(
        // "Recorded for later: sv2 has no clipboard bridge yet, so nothing changes now",
        // )
        // .theme(theme);
        // for (choice, label, description) in CLIPBOARD {
        // s = s.option(
        // DemandOption::new(*choice)
        // .label(label)
        // .description(description)
        // .selected(a.clipboard == *choice),
        // );
        // }
        // a.clipboard = s.run()?;
        // Ok(Navigation::Next)
        // })
        .section(SECTIONS[3], |a: &mut Answers, theme| {
            breadcrumb(name, 3);
            let _ = console::Term::stderr().write_line(&format!("{}\n", summary(a)));
            let write = Confirm::new(format!("Write policy {name}?"))
                .affirmative("Write it")
                .negative("Go back")
                .theme(theme)
                .run()?;
            Ok(if write {
                Navigation::Done
            } else {
                Navigation::Jump(0)
            })
        })
        .run(&mut answers);
    match result {
        Ok(()) => Ok(answers),
        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => Err(Error::new(
            "cancelled; nothing was written",
            Obelus("pensive blunderbuss"),
        )),
        Err(e) => Err(Error::new(
            format!("cannot ask the questions: {e}"),
            Obelus("frazzled nutmeg"),
        )),
    }
}

#[cfg(test)]
mod tests;

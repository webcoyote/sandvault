//! What `sv2` says about itself: `sv2 --help`, `sv2 help TOPIC`,
//! `sv2 COMMAND --help`, and a usage error.
//!
//! `sv2 --help` is short: how to run an agent, its three most used
//! options, and four commands. The rest is one command away: `help all`
//! (every command and option), `help examples`, and `help COMMAND`. The
//! text was agreed line by line with Pat on 2026-12-07 (TASK-0044).
//!
//! Every page fits 80 columns; a test checks each. Color follows
//! `color.rs`, and nothing depends on it.

use crate::args::{Topic, UsageError};
use sv2_common::{Error, VERSION};

/// The widest a page may be.
pub const WIDTH: usize = 80;

const BOLD: &str = "1";
const TITLE: &str = "1;4";
const LITERAL: &str = "32";
const PLACEHOLDER: &str = "36";
const DIM: &str = "2";
const WARN: &str = "33";
const WARN_BOLD: &str = "1;33";
const DANGER: &str = "1;31";

/// What a description ends with, after its plain text.
#[derive(Clone, Copy)]
enum Note<'a> {
    None,
    /// Context: `(default: default)`, `# use it`.
    Dim(&'a str),
    /// The command asks for a password.
    Sudo,
}

/// A page being written.
struct Page {
    text: String,
    color: bool,
}

impl Page {
    fn new(color: bool) -> Page {
        Page {
            text: String::new(),
            color,
        }
    }

    fn paint(&mut self, sgr: &str, s: &str) {
        if self.color && !s.is_empty() {
            self.text.push_str(&format!("\x1b[{sgr}m{s}\x1b[0m"));
        } else {
            self.text.push_str(s);
        }
    }

    fn plain(&mut self, s: &str) {
        self.text.push_str(s);
    }

    fn nl(&mut self) {
        self.text.push('\n');
    }

    /// A line of plain text, indented by two.
    fn line(&mut self, s: &str) {
        self.plain("  ");
        self.plain(s);
        self.nl();
    }

    /// A command line: literals green, PLACEHOLDERS cyan, and `[ ] | ...`
    /// plain.
    fn syn(&mut self, s: &str) {
        for (kind, piece) in synopsis(s) {
            match kind {
                Piece::Literal => self.paint(LITERAL, piece),
                Piece::Placeholder => self.paint(PLACEHOLDER, piece),
                Piece::Mark => self.plain(piece),
            }
        }
    }

    fn title(&mut self) {
        self.paint(TITLE, "sandvault2");
        self.plain(" (sv2) ");
        self.paint(DIM, VERSION);
        self.plain(" · run AI agents in a sandboxed macOS user account");
        self.nl();
    }

    /// A command's own page starts with its name and what it does.
    fn command_title(&mut self, command: &str, what: &str) {
        self.syn(&format!("sv2 {command}"));
        self.plain(" — ");
        self.plain(what);
        self.nl();
    }

    fn heading(&mut self, s: &str) {
        self.nl();
        self.paint(BOLD, s);
        self.nl();
    }

    fn heading_noted(&mut self, s: &str, note: &str) {
        self.nl();
        self.paint(BOLD, s);
        self.plain(" ");
        self.paint(DIM, note);
        self.nl();
    }

    /// A command line alone on its line.
    fn usage(&mut self, s: &str) {
        self.plain("  ");
        self.syn(s);
        self.nl();
    }

    /// A command line in a column `col` wide, and what it does.
    fn row(&mut self, syn: &str, desc: &str, note: Note, col: usize) {
        self.plain("  ");
        self.syn(syn);
        let rest = !desc.is_empty() || !matches!(note, Note::None);
        if rest {
            let pad = col.saturating_sub(width(syn)).max(2);
            self.plain(&" ".repeat(pad));
        }
        self.plain(desc);
        match note {
            Note::None => {}
            Note::Dim(s) => {
                if !desc.is_empty() {
                    self.plain(" ");
                }
                self.paint(DIM, s);
            }
            Note::Sudo => {
                self.plain(" ");
                self.paint(WARN, "(sudo)");
            }
        }
        self.nl();
    }

    /// Names in a row, in green, wrapped to the page.
    fn names(&mut self, names: &[String]) {
        let mut at = 2;
        self.plain("  ");
        for (i, name) in names.iter().enumerate() {
            if i > 0 {
                if at + 2 + width(name) > WIDTH {
                    self.nl();
                    self.plain("  ");
                    at = 2;
                } else {
                    self.plain("  ");
                    at += 2;
                }
            }
            self.paint(LITERAL, name);
            at += width(name);
        }
        self.nl();
    }

    /// `More:  sv2 help all · sv2 help examples · ...`
    fn more(&mut self, commands: &[&str]) {
        self.nl();
        self.paint(DIM, "More:");
        self.plain("  ");
        for (i, c) in commands.iter().enumerate() {
            if i > 0 {
                self.plain(" ");
                self.paint(DIM, "·");
                self.plain(" ");
            }
            self.syn(c);
        }
        self.nl();
    }
}

/// Columns a piece of text takes; every character here is one wide.
fn width(s: &str) -> usize {
    s.chars().count()
}

#[derive(Debug, PartialEq, Eq)]
enum Piece {
    Literal,
    Placeholder,
    /// `[`, `]`, `|` and `...`: what reads as notation, not to be typed.
    Mark,
}

/// A command line in pieces. A placeholder is two or more capitals, with
/// `-` or `/` between them: `AGENT`, `OWNER/REPO`, `SESSION-TOKEN`.
fn synopsis(s: &str) -> Vec<(Piece, &str)> {
    let mut out: Vec<(Piece, &str)> = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut literal_from = 0;
    while i < bytes.len() {
        let mark = if s[i..].starts_with("...") {
            3
        } else if matches!(bytes[i], b'[' | b']' | b'|') {
            1
        } else {
            0
        };
        let caps =
            if bytes[i].is_ascii_uppercase() && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
                let mut end = i;
                let mut last_cap = i;
                while end < bytes.len()
                    && (bytes[end].is_ascii_uppercase() || bytes[end] == b'-' || bytes[end] == b'/')
                {
                    if bytes[end].is_ascii_uppercase() {
                        last_cap = end;
                    }
                    end += 1;
                }
                let end = last_cap + 1;
                let whole = end >= bytes.len() || !bytes[end].is_ascii_alphanumeric();
                if end - i >= 2 && whole {
                    end - i
                } else {
                    0
                }
            } else {
                0
            };
        let (len, kind) = match (mark, caps) {
            (m, _) if m > 0 => (m, Piece::Mark),
            (_, c) if c > 0 => (c, Piece::Placeholder),
            _ => {
                i += 1;
                continue;
            }
        };
        if literal_from < i {
            out.push((Piece::Literal, &s[literal_from..i]));
        }
        out.push((kind, &s[i..i + len]));
        i += len;
        literal_from = i;
    }
    if literal_from < s.len() {
        out.push((Piece::Literal, &s[literal_from..]));
    }
    out
}

/// The options of `sv2 run` (and the shorthand) that most people use.
fn common_options(p: &mut Page) {
    p.row(
        "-p, --profile=PROFILE",
        "which sandbox",
        Note::Dim("(default: default)"),
        COL,
    );
}

/// The options of `sv2 run` that fewer people need.
fn other_options(p: &mut Page) {
    p.row(
        "    --write-scope=SCOPE",
        "workspace or project",
        Note::Dim("(default: workspace)"),
        COL,
    );
    p.row(
        "    --write-dir=PATH",
        "with project scope, write PATH too",
        Note::Dim("(repeatable)"),
        COL,
    );
    p.row(
        "    --write-repo=PATH",
        "with project scope, its git repo too",
        Note::Dim("(repeatable)"),
        COL,
    );
    p.row(
        "    --native",
        "use the agent's own installer",
        Note::Dim("(default: Homebrew)"),
        COL,
    );
    p.row(
        "-D, --pbcopy=decline",
        "disable pbcopy for apps that send OSC 52 to terminal",
        Note::None,
        COL,
    );
    p.row(
        "    --audit-recorder=off",
        "record no denials; sv2 audit sees what macOS keeps",
        Note::None,
        COL,
    );
}

/// Where the description of an option starts.
const COL: usize = 26;

fn short(p: &mut Page, agents: &[String]) {
    p.title();
    p.heading("USAGE");
    p.usage("sv2 [OPTIONS] AGENT [ARGS...]");
    p.heading("AGENTS");
    p.names(agents);
    p.heading_noted("OPTIONS", "(before AGENT; ARGS are passed to the agent)");
    common_options(p);
    p.heading("MANAGE");
    let col = 12;
    p.row(
        "profile",
        "add, change, remove, list sandboxes",
        Note::None,
        col,
    );
    p.row("policy", "configure sandbox permissions", Note::None, col);
    p.row(
        "clipboard",
        "move between sandbox and host clipboards",
        Note::None,
        col,
    );
    p.row(
        "repo",
        "list, clone, remove sandbox git repositories",
        Note::None,
        col,
    );
    p.row("audit", "what the sandbox refused", Note::None, col);
    p.row(
        "repair",
        "fix access to files in a workspace",
        Note::None,
        col,
    );
    p.row(
        "doctor",
        "find problems and how to fix them",
        Note::None,
        col,
    );
    p.more(&["sv2 help all", "sv2 help examples", "sv2 help COMMAND"]);
}

fn all(p: &mut Page, agents: &[String], browsers: &[String]) {
    p.title();
    p.heading("USAGE");
    p.usage("sv2 [run] [OPTIONS] AGENT [ARGS...]");
    p.usage("sv2 COMMAND ...");
    p.heading("AGENTS");
    p.names(agents);
    p.heading("BROWSERS");
    p.names(browsers);

    p.heading_noted(
        "OPTIONS",
        "(before AGENT; -p also before a command that takes it)",
    );
    common_options(p);
    other_options(p);
    p.row(
        "    --color=WHEN",
        "auto, always, never",
        Note::Dim("(default: auto)"),
        COL,
    );
    p.row(
        &format!("    {}", crate::policies::NO_POLICY_WARNINGS_FLAG),
        "print no policy caveats",
        Note::Dim("(sv2 profile add|set)"),
        COL,
    );

    let col = 40;
    p.heading("COMMANDS");
    p.row(
        "profile [list]|add|set|remove",
        "manage sandboxes",
        Note::None,
        col,
    );
    p.row(
        "profile migrate [PROFILE]",
        "move a sandvault 1 workspace into sv2",
        Note::None,
        col,
    );
    p.row(
        "repair PATH",
        "fix access to files in a workspace",
        Note::None,
        col,
    );
    p.row(
        "policy [list]|show|new|edit|check",
        "configure sandbox permissions",
        Note::None,
        col,
    );
    p.row(
        "repo [list]|clone|remove",
        "the sandbox's git repositories",
        Note::None,
        col,
    );
    p.row(
        "clipboard copy|paste",
        "between sandbox and host clipboards",
        Note::None,
        col,
    );
    p.row(
        "audit [-p=PROFILE | --session=ID]",
        "what the sandbox denied each session",
        Note::None,
        col,
    );
    p.row(
        "audit watch [-p=PROFILE]",
        "each new denial, as it happens",
        Note::None,
        col,
    );
    p.row(
        "audit suggest [--session=ID]",
        "policy rules that would allow them",
        Note::None,
        col,
    );
    p.heading("GITHUB");
    p.row(
        "github key OWNER/REPO [--write]",
        "an SSH key for one repository",
        Note::None,
        col,
    );
    p.row(
        "github token [status]|login|logout|url",
        "a read-only token for gh",
        Note::None,
        col,
    );
    p.heading("DEFINITIONS");
    p.row(
        "agent [list]|describe|new",
        "the agents there are; write your own",
        Note::None,
        col,
    );
    p.row(
        "browser [list]|describe|new",
        "the same for browsers",
        Note::None,
        col,
    );
    p.heading("SETUP");
    p.row(
        "doctor",
        "find problems and how to fix them",
        Note::None,
        col,
    );
    p.row(
        "host completions zsh|bash|fish",
        "tab completion for your shell",
        Note::None,
        col,
    );
    p.row("install", "install sv2", Note::Sudo, col);
    p.row("uninstall [--all-profiles]", "remove sv2", Note::Sudo, col);
    p.row(
        "host user allow|deny USER",
        "permit USER to use sandboxes",
        Note::Sudo,
        col,
    );

    p.heading("NOTES");
    p.plain("  Names can be shortened: ");
    p.syn("sv2 s");
    p.plain(" is ");
    p.syn("sv2 shell");
    p.plain(", ");
    p.syn("sv2 pol l");
    p.plain(" is ");
    p.syn("sv2 policy list");
    p.nl();
    p.plain("  A session starts in the workspace ");
    p.syn("/Users/sandvault/YOU/PROFILE");
    p.nl();
    p.plain("  ");
    p.paint(LITERAL, "NO_COLOR=1");
    p.plain(" in the environment is the same as ");
    p.syn("--color=never");
    p.nl();
    p.more(&["sv2 help examples", "sv2 help COMMAND"]);
}

fn examples(p: &mut Page) {
    let col = 36;
    let ex = |p: &mut Page, syn: &str, desc: &str| p.row(syn, desc, Note::None, col);
    p.title();
    p.heading("RUN AN AGENT");
    ex(p, "sv2 claude", "Claude Code in the default sandbox");
    ex(
        p,
        "sv2 claude --resume SESSION-TOKEN",
        "pass --resume to Claude Code",
    );
    ex(p, "sv2 shell ls -la", "one command, then back");
    ex(p, "sv2 -p=work codex", "Codex in the sandbox \"work\"");
    p.heading("PIPE INPUT");
    ex(
        p,
        "git diff | sv2 claude -p \"review\"",
        "Claude Code reviews the diff",
    );
    ex(
        p,
        "sv2 shell < setup.sh",
        "run a host script in the sandbox",
    );
    p.heading("GIVE IT MORE");
    ex(
        p,
        "sv2 profile set work --browser=chrome",
        "give a sandbox a headless browser",
    );
    ex(
        p,
        "sv2 profile set ios --policy=sv2/default-ios",
        "give a sandbox the iOS simulator",
    );
    ex(
        p,
        "sv2 github key me/repo --write",
        "let it push to one GitHub repository",
    );
    ex(
        p,
        "sv2 clipboard copy",
        "sandbox clipboard to host clipboard",
    );
    p.heading("WHEN SOMETHING FAILS");
    ex(p, "sv2 audit", "a command failed: what was denied");
    ex(
        p,
        "sv2 audit suggest --session=ID",
        "rules that would allow it",
    );
    ex(p, "sv2 doctor", "find problems and how to fix them");
    p.heading("MORE SANDBOXES");
    ex(p, "sv2 profile add work", "a second, separate sandbox");
    ex(
        p,
        "sv2 policy new web",
        "write a policy by answering questions",
    );
    ex(
        p,
        "sv2 profile set work --policy=web",
        "give a sandbox that policy",
    );
}

/// The usage lines of a command, shown with a usage error.
pub fn brief(command: &str) -> &'static [&'static str] {
    match command {
        "run" => &["sv2 [run] [OPTIONS] AGENT [ARGS...]"],
        "profile" => &["sv2 profile [list]|show|add|set|remove|migrate ..."],
        "policy" => &["sv2 policy [list]|show|new|edit|check|rename|remove ..."],
        "clipboard" => &["sv2 clipboard [-p=PROFILE] copy|paste [--force]"],
        "github" => &["sv2 github key|token ..."],
        "repo" => &["sv2 repo [-p=PROFILE] [list]|clone NAME [DIR]|remove NAME"],
        "repo list" => &["sv2 repo [-p=PROFILE] [list]"],
        "repo clone" => &["sv2 repo [-p=PROFILE] clone NAME [DIR]"],
        "repo remove" => &["sv2 repo [-p=PROFILE] remove NAME [--discard-ignored|--force]"],
        "github key" => &["sv2 github key [-p=PROFILE] OWNER/REPO [--write]"],
        "github token" => &[
            "sv2 github token [-p=PROFILE] [status]|logout",
            "sv2 github token [-p=PROFILE] [OPTIONS] login",
            "sv2 github token [-p=PROFILE] [--no-browser] login --classic",
            "sv2 github token [--days=N] url [OWNER/REPO]",
        ],
        "agent" => &["sv2 agent [list]|describe NAME|new NAME [--from=AGENT]"],
        "browser" => &["sv2 browser [list]|describe NAME|new NAME [--from=BROWSER]"],
        "host" => &["sv2 host user|completions ..."],
        "install" => &["sv2 install"],
        "uninstall" => &["sv2 uninstall [--all-profiles [--discard-ignored|--force]]"],
        "host user" => &["sv2 host user allow|deny USER"],
        "doctor" => &["sv2 doctor"],
        "audit" => &[
            "sv2 audit [--session=ID | [-p=PROFILE] [--last=DURATION]] [--all] [--json]",
            "sv2 audit watch [-p=PROFILE | --session=ID | --every-session] [--all] [--json]",
            "sv2 audit suggest [--session=ID | [-p=PROFILE] [--last=DURATION]]",
            "sv2 audit --session=ID --save=FILE [--force] [--all]",
        ],
        "profile list" => &["sv2 profile [list]"],
        "profile show" => &["sv2 profile show NAME"],
        "profile add" => &["sv2 profile add NAME [--policy=POLICY] [SETTING]..."],
        "profile set" => &["sv2 profile set NAME [--policy=POLICY] [SETTING]..."],
        "profile remove" => &["sv2 profile remove NAME [--discard-ignored|--force]"],
        "repair" => &["sv2 repair PATH"],
        "profile migrate" => &["sv2 profile migrate [PROFILE] [--from=PATH] [--dry-run]"],
        "policy list" => &["sv2 policy [list [all|policies|components]]"],
        "policy show" => &["sv2 policy show NAME [--expanded]"],
        "policy new" => &[
            "sv2 policy new NAME [--from=POLICY]",
            "sv2 policy new NAME --again",
        ],
        "policy edit" => &["sv2 policy edit NAME"],
        "policy check" => &["sv2 policy check NAME [--replay=FILE]"],
        "policy rename" => &["sv2 policy rename OLD NEW"],
        "policy remove" => &["sv2 policy remove NAME"],
        "agent list" => &["sv2 agent [list]"],
        "agent describe" => &["sv2 agent describe NAME"],
        "agent new" => &["sv2 agent new NAME [--from=AGENT]"],
        "browser list" => &["sv2 browser [list]"],
        "browser describe" => &["sv2 browser describe NAME"],
        "browser new" => &["sv2 browser new NAME [--from=BROWSER]"],
        "host user allow" => &["sv2 host user allow USER"],
        "host user deny" => &["sv2 host user deny USER"],
        "host completions" => &["sv2 host completions zsh|bash|fish"],
        _ => &[],
    }
}

/// `sv2 help COMMAND [VERB]`. Every name in `SUBCOMMANDS` and `PAGES` has
/// a page; `help` itself is the short one.
fn command(p: &mut Page, name: &str, agents: &[String]) {
    match name {
        "run" => {
            p.command_title("run", "run an agent in a sandbox");
            p.heading("USAGE");
            p.usage("sv2 [run] [OPTIONS] AGENT [ARGS...]");
            p.heading("OPTIONS");
            common_options(p);
            other_options(p);
            p.heading("AGENTS");
            p.names(agents);
            p.nl();
            p.paint(
                DIM,
                "Options come before AGENT; everything after it goes to the agent unchanged.",
            );
            p.nl();
            p.paint(
                DIM,
                "Run sv2 in the workspace: the session writes all of it, wherever it starts.",
            );
            p.nl();
            p.paint(
                DIM,
                "With --write-scope=project it writes only the git repo it starts in.",
            );
            p.nl();
        }
        "profile" => {
            p.command_title(
                "profile",
                "separate sandboxes, each with its own account and workspace",
            );
            p.heading("USAGE");
            p.usage("sv2 profile [list]");
            p.usage("sv2 profile show NAME");
            p.usage("sv2 profile add NAME [--policy=POLICY] [SETTING]...");
            p.usage("sv2 profile set NAME [--policy=POLICY] [SETTING]...");
            p.usage("sv2 profile remove NAME");
            p.usage("sv2 profile migrate [PROFILE] [--from=PATH] [--dry-run]");
            p.nl();
            p.line("list is the default.");
            p.line(&format!(
                "add and set print the policy's caveats; {} leaves them out.",
                crate::policies::NO_POLICY_WARNINGS_FLAG
            ));
            p.heading("SETTINGS");
            let col = 22;
            for s in crate::settings::ALL {
                // No default: the session is left to its program's, Xcode's.
                let default = s
                    .default
                    .map_or_else(|| "Xcode's".to_string(), |d| d.to_string());
                p.row(
                    &format!("{}=N", s.flag),
                    &format!("{} (default {default})", s.about),
                    Note::None,
                    col,
                );
            }
            p.row(
                &format!("{}=BROWSER", crate::settings::BROWSER_FLAG),
                "headless browser for sv-browser run",
                Note::Dim("(sv2 browser list)"),
                col,
            );
            p.row(
                &format!(
                    "{}={}",
                    crate::settings::BROWSER_FLAG,
                    crate::settings::NO_BROWSER_WORD
                ),
                "no browser (the default)",
                Note::None,
                col,
            );
            p.row(
                &format!("SETTING={}", crate::settings::DEFAULT_WORD),
                "back to the default",
                Note::None,
                col,
            );
            p.heading("OPTIONS OF RUN IT KEEPS");
            p.line("Each session of the profile has them, and those of its command line.");
            p.row(
                &format!("{}=SCOPE", crate::settings::WRITE_SCOPE_FLAG),
                "workspace or project",
                Note::Dim("(default: workspace)"),
                col,
            );
            for kind in [
                crate::settings::WriteKind::Dir,
                crate::settings::WriteKind::Repo,
            ] {
                let what = match kind {
                    crate::settings::WriteKind::Dir => "write PATH too",
                    crate::settings::WriteKind::Repo => "write the git repo of PATH too",
                };
                p.row(
                    &format!("{}=PATH", kind.flag()),
                    what,
                    Note::Dim("(repeatable)"),
                    col,
                );
                p.row(
                    &format!("{}=PATH", kind.no_flag()),
                    "take one out",
                    Note::None,
                    col,
                );
            }
            for t in crate::settings::TOGGLES {
                let on = if t.on_short.is_empty() {
                    t.on.to_string()
                } else {
                    format!("{}, {}", t.on_short, t.on)
                };
                p.row(&on, t.about_on, Note::None, col);
                p.row(t.off, t.about_off, Note::None, col);
            }
            p.heading("EXAMPLE");
            p.row(
                "sv2 profile add work",
                "",
                Note::Dim("# then: sv2 -p=work claude"),
                36,
            );
        }
        "policy" => {
            p.command_title("policy", "configure sandbox permissions");
            p.heading("USAGE");
            let col = 40;
            let r = |p: &mut Page, syn: &str, desc: &str| p.row(syn, desc, Note::None, col);
            r(p, "sv2 policy [list [all|policies|components]]", "");
            r(
                p,
                "sv2 policy show NAME [--expanded]",
                "the policy, or the profile it makes",
            );
            r(
                p,
                "sv2 policy new NAME [--from=POLICY]",
                "answer questions, or copy a policy",
            );
            r(
                p,
                "sv2 policy new NAME --again",
                "remake one from the current default",
            );
            r(
                p,
                "sv2 policy edit NAME",
                "open it in $EDITOR, then check it",
            );
            r(p, "sv2 policy check NAME", "");
            r(
                p,
                "sv2 policy check NAME --replay=FILE",
                "which saved denials it allows",
            );
            r(p, "sv2 policy rename OLD NEW", "");
            r(p, "sv2 policy remove NAME", "");
            p.nl();
            p.line("list is the default.");
            p.nl();
            p.line("check --replay=FILE loads the policy as the profile in FILE would have it,");
            p.line("and asks the sandbox about each denial sv2 audit --save wrote to FILE:");
            p.line("allowed now, still refused, or one it cannot tell. It needs no session.");
            p.heading("EXAMPLE");
            p.row(
                "sv2 policy new web",
                "",
                Note::Dim("# answer a few questions"),
                36,
            );
            p.row(
                "sv2 profile set work --policy=web",
                "",
                Note::Dim("# use it"),
                36,
            );
        }
        "clipboard" => {
            p.command_title("clipboard", "move between sandbox and host clipboards");
            p.nl();
            p.plain("A sandbox has its own clipboard: pbcopy and pbpaste in a session use it.");
            p.nl();
            p.plain("It reaches the host clipboard through these commands, run on the host.");
            p.nl();
            p.heading("USAGE");
            let col = 44;
            p.row(
                "sv2 clipboard [-p=PROFILE] copy",
                "sandbox clipboard to host",
                Note::None,
                col,
            );
            p.row(
                "sv2 clipboard [-p=PROFILE] paste [--force]",
                "host clipboard to sandbox",
                Note::None,
                col,
            );
            p.nl();
            p.plain("  ");
            p.paint(
                DIM,
                "copy refuses text with escape sequences. paste refuses passwords your",
            );
            p.nl();
            p.plain("  ");
            p.paint(DIM, "password manager marked concealed, unless --force.");
            p.nl();
            p.heading("OPTIONS");
            p.row(
                "-D, --pbcopy=decline",
                "disable pbcopy for apps that send OSC 52 to terminal",
                Note::None,
                COL,
            );
            p.row(
                "",
                "",
                Note::Dim("# example: sv2 -D shell SOME-APP-THAT-SUPPORTS-OSC52"),
                COL,
            );
            p.nl();
            p.paint(WARN_BOLD, "SECURITY ALERT");
            p.nl();
            p.line("A program in a sandbox can set the host clipboard by printing the OSC 52");
            // Color is closed at each line's end, so a pager or a cut line
            // never carries it on.
            p.plain("  escape sequence, if your terminal allows it. ");
            p.paint(WARN, "OSC 52 cannot be blocked by sv2.");
            p.nl();
            p.plain("  ");
            p.paint(
                WARN,
                "You must configure your terminal (e.g. iTerm2, Ghostty, Kitty, WezTerm, etc.)",
            );
            p.nl();
            p.plain("  ");
            p.paint(WARN, "to block OSC 52 clipboard writes, or to ask first.");
            p.nl();
            p.plain("  ");
            p.paint(
                DANGER,
                "NEVER allow OSC 52 clipboard reads: the sandbox could steal your passwords.",
            );
            p.nl();
        }
        "github" => {
            p.command_title("github", "give a sandbox access to GitHub");
            p.heading("USAGE");
            let col = 44;
            p.row(
                "sv2 github key [-p=PROFILE] OWNER/REPO",
                "an SSH key for one repository",
                Note::None,
                col,
            );
            p.row(
                "sv2 github token [-p=PROFILE] [login]",
                "a read-only token for gh",
                Note::None,
                col,
            );
            p.more(&["sv2 help github key", "sv2 help github token"]);
        }
        "github key" => {
            p.command_title("github key", "an SSH key for one GitHub repository");
            p.heading("USAGE");
            p.usage("sv2 github key [-p=PROFILE] OWNER/REPO [--write]");
            p.nl();
            p.line("Makes the key in the sandbox and prints the command that adds its public");
            p.line("half to the repository; you run that yourself. The key can only read");
            p.line("unless --write.");
            p.heading("EXAMPLE");
            p.row(
                "sv2 github key me/repo --write",
                "",
                Note::Dim("# let it push to me/repo"),
                36,
            );
        }
        "github token" => {
            p.command_title(
                "github token",
                "a read-only GitHub token for gh in a sandbox",
            );
            p.heading("USAGE");
            p.row(
                "sv2 github token [-p=PROFILE] [status]|logout",
                "",
                Note::None,
                COL,
            );
            p.row(
                "sv2 github token [-p=PROFILE] [OPTIONS] login",
                "",
                Note::None,
                COL,
            );
            p.row(
                "sv2 github token [-p=PROFILE] [--no-browser] login --classic",
                "",
                Note::None,
                COL,
            );
            p.row(
                "sv2 github token [--days=N] url [OWNER/REPO]",
                "",
                Note::None,
                COL,
            );
            p.heading("OPTIONS");
            p.row(
                "--owner=NAME",
                "the account or organization it is for",
                Note::None,
                COL,
            );
            p.row(
                "--days=N",
                "how long it lasts",
                Note::Dim("(default: 90)"),
                COL,
            );
            p.row(
                "--no-browser",
                "print GitHub's form; do not open it",
                Note::None,
                COL,
            );
            p.row(
                "--classic",
                "accept a classic token, after asking",
                Note::None,
                COL,
            );
            p.nl();
            p.line("status is the default: login, which stores a token, runs only when typed.");
            p.line("url prints the address of GitHub's form for one repository's token and");
            p.line("does nothing else, so an agent can run it in a session and hand you the");
            p.line("link.");
            p.nl();
            p.line("A classic token's scopes reach every repository you can reach: its");
            p.line("repo scope can push to all of them. Only a classic token reaches");
            p.line("Projects owned by a user account. login --classic shows what the");
            p.line("token's scopes grant and stores it only if you answer y, on a terminal.");
        }
        "agent" | "browser" => {
            let (what, file, other) = if name == "agent" {
                (
                    "the agents there are; write your own",
                    "agent.toml",
                    "AGENT",
                )
            } else {
                (
                    "the browsers there are; write your own",
                    "browser.toml",
                    "BROWSER",
                )
            };
            p.command_title(name, what);
            p.heading("USAGE");
            let col = 38;
            p.row(
                &format!("sv2 {name} [list]"),
                &format!("every {name}: built-in or yours"),
                Note::None,
                col,
            );
            p.row(
                &format!("sv2 {name} describe NAME"),
                "what it is, and its homepage",
                Note::None,
                col,
            );
            p.row(
                &format!("sv2 {name} new NAME [--from={other}]"),
                "a definition from a template, or a copy",
                Note::None,
                col,
            );
            p.nl();
            p.line("list is the default.");
            p.line(&format!(
                "Yours live in ~/.config/sandvault2/{name}s/NAME/{file}"
            ));
            p.line("and take precedence over the built-ins of the same name.");
            if name == "browser" {
                p.line("Give a profile one with: sv2 profile set PROFILE --browser=NAME");
                p.line("and in its sessions run: sv-browser run COMMAND");
            }
        }
        "host" => {
            p.command_title("host", "who may use sv2 on this Mac, and tab completion");
            p.heading("USAGE");
            let col = 38;
            p.row(
                "sv2 host user allow|deny USER",
                "permit USER to use sandboxes",
                Note::Sudo,
                col,
            );
            p.row(
                "sv2 host completions zsh|bash|fish",
                "tab completion for your shell",
                Note::None,
                col,
            );
        }
        "install" => {
            p.command_title("install", "install sv2");
            p.heading("USAGE");
            p.row("sv2 install", "", Note::Sudo, 0);
            p.nl();
            p.line("Copies the helper to /Library/PrivilegedHelperTools, lets members of the");
            p.line("sv2-users group call it, adds you to that group, and keeps sandbox");
            p.line("accounts from logging in over SSH. Run it again when sv2 says the");
            p.line("installed helper is out of date. sv2 host install is another way to");
            p.line("write it.");
        }
        "uninstall" => {
            p.command_title("uninstall", "remove sv2");
            p.heading("USAGE");
            p.row("sv2 uninstall [--all-profiles]", "", Note::Sudo, 0);
            p.nl();
            p.line("Refuses while profiles exist, and names them; --all-profiles removes every");
            p.line("profile of every user as well. Workspaces with files in them stay.");
            p.line("sv2 host uninstall is another way to write it.");
        }
        "host user" => {
            p.command_title(
                "host user",
                "permit another user of this Mac to use sandboxes",
            );
            p.heading("USAGE");
            p.row("sv2 host user allow USER", "", Note::Sudo, 0);
            p.row("sv2 host user deny USER", "", Note::Sudo, 0);
        }
        "audit" => {
            p.command_title("audit", "what the sandbox refused each session");
            p.heading("USAGE");
            let col = 40;
            p.row(
                "sv2 audit",
                "recent sessions, their denials",
                Note::None,
                col,
            );
            p.row(
                "sv2 audit --session=ID",
                "what one session was refused",
                Note::None,
                col,
            );
            p.row(
                "sv2 audit -p=PROFILE [--last=DURATION]",
                "a profile's, lately",
                Note::None,
                col,
            );
            p.row(
                "sv2 audit watch [-p=PROFILE]",
                "each new one as it happens",
                Note::None,
                col,
            );
            p.row(
                "sv2 audit suggest [--session=ID]",
                "rules a policy could have for them",
                Note::None,
                col,
            );
            p.heading("OPTIONS");
            p.row(
                "    --session=ID",
                "a session, or the start of its ID",
                Note::None,
                COL,
            );
            p.row(
                "    --last=DURATION",
                "30m, 2h, 7d, up to 30d",
                Note::Dim("(default: 1h)"),
                COL,
            );
            p.row(
                "    --all",
                "show known noise too; list every session",
                Note::None,
                COL,
            );
            p.row(
                "    --json",
                "print JSON (watch: one object a line)",
                Note::None,
                COL,
            );
            p.row(
                "    --every-session",
                "watch every session of yours",
                Note::None,
                COL,
            );
            p.row(
                "    --save=FILE",
                "write a session's denials to FILE",
                Note::None,
                COL,
            );
            p.row(
                "    --force",
                "with --save: replace FILE if it exists",
                Note::None,
                COL,
            );
            p.nl();
            p.line("Run it on your Mac, not in a sandbox, after a command fails: it needs no");
            p.line("setup and no password. Each session records its denials as it runs,");
            p.line("with the tag sv2 gives each; sv2 audit reads those, and the system log");
            p.line("where macOS keeps denials: all there is of a session run with");
            p.line("--audit-recorder=off, which records nothing. Sessions of this terminal are");
            p.line("listed first, in bold; sessions without a denial are counted, not");
            p.line("listed. The sessions sv2 runs for itself, such as copying your files");
            p.line("into the sandbox, are listed only when refused something, as \"sv2");
            p.line("itself\". It changes no policy.");
            p.nl();
            p.line("A session's denials are grouped by what you can do: allowed by a rule in");
            p.line("your policy (green), refused on purpose by a built-in or by your policy");
            p.line("(yellow), or refused by a rule no policy can undo (red). Each is shown");
            p.line("once, with how often, the processes that met it, and the rule that");
            p.line("refused it; denials of one rule and process that came together share a");
            p.line("line. --json prints the same as the file --save writes, each denial on");
            p.line("its own.");
            p.nl();
            p.line("macOS drops old log entries: a denial is gone once it does, unless");
            p.line("sv2 audit read it before, which saves what it reads for 30 days in");
            p.line("~/.local/state/sandvault2/audit/logs. The log cannot be searched by the");
            p.line("denied process; sv2 audit searches it by the tag.");
            p.nl();
            p.line("macOS lets only administrators read the system log: for anyone else,");
            p.line("sessions are not recorded and sv2 audit says it needs an administrator.");
            p.line("Its records hold each session's command line, and its logs the paths");
            p.line("each was denied; sv2 profile remove deletes a profile's, and sv2 host");
            p.line("uninstall all of yours. Color: sv2 --color=always audit, before audit.");
            p.nl();
            p.line("sv2 audit watch shows each new denial once a profile, as it happens, of");
            p.line("the sessions of this terminal and of those started after it; -p=PROFILE,");
            p.line("--session=ID or --every-session chooses others. Denials of one process,");
            p.line("operation and rule that arrive within about a second are one line: the");
            p.line("first target and how many more. A rule's text is quoted the first time.");
            p.line("Its mark: + a rule can allow it, ~ refused on purpose, × no policy can.");
            p.line("^C stops it and says how many it showed. With --json it prints a line");
            p.line("saying what it watches, then one JSON object a line for each denial.");
            p.nl();
            p.line("sv2 audit suggest takes the sessions as sv2 audit does, and prints rules");
            p.line("to copy into a policy of your own, each with what else it lets through.");
            p.line("It writes no rule for a denial of a built-in or of your policy, which is");
            p.line("on purpose, for one no policy can undo, for an operation a policy cannot");
            p.line("allow for one target, or for a target such as ~/.ssh or a keychain. It");
            p.line("prints only: no policy changes until you edit and set one.");
            p.nl();
            p.line("sv2 audit --session=ID --save=FILE writes that session's distinct denials");
            p.line("to FILE, as JSON (version 2 of the format; replay reads 1 and 2). It");
            p.line("does not replace a file that is there unless you give --force. After");
            p.line("you edit a policy, sv2 policy check NAME --replay=FILE says which of them");
            p.line("it allows now, without starting a session.");
        }
        "doctor" => {
            p.command_title("doctor", "find problems and how to fix them");
            p.heading("USAGE");
            p.usage("sv2 doctor");
            p.nl();
            p.line("Changes nothing and needs no password. Each line is ok, note or PROBLEM,");
            p.line("and a problem says what to run.");
        }
        "repo" => {
            p.command_title("repo", "the sandbox's copies of your git repositories");
            p.heading("USAGE");
            let col = 34;
            p.row(
                "sv2 repo [list]",
                "each copy, and your clone of it",
                Note::None,
                col,
            );
            p.row(
                "sv2 repo clone NAME [DIR]",
                "a clone for you, of one the agent made",
                Note::None,
                col,
            );
            p.row(
                "sv2 repo remove NAME",
                "save its work in your clone, delete it",
                Note::None,
                col,
            );
            p.nl();
            p.line("sv2 run in a clone of yours makes a copy in the sandbox, brings it up to");
            p.line("date, and fetches the agent's work after the session. -p=PROFILE names");
            p.line("another sandbox than default.");
            p.nl();
            p.line("remove saves what you have not merged as branches, sandbox-saved/...,");
            p.line("and stops for files git does not keep, such as ignored ones, except build");
            p.line("output and the like: ~/.config/sandvault2/disposable names those.");
            p.heading("OPTIONS OF REMOVE");
            p.line("Also of sv2 profile remove and sv2 uninstall --all-profiles, which save the");
            p.line("same way (uninstall: only your own profiles, not other users').");
            p.row(
                crate::repos::Loss::DISCARD_IGNORED,
                "lose files git does not keep",
                Note::None,
                col,
            );
            p.row(
                crate::repos::Loss::FORCE,
                "save nothing, lose everything",
                Note::None,
                col,
            );
        }
        "repair" => {
            p.command_title("repair", "fix access to files in a workspace");
            p.heading("USAGE");
            p.usage("sv2 repair PATH");
            p.nl();
            p.line("Files moved into a workspace from elsewhere lack the permissions that");
            p.line("files created there get. repair puts them right, and logs what it had");
            p.line("to skip in ~/.local/state/sandvault2/logs. sv2 profile repair PATH is");
            p.line("another way to write it.");
        }
        "profile migrate" => {
            p.command_title("profile migrate", "move a sandvault 1 workspace into sv2");
            p.heading("USAGE");
            p.usage("sv2 profile migrate [PROFILE] [--from=PATH] [--dry-run]");
            p.nl();
            p.line("Moves your files into /Users/sandvault/YOU/PROFILE: renamed on the same");
            p.line("disk, never copied. sandvault 1 is not changed. --dry-run lists what");
            p.line("would move; --from names a workspace other than sandvault 1's default.");
            p.heading("EXAMPLE");
            p.row(
                "sv2 profile migrate --dry-run",
                "",
                Note::Dim("# look first"),
                36,
            );
        }
        "host completions" => {
            p.command_title("host completions", "tab completion for your shell");
            p.heading("USAGE");
            p.usage("sv2 host completions zsh|bash|fish");
            p.nl();
            p.line("Prints a script that completes commands, agents, browsers, profiles and");
            p.line("policies. The script asks sv2 at each TAB, so it stays right as they");
            p.line("change and as sv2 is upgraded: install it once.");
            p.heading("INSTALL");
            p.plain("  ");
            p.paint(BOLD, "zsh");
            p.plain(", in ~/.zshrc after compinit:");
            p.nl();
            p.usage("  source <(sv2 host completions zsh)");
            p.plain("  ");
            p.paint(BOLD, "bash");
            p.plain(", in ~/.bashrc:");
            p.nl();
            p.usage("  eval \"$(sv2 host completions bash)\"");
            p.plain("  ");
            p.paint(BOLD, "fish");
            p.plain(", once:");
            p.nl();
            p.usage("  sv2 host completions fish > ~/.config/fish/completions/sv2.fish");
            p.nl();
            p.line("Then start a new shell.");
        }
        _ => short(p, agents),
    }
}

/// The page for `topic`, for stdout.
pub fn page(topic: Topic, agents: &[String], browsers: &[String], color: bool) -> String {
    let mut p = Page::new(color);
    match topic {
        Topic::Short => short(&mut p, agents),
        Topic::All => all(&mut p, agents, browsers),
        Topic::Examples => examples(&mut p),
        Topic::Command(name) => command(&mut p, name, agents),
    }
    p.text
}

/// One line of an error or a warning: the word in its color, the message,
/// and its obelus dim.
fn labeled(label: &str, sgr: &str, e: &Error, color: bool) -> String {
    let mut p = Page::new(color);
    p.paint(sgr, label);
    p.plain(" ");
    // A message of several lines ends its first with the obelus (the
    // last may end with something to copy); one line ends with it.
    let msg = e.message();
    let (first, rest) = msg
        .split_once('\n')
        .map_or((msg, None), |(f, r)| (f, Some(r)));
    p.plain(first);
    p.plain(" ");
    p.paint(DIM, &format!("({})", e.obelus()));
    if let Some(rest) = rest {
        p.nl();
        p.plain(rest);
    }
    p.nl();
    p.text
}

/// A runtime error, for stderr: `Error: MESSAGE (obelus)`.
pub fn error_line(e: &Error, color: bool) -> String {
    labeled("Error:", DANGER, e, color)
}

/// A problem sv2 goes on after, for stderr: `Warning: MESSAGE`.
pub fn warning_line(e: &Error, color: bool) -> String {
    labeled("Warning:", WARN_BOLD, e, color)
}

/// A usage error, for stderr:
///
/// ```text
/// Error: MESSAGE[. Did you mean NAME?] (obelus)
///   usage:    LINE
///             LINE
///   browsers: NAMES
///   more:     sv2 help COMMAND
/// ```
pub fn usage_error(e: &UsageError, browsers: &[String], color: bool) -> String {
    let mut p = Page::new(color);
    p.paint(DANGER, "Error:");
    p.plain(" ");
    // The obelus ends the line, after "Did you mean".
    p.plain(e.error.message());
    if let Some(name) = &e.suggestion {
        p.plain(". Did you mean ");
        p.paint(LITERAL, name);
        p.plain("?");
    }
    p.plain(" ");
    p.paint(DIM, &format!("({})", e.error.obelus()));
    p.nl();
    let usage: Vec<&str> = if !e.usage.is_empty() {
        e.usage.clone()
    } else {
        e.command.map(brief).unwrap_or_default().to_vec()
    };
    let more = e.more.then(|| match e.command {
        Some(command) => format!("sv2 help {command}"),
        None => "sv2 --help".to_string(),
    });
    let listed = e.browsers && !browsers.is_empty();
    let mut labels = Vec::new();
    if !usage.is_empty() {
        labels.push("usage:");
    }
    if listed {
        labels.push("browsers:");
    }
    if more.is_some() {
        labels.push("more:");
    }
    let col = labels.iter().map(|l| width(l)).max().unwrap_or(0) + 1;
    let label = |p: &mut Page, l: &str| {
        p.plain("  ");
        p.paint(DIM, l);
        p.plain(&" ".repeat(col - width(l)));
    };
    for (i, line) in usage.iter().enumerate() {
        if i == 0 {
            label(&mut p, "usage:");
        } else {
            p.plain(&" ".repeat(2 + col));
        }
        p.syn(line);
        p.nl();
    }
    if listed {
        label(&mut p, "browsers:");
        p.paint(LITERAL, &browsers.join(" "));
        p.nl();
    }
    if let Some(more) = more {
        label(&mut p, "more:");
        p.syn(&more);
        p.nl();
    }
    p.text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::{PAGES, SUBCOMMANDS, TOPICS};

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    fn agents() -> Vec<String> {
        strings(&[
            "shell", "agy", "claude", "codex", "gemini", "herdr", "muse", "opencode", "pi",
        ])
    }

    fn browsers() -> Vec<String> {
        strings(&["chrome", "lightpanda", "moli", "moli-lite"])
    }

    fn every_page(agents: &[String], browsers: &[String], color: bool) -> Vec<(String, String)> {
        let mut topics = vec![Topic::Short, Topic::All, Topic::Examples];
        topics.extend(SUBCOMMANDS.iter().map(|c| Topic::Command(c)));
        topics.extend(PAGES.iter().map(|c| Topic::Command(c)));
        topics
            .into_iter()
            .map(|t| (format!("{t:?}"), page(t, agents, browsers, color)))
            .collect()
    }

    #[test]
    fn every_page_fits_80_columns() {
        // Also with many agents and browsers, and long names.
        let many: Vec<String> = (0..40).map(|i| format!("agent-number-{i}")).collect();
        let browsers_many: Vec<String> = (0..10).map(|i| format!("browser{i}")).collect();
        for (a, b) in [(agents(), browsers()), (many, browsers_many)] {
            for (topic, text) in every_page(&a, &b, false) {
                for line in text.lines() {
                    assert!(
                        width(line) <= WIDTH,
                        "{topic}: {} columns: {line}",
                        width(line)
                    );
                }
            }
        }
    }

    #[test]
    fn no_color_means_no_escape_and_color_changes_nothing_else() {
        for ((topic, plain), (_, colored)) in every_page(&agents(), &browsers(), false)
            .into_iter()
            .zip(every_page(&agents(), &browsers(), true))
        {
            assert!(!plain.contains('\x1b'), "{topic}");
            assert!(colored.contains('\x1b'), "{topic}");
            assert_eq!(strip(&colored), plain, "{topic}");
        }
    }

    /// The text without its escape sequences.
    fn strip(s: &str) -> String {
        let mut out = String::new();
        let mut it = s.chars();
        while let Some(c) = it.next() {
            if c == '\x1b' {
                for c in it.by_ref() {
                    if c == 'm' {
                        break;
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    #[test]
    fn every_subcommand_has_a_page_and_a_brief() {
        let short = page(Topic::Short, &agents(), &browsers(), false);
        for c in SUBCOMMANDS.iter().chain(PAGES) {
            let text = page(Topic::Command(c), &agents(), &browsers(), false);
            if *c == "help" {
                assert_eq!(text, short);
                continue;
            }
            assert!(text.starts_with(&format!("sv2 {c} — ")), "{c}: {text}");
            assert!(!brief(c).is_empty(), "{c}");
        }
        assert!(!TOPICS.is_empty());
    }

    #[test]
    fn the_short_page() {
        let text = page(Topic::Short, &agents(), &browsers(), false);
        assert!(text.starts_with(&format!("sandvault2 (sv2) {VERSION} · ")));
        for want in [
            "  sv2 [OPTIONS] AGENT [ARGS...]\n",
            "  shell  agy  claude  codex  gemini  herdr  muse  opencode  pi\n",
            "  -p, --profile=PROFILE     which sandbox (default: default)\n",
            "  clipboard   move between sandbox and host clipboards\n",
            "  repair      fix access to files in a workspace\n",
            "  doctor      find problems and how to fix them\n",
            "More:  sv2 help all · sv2 help examples · sv2 help COMMAND\n",
        ] {
            assert!(text.contains(want), "{want}\n{text}");
        }
        // The rarer options are a page away.
        assert!(!text.contains("--native") && !text.contains("--pbcopy"));
    }

    #[test]
    fn repair_is_named_at_the_top_level() {
        let all = page(Topic::All, &agents(), &browsers(), false);
        assert!(
            all.lines()
                .any(|l| l.starts_with("  repair PATH ") && l.ends_with("in a workspace")),
            "{all}"
        );
        let repair = page(Topic::Command("repair"), &agents(), &browsers(), false);
        assert!(repair.contains("  sv2 repair PATH\n"), "{repair}");
        assert_eq!(brief("repair"), ["sv2 repair PATH"]);
        // `profile repair` still works, but no page lists it as a verb.
        for t in [Topic::Short, Topic::All, Topic::Command("profile")] {
            let text = page(t, &agents(), &browsers(), false);
            assert!(!text.contains("profile repair"), "{t:?}: {text}");
            assert!(!text.contains("|repair"), "{t:?}: {text}");
        }
        assert!(!brief("profile")[0].contains("repair"));
    }

    #[test]
    fn install_and_uninstall_are_named_at_the_top_level() {
        // `host install` still works, but no page lists it as a verb.
        for t in [Topic::Short, Topic::All, Topic::Command("host")] {
            let text = page(t, &agents(), &browsers(), false);
            assert!(!text.contains("host install"), "{t:?}: {text}");
            assert!(!text.contains("host uninstall"), "{t:?}: {text}");
        }
        assert_eq!(brief("install"), ["sv2 install"]);
        assert_eq!(
            brief("uninstall"),
            ["sv2 uninstall [--all-profiles [--discard-ignored|--force]]"]
        );
        assert!(!brief("host")[0].contains("install"));
    }

    #[test]
    fn sudo_is_marked_on_the_commands_that_ask_for_a_password() {
        let text = page(Topic::All, &agents(), &browsers(), false);
        for c in ["install ", "uninstall ", "host user allow"] {
            let line = text
                .lines()
                .find(|l| l.trim_start().starts_with(c))
                .unwrap();
            assert!(line.ends_with("(sudo)"), "{line}");
        }
        let doctor = text
            .lines()
            .find(|l| l.trim_start().starts_with("doctor"))
            .unwrap();
        assert!(!doctor.contains("sudo"));
    }

    #[test]
    fn the_profile_page_has_the_browser_and_the_short_one_no_b() {
        let text = page(Topic::Command("profile"), &agents(), &browsers(), false);
        assert!(
            text.contains(
                "  --browser=BROWSER     headless browser for sv-browser run (sv2 browser list)\n"
            ),
            "{text}"
        );
        // -b is gone from the short page.
        let short = page(Topic::Short, &agents(), &browsers(), false);
        assert!(
            !short.contains("-b,") && !short.contains("--browser=BROWSER"),
            "{short}"
        );
        let examples = page(Topic::Examples, &agents(), &browsers(), false);
        assert!(
            examples.contains("sv2 profile set work --browser=chrome"),
            "{examples}"
        );
    }

    #[test]
    fn audit_is_with_the_commands_in_help_all_and_has_an_example() {
        let all = page(Topic::All, &agents(), &browsers(), false);
        let commands = all
            .split("\nCOMMANDS")
            .nth(1)
            .and_then(|s| s.split("\nGITHUB").next())
            .unwrap_or_default();
        for row in [
            "audit [-p=PROFILE | --session=ID]",
            "audit watch [-p=PROFILE]",
            "audit suggest [--session=ID]",
        ] {
            assert!(commands.contains(row), "{row} not in COMMANDS of:\n{all}");
        }
        let setup = all.split("\nSETUP").nth(1).unwrap_or_default();
        assert!(!setup.contains("audit"), "{all}");
        let examples = page(Topic::Examples, &agents(), &browsers(), false);
        assert!(
            examples.contains("sv2 audit ") && examples.contains("a command failed"),
            "{examples}"
        );
        let audit = page(Topic::Command("audit"), &agents(), &browsers(), false);
        assert!(audit.contains("--force"), "{audit}");
    }

    #[test]
    fn synopsis_pieces() {
        let kinds = |s: &str| {
            synopsis(s)
                .into_iter()
                .map(|(k, p)| format!("{k:?}:{p}"))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            kinds("sv2 [OPTIONS] AGENT [ARGS...]"),
            [
                "Literal:sv2 ",
                "Mark:[",
                "Placeholder:OPTIONS",
                "Mark:]",
                "Literal: ",
                "Placeholder:AGENT",
                "Literal: ",
                "Mark:[",
                "Placeholder:ARGS",
                "Mark:...",
                "Mark:]",
            ]
        );
        assert_eq!(
            kinds("-p=PROFILE OWNER/REPO SESSION-TOKEN -D"),
            [
                "Literal:-p=",
                "Placeholder:PROFILE",
                "Literal: ",
                "Placeholder:OWNER/REPO",
                "Literal: ",
                "Placeholder:SESSION-TOKEN",
                "Literal: -D",
            ]
        );
        assert_eq!(
            kinds("login|status"),
            ["Literal:login", "Mark:|", "Literal:status"]
        );
    }

    fn error(e: UsageError) -> String {
        usage_error(&e, &browsers(), false)
    }

    fn mistake(message: &str) -> Error {
        crate::test_error(message)
    }

    #[test]
    fn a_usage_error_names_the_usage_and_where_to_read_more() {
        let e = UsageError {
            command: Some("policy"),
            more: true,
            ..mistake("unknown subcommand 'shw' for sv2 policy").into()
        };
        assert_eq!(
            error(e),
            "Error: unknown subcommand 'shw' for sv2 policy (rambunctious okapi)\n  \
             usage: sv2 policy [list]|show|new|edit|check|rename|remove ...\n  \
             more:  sv2 help policy\n"
        );
    }

    #[test]
    fn a_usage_error_with_a_suggestion_and_no_command() {
        let e = UsageError {
            suggestion: Some("claude".into()),
            more: true,
            ..mistake("unknown command or agent 'cluade'").into()
        };
        assert_eq!(
            error(e),
            "Error: unknown command or agent 'cluade'. Did you mean claude? (rambunctious okapi)\n  \
             more: sv2 --help\n"
        );
        // The obelus is dim.
        let e = UsageError {
            suggestion: Some("claude".into()),
            ..mistake("unknown agent 'cluade'").into()
        };
        assert_eq!(
            usage_error(&e, &[], true),
            "\x1b[1;31mError:\x1b[0m unknown agent 'cluade'. Did you mean \x1b[32mclaude\x1b[0m? \x1b[2m(rambunctious okapi)\x1b[0m\n"
        );
    }

    #[test]
    fn a_usage_error_that_lists_the_browsers() {
        let e = UsageError {
            command: Some("run"),
            usage: vec!["sv2 -b=BROWSER AGENT", "sv2 --browser=BROWSER AGENT"],
            browsers: true,
            ..mistake("-b takes its browser after '=': -b=BROWSER").into()
        };
        assert_eq!(
            error(e),
            "Error: -b takes its browser after '=': -b=BROWSER (rambunctious okapi)\n  \
             usage:    sv2 -b=BROWSER AGENT\n            \
             sv2 --browser=BROWSER AGENT\n  \
             browsers: chrome lightpanda moli moli-lite\n"
        );
    }

    #[test]
    fn a_plain_error_is_one_line() {
        assert_eq!(
            error(mistake("an argument is not valid UTF-8").into()),
            "Error: an argument is not valid UTF-8 (rambunctious okapi)\n"
        );
    }

    #[test]
    fn runtime_errors_and_warnings() {
        assert_eq!(
            error_line(&mistake("no profile named 'work'"), false),
            "Error: no profile named 'work' (rambunctious okapi)\n"
        );
        assert_eq!(
            warning_line(&mistake("uv was not installed; going on without it"), false),
            "Warning: uv was not installed; going on without it (rambunctious okapi)\n"
        );
        // The obelus is dim, and only it: brackets in the message are not.
        assert_eq!(
            error_line(&mistake("could not read it (1, see above)."), true),
            "\x1b[1;31mError:\x1b[0m could not read it (1, see above). \x1b[2m(rambunctious okapi)\x1b[0m\n"
        );
        // Several lines: the obelus ends the first, and only it is dimmed.
        assert_eq!(
            error_line(
                &mistake("x has a rule that does not do what it seems to:\n    mine, line 2: (allow signal)"),
                true
            ),
            "\x1b[1;31mError:\x1b[0m x has a rule that does not do what it seems to: \x1b[2m(rambunctious okapi)\x1b[0m\n    mine, line 2: (allow signal)\n"
        );
        // Without color, the line is what `Error::shown` gives.
        let e = mistake("x has a rule:\n    mine, line 2: ;; sv2-accept: never-applies");
        assert_eq!(error_line(&e, false), format!("Error: {}\n", e.shown()));
    }
}

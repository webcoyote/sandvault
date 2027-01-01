//! Tab completion.
//!
//! `sv2 host completions SHELL` prints a script for zsh, bash or fish. The
//! script knows nothing of sv2's commands: at each TAB it runs
//!
//! ```text
//! sv2 host completions complete WORD... CURRENT
//! ```
//!
//! (Scripts printed before TASK-0084 run `sv2 completions complete`, which
//! `args::take_moved` makes this one without a word.)
//!
//! with the words before the cursor (without `sv2`) and the one being
//! typed, and offers what that prints. So the grammar is written once, here,
//! next to the parser it follows, and a script never goes out of date.
//!
//! The reply is a line saying what kind it is, then one candidate a line:
//!
//! ```text
//! words            files
//! policy           (nothing: the shell completes a path)
//! profile
//! --profile=       (ends in '=': no space after it)
//! ```
//!
//! Names (agents, browsers, profiles, policies) are read when they are
//! asked for, so a new profile completes at once. Nothing is ever said on
//! stderr: it would land in the middle of the line being typed.

use crate::agent::DefKind;
use crate::args::{
    self, DEF_VERBS, GITHUB_VERBS, HOST_VERBS, POLICY_VERBS, PROFILE_VERBS, SUBCOMMANDS, TOPICS,
    USER_VERBS,
};
use crate::color::When;
use crate::policies::Listed;
use crate::repos::Loss;

/// A shell `sv2 host completions` writes a script for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shell {
    Zsh,
    Bash,
    Fish,
}

impl Shell {
    pub const WORDS: &'static [&'static str] = &["zsh", "bash", "fish"];

    pub fn from_word(word: &str) -> Option<Shell> {
        match word {
            "zsh" => Some(Shell::Zsh),
            "bash" => Some(Shell::Bash),
            "fish" => Some(Shell::Fish),
            _ => None,
        }
    }

    /// The script `sv2 host completions SHELL` prints.
    pub fn script(self) -> &'static str {
        match self {
            Shell::Zsh => include_str!("completions/sv2.zsh"),
            Shell::Bash => include_str!("completions/sv2.bash"),
            Shell::Fish => include_str!("completions/sv2.fish"),
        }
    }
}

/// Which policies to offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// Every policy and component, sv2's and the user's: show, check, --from.
    All,
    /// Policies a profile can be given (no components): --policy.
    Settable,
    /// The user's own, which can be changed: edit, rename, remove.
    Yours,
}

/// Where the names come from: the machine, or a test's lists.
pub trait Names {
    /// Every agent `sv2 run` takes, `shell` first.
    fn agents(&self) -> Vec<String>;
    /// The definitions of a kind; for agents, without `shell`.
    fn definitions(&self, kind: DefKind) -> Vec<String>;
    /// The caller's profiles; none when they cannot be read.
    fn profiles(&self) -> Vec<String>;
    fn policies(&self, which: Which) -> Vec<String>;
    /// The caller's most recent sessions' IDs, newest first.
    fn sessions(&self) -> Vec<String>;
}

/// The names on this Mac.
pub struct Live<'a> {
    /// What main.rs has already read for the parser.
    pub agents: &'a [String],
}

impl Names for Live<'_> {
    fn agents(&self) -> Vec<String> {
        self.agents.to_vec()
    }

    fn definitions(&self, kind: DefKind) -> Vec<String> {
        crate::agent::Sources::locate(kind).names()
    }

    fn profiles(&self) -> Vec<String> {
        crate::profile_names_quietly()
    }

    fn policies(&self, which: Which) -> Vec<String> {
        crate::policies::names(which)
    }

    fn sessions(&self) -> Vec<String> {
        crate::audit::recent_session_ids(crate::audit::COMPLETED_SESSIONS)
    }
}

/// What fits where the cursor is.
#[derive(Debug, PartialEq, Eq)]
pub enum Reply {
    /// These words; the shell keeps those that start with what is typed.
    Words(Vec<String>),
    /// A path: the shell's own completion of files.
    Files,
}

impl Reply {
    /// The reply as the scripts read it.
    pub fn text(&self) -> String {
        match self {
            Reply::Files => "files\n".to_string(),
            Reply::Words(words) => {
                let mut out = "words\n".to_string();
                for w in words {
                    out.push_str(w);
                    out.push('\n');
                }
                out
            }
        }
    }
}

fn nothing() -> Reply {
    Reply::Words(Vec::new())
}

fn words(list: &[&str]) -> Reply {
    Reply::Words(list.iter().map(|w| (*w).to_string()).collect())
}

/// `values`, each after `prefix`: `--profile=` and `work` make
/// `--profile=work`, which is what the shell matches against what is typed.
fn after(prefix: &str, values: Vec<String>) -> Reply {
    Reply::Words(values.into_iter().map(|v| format!("{prefix}{v}")).collect())
}

/// The one of `flags` (each ending in '=') that `current` starts with.
fn valued<'a>(current: &str, flags: &[&'a str]) -> Option<&'a str> {
    flags.iter().find(|f| current.starts_with(**f)).copied()
}

/// The name `word` stands for among `names`, shortened as the parser
/// allows; None when it stands for none, or for several.
fn resolve<'a>(word: &str, names: &[&'a str]) -> Option<&'a str> {
    args::resolve(word, names).ok().flatten()
}

const PROFILE_FLAGS: &[&str] = &["--profile=", "-p="];
const COLOR_FLAG: &str = "--color=";

/// The options of `sv2 run` and the shorthand, as offered.
const RUN_OPTIONS: &[&str] = &[
    "--profile=",
    "--write-scope=workspace",
    "--write-scope=project",
    "--write-dir",
    "--write-repo",
    "--native",
    "--pbcopy=decline",
    "--audit-recorder=off",
    "--color=",
    crate::policies::NO_POLICY_WARNINGS_FLAG,
    "--help",
];

/// What fits at `current`, after `before` (the words after `sv2`).
pub fn complete(before: &[String], current: &str, names: &dyn Names) -> Reply {
    let before = without_color(before);
    // Options first, as before an agent or a command (`args::parse`): what
    // follows them is completed as if they were not there.
    let i = options_end(&before);
    if i == before.len() {
        return run(&before, current, names, true);
    }
    let before = &before[i..];
    let agents = names.agents();
    let mut all: Vec<&str> = SUBCOMMANDS.to_vec();
    all.extend(agents.iter().map(String::as_str));
    let Some(name) = resolve(&before[0], &all) else {
        return nothing();
    };
    let rest = &before[1..];
    match name {
        "run" => run(rest, current, names, false),
        "help" if rest.is_empty() => {
            let mut list: Vec<String> = TOPICS.iter().map(|t| (*t).to_string()).collect();
            list.extend(SUBCOMMANDS.iter().map(|c| (*c).to_string()));
            list.extend(agents);
            Reply::Words(list)
        }
        "help" if rest.len() == 1 => match resolve(&rest[0], SUBCOMMANDS) {
            Some("profile") => words(PROFILE_VERBS),
            Some("github") => words(GITHUB_VERBS),
            Some("host") => words(HOST_VERBS),
            Some("repo") => words(args::REPO_VERBS),
            _ => nothing(),
        },
        "host" => host(rest),
        "github" => match rest.first().and_then(|w| resolve(w, GITHUB_VERBS)) {
            None if rest.is_empty() => words(GITHUB_VERBS),
            Some("key") => profiled("github key", &rest[1..], current, names),
            Some("token") => profiled("github token", &rest[1..], current, names),
            _ => nothing(),
        },
        "profile" => profile(rest, current, names),
        "policy" => policy(rest, current, names),
        "agent" => definition(rest, current, || names.definitions(DefKind::Agent)),
        "browser" => definition(rest, current, || names.definitions(DefKind::Browser)),
        "clipboard" => profiled(name, rest, current, names),
        "audit" => audit(rest, current, names),
        "repair" => repair(rest),
        "repo" => profiled(name, rest, current, names),
        "uninstall" => uninstall(rest),
        // An agent: what follows is the agent's (TASK-0065 may hand it on).
        _ => nothing(),
    }
}

/// The words without the `--color=WHEN` that `args::take_color` takes out
/// before the parser sees them, and `--no-policy-warnings`, which
/// `args::take_policy_warnings` takes from the same places: among the
/// options before the command, and after a first `run`.
fn without_color(before: &[String]) -> Vec<String> {
    let mut kept = Vec::with_capacity(before.len());
    let mut it = before.iter().enumerate();
    while let Some((i, w)) = it.next() {
        if i == 0 && w == "run" {
            kept.push(w.clone());
            continue;
        }
        if !w.starts_with('-') {
            kept.extend(before[i..].iter().cloned());
            break;
        }
        if w.starts_with(COLOR_FLAG) || w == crate::policies::NO_POLICY_WARNINGS_FLAG {
            continue;
        }
        kept.push(w.clone());
        if takes_value(w) {
            if let Some((_, value)) = it.next() {
                kept.push(value.clone());
            }
        }
    }
    kept
}

/// Whether the option `w` takes the next word as its value.
fn takes_value(w: &str) -> bool {
    matches!(w, "-p" | "--profile" | "--write-dir" | "--write-repo")
}

/// Where the options at the start of `words` end: each word starting with
/// '-', and the value after `-p`, `--profile`, `--write-dir` or `--write-repo`.
fn options_end(words: &[String]) -> usize {
    let mut i = 0;
    while let Some(w) = words.get(i) {
        if !w.starts_with('-') {
            break;
        }
        i += if takes_value(w) { 2 } else { 1 };
    }
    i.min(words.len())
}

/// `[OPTIONS] AGENT [ARGS...]` with `given` typed, after `sv2 run` or
/// (`bare`) after `sv2`, where a command may come after the options too.
fn run(given: &[String], current: &str, names: &dyn Names, bare: bool) -> Reply {
    let mut i = 0;
    while let Some(w) = given.get(i) {
        if w == "-p" || w == "--profile" {
            if i + 1 == given.len() {
                return Reply::Words(names.profiles());
            }
            i += 2;
            continue;
        }
        if w == "--write-dir" || w == "--write-repo" {
            if i + 1 == given.len() {
                return Reply::Files;
            }
            i += 2;
            continue;
        }
        if !w.starts_with('-') {
            // The agent: the rest is its own.
            return nothing();
        }
        if matches!(w.as_str(), "-h" | "--help" | "-V" | "--version") {
            return nothing();
        }
        i += 1;
    }
    if let Some(flag) = valued(current, PROFILE_FLAGS) {
        return after(flag, names.profiles());
    }
    if current.starts_with(COLOR_FLAG) {
        return after(
            COLOR_FLAG,
            When::WORDS.iter().map(|w| (*w).to_string()).collect(),
        );
    }
    let first = bare && given.is_empty();
    if current.starts_with('-') {
        let mut list = RUN_OPTIONS.to_vec();
        if first {
            list.push("--version");
        }
        return words(&list);
    }
    let mut list = Vec::new();
    if first {
        list.extend(SUBCOMMANDS.iter().map(|c| (*c).to_string()));
    } else if bare {
        // The commands that take the options given (`Options::check`).
        let profile_only = given.iter().enumerate().all(|(i, w)| {
            let value = i > 0 && matches!(given[i - 1].as_str(), "-p" | "--profile");
            value || w == "-p" || w == "--profile" || valued(w, PROFILE_FLAGS).is_some()
        });
        list.push("run".to_string());
        if profile_only {
            list.extend(["clipboard", "github", "repo", "audit"].map(str::to_string));
        }
    }
    list.extend(names.agents());
    Reply::Words(list)
}

/// `sv2 uninstall [--all-profiles [--discard-ignored|--force]]`.
fn uninstall(rest: &[String]) -> Reply {
    match rest {
        [] => words(&["--all-profiles"]),
        [all] if all == "--all-profiles" => words(&[Loss::DISCARD_IGNORED, Loss::FORCE]),
        _ => nothing(),
    }
}

/// `sv2 host user|completions ...`, and `host install` and `host uninstall`,
/// which are `install` and `uninstall` (`args::ALSO`): never offered, but
/// completed when written in full.
fn host(rest: &[String]) -> Reply {
    let Some(first) = rest.first() else {
        return words(HOST_VERBS);
    };
    if args::also("host", Some(first)) == Some("uninstall") {
        return uninstall(&rest[1..]);
    }
    let verb = resolve(first, HOST_VERBS);
    match (verb, rest.len()) {
        (Some("completions"), 1) => words(Shell::WORDS),
        (Some("user"), 1) => words(USER_VERBS),
        _ => nothing(),
    }
}

/// `sv2 profile migrate [PROFILE] [--from PATH] [--dry-run]`.
fn migrate(rest: &[String], current: &str, names: &dyn Names) -> Reply {
    if rest.last().is_some_and(|w| w == "--from") {
        return Reply::Files;
    }
    if current.starts_with('-') {
        return words(&["--from", "--dry-run"]);
    }
    let mut named = false;
    let mut it = rest.iter();
    while let Some(w) = it.next() {
        if w == "--from" {
            it.next();
        } else if !w.starts_with('-') {
            named = true;
        }
    }
    if named {
        nothing()
    } else {
        Reply::Words(names.profiles())
    }
}

/// The words after a verb, with `--flag=VALUE` made `--flag VALUE` as
/// `args::split_equals` does.
fn split<'a>(words: &'a [String], flags: &[&str]) -> Vec<&'a str> {
    let mut out = Vec::with_capacity(words.len());
    for w in words {
        match w.split_once('=') {
            Some((flag, value)) if flags.contains(&flag) => out.extend([flag, value]),
            _ => out.push(w.as_str()),
        }
    }
    out
}

/// `sv2 repair PATH`.
fn repair(rest: &[String]) -> Reply {
    if rest.is_empty() {
        Reply::Files
    } else {
        nothing()
    }
}

/// `sv2 profile add|set|remove|list|show|migrate ...`, and `profile repair`,
/// which is `repair` (`args::ALSO`): never offered, but completed when
/// written in full.
fn profile(rest: &[String], current: &str, names: &dyn Names) -> Reply {
    // Taken out anywhere in `sv2 profile` (`args::take_policy_warnings`).
    let no_warnings = crate::policies::NO_POLICY_WARNINGS_FLAG;
    let warnings_given = rest.iter().any(|w| w == no_warnings);
    let rest: Vec<String> = rest.iter().filter(|w| *w != no_warnings).cloned().collect();
    let rest = &rest[..];
    let Some(first) = rest.first() else {
        return words(PROFILE_VERBS);
    };
    if args::also("profile", Some(first)) == Some("repair") {
        return repair(&rest[1..]);
    }
    let Some(verb) = resolve(first, PROFILE_VERBS) else {
        return nothing();
    };
    if verb == "migrate" {
        return migrate(&rest[1..], current, names);
    }
    use crate::settings::{self, WriteKind};
    let browser = settings::BROWSER_FLAG;
    // The options that take a value, each once.
    let mut flags = vec!["--policy"];
    flags.extend(settings::ALL.iter().map(|s| s.flag));
    flags.push(browser);
    // Those that take a path, as often as wanted.
    let paths = [WriteKind::Dir, WriteKind::Repo]
        .map(|k| [k.flag(), k.no_flag()])
        .concat();
    let mut split_flags = flags.clone();
    split_flags.extend(&paths);
    let args = split(&rest[1..], &split_flags);
    if args.last() == Some(&"--policy") {
        return Reply::Words(names.policies(Which::Settable));
    }
    if current.starts_with("--policy=") {
        return after("--policy=", names.policies(Which::Settable));
    }
    // A browser's name, or the word that takes the profile's away.
    let browsers = || {
        let mut b = names.definitions(DefKind::Browser);
        b.push(settings::NO_BROWSER_WORD.to_string());
        b
    };
    if args.last() == Some(&browser) {
        return Reply::Words(browsers());
    }
    if current.starts_with(&format!("{browser}=")) {
        return after(&format!("{browser}="), browsers());
    }
    match (verb, args.len()) {
        ("set" | "remove" | "show", 0) => return Reply::Words(names.profiles()),
        ("add" | "set", 1..) => {}
        _ => return nothing(),
    }
    // Walk the options after the name: a number is not offered, a path
    // is (from the current directory, as for sv2 run).
    let mut given: Vec<&str> = Vec::new();
    let mut i = 1;
    while let Some(w) = args.get(i).copied() {
        if settings::toggle_by_flag(w).is_some() || w.starts_with(settings::WRITE_SCOPE_FLAG) {
            given.push(w);
            i += 1;
            continue;
        }
        if i + 1 == args.len() {
            // A flag waiting for its value.
            return if paths.contains(&w) {
                Reply::Files
            } else {
                nothing()
            };
        }
        given.push(w);
        i += 2;
    }
    let mut offered: Vec<String> = flags
        .iter()
        .filter(|f| !given.contains(f))
        .map(|f| format!("{f}="))
        .collect();
    // A toggle is on or off, so once.
    for t in settings::TOGGLES {
        let used = given
            .iter()
            .any(|w| settings::toggle_by_flag(w).is_some_and(|(x, _)| x == *t));
        if !used {
            offered.extend([t.on, t.off].map(str::to_string));
        }
    }
    if !given
        .iter()
        .any(|w| w.starts_with(settings::WRITE_SCOPE_FLAG))
    {
        offered.extend(settings::WriteScope::ALL.map(settings::WriteScope::option));
    }
    offered.extend(paths.iter().map(|f| format!("{f}=")));
    if !warnings_given {
        offered.push(no_warnings.to_string());
    }
    Reply::Words(offered)
}

/// `sv2 policy list|show|check|edit|new|rename|remove ...`.
fn policy(rest: &[String], current: &str, names: &dyn Names) -> Reply {
    let Some(first) = rest.first() else {
        return words(POLICY_VERBS);
    };
    let Some(verb) = resolve(first, POLICY_VERBS) else {
        return nothing();
    };
    let args = split(&rest[1..], &["--from", "--replay"]);
    match (verb, args.as_slice()) {
        ("list", []) => words(Listed::WORDS),
        ("show" | "check", []) => Reply::Words(names.policies(Which::All)),
        ("show", [_]) => words(&["--expanded"]),
        ("check", [_]) if !current.starts_with("--replay=") => words(&["--replay"]),
        ("check", [_, "--replay"]) => Reply::Files,
        ("edit" | "remove" | "rename", []) => Reply::Words(names.policies(Which::Yours)),
        ("new", [_]) if current.starts_with("--from=") => {
            after("--from=", names.policies(Which::All))
        }
        ("new", [_]) => words(&["--from=", "--again"]),
        ("new", [_, "--from"]) => Reply::Words(names.policies(Which::All)),
        _ => nothing(),
    }
}

/// `sv2 agent|browser list|describe NAME|new NAME [--from=NAME]`.
fn definition(rest: &[String], current: &str, defined: impl Fn() -> Vec<String>) -> Reply {
    let Some(first) = rest.first() else {
        return words(DEF_VERBS);
    };
    let Some(verb) = resolve(first, DEF_VERBS) else {
        return nothing();
    };
    let args = split(&rest[1..], &["--from"]);
    match (verb, args.as_slice()) {
        ("describe", []) => Reply::Words(defined()),
        ("new", [_]) if current.starts_with("--from=") => after("--from=", defined()),
        ("new", [_]) => words(&["--from="]),
        ("new", [_, "--from"]) => Reply::Words(defined()),
        _ => nothing(),
    }
}

/// `sv2 audit [watch | suggest] ...`: of the options, those the
/// subcommand takes (`args::parse_audit`), each once, and none that a
/// given one rules out.
///
/// ```text
/// sv2 audit [--session ID | [-p PROFILE] [--last DURATION]] [--all] [--json]
/// sv2 audit --session ID --save FILE [--force] [--all]
/// sv2 audit watch [-p PROFILE | --session ID | --every-session] [--all] [--json]
/// sv2 audit suggest [--session ID | [-p PROFILE] [--last DURATION]]
/// ```
fn audit(rest: &[String], current: &str, names: &dyn Names) -> Reply {
    let args = split(rest, &["-p", "--profile", "--session", "--last", "--save"]);
    match args.last().copied() {
        Some("-p" | "--profile") => return Reply::Words(names.profiles()),
        Some("--session") => return Reply::Words(names.sessions()),
        Some("--save") => return Reply::Files,
        Some("--last") => return nothing(),
        _ => {}
    }
    if let Some(flag) = valued(current, PROFILE_FLAGS) {
        return after(flag, names.profiles());
    }
    if current.starts_with("--session=") {
        return after("--session=", names.sessions());
    }
    if current.starts_with("--last=") || current.starts_with("--save=") {
        return nothing();
    }
    let verb = match args.first().copied() {
        Some(v @ ("watch" | "suggest")) => Some(v),
        _ => None,
    };
    // What was given: the flags, not their values.
    let mut given: Vec<&str> = Vec::new();
    let mut it = args.iter().copied().skip(usize::from(verb.is_some()));
    while let Some(w) = it.next() {
        if matches!(w, "-p" | "--profile" | "--session" | "--last" | "--save") {
            it.next();
        }
        given.push(if w == "-p" { "--profile" } else { w });
    }
    let has = |f: &str| given.contains(&f);
    let session = has("--session");
    let profile = has("--profile");
    let mut list: Vec<&str> = Vec::new();
    if args.is_empty() && !current.starts_with('-') {
        list.extend(["watch", "suggest"]);
    }
    let save = has("--save");
    match verb {
        None => {
            let recent = !session && !save;
            if recent {
                list.push("--profile=");
            }
            if !profile && !has("--last") {
                list.push("--session=");
            }
            if recent {
                list.push("--last=");
            }
            list.push("--all");
            if !save {
                list.push("--json");
            }
            // --save is for one session: offered with or before --session.
            if !profile && !has("--last") && !has("--json") {
                list.push("--save");
                if save {
                    list.push("--force");
                }
            }
        }
        Some("watch") => {
            let every = has("--every-session");
            if !session && !every {
                list.push("--profile=");
            }
            if !profile && !every {
                list.push("--session=");
            }
            if !profile && !session {
                list.push("--every-session");
            }
            list.extend(["--all", "--json"]);
        }
        _ => {
            if !session {
                list.push("--profile=");
            }
            if !profile && !has("--last") {
                list.push("--session=");
            }
            if !session {
                list.push("--last=");
            }
        }
    }
    // Each once; --profile= stands for -p too.
    list.retain(|o| {
        let flag = o.trim_end_matches('=');
        !given.contains(&flag)
    });
    words(&list)
}

/// The commands that take `--profile` anywhere after their verb
/// (`args::take_profile`): github key, github token and clipboard.
fn profiled(command: &str, rest: &[String], current: &str, names: &dyn Names) -> Reply {
    let last = rest.last().map(String::as_str);
    if matches!(last, Some("-p" | "--profile")) {
        return Reply::Words(names.profiles());
    }
    if let Some(flag) = valued(current, PROFILE_FLAGS) {
        return after(flag, names.profiles());
    }
    // The words without the profile and its value.
    let mut plain = Vec::new();
    let mut it = rest.iter();
    while let Some(w) = it.next() {
        if w == "-p" || w == "--profile" {
            it.next();
        } else if !w.starts_with("--profile=") && !w.starts_with("-p=") {
            plain.push(w.as_str());
        }
    }
    let has = |list: &[&str]| plain.iter().any(|w| list.contains(w));
    match command {
        "github key" if current.starts_with('-') => words(&["--profile=", "--write"]),
        "github token" => {
            let verbs = ["login", "status", "logout", "url"];
            if matches!(last, Some("--owner" | "--days")) || current.contains('=') {
                nothing()
            } else if current.starts_with('-') {
                words(&[
                    "--profile=",
                    "--owner=",
                    "--days=",
                    "--no-browser",
                    "--classic",
                ])
            } else if has(&verbs) {
                nothing()
            } else {
                words(&verbs)
            }
        }
        "repo" => {
            if current.starts_with('-') {
                if plain.contains(&"remove") {
                    words(&["--profile=", Loss::DISCARD_IGNORED, Loss::FORCE])
                } else {
                    words(&["--profile="])
                }
            } else if has(args::REPO_VERBS) {
                nothing()
            } else {
                words(args::REPO_VERBS)
            }
        }
        "clipboard" => {
            if current.starts_with('-') {
                words(&["--profile=", "--force"])
            } else if plain.contains(&"paste") && !plain.contains(&"--force") {
                words(&["--force"])
            } else if has(&["copy", "paste"]) {
                nothing()
            } else {
                words(&["copy", "paste"])
            }
        }
        _ => nothing(),
    }
}

#[cfg(test)]
mod tests;

//! Command-line parsing.
//!
//! ```text
//! sv2 profile add NAME [--policy POLICY] [SETTINGS] | profile set NAME
//!     [--policy POLICY] [SETTINGS]     SETTINGS: --simulators=N,
//!     --test-simulators=N (each also =default), --browser=BROWSER (also =none)
//! sv2 profile remove NAME | profile [list]
//! sv2 profile migrate [PROFILE] [--from PATH] [--dry-run]
//! sv2 repair PATH                     also written: sv2 profile repair PATH
//! sv2 policy [list [all | policies | components]]
//! sv2 policy show NAME [--expanded] | check NAME [--replay FILE] | edit NAME
//! sv2 policy new NAME [--from POLICY | --again] | rename OLD NEW
//! sv2 policy remove NAME
//! sv2 run [OPTIONS] NAME [ARGS...]   OPTIONS: --profile=NAME (-p=NAME, or
//!                                    with a space), --native,
//!                                    --pbcopy=decline (-D), --audit-recorder=off;
//!                                    --ios and
//!                                    --browser (-b) are parsed so that
//!                                    `run` can refuse them
//! sv2 [OPTIONS] NAME [ARGS...]        shorthand for sv2 run
//! sv2 [--help | help [all | examples | COMMAND [VERB] | AGENT]]
//! sv2 COMMAND [VERB] --help
//! sv2 --color=auto|always|never ...  before the command, see `take_color`
//! sv2 --no-policy-warnings ...        before the command, or anywhere in
//!                                     `sv2 profile`; see `take_policy_warnings`
//! sv2 agent [list] | describe NAME | new NAME [--from AGENT]
//! sv2 browser [list] | describe NAME | new NAME [--from BROWSER]
//! sv2 clipboard [--profile NAME] copy | paste [--force]
//! sv2 github key [--profile NAME] OWNER/REPO [--write]
//! sv2 github token [--profile NAME] [status] | logout    status is the default
//! sv2 github token [--profile NAME] [--owner NAME] [--days N] [--no-browser]
//!                  login
//! sv2 github token [--profile NAME] [--no-browser] login --classic
//! sv2 github token [--days N] url [OWNER/REPO]
//! sv2 install                         also written: sv2 host install
//! sv2 uninstall [--all-profiles]      also written: sv2 host uninstall
//! sv2 host user allow USER | user deny USER
//! sv2 doctor
//! sv2 audit [watch | suggest] [-p PROFILE] [--session ID] [--last DURATION] [--all] [--json]
//!     [--every-session]
//! sv2 audit --session ID --save FILE [--force] [--all]
//! sv2 host completions zsh | bash | fish
//! sv2 host completions complete [WORDS...] CURRENT   for the scripts, unlisted
//! ```
//!
//! The commands that were at the top level before they moved into
//! `profile`, `github` and `host` still work for a while, named in full,
//! with a warning: see `MOVED`. `repair`, `install` and
//! `uninstall` moved too, and came back: `ALSO`.
//!
//! Options come before NAME. Everything after NAME goes to the agent
//! unchanged. The same options may come before a command
//! (`sv2 -p work github token`), which takes those it has: see
//! `Options::check`. Subcommands always win over agent names, also after
//! options, and a first argument that is neither is an error: nothing is
//! ever looked up on `PATH`.
//!
//! A subcommand, a verb after one, and an agent name may be
//! shortened to any prefix that fits exactly one name: `sv2 s` and `sv2 sh`
//! are `sv2 shell`. See `resolve` for the rules.

use std::ffi::OsString;
use std::path::PathBuf;

use sv2_common::{valid_profile, Error, Obelus, DEFAULT_PROFILE};

use crate::agent::{valid_agent_name, DefKind};
use crate::clipboard::Verb as ClipboardVerb;
use crate::color::When;
use crate::completions::Shell;
use crate::credentials::TokenVerb;
use crate::policies::Listed;
use crate::repos::Loss;
use crate::settings;

pub const SUBCOMMANDS: &[&str] = &[
    "profile",
    "policy",
    "run",
    "clipboard",
    "agent",
    "browser",
    "github",
    "repo",
    "host",
    "audit",
    "doctor",
    "repair",
    "install",
    "uninstall",
    "help",
];

/// The verbs of a subcommand that have a help page of their own, as
/// "COMMAND VERB". With `SUBCOMMANDS`, every page there is.
pub const PAGES: &[&str] = &[
    "profile migrate",
    "github key",
    "github token",
    "host user",
    "host completions",
];

/// Commands that were at the top level, and where they live now
/// (TASK-0084). The old name still works when written in full: it is never
/// a prefix's match, so it takes no shortcut from the names there are. It
/// prints one warning naming the new command; remove these a release or
/// two after 2026-12. `completions complete` is run by the completion
/// scripts already installed, at each TAB, and says nothing: keep it
/// longer than the rest, or those scripts stop completing.
pub const MOVED: &[(&str, &str)] = &[
    ("user", "host user"),
    ("completions", "host completions"),
    ("migrate", "profile migrate"),
    ("deploy-key", "github key"),
    ("gh-token", "github token"),
];

/// Other ways to write a command, and the command they are (TASK-0125).
/// `repair` was `profile repair` for a while (TASK-0084), and `install` and
/// `uninstall` were under `host`; they are at the top level again, and the
/// longer names still work, with no warning. As with `MOVED`, only in full:
/// they are never a prefix's match, so the verbs of `profile` and `host`
/// keep their shortcuts. Help and messages name the command.
pub const ALSO: &[(&str, &str)] = &[
    ("profile repair", "repair"),
    ("host install", "install"),
    ("host uninstall", "uninstall"),
];

/// The command that `command word` is another way to write (`ALSO`).
pub fn also(command: &str, word: Option<&str>) -> Option<&'static str> {
    let word = word?;
    ALSO.iter()
        .find(|(other, _)| {
            other
                .strip_prefix(command)
                .and_then(|r| r.strip_prefix(' '))
                .is_some_and(|r| r == word)
        })
        .map(|(_, name)| *name)
}

/// `args` with a command's old name (`MOVED`) put as its new one, and the
/// warning to print; `args` unchanged and no warning otherwise.
/// The command is the first word after the options, which may come before
/// it (`sv2 -p work gh-token`); they are kept where they are.
pub fn take_moved(args: Vec<OsString>) -> (Vec<OsString>, Option<Error>) {
    // As `read_options` steps over them: each word starting with '-', and
    // the profile after `-p` or `--profile`.
    let mut i = 0;
    while let Some(w) = args.get(i).and_then(|w| w.to_str()) {
        if !w.starts_with('-') {
            break;
        }
        i += if w == "-p" || w == "--profile" { 2 } else { 1 };
    }
    let Some((old, new)) = args
        .get(i)
        .and_then(|w| MOVED.iter().find(|(old, _)| w == *old))
    else {
        return (args, None);
    };
    let quiet = *old == "completions" && args.get(i + 1).is_some_and(|w| w == "complete");
    let warning = (!quiet).then(|| {
        Error::new(
            format!("`sv2 {old}` is now `sv2 {new}`; the old name goes away in a later release"),
            Obelus("bewildered signpost"),
        )
    });
    let mut out: Vec<OsString> = args[..i].to_vec();
    out.extend(new.split(' ').map(OsString::from));
    out.extend(args.into_iter().skip(i + 1));
    (out, warning)
}

/// The verbs of a subcommand that has them.
fn verbs_of(command: &str) -> Option<&'static [&'static str]> {
    match command {
        "profile" => Some(PROFILE_VERBS),
        "policy" => Some(POLICY_VERBS),
        "agent" | "browser" => Some(DEF_VERBS),
        "github" => Some(GITHUB_VERBS),
        "repo" => Some(REPO_VERBS),
        "host" => Some(HOST_VERBS),
        _ => None,
    }
}

/// The page of `command` and the verb `word` stands for: the verb's own,
/// when it has one, else the command's.
fn page_of(command: &'static str, word: Option<&str>) -> &'static str {
    if let Some(name) = also(command, word) {
        return name;
    }
    let verb = word.and_then(|w| resolve(w, verbs_of(command)?).ok().flatten());
    verb.and_then(|v| {
        PAGES.iter().copied().find(|p| {
            p.strip_prefix(command)
                .and_then(|r| r.strip_prefix(' '))
                .is_some_and(|r| r == v)
        })
    })
    .unwrap_or(command)
}

/// What `sv2 help` was asked about (help.rs has the pages).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Topic {
    /// `sv2`, `sv2 --help`, `sv2 help`.
    Short,
    /// `sv2 help all`.
    All,
    /// `sv2 help examples`.
    Examples,
    /// `sv2 help COMMAND [VERB]` and `sv2 COMMAND [VERB] --help`; one of
    /// `SUBCOMMANDS` or `PAGES`. An agent's name gives "run".
    Command(&'static str),
}

/// The topics of `sv2 help` that are not a command.
pub const TOPICS: &[&str] = &["all", "examples"];

/// What a session may write in the workspace, as a command line or a
/// profile gives it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Writes {
    /// `--write-scope=SCOPE`; None when not given.
    pub scope: Option<settings::WriteScope>,
    /// `--write-dir PATH`, each as written; resolved and checked where it
    /// is used.
    pub dirs: Vec<OsString>,
    /// `--write-repo PATH`, each as written: the repository that contains
    /// PATH. Resolved and checked where it is used.
    pub repos: Vec<OsString>,
}

impl Writes {
    /// Adds the path of `--write-dir` or `--write-repo`.
    fn push(&mut self, flag: &str, path: OsString) {
        if flag == "--write-repo" {
            self.repos.push(path);
        } else {
            self.dirs.push(path);
        }
    }
}

/// A command line `sv2` does not accept. help.rs prints it: the message,
/// then the usage of `command` (or `usage`), and where to read more.
#[derive(Debug, PartialEq, Eq)]
pub struct UsageError {
    /// What is wrong, and the obelus of the place that found it.
    pub error: Error,
    /// A name close to the one written: "Did you mean NAME?".
    pub suggestion: Option<String>,
    /// The command whose usage is shown, and whose help page `more` names.
    pub command: Option<&'static str>,
    /// Usage lines to show in place of the command's.
    pub usage: Vec<&'static str>,
    /// List the browsers there are under the usage.
    pub browsers: bool,
    /// End with where to read more: `sv2 help COMMAND`, or `sv2 --help`
    /// when there is no command.
    pub more: bool,
}

impl UsageError {
    /// A mistake in using `command`: its usage follows the message.
    fn of(command: &'static str, error: Error) -> UsageError {
        UsageError {
            command: Some(command),
            more: true,
            ..error.into()
        }
    }

    /// A name that is no command or agent, with the nearest of `names`.
    fn unknown(error: Error, word: &str, names: &[&str]) -> UsageError {
        UsageError {
            suggestion: suggest(word, names).map(str::to_owned),
            more: true,
            ..error.into()
        }
    }
}

impl From<Error> for UsageError {
    fn from(error: Error) -> UsageError {
        UsageError {
            error,
            suggestion: None,
            command: None,
            usage: Vec::new(),
            browsers: false,
            more: false,
        }
    }
}

/// What is wrong with the words after `sv2 COMMAND`: none where some are
/// needed, a verb that is not one of `verbs`, or the wrong words after one.
///
/// `obelus` is the call site's: each place that finds a mistake has its own.
fn bad_use(
    command: &'static str,
    verbs: &[&str],
    words: &[OsString],
    obelus: Obelus,
) -> UsageError {
    let first = words.first().map(|w| w.to_string_lossy().into_owned());
    let message = match (first, verbs.is_empty()) {
        (None, false) => Error::new(format!("sv2 {command} needs a subcommand"), obelus),
        (None, true) => Error::new(format!("sv2 {command} needs arguments"), obelus),
        (Some(w), false) => match resolve(&w, verbs) {
            Ok(Some(verb)) => {
                let message = match (words.len(), wanted(command, verb)) {
                    (1, Some(what)) => format!("sv2 {command} {verb} needs {what}"),
                    _ => format!("wrong arguments for sv2 {command} {verb}"),
                };
                // Only the usage of the subcommand, when it has its own.
                let usage = crate::help::brief(&format!("{command} {verb}")).to_vec();
                return UsageError {
                    usage,
                    ..UsageError::of(command, Error::new(message, obelus))
                };
            }
            Ok(None) => Error::new(
                format!("unknown subcommand '{w}' for sv2 {command}"),
                obelus,
            ),
            // Ambiguous, or not to be shortened: resolve's own message.
            Err(e) => e,
        },
        (Some(_), true) => Error::new(format!("wrong arguments for sv2 {command}"), obelus),
    };
    UsageError::of(command, message)
}

/// What the subcommand `verb` of `sv2 COMMAND` needs after it, said when
/// nothing is: `sv2 profile add needs a profile name`.
fn wanted(command: &str, verb: &str) -> Option<&'static str> {
    Some(match (command, verb) {
        ("profile", "add" | "set" | "remove" | "show") => "a profile name",
        ("policy", "show" | "new" | "edit" | "check" | "remove") => "a policy name",
        ("policy", "rename") => "the policy's name and its new name",
        ("repo", "clone" | "remove") => "a repository name",
        ("agent", "describe" | "new") => "an agent name",
        ("browser", "describe" | "new") => "a browser name",
        ("host user", "allow" | "deny") => "a user name",
        _ => return None,
    })
}

/// The name in `names` within two edits of `word` (a letter added, left
/// out, changed, or two swapped), the nearest first; for "Did you mean".
pub fn suggest<'a>(word: &str, names: &[&'a str]) -> Option<&'a str> {
    names
        .iter()
        .map(|n| (distance(word, n), *n))
        .filter(|(d, _)| *d <= 2)
        .min_by_key(|(d, _)| *d)
        .map(|(_, n)| n)
}

/// Edits from `a` to `b`, counting a swap of neighbors as one.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = best;
        }
    }
    d[a.len()][b.len()]
}

#[derive(Debug, PartialEq, Eq)]
pub enum Cmd {
    Help(Topic),
    Version,
    Install,
    Uninstall {
        /// Remove every user's profiles too, instead of refusing.
        all_profiles: bool,
        /// What of the sandbox's git repositories may be lost.
        loss: Loss,
    },
    UserAllow(String),
    UserDeny(String),
    ProfileAdd {
        name: String,
        /// The policy to give it; the one it has, or `default`, when None.
        policy: Option<String>,
        /// Settings to give it (`--simulators=N`), in the order given;
        /// None for `default`.
        settings: Changes,
        /// `--browser=BROWSER`: Some(None) for `none`, which takes the
        /// browser away; None when not given.
        browser: Option<Option<String>>,
        /// Options of `sv2 run` turned on (true) or off, each once:
        /// `--native`, `--no-native`, ...
        toggles: Toggles,
        /// `--write-scope=SCOPE`, when given.
        scope: Option<settings::WriteScope>,
        /// `--write-dir PATH`, `--no-write-dir PATH`, ..., in the order
        /// given.
        writes: Vec<settings::WriteChange>,
    },
    /// At least one of them.
    ProfileSet {
        name: String,
        policy: Option<String>,
        settings: Changes,
        browser: Option<Option<String>>,
        toggles: Toggles,
        scope: Option<settings::WriteScope>,
        writes: Vec<settings::WriteChange>,
    },
    ProfileRemove(String, Loss),
    /// `sv2 repo`: the sandbox's copies of git repositories.
    Repo {
        profile: String,
        verb: crate::repos::Verb,
    },
    ProfileList,
    /// `sv2 profile show NAME`: all sv2 knows of one profile.
    ProfileShow(String),
    /// What to list: both tables when the command line names neither.
    PolicyList(Listed),
    PolicyShow {
        name: String,
        /// What the helper would render, not the text.
        expanded: bool,
    },
    PolicyCheck(String),
    /// `sv2 policy check NAME --replay FILE`.
    PolicyReplay {
        name: String,
        file: PathBuf,
    },
    PolicyEdit(String),
    PolicyNew {
        name: String,
        /// The policy to start from, as includes; the questions or the
        /// template when None.
        from: Option<String>,
    },
    /// Make again a policy `policy new` made, from sv2/default as it is now.
    PolicyNewAgain(String),
    PolicyRename {
        old: String,
        new: String,
    },
    PolicyRemove(String),
    Run {
        profile: String,
        /// Install the agent with its own installer, inside the sandbox.
        native: bool,
        /// `-b=NAME` or `--browser=NAME`, which a profile's browser
        /// replaced: parsed so that `run` refuses it with the command that
        /// sets the profile's browser. What follows `=`, or empty.
        browser: Option<String>,
        /// `--ios`, which a profile's policy replaced: parsed so that
        /// `run` refuses it with the command that gives the simulator.
        ios: bool,
        /// Make pbcopy in the session fail (SV_PBCOPY_DECLINE), so programs
        /// that fall back to OSC 52 copy to the host clipboard (#445).
        pbcopy_decline: bool,
        /// `--audit-recorder=off`: start no recorder of the session's denials
        /// (audit::recorder).
        audit_off: bool,
        /// Where the session may write in the workspace, besides the
        /// directory it starts in.
        writes: Writes,
        agent: String,
        args: Vec<OsString>,
    },
    Repair(OsString),
    /// Move a sandvault 1 workspace into a profile.
    Migrate(crate::migrate::Request),
    Doctor,
    /// `sv2 audit ...`: what sessions were refused.
    Audit(crate::audit::Request),
    /// Make a deploy key for a repository in a profile's sandbox.
    DeployKey {
        profile: String,
        /// As the user wrote it; checked where it is used.
        repo: String,
        /// Ask for a key that may push.
        write: bool,
    },
    /// Give a profile's sandbox a read-only token for GitHub's API.
    GhToken {
        profile: String,
        verb: TokenVerb,
        owner: Option<String>,
        days: Option<String>,
        open_browser: bool,
        /// Accept a classic token, after asking.
        classic: bool,
    },
    /// Print the form for a token that reads one repository.
    GhTokenUrl {
        /// As the user wrote it, or none for the checkout's own.
        repo: Option<String>,
        days: Option<String>,
    },
    /// Move text between a profile's sandbox clipboard and the host's.
    Clipboard {
        profile: String,
        verb: ClipboardVerb,
    },
    /// `sv2 agent ...` and `sv2 browser ...`: the definitions of a kind.
    Def(DefKind, DefVerb),
    /// Print the completion script for a shell.
    Completions(Shell),
    /// What fits at the cursor; asked by the scripts at each TAB.
    Complete {
        /// The words after `sv2` and before the one being typed.
        before: Vec<String>,
        /// The word being typed, maybe empty.
        current: String,
    },
}

/// What `sv2 agent` and `sv2 browser` do.
#[derive(Debug, PartialEq, Eq)]
pub enum DefVerb {
    /// One line for each definition.
    List,
    /// What one definition says.
    Describe(String),
    /// Create the user's definition.
    New {
        name: String,
        /// The definition to copy; the template when None.
        from: Option<String>,
    },
}

fn utf8(arg: &OsString, what: &str) -> Result<String, Error> {
    arg.to_str().map(str::to_owned).ok_or_else(|| {
        Error::new(
            format!("{what} is not valid UTF-8"),
            Obelus("crestfallen scallop"),
        )
    })
}

/// The one word of `rest`; else what is wrong, for `sv2 COMMAND` and its
/// `verbs` given the words after the command, `all`.
fn exactly_one(
    rest: &[OsString],
    command: &'static str,
    verbs: &[&str],
    all: &[OsString],
    obelus: Obelus,
) -> Result<String, UsageError> {
    match rest {
        [one] => Ok(utf8(one, "argument")?),
        _ => Err(bad_use(command, verbs, all, obelus)),
    }
}

fn none(
    rest: &[OsString],
    command: &'static str,
    verbs: &[&str],
    all: &[OsString],
    obelus: Obelus,
) -> Result<(), UsageError> {
    if rest.is_empty() {
        Ok(())
    } else {
        Err(bad_use(command, verbs, all, obelus))
    }
}

/// `--flag=VALUE` of one of `flags`, made the two words `--flag VALUE`
/// that the patterns below match. An empty value is an error.
fn split_equals<'a>(
    command: &'static str,
    words: &[&'a str],
    flags: &[&str],
) -> Result<Vec<&'a str>, UsageError> {
    let mut out = Vec::with_capacity(words.len() + 1);
    for w in words {
        match w.split_once('=') {
            Some((flag, value)) if flags.contains(&flag) => {
                if value.is_empty() {
                    return Err(UsageError::of(
                        command,
                        Error::new(
                            format!("{flag}= needs a value"),
                            Obelus("rambunctious walrus"),
                        ),
                    ));
                }
                out.extend([flag, value]);
            }
            _ => out.push(*w),
        }
    }
    Ok(out)
}

/// Settings given on a command line, each with its value.
pub type Changes = Vec<(&'static settings::Setting, Option<u32>)>;

/// Options of `sv2 run` a profile is given on (true) or off.
pub type Toggles = Vec<(&'static settings::Toggle, bool)>;

/// What `profile add` and `profile set` are given after the name.
#[derive(Default)]
struct ProfileOptions {
    policy: Option<String>,
    settings: Changes,
    browser: Option<Option<String>>,
    toggles: Toggles,
    scope: Option<settings::WriteScope>,
    writes: Vec<settings::WriteChange>,
}

impl ProfileOptions {
    /// Whether it changes nothing.
    fn is_empty(&self) -> bool {
        self.policy.is_none()
            && self.settings.is_empty()
            && self.browser.is_none()
            && self.toggles.is_empty()
            && self.scope.is_none()
            && self.writes.is_empty()
    }
}

/// The options of `profile add` and `profile set` that take a path, and
/// so the next word.
const PROFILE_PATH_FLAGS: [&str; 4] = [
    settings::WRITE_DIR_FLAG,
    settings::WRITE_REPO_FLAG,
    settings::NO_WRITE_DIR_FLAG,
    settings::NO_WRITE_REPO_FLAG,
];

/// The options of `profile add` and `profile set` after the name:
/// `--policy NAME`, `--browser NAME` and each setting's flag with a number,
/// each at most once; each toggle's flag (`--native`, `--no-native`), one
/// of each toggle; `--write-scope=SCOPE` once; and `--write-dir PATH` and
/// the others of `PROFILE_PATH_FLAGS`, as often as wanted. None for
/// anything else; an error for a setting's value out of range, a browser's
/// name that is not one, a scope that is not one, or a path a profile
/// cannot keep.
fn profile_options(words: &[&str]) -> Result<Option<ProfileOptions>, UsageError> {
    let mut o = ProfileOptions::default();
    let mut i = 0;
    while let Some(flag) = words.get(i).copied() {
        if let Some(scope) = settings::parse_write_scope(flag, Obelus("indecisive surveyor")) {
            let scope = scope.map_err(|e| UsageError::of("profile", e))?;
            if o.scope.replace(scope).is_some() {
                return Ok(None);
            }
            i += 1;
            continue;
        }
        if let Some((t, on)) = settings::toggle_by_flag(flag) {
            if o.toggles.iter().any(|(x, _)| *x == t) {
                return Ok(None);
            }
            o.toggles.push((t, on));
            i += 1;
            continue;
        }
        let Some(value) = words.get(i + 1).copied() else {
            return Ok(None);
        };
        i += 2;
        if flag == "--policy" && o.policy.is_none() {
            o.policy = Some(value.to_string());
            continue;
        }
        if flag == settings::BROWSER_FLAG && o.browser.is_none() {
            let b = settings::parse_browser(value, Obelus("muddled spyglass"))
                .map_err(|e| UsageError::of("profile", e))?;
            o.browser = Some(b);
            continue;
        }
        if let Some((kind, adding)) = settings::WriteKind::by_flag(flag) {
            let path = settings::parse_write_path(flag, value, Obelus("crumpled bindweed"))
                .map_err(|e| UsageError::of("profile", e))?;
            o.writes.push(if adding {
                settings::WriteChange::Add(kind, path)
            } else {
                settings::WriteChange::Remove(kind, path)
            });
            continue;
        }
        match settings::by_flag(flag) {
            Some(s) if !o.settings.iter().any(|(c, _)| *c == s) => {
                let n = settings::parse_value(s, value, Obelus("frazzled abacus"))
                    .map_err(|e| UsageError::of("profile", e))?;
                o.settings.push((s, n));
            }
            _ => return Ok(None),
        }
    }
    Ok(Some(o))
}

pub const USER_VERBS: &[&str] = &["allow", "deny"];
pub const DEF_VERBS: &[&str] = &["list", "describe", "new"];
pub const PROFILE_VERBS: &[&str] = &["add", "set", "remove", "list", "show", "migrate"];
pub const GITHUB_VERBS: &[&str] = &["key", "token"];
pub const REPO_VERBS: &[&str] = &["list", "clone", "remove"];
pub const HOST_VERBS: &[&str] = &["user", "completions"];
pub const POLICY_VERBS: &[&str] = &["list", "show", "check", "edit", "new", "rename", "remove"];

/// Commands that delete things and ask nothing first. A slip of one letter
/// must not reach them, so they are never matched by a prefix.
const WRITTEN_IN_FULL: &[&str] = &["uninstall", "remove"];

/// The name in `names` that `word` stands for, or None when it stands for
/// none of them.
///
/// - A whole name always matches itself, also when it is the start of a
///   longer one.
/// - Otherwise `word` must be the start of exactly one name. When it starts
///   several, nothing is chosen and the error lists them: a command or agent
///   added later can turn a prefix that worked into an error, never into
///   another command.
/// - A name in `WRITTEN_IN_FULL` still counts towards that, but is refused
///   when it is the only match.
pub fn resolve<'a>(word: &str, names: &[&'a str]) -> Result<Option<&'a str>, Error> {
    if let Some(exact) = names.iter().find(|n| **n == word) {
        return Ok(Some(exact));
    }
    if word.is_empty() {
        return Ok(None);
    }
    let mut matches: Vec<&str> = Vec::new();
    for n in names.iter().filter(|n| n.starts_with(word)) {
        if !matches.contains(n) {
            matches.push(n);
        }
    }
    match matches.as_slice() {
        [] => Ok(None),
        [one] if WRITTEN_IN_FULL.contains(one) => Err(Error::new(
            format!("'{word}' is short for '{one}', which must be written in full"),
            Obelus("jaunty gondola"),
        )),
        [one] => Ok(Some(one)),
        many => Err(Error::new(
            format!("'{word}' is ambiguous: it could be {}", many.join(", ")),
            Obelus("persnickety cobbler"),
        )),
    }
}

/// The options of `run`, given before its agent; read the same way before
/// any command, and checked (`Options::check`) once the word after them
/// says which command it is.
#[derive(Debug, Default)]
struct Options {
    /// The profile, and how it was given: `-p` or `--profile`.
    profile: Option<(String, String)>,
    native: bool,
    browser: Option<String>,
    ios: bool,
    pbcopy_decline: bool,
    audit_off: bool,
    writes: Writes,
    help: bool,
    /// The first option given other than `--help`, as written up to '='.
    first: Option<String>,
    /// The first option given that only `run` takes, as written up to '='.
    run_only: Option<String>,
}

impl Options {
    /// The options of `run` that `command`, written after them, does not
    /// take: a usage error naming the first of them. `run` takes them all;
    /// `github` and `clipboard` only the profile; the rest none.
    fn check(&self, command: &'static str, words: &[OsString]) -> Result<(), UsageError> {
        let wrong = match command {
            "run" => None,
            "github" | "clipboard" | "audit" | "repo" => self.run_only.as_deref(),
            _ => self.first.as_deref(),
        };
        let Some(option) = wrong else {
            return Ok(());
        };
        if command == "profile" {
            if let Some((_, name)) = self.profile.as_ref().filter(|(f, _)| f == option) {
                let verb = words.first().and_then(|w| w.to_str());
                let verb = match verb.map(|w| resolve(w, &["add", "set", "remove", "migrate"])) {
                    Some(Ok(Some(verb))) => verb,
                    _ => "add|set|remove|migrate",
                };
                return Err(UsageError::of(
                    command,
                    Error::new(
                        format!(
                            "sv2 profile takes no {option}: write the profile after the verb, \
                             as in: sv2 profile {verb} {name}"
                        ),
                        Obelus("ruminating samovar"),
                    ),
                ));
            }
        }
        Err(UsageError::of(
            command,
            Error::new(
                format!("{option} is not an option of sv2 {command}"),
                Obelus("vagabond pinwheel"),
            ),
        ))
    }
}

/// The options at the start of `args`, added to `before` (those written
/// before `run`, `sv2 -p work run claude`), and where they end. A profile
/// given in both is an error; `--help` is noted, not acted on.
fn read_options(args: &[OsString], before: Options) -> Result<(Options, usize), UsageError> {
    let run = |error: Error| UsageError::of("run", error);
    let given_before = before.profile.is_some();
    let mut o = before;
    let mut i = 0;
    while i < args.len() {
        let Some(a) = args[i].to_str() else { break };
        if !a.starts_with('-') {
            break;
        }
        let flag = a.split('=').next().unwrap_or(a);
        if a != "-h" && a != "--help" && o.first.is_none() {
            o.first = Some(flag.to_string());
        }
        let profile = if a == "--profile" || a == "-p" {
            i += 1;
            let value = args.get(i).ok_or_else(|| {
                run(Error::new(
                    format!("{a} needs a profile name"),
                    Obelus("perplexed kettle"),
                ))
            })?;
            Some(utf8(value, "profile name")?)
        } else {
            a.strip_prefix("--profile=")
                .or_else(|| a.strip_prefix("-p="))
                .map(str::to_string)
        };
        if let Some(name) = profile {
            if given_before {
                return Err(run(Error::new(
                    format!(
                        "{flag} gives the profile again: it was given before sv2 run; give it once"
                    ),
                    Obelus("hobnobbing sextant"),
                )));
            }
            o.profile = Some((flag.to_string(), name));
            i += 1;
            continue;
        }
        if a == "-h" || a == "--help" {
            o.help = true;
            i += 1;
            continue;
        }
        if o.run_only.is_none() {
            o.run_only = Some(flag.to_string());
        }
        if let Some(scope) = settings::parse_write_scope(a, Obelus("wobbly theodolite")) {
            let scope = scope.map_err(run)?;
            if o.writes.scope.replace(scope).is_some() {
                return Err(run(Error::new(
                    format!(
                        "{} is given twice; give it once",
                        settings::WRITE_SCOPE_FLAG
                    ),
                    Obelus("doubtful cartographer"),
                )));
            }
        } else if a == "--native" {
            o.native = true;
        } else if a == "--browser" || a == "-b" {
            // Gone, as -b=NAME is (see main.rs), which `run` says with the
            // profile. Bare, the next word would be read as the agent, so
            // it is said here, with the browsers there are.
            return Err(UsageError {
                usage: vec!["sv2 profile set PROFILE --browser=BROWSER"],
                browsers: true,
                more: false,
                ..run(Error::new(
                    format!("{a} is gone: a profile now has a browser, which a command of any of its sessions starts for itself with sv-browser run COMMAND"),
                    Obelus("haphazard seahorse"),
                ))
            });
        } else if let Some(wanted) = a
            .strip_prefix("--browser=")
            .or_else(|| a.strip_prefix("-b="))
        {
            o.browser = Some(wanted.to_string());
        } else if a == "--write-dir" || a == "--write-repo" {
            i += 1;
            let value = args.get(i).ok_or_else(|| {
                run(Error::new(
                    format!("{a} needs a path: {a} PATH"),
                    Obelus("forlorn gatepost"),
                ))
            })?;
            o.writes.push(a, value.clone());
        } else if let Some((flag, value)) = ["--write-dir", "--write-repo"]
            .into_iter()
            .find_map(|f| Some((f, a.strip_prefix(f)?.strip_prefix('=')?)))
        {
            if value.is_empty() {
                return Err(run(Error::new(
                    format!("{flag}= needs a path: {flag}=PATH"),
                    Obelus("hollow weathervane"),
                )));
            }
            o.writes.push(flag, value.into());
        } else if a == "--ios" {
            o.ios = true;
        } else if a == "--pbcopy=decline" || a == "-D" {
            o.pbcopy_decline = true;
        } else if a == settings::AUDIT_OFF.on {
            o.audit_off = true;
        } else if a == "--audit-recorder" {
            return Err(run(Error::new(
                format!(
                    "{a} takes its setting after '=': {}",
                    settings::AUDIT_OFF.on
                ),
                Obelus("sleepy gondolier"),
            )));
        } else if a == settings::AUDIT_OFF.off {
            // On is the default, so the command line has nothing to turn
            // on; nor can it undo a profile's off, as with every toggle.
            return Err(run(Error::new(
                format!(
                    "sv2 run takes only {}: the recorder is on unless the profile keeps it off, which sv2 profile set PROFILE {a} undoes",
                    settings::AUDIT_OFF.on
                ),
                Obelus("truant metronome"),
            )));
        } else if let Some(mode) = a.strip_prefix("--audit-recorder=") {
            return Err(run(Error::new(
                format!(
                    "unknown audit setting '{mode}': the only one is {}",
                    settings::AUDIT_OFF.on
                ),
                Obelus("wistful chronicler"),
            )));
        } else if a == "--pbcopy" {
            return Err(run(Error::new(
                format!("{a} takes its mode after '=': {a}=decline"),
                Obelus("placid jackdaw"),
            )));
        } else if let Some(mode) = a.strip_prefix("--pbcopy=") {
            return Err(run(Error::new(
                format!("unknown pbcopy mode '{mode}': the only one is decline"),
                Obelus("timid locket"),
            )));
        } else {
            return Err(run(Error::new(
                format!("unknown option '{a}'"),
                Obelus("peckish basilisk"),
            )));
        }
        i += 1;
    }
    Ok((o, i))
}

/// `[OPTIONS] NAME [ARGS...]`, for both `sv2 run` and the shorthand.
/// `before` are the options written before `run`.
fn parse_run(args: &[OsString], agents: &[&str], before: Options) -> Result<Cmd, UsageError> {
    let run = |error: Error| UsageError::of("run", error);
    let (o, i) = read_options(args, before)?;
    if o.help {
        return Ok(Cmd::Help(Topic::Command("run")));
    }
    let profile = o
        .profile
        .map_or_else(|| DEFAULT_PROFILE.to_string(), |(_, name)| name);
    if !valid_profile(&profile) {
        return Err(Error::new(
            format!("invalid profile name '{profile}': use 1-16 characters from a-z and 0-9"),
            Obelus("capricious lozenge"),
        )
        .into());
    }
    let agent = utf8(
        args.get(i).ok_or_else(|| {
            run(Error::new(
                "missing agent name; try: sv2 run shell",
                Obelus("obstinate macaroon"),
            ))
        })?,
        "agent name",
    )?;
    let agent = match resolve(&agent, agents)? {
        Some(name) if valid_agent_name(name) => name.to_string(),
        _ => {
            return Err(UsageError::unknown(
                Error::new(
                    format!("unknown agent '{agent}'"),
                    Obelus("jittery marionette"),
                ),
                &agent,
                agents,
            ));
        }
    };
    // `shell` is part of sv2: there is nothing to install.
    if o.native && agent == "shell" {
        return Err(run(Error::new(
            "--native does not apply to shell: there is nothing to install",
            Obelus("jaunty mandolin"),
        )));
    }
    Ok(Cmd::Run {
        profile,
        native: o.native,
        browser: o.browser,
        ios: o.ios,
        pbcopy_decline: o.pbcopy_decline,
        audit_off: o.audit_off,
        writes: o.writes,
        agent,
        args: args[i + 1..].to_vec(),
    })
}

/// The words of a command that takes options anywhere: `-p NAME`,
/// `--profile NAME`, `-p=NAME` and `--profile=NAME` are taken out, and the
/// rest is returned with the profile. `before` is the profile given before
/// the command (`sv2 -p work github token`); one among the words too is an
/// error.
fn take_profile(
    command: &'static str,
    rest: &[OsString],
    before: Option<String>,
) -> Result<(String, Vec<String>), UsageError> {
    let given_before = before.is_some();
    let mut profile = before.unwrap_or_else(|| DEFAULT_PROFILE.to_string());
    let mut words = Vec::new();
    let mut it = rest.iter();
    while let Some(arg) = it.next() {
        let a = utf8(arg, "argument")?;
        if a == "-p" || a == "--profile" {
            let value = it.next().ok_or_else(|| {
                UsageError::of(
                    command,
                    Error::new(
                        format!("{a} needs a profile name"),
                        Obelus("blustery dormouse"),
                    ),
                )
            })?;
            profile = utf8(value, "profile name")?;
        } else if let Some(value) = a
            .strip_prefix("--profile=")
            .or_else(|| a.strip_prefix("-p="))
        {
            profile = value.to_string();
        } else {
            words.push(a);
            continue;
        }
        if given_before {
            let flag = a.split('=').next().unwrap_or(&a);
            return Err(UsageError::of(
                command,
                Error::new(
                    format!(
                        "{flag} gives the profile again: it was given before sv2 {command}; \
                         give it once"
                    ),
                    Obelus("fidgety ombudsman"),
                ),
            ));
        }
    }
    if !valid_profile(&profile) {
        return Err(Error::new(
            format!("invalid profile name '{profile}': use 1-16 characters from a-z and 0-9"),
            Obelus("pompous crankshaft"),
        )
        .into());
    }
    Ok((profile, words))
}

fn parse_migrate(rest: &[OsString]) -> Result<Cmd, UsageError> {
    let mut profile = None;
    let mut from = None;
    let mut dry_run = false;
    let mut it = rest.iter();
    while let Some(arg) = it.next() {
        match arg.to_str() {
            Some("--dry-run") => dry_run = true,
            Some(a) if a.starts_with("--from=") => {
                let path = &a["--from=".len()..];
                if path.is_empty() {
                    return Err(UsageError::of(
                        "profile migrate",
                        Error::new("--from= needs a path", Obelus("perplexed caravel")),
                    ));
                }
                from = Some(OsString::from(path));
            }
            Some("--from") => {
                let path = it.next().ok_or_else(|| {
                    UsageError::of(
                        "profile migrate",
                        Error::new("--from needs a path", Obelus("forlorn abacus")),
                    )
                })?;
                from = Some(path.clone());
            }
            Some(a) if a.starts_with('-') => {
                return Err(UsageError::of(
                    "profile migrate",
                    Error::new(format!("unknown option '{a}'"), Obelus("dapper okapi")),
                ))
            }
            _ if profile.is_some() => {
                return Err(bad_use(
                    "profile migrate",
                    &[],
                    rest,
                    Obelus("woebegone nutmeg"),
                ))
            }
            _ => profile = Some(utf8(arg, "profile name")?),
        }
    }
    if let Some(p) = profile.as_deref().filter(|p| !valid_profile(p)) {
        return Err(Error::new(
            format!("invalid profile name '{p}': use 1-16 characters from a-z and 0-9"),
            Obelus("pompous caravel"),
        )
        .into());
    }
    Ok(Cmd::Migrate(crate::migrate::Request {
        explicit: profile.is_some(),
        profile: profile.unwrap_or_else(|| DEFAULT_PROFILE.to_string()),
        from,
        dry_run,
    }))
}

fn parse_deploy_key(rest: &[OsString], before: Option<String>) -> Result<Cmd, UsageError> {
    let (profile, words) = take_profile("github key", rest, before)?;
    let mut repo = None;
    let mut write = false;
    for w in words {
        match w.as_str() {
            "--write" => write = true,
            w if w.starts_with('-') => {
                return Err(UsageError::of(
                    "github key",
                    Error::new(format!("unknown option '{w}'"), Obelus("hapless earwig")),
                ))
            }
            _ if repo.is_some() => {
                return Err(bad_use("github key", &[], rest, Obelus("smug metronome")))
            }
            _ => repo = Some(w),
        }
    }
    Ok(Cmd::DeployKey {
        profile,
        repo: repo.ok_or_else(|| {
            UsageError::of(
                "github key",
                Error::new(
                    "which repository? Name it as OWNER/REPO",
                    Obelus("clumsy kumquat"),
                ),
            )
        })?,
        write,
    })
}

/// `sv2 audit [watch | suggest] [-p PROFILE] [--session ID] [--last DURATION]
/// [--all] [--json]`. `before` is the profile given before `audit` (`sv2 -p
/// work audit`).
fn parse_audit(rest: &[OsString], before: Option<String>) -> Result<Cmd, UsageError> {
    use crate::audit::Request;
    let wrong = |error: Error| UsageError::of("audit", error);
    let mut words = Vec::new();
    for a in rest {
        let a = utf8(a, "argument")?;
        match a.split_once('=') {
            Some((flag, value))
                if ["-p", "--profile", "--session", "--last", "--save"].contains(&flag) =>
            {
                words.push(flag.to_string());
                words.push(value.to_string());
            }
            _ => words.push(a),
        }
    }
    let mut profile = before;
    let (mut session, mut last, mut all, mut watch, mut suggest, mut every) =
        (None, None, false, false, false, false);
    let mut json = false;
    let mut force = false;
    let mut save: Option<String> = None;
    let mut it = words.iter().enumerate();
    while let Some((i, w)) = it.next() {
        let mut value = |what: &str, obelus| {
            it.next()
                .map(|(_, v)| v.clone())
                .ok_or_else(|| wrong(Error::new(format!("{w} needs {what}"), obelus)))
        };
        match w.as_str() {
            "watch" if i == 0 => watch = true,
            "suggest" if i == 0 => suggest = true,
            "-p" | "--profile" => {
                let v = value("a profile name", Obelus("wayward sundial"))?;
                if profile.replace(v).is_some() {
                    return Err(wrong(Error::new(
                        format!("{w} gives the profile again; give it once"),
                        Obelus("echoing gazebo"),
                    )));
                }
            }
            "--session" => {
                session = Some(value(
                    "a session ID, as sv2 audit lists them",
                    Obelus("absent stagecoach"),
                )?);
            }
            "--last" => {
                let v = value("a time, such as 30m, 2h or 7d", Obelus("tardy hourglass"))?;
                last = Some(crate::audit::duration(&v).ok_or_else(|| {
                    wrong(Error::new(
                        format!("--last takes a time such as 30m, 2h or 7d, up to 30d, not '{v}'"),
                        Obelus("lopsided hourglass"),
                    ))
                })?);
            }
            "--all" => all = true,
            "--json" => json = true,
            "--every-session" => every = true,
            "--force" => force = true,
            "--save" => save = Some(value("a file to write", Obelus("forgetful satchel"))?),
            w if w.starts_with('-') => {
                return Err(wrong(Error::new(
                    format!("unknown option '{w}'"),
                    Obelus("bemused stethoscope"),
                )))
            }
            _ => {
                return Err(bad_use(
                    "audit",
                    &["watch", "suggest"],
                    rest,
                    Obelus("muddled sextant"),
                ))
            }
        }
    }
    if let Some(p) = profile.as_deref().filter(|p| !valid_profile(p)) {
        return Err(Error::new(
            format!("invalid profile name '{p}': use 1-16 characters from a-z and 0-9"),
            Obelus("pompous sundial"),
        )
        .into());
    }
    if session.is_some() && (profile.is_some() || last.is_some()) {
        return Err(wrong(Error::new(
            "--session names one session: give it without -p or --last",
            Obelus("solitary turnstile"),
        )));
    }
    if every && !watch {
        return Err(wrong(Error::new(
            "--every-session is for sv2 audit watch, which shows the sessions of this terminal and those started after it without it",
            Obelus("gregarious lamplighter"),
        )));
    }
    if every && (profile.is_some() || session.is_some()) {
        return Err(wrong(Error::new(
            "--every-session shows every session: give it without -p or --session",
            Obelus("crowded carousel"),
        )));
    }
    if json && suggest {
        return Err(wrong(Error::new(
            "sv2 audit suggest prints rules to copy into a policy, not JSON: give it without --json (sv2 audit --session ID --json has the denials)",
            Obelus("bilingual scarecrow"),
        )));
    }
    if json && save.is_some() {
        return Err(wrong(Error::new(
            "--save writes the JSON to FILE: give it without --json",
            Obelus("redundant inkpot"),
        )));
    }
    if force && save.is_none() {
        return Err(wrong(Error::new(
            "--force lets --save replace its FILE: give it with --save FILE",
            Obelus("headstrong bulldozer"),
        )));
    }
    if let Some(file) = save {
        let id = session.filter(|_| !watch && !suggest).ok_or_else(|| {
            wrong(Error::new(
                "--save writes the denials of one session: give it with --session ID, as sv2 audit lists them",
                Obelus("homeless satchel"),
            ))
        })?;
        return Ok(Cmd::Audit(Request::Save {
            id,
            file: std::path::PathBuf::from(file),
            all,
            force,
        }));
    }
    let request = if suggest {
        if all {
            return Err(wrong(Error::new(
                "sv2 audit suggest leaves known noise out: it takes no --all",
                Obelus("fastidious scarecrow"),
            )));
        }
        Request::Suggest {
            profile,
            session,
            last: last.unwrap_or(crate::audit::DEFAULT_LAST),
        }
    } else if watch {
        if last.is_some() {
            return Err(wrong(Error::new(
                "sv2 audit watch shows what happens from now on: it takes no --last",
                Obelus("impatient weathercock"),
            )));
        }
        Request::Watch {
            profile,
            session,
            every,
            all,
            json,
        }
    } else if let Some(id) = session {
        Request::Session { id, all, json }
    } else if profile.is_some() || last.is_some() {
        Request::Recent {
            profile,
            last: last.unwrap_or(crate::audit::DEFAULT_LAST),
            all,
            json,
        }
    } else {
        Request::List { all, json }
    };
    Ok(Cmd::Audit(request))
}

fn parse_clipboard(rest: &[OsString], before: Option<String>) -> Result<Cmd, UsageError> {
    let (profile, words) = take_profile("clipboard", rest, before)?;
    // --force: paste a password too. Only for paste; copy has nothing to force.
    let verb = match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["copy"] => ClipboardVerb::Copy,
        ["paste"] => ClipboardVerb::Paste { force: false },
        ["paste", "--force"] | ["--force", "paste"] => ClipboardVerb::Paste { force: true },
        _ => {
            let words: Vec<OsString> = words.iter().map(OsString::from).collect();
            return Err(bad_use(
                "clipboard",
                &["copy", "paste"],
                &words,
                Obelus("sleepy thimble"),
            ));
        }
    };
    Ok(Cmd::Clipboard { profile, verb })
}

fn parse_gh_token(rest: &[OsString], before: Option<String>) -> Result<Cmd, UsageError> {
    let wrong = |error: Error| UsageError::of("github token", error);
    let (profile, words) = take_profile("github token", rest, before)?;
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let words: Vec<String> = split_equals("github token", &words, &["--owner", "--days"])?
        .into_iter()
        .map(str::to_owned)
        .collect();
    let (mut verb, mut owner, mut days, mut open_browser) = (None, None, None, true);
    let mut classic = false;
    let (mut url, mut repo) = (false, None);
    let mut it = words.into_iter();
    while let Some(w) = it.next() {
        let mut value = |name: &str| {
            it.next().ok_or_else(|| {
                wrong(Error::new(
                    format!("{name} needs a value"),
                    Obelus("hapless gherkin"),
                ))
            })
        };
        match w.as_str() {
            "--owner" => owner = Some(value("--owner")?),
            "--days" => days = Some(value("--days")?),
            "--no-browser" => open_browser = false,
            "--classic" => classic = true,
            "login" | "status" | "logout" if verb.is_none() && !url => {
                verb = Some(match w.as_str() {
                    "login" => TokenVerb::Login,
                    "status" => TokenVerb::Status,
                    _ => TokenVerb::Logout,
                });
            }
            "url" if verb.is_none() && !url => url = true,
            r if url && repo.is_none() && !r.starts_with('-') => repo = Some(w),
            r if r.starts_with('-') => {
                return Err(wrong(Error::new(
                    format!("unknown option '{r}'"),
                    Obelus("sprightly seahorse"),
                )))
            }
            r => {
                return Err(wrong(Error::new(
                    format!("unexpected '{r}'"),
                    Obelus("doleful ferret"),
                )))
            }
        }
    }
    if days
        .as_deref()
        .is_some_and(|d| !d.parse::<u32>().is_ok_and(|n| (1..=366).contains(&n)))
    {
        return Err(wrong(Error::new(
            "--days must be a number from 1 to 366",
            Obelus("wary aardvark"),
        )));
    }
    if owner
        .as_deref()
        .is_some_and(|o| !crate::credentials::valid_owner(o))
    {
        return Err(wrong(Error::new(
            "--owner must be a GitHub user or organization name",
            Obelus("frazzled ottoman"),
        )));
    }
    // Bare, github token only looks (status), so login is never implied: not
    // by --classic either.
    if classic && verb.is_none() && !url {
        return Err(wrong(Error::new(
            "--classic is for login, which must be typed: sv2 github token login --classic",
            Obelus("bashful harmonium"),
        )));
    }
    if classic && (url || verb.is_some_and(|v| v != TokenVerb::Login)) {
        return Err(wrong(Error::new(
            "--classic is for login only",
            Obelus("lopsided accordion"),
        )));
    }
    if classic && (owner.is_some() || days.is_some()) {
        return Err(wrong(Error::new(
            "--classic takes no --owner or --days: GitHub's form for a classic token has neither",
            Obelus("grumpy bassoon"),
        )));
    }
    if url {
        // The form is the same for every profile: no sandbox is asked for
        // anything, and the owner is the repository's.
        if owner.is_some() || !open_browser {
            return Err(wrong(
                Error::new("url takes no --owner or --no-browser: it only prints, and the owner is the repository's", Obelus("reclusive jackdaw")),
            ));
        }
        return Ok(Cmd::GhTokenUrl { repo, days });
    }
    Ok(Cmd::GhToken {
        profile,
        // Bare, it only looks: login, which changes things, must be typed.
        verb: verb.unwrap_or(TokenVerb::Status),
        owner,
        days,
        open_browser,
        classic,
    })
}

/// `sv2 host completions SHELL`, and `... complete WORDS...` that
/// the scripts run at each TAB (completions.rs). The words after `complete`
/// are whatever is on the command line, so none of them is an option here.
fn parse_completions(rest: &[OsString]) -> Result<Cmd, UsageError> {
    let wrong = |error: Error| UsageError::of("host completions", error);
    if rest.first().is_some_and(|w| w == "complete") {
        let mut words: Vec<String> = rest[1..]
            .iter()
            .map(|w| w.to_string_lossy().into_owned())
            .collect();
        let current = words.pop().unwrap_or_default();
        return Ok(Cmd::Complete {
            before: words,
            current,
        });
    }
    let word = match rest {
        [one] => utf8(one, "shell")?,
        [] => {
            return Err(wrong(Error::new(
                format!("which shell? Name one of {}", Shell::WORDS.join(", ")),
                Obelus("quizzical tambourine"),
            )))
        }
        [_, extra, ..] => {
            return Err(wrong(Error::new(
                format!("unexpected '{}' after the shell", extra.to_string_lossy()),
                Obelus("garrulous periwinkle"),
            )))
        }
    };
    match resolve(&word, Shell::WORDS)
        .map_err(wrong)?
        .and_then(Shell::from_word)
    {
        Some(shell) => Ok(Cmd::Completions(shell)),
        None => Err(UsageError {
            suggestion: suggest(&word, Shell::WORDS).map(str::to_owned),
            ..wrong(Error::new(
                format!(
                    "no completions for the shell '{word}': there are {}",
                    Shell::WORDS.join(", ")
                ),
                Obelus("befuddled accordion"),
            ))
        }),
    }
}

/// `sv2 install`, also written `sv2 host install`.
fn parse_install(rest: &[OsString]) -> Result<Cmd, UsageError> {
    none(rest, "install", &[], rest, Obelus("lumbering lobster")).map(|()| Cmd::Install)
}

/// `sv2 uninstall [--all-profiles]`, also written `sv2 host uninstall`.
fn parse_uninstall(rest: &[OsString]) -> Result<Cmd, UsageError> {
    let (words, loss) = take_loss(rest);
    match words.iter().map(|a| a.to_str()).collect::<Vec<_>>()[..] {
        [] if loss == Loss::Nothing => Ok(Cmd::Uninstall {
            all_profiles: false,
            loss,
        }),
        // Written in full, like the command: it deletes sandbox homes.
        [Some("--all-profiles")] => Ok(Cmd::Uninstall {
            all_profiles: true,
            loss,
        }),
        _ => Err(bad_use("uninstall", &[], rest, Obelus("grumpy parsnip"))),
    }
}

/// `sv2 host VERB ...`, with `verb` the one the first of `rest` stands for.
fn parse_host(verb: Option<&str>, rest: &[OsString]) -> Result<Cmd, UsageError> {
    let after = rest.get(1..).unwrap_or(&[]);
    match verb {
        Some("user") => {
            let user_verb = match after.first().and_then(|a| a.to_str()) {
                Some(word) => resolve(word, USER_VERBS)?,
                None => None,
            };
            let obelus = match user_verb {
                Some("allow") => Obelus("drowsy buttonhook"),
                Some("deny") => Obelus("sprightly narwhal"),
                _ => {
                    return Err(bad_use(
                        "host user",
                        USER_VERBS,
                        after,
                        Obelus("indignant jackdaw"),
                    ))
                }
            };
            let user = exactly_one(&after[1..], "host user", USER_VERBS, after, obelus)?;
            Ok(if user_verb == Some("allow") {
                Cmd::UserAllow(user)
            } else {
                Cmd::UserDeny(user)
            })
        }
        Some("completions") => parse_completions(after),
        _ => Err(bad_use("host", HOST_VERBS, rest, Obelus("drowsy sextant"))),
    }
}

/// `sv2 repair PATH`, also written `sv2 profile repair PATH`. PATH may be
/// any bytes, and is never read as an option.
/// `words` without `--discard-ignored` and `--force`, and what they allow
/// to be lost.
fn take_loss(words: &[OsString]) -> (Vec<OsString>, Loss) {
    let mut loss = Loss::Nothing;
    let mut kept = Vec::new();
    for w in words {
        if w == Loss::FORCE {
            loss = Loss::Everything;
        } else if w == Loss::DISCARD_IGNORED {
            if loss == Loss::Nothing {
                loss = Loss::Ignored;
            }
        } else {
            kept.push(w.clone());
        }
    }
    (kept, loss)
}

/// `sv2 repo [list] | clone NAME [DIR] | remove NAME`.
fn parse_repo(rest: &[OsString], before: Option<String>) -> Result<Cmd, UsageError> {
    use crate::repos::Verb;
    let (profile, words) = take_profile("repo", rest, before)?;
    let words: Vec<OsString> = words.into_iter().map(OsString::from).collect();
    let word = words.first().and_then(|w| w.to_str());
    let verb = word.map_or(Ok(None), |w| resolve(w, REPO_VERBS))?;
    let (words, loss) = match verb {
        Some("remove") => take_loss(&words),
        _ => (words.clone(), Loss::Nothing),
    };
    let after: Vec<&str> = words.iter().skip(1).filter_map(|w| w.to_str()).collect();
    let verb = match (verb, &after[..]) {
        // Bare, it only looks.
        _ if words.is_empty() => Verb::List,
        (Some("list"), []) => Verb::List,
        (Some("clone"), [name]) => Verb::Clone {
            name: (*name).to_string(),
            dir: None,
        },
        (Some("clone"), [name, dir]) if !dir.starts_with('-') => Verb::Clone {
            name: (*name).to_string(),
            dir: Some(PathBuf::from(dir)),
        },
        (Some("remove"), [name]) => Verb::Remove {
            name: (*name).to_string(),
            loss,
        },
        _ => {
            return Err(bad_use(
                "repo",
                REPO_VERBS,
                &words,
                Obelus("bewildered postmark"),
            ))
        }
    };
    Ok(Cmd::Repo { profile, verb })
}

fn parse_repair(rest: &[OsString]) -> Result<Cmd, UsageError> {
    match rest {
        [path] => Ok(Cmd::Repair(path.clone())),
        _ => Err(bad_use("repair", &[], rest, Obelus("testy macaroon"))),
    }
}

/// `sv2 help [TOPIC [VERB]]`: a topic is shortened as a command is, a
/// verb as after its command, and an agent's name is the page of `run`. A
/// command's old name (`MOVED`), in full, is the page of its new one.
fn parse_help(rest: &[OsString], agents: &[&str]) -> Result<Cmd, UsageError> {
    let wrong = |error: Error| UsageError {
        usage: vec!["sv2 help [all|examples|COMMAND [VERB]]"],
        more: true,
        ..error.into()
    };
    let (word, verb) = match rest {
        [] => return Ok(Cmd::Help(Topic::Short)),
        [one] => (utf8(one, "help topic")?, None),
        [one, two] => (utf8(one, "help topic")?, Some(utf8(two, "help topic")?)),
        [_, _, extra, ..] => {
            return Err(wrong(Error::new(
                format!("unexpected '{}' after the topic", extra.to_string_lossy()),
                Obelus("prim mandolin"),
            )))
        }
    };
    if let Some((_, new)) = MOVED.iter().find(|(old, _)| *old == word) {
        if let Some(v) = verb {
            return Err(wrong(Error::new(
                format!("unexpected '{v}' after the topic"),
                Obelus("fussy weathervane"),
            )));
        }
        return Ok(Cmd::Help(Topic::Command(new)));
    }
    let mut names = TOPICS.to_vec();
    names.extend(SUBCOMMANDS);
    names.extend(agents);
    let topic = match resolve(&word, &names).map_err(wrong)? {
        Some("all") => Topic::All,
        Some("examples") => Topic::Examples,
        Some("help") => Topic::Short,
        Some(name) => match SUBCOMMANDS.iter().find(|s| **s == name) {
            // `help profile repair` is the page of `repair`, and takes no
            // more words.
            Some(command) if also(command, verb.as_deref()).is_some() => {
                return Ok(Cmd::Help(Topic::Command(page_of(command, verb.as_deref()))));
            }
            Some(command) => Topic::Command(page_of(command, verb.as_deref())),
            None => Topic::Command("run"),
        },
        None => {
            return Err(UsageError {
                suggestion: suggest(&word, &names).map(str::to_owned),
                ..wrong(Error::new(
                    format!("no help for '{word}'"),
                    Obelus("wistful flamingo"),
                ))
            })
        }
    };
    // A verb only after a command that has verbs.
    match (&topic, verb) {
        (Topic::Command(c), Some(v)) if verbs_of(c.split(' ').next().unwrap_or(c)).is_none() => {
            Err(wrong(Error::new(
                format!("unexpected '{v}' after the topic"),
                Obelus("brusque harmonica"),
            )))
        }
        (Topic::All | Topic::Examples | Topic::Short, Some(v)) => Err(wrong(Error::new(
            format!("unexpected '{v}' after the topic"),
            Obelus("tetchy lamplighter"),
        ))),
        _ => Ok(Cmd::Help(topic)),
    }
}

/// `--color=WHEN` before the command (or after `run`), taken out of `args`
/// so that the command never sees it. Only the `=` form, as with
/// `--browser=NAME`. Later ones win. Options of `run` that take a value
/// after a space are stepped over with it.
pub fn take_color(args: &[OsString]) -> Result<(Vec<OsString>, When), UsageError> {
    let wrong = |error: Error| UsageError {
        usage: vec!["sv2 --color=auto|always|never ..."],
        ..error.into()
    };
    let mut kept = Vec::with_capacity(args.len());
    let mut when = When::Auto;
    let mut it = args.iter().enumerate();
    while let Some((i, arg)) = it.next() {
        let a = arg.to_str().unwrap_or("");
        if a == "run" && i == 0 {
            kept.push(arg.clone());
            continue;
        }
        if !a.starts_with('-') {
            kept.extend(args[i..].iter().cloned());
            break;
        }
        if a == "--color" {
            return Err(wrong(Error::new(
                "--color takes its mode after '=': --color=WHEN",
                Obelus("chipper inkwell"),
            )));
        }
        if let Some(mode) = a.strip_prefix("--color=") {
            when = When::from_word(mode).ok_or_else(|| {
                wrong(Error::new(
                    format!(
                        "unknown color mode '{mode}': use {}",
                        When::WORDS.join(", ")
                    ),
                    Obelus("lofty abacus"),
                ))
            })?;
            continue;
        }
        kept.push(arg.clone());
        if a == "-p" || a == "--profile" {
            if let Some((_, value)) = it.next() {
                kept.push(value.clone());
            }
        }
    }
    Ok((kept, when))
}

/// `--no-policy-warnings`, taken out of `args` so that no command sees it:
/// before the command (or after `run`), as `--color` is, and anywhere in
/// `sv2 profile ...`, whose `add` and `set` print a policy's caveats. Never
/// after an agent's name: what follows is the agent's. True (warnings on)
/// when it is not there.
pub fn take_policy_warnings(args: Vec<OsString>) -> (Vec<OsString>, bool) {
    const FLAG: &str = crate::policies::NO_POLICY_WARNINGS_FLAG;
    let mut on = true;
    let mut kept = Vec::with_capacity(args.len());
    let mut it = args.into_iter().enumerate().peekable();
    // The options before the command, as `take_color` steps over them.
    while let Some((i, arg)) = it.peek() {
        let a = arg.to_str().unwrap_or("");
        if a == "run" && *i == 0 {
            kept.extend(it.next().map(|(_, a)| a));
            continue;
        }
        if !a.starts_with('-') {
            break;
        }
        let a = a.to_string();
        let (_, arg) = it.next().unwrap_or_default();
        if a == FLAG {
            on = false;
            continue;
        }
        kept.push(arg);
        if a == "-p" || a == "--profile" {
            kept.extend(it.next().map(|(_, v)| v));
        }
    }
    let profile = it.peek().is_some_and(|(_, a)| a == "profile");
    for (_, arg) in it {
        if profile && arg == FLAG {
            on = false;
        } else {
            kept.push(arg);
        }
    }
    (kept, on)
}

/// `agents` is every agent name there is. Nothing else is ever run.
pub fn parse(args: &[OsString], agents: &[&str]) -> Result<Cmd, UsageError> {
    let Some(first) = args.first() else {
        return Ok(Cmd::Help(Topic::Short));
    };
    match utf8(first, "command")?.as_str() {
        "-V" | "--version" => return Ok(Cmd::Version),
        "-h" | "--help" if args.len() == 1 => return Ok(Cmd::Help(Topic::Short)),
        _ => {}
    }
    // Options go before an agent (`sv2 -p work shell`) and may go before a
    // command (`sv2 -p work github token`). They are read before it is
    // known which, and checked once the word after them says.
    let (options, i) = read_options(args, Options::default())?;
    let Some(first) = args.get(i) else {
        // Options alone: run's help, or what run misses.
        return parse_run(args, agents, Options::default());
    };
    let first = utf8(first, "command")?;
    let rest = &args[i + 1..];
    // Subcommands come first in the list, so one always wins over an agent
    // of the same name; a prefix that fits a subcommand and an agent is
    // ambiguous and runs neither.
    let mut names = SUBCOMMANDS.to_vec();
    names.extend(agents);
    let Some(name) = resolve(&first, &names)? else {
        return Err(UsageError::unknown(
            Error::new(
                format!("unknown command or agent '{first}'"),
                Obelus("mirthful colander"),
            ),
            &first,
            &names,
        ));
    };
    // `sv2 policy --help`, `sv2 host user --help`; but `sv2 claude --help`
    // is claude's, and `run` reads its own options.
    // The words after `host completions complete` are a command line being
    // typed, not this one's.
    let Some(&name) = SUBCOMMANDS.iter().find(|s| **s == name) else {
        // Shorthand: `sv2 shell`. `parse_run` reads the options and the
        // same word again and, among agents alone, finds the same one.
        return parse_run(args, agents, Options::default());
    };
    let completing = name == "host"
        && rest.first().is_some_and(|a| a == "completions")
        && rest.get(1).is_some_and(|a| a == "complete");
    // `--help` before the command is always sv2's.
    let asks_help = options.help
        || (!completing && name != "run" && rest.iter().any(|a| a == "--help" || a == "-h"));
    if asks_help && name != "help" {
        let verb = rest.first().and_then(|a| a.to_str());
        return Ok(Cmd::Help(Topic::Command(page_of(name, verb))));
    }
    options.check(name, rest)?;
    let profile = options.profile.as_ref().map(|(_, name)| name.clone());
    let verb = |verbs: &[&'static str]| match rest.first().and_then(|a| a.to_str()) {
        Some(word) => resolve(word, verbs),
        None => Ok(None),
    };
    match name {
        "help" => parse_help(rest, agents),
        // `host install` and `host uninstall` are commands (`ALSO`).
        "host" => match also("host", rest.first().and_then(|a| a.to_str())) {
            Some("install") => parse_install(&rest[1..]),
            Some("uninstall") => parse_uninstall(&rest[1..]),
            _ => parse_host(verb(HOST_VERBS)?, rest),
        },
        "install" => parse_install(rest),
        "uninstall" => parse_uninstall(rest),
        "doctor" => {
            none(rest, "doctor", &[], rest, Obelus("gregarious bandicoot")).map(|()| Cmd::Doctor)
        }
        "audit" => parse_audit(rest, profile),
        "repair" => parse_repair(rest),
        "repo" => parse_repo(rest, profile),
        "github" => match verb(GITHUB_VERBS)? {
            Some("key") => parse_deploy_key(&rest[1..], profile),
            Some("token") => parse_gh_token(&rest[1..], profile),
            _ => Err(bad_use(
                "github",
                GITHUB_VERBS,
                rest,
                Obelus("befuddled lighthouse"),
            )),
        },
        "profile" => {
            // PATH may be any bytes, so these two come before the words
            // are read as text. `profile repair` is `repair` (`ALSO`).
            let word = rest.first().and_then(|a| a.to_str());
            if also("profile", word) == Some("repair") {
                return parse_repair(&rest[1..]);
            }
            if verb(PROFILE_VERBS)? == Some("migrate") {
                return parse_migrate(&rest[1..]);
            }
            let words: Option<Vec<&str>> = rest.iter().map(|a| a.to_str()).collect();
            let words = words.ok_or_else(|| {
                Error::new("an argument is not valid UTF-8", Obelus("wistful nutmeg"))
            })?;
            let mut flags = vec!["--policy", settings::BROWSER_FLAG];
            flags.extend(settings::ALL.iter().map(|s| s.flag));
            flags.extend(PROFILE_PATH_FLAGS);
            let after = split_equals("profile", words.get(1..).unwrap_or(&[]), &flags)?;
            let verb = verb(PROFILE_VERBS)?;
            let options = match (verb, &after[..]) {
                (Some("add" | "set"), [name, rest @ ..]) => profile_options(rest)?
                    .filter(|o| verb == Some("add") || !o.is_empty())
                    .map(|o| ((*name).to_string(), o)),
                _ => None,
            };
            match (verb, options) {
                // Bare, it only looks: `sv2 profile` lists.
                _ if rest.is_empty() => Ok(Cmd::ProfileList),
                (Some("add"), Some((name, o))) => Ok(Cmd::ProfileAdd {
                    name,
                    policy: o.policy,
                    settings: o.settings,
                    browser: o.browser,
                    toggles: o.toggles,
                    scope: o.scope,
                    writes: o.writes,
                }),
                (Some("set"), Some((name, o))) => Ok(Cmd::ProfileSet {
                    name,
                    policy: o.policy,
                    settings: o.settings,
                    browser: o.browser,
                    toggles: o.toggles,
                    scope: o.scope,
                    writes: o.writes,
                }),
                (Some("remove"), _) => {
                    let (words, loss) = take_loss(&rest[1..]);
                    exactly_one(
                        &words,
                        "profile",
                        PROFILE_VERBS,
                        rest,
                        Obelus("giddy okapi"),
                    )
                    .map(|name| Cmd::ProfileRemove(name, loss))
                }
                (Some("show"), _) => exactly_one(
                    &rest[1..],
                    "profile",
                    PROFILE_VERBS,
                    rest,
                    Obelus("nosy periscope"),
                )
                .map(Cmd::ProfileShow),
                (Some("list"), _) => none(
                    &rest[1..],
                    "profile",
                    PROFILE_VERBS,
                    rest,
                    Obelus("mournful cobbler"),
                )
                .map(|()| Cmd::ProfileList),
                _ => Err(bad_use(
                    "profile",
                    PROFILE_VERBS,
                    rest,
                    Obelus("earnest pocketwatch"),
                )),
            }
        }
        "policy" => {
            let words: Option<Vec<&str>> = rest.iter().map(|a| a.to_str()).collect();
            let words = words.ok_or_else(|| {
                Error::new("an argument is not valid UTF-8", Obelus("mournful gazebo"))
            })?;
            let after = split_equals(
                "policy",
                words.get(1..).unwrap_or(&[]),
                &["--from", "--replay"],
            )?;
            let name = |n: &str| n.to_string();
            match (verb(POLICY_VERBS)?, &after[..]) {
                // Bare, it only looks: `sv2 policy` lists.
                _ if rest.is_empty() => Ok(Cmd::PolicyList(Listed::All)),
                (Some("list"), []) => Ok(Cmd::PolicyList(Listed::All)),
                // Shortened as a verb may be: `sv2 policy list c`.
                (Some("list"), [what]) => resolve(what, Listed::WORDS)?
                    .and_then(Listed::from_word)
                    .map(Cmd::PolicyList)
                    .ok_or_else(|| bad_use("policy", POLICY_VERBS, rest, Obelus("sassy pretzel"))),
                (Some("show"), [n]) => Ok(Cmd::PolicyShow {
                    name: name(n),
                    expanded: false,
                }),
                (Some("show"), [n, "--expanded"]) => Ok(Cmd::PolicyShow {
                    name: name(n),
                    expanded: true,
                }),
                (Some("check"), [n]) => Ok(Cmd::PolicyCheck(name(n))),
                (Some("check"), [n, "--replay", file]) => Ok(Cmd::PolicyReplay {
                    name: name(n),
                    file: PathBuf::from(file),
                }),
                (Some("edit"), [n]) => Ok(Cmd::PolicyEdit(name(n))),
                (Some("new"), [n]) => Ok(Cmd::PolicyNew {
                    name: name(n),
                    from: None,
                }),
                (Some("new"), [n, "--from", from]) => Ok(Cmd::PolicyNew {
                    name: name(n),
                    from: Some(name(from)),
                }),
                (Some("new"), [n, "--again"]) => Ok(Cmd::PolicyNewAgain(name(n))),
                (Some("rename"), [old, new]) => Ok(Cmd::PolicyRename {
                    old: name(old),
                    new: name(new),
                }),
                (Some("remove"), [n]) => Ok(Cmd::PolicyRemove(name(n))),
                _ => Err(bad_use(
                    "policy",
                    POLICY_VERBS,
                    rest,
                    Obelus("clumsy puffin"),
                )),
            }
        }
        "run" => parse_run(rest, agents, options),
        "clipboard" => parse_clipboard(rest, profile),
        // "agent" or "browser", the rest of `SUBCOMMANDS`.
        _ => {
            let (kind, command) = if name == "agent" {
                (DefKind::Agent, "agent")
            } else {
                (DefKind::Browser, "browser")
            };
            let words: Option<Vec<&str>> = rest.iter().map(|a| a.to_str()).collect();
            let words = words.ok_or_else(|| {
                Error::new("an argument is not valid UTF-8", Obelus("sassy gondola"))
            })?;
            let after = split_equals(command, words.get(1..).unwrap_or(&[]), &["--from"])?;
            let verb = match (verb(DEF_VERBS)?, &after[..]) {
                // Bare, it only looks: `sv2 agent` lists.
                _ if rest.is_empty() => DefVerb::List,
                (Some("list"), []) => DefVerb::List,
                (Some("describe"), [one]) => DefVerb::Describe((*one).into()),
                (Some("new"), [one]) => DefVerb::New {
                    name: (*one).into(),
                    from: None,
                },
                (Some("new"), [one, "--from", from]) => DefVerb::New {
                    name: (*one).into(),
                    from: Some((*from).into()),
                },
                _ => return Err(bad_use(command, DEF_VERBS, rest, Obelus("pompous okapi"))),
            };
            Ok(Cmd::Def(kind, verb))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(v: &[&str]) -> Vec<OsString> {
        v.iter().map(OsString::from).collect()
    }

    const UNINSTALL: Cmd = Cmd::Uninstall {
        all_profiles: false,
        loss: Loss::Nothing,
    };

    /// The message of a usage error without its obelus, which every one
    /// has beside it (checked in `every_usage_error_ends_with_an_obelus`).
    fn text(e: &UsageError) -> String {
        e.error.message().to_string()
    }

    /// The command, or the message of the usage error.
    fn p(v: &[&str]) -> Result<Cmd, String> {
        parse(&os(v), &["shell"]).map_err(|e| text(&e))
    }

    fn run_agent(agent: &str) -> Cmd {
        Cmd::Run {
            profile: "default".into(),
            native: false,
            browser: None,
            ios: false,
            pbcopy_decline: false,
            audit_off: false,
            writes: Writes::default(),
            agent: agent.into(),
            args: vec![],
        }
    }

    fn run(profile: &str, args: &[&str]) -> Cmd {
        Cmd::Run {
            profile: profile.into(),
            native: false,
            browser: None,
            ios: false,
            pbcopy_decline: false,
            audit_off: false,
            writes: Writes::default(),
            agent: "shell".into(),
            args: os(args),
        }
    }

    #[test]
    fn audit() {
        use crate::audit::Request;
        let audit = |r| Ok(Cmd::Audit(r));
        let list = |all, json| audit(Request::List { all, json });
        assert_eq!(p(&["audit"]), list(false, false));
        assert_eq!(p(&["au"]), list(false, false));
        assert_eq!(p(&["audit", "--all", "--json"]), list(true, true));
        assert_eq!(
            p(&["audit", "--session", "0A1B"]),
            audit(Request::Session {
                id: "0A1B".into(),
                all: false,
                json: false
            })
        );
        assert_eq!(
            p(&["audit", "--session=0A1B", "--all", "--json"]),
            audit(Request::Session {
                id: "0A1B".into(),
                all: true,
                json: true
            })
        );
        let recent = |profile: Option<&str>, last| {
            audit(Request::Recent {
                profile: profile.map(Into::into),
                last,
                all: false,
                json: false,
            })
        };
        assert_eq!(
            p(&["audit", "-p", "work", "--json"]),
            audit(Request::Recent {
                profile: Some("work".into()),
                last: 3600,
                all: false,
                json: true,
            })
        );
        assert_eq!(p(&["audit", "-p", "work"]), recent(Some("work"), 3600));
        assert_eq!(p(&["-p", "work", "audit"]), recent(Some("work"), 3600));
        assert_eq!(
            p(&["audit", "--profile=work", "--last", "2h"]),
            recent(Some("work"), 7200)
        );
        assert_eq!(p(&["audit", "--last=1d"]), recent(None, 86400));
        assert_eq!(
            p(&["audit", "watch", "-p", "work"]),
            audit(Request::Watch {
                profile: Some("work".into()),
                session: None,
                every: false,
                all: false,
                json: false
            })
        );
        assert_eq!(
            p(&["audit", "watch", "--json"]),
            audit(Request::Watch {
                profile: None,
                session: None,
                every: false,
                all: false,
                json: true
            })
        );
        assert_eq!(
            p(&["audit", "watch", "--every-session", "--all"]),
            audit(Request::Watch {
                profile: None,
                session: None,
                every: true,
                all: true,
                json: false
            })
        );
        let suggest = |profile: Option<&str>, session: Option<&str>, last| {
            audit(Request::Suggest {
                profile: profile.map(Into::into),
                session: session.map(Into::into),
                last,
            })
        };
        assert_eq!(p(&["audit", "suggest"]), suggest(None, None, 3600));
        assert_eq!(
            p(&["audit", "suggest", "--session=0A1B"]),
            suggest(None, Some("0A1B"), 3600)
        );
        assert_eq!(
            p(&["-p", "work", "audit", "suggest", "--last", "2h"]),
            suggest(Some("work"), None, 7200)
        );
        for (bad, says) in [
            (&["audit", "--last", "1w"][..], "--last takes a time"),
            (&["audit", "--last"][..], "--last needs a time"),
            (&["audit", "--session"][..], "--session needs a session ID"),
            (
                &["audit", "--session", "x", "-p", "work"][..],
                "--session names one session",
            ),
            (&["audit", "watch", "--last", "1h"][..], "takes no --last"),
            (&["audit", "--every-session"][..], "is for sv2 audit watch"),
            (
                &["audit", "watch", "--every-session", "-p", "work"][..],
                "give it without -p or --session",
            ),
            (&["audit", "suggest", "--all"][..], "it takes no --all"),
            (
                &["audit", "suggest", "--json"][..],
                "sv2 audit suggest prints rules to copy into a policy, not JSON: give it without --json",
            ),
            (
                &["audit", "--session", "0A1B", "--save", "d.json", "--json"][..],
                "--save writes the JSON to FILE",
            ),
            (
                &["audit", "suggest", "--session", "x", "--last", "1h"][..],
                "give it without -p or --last",
            ),
            (&["audit", "--bogus"][..], "unknown option '--bogus'"),
            (
                &["audit", "list"][..],
                "unknown subcommand 'list' for sv2 audit",
            ),
            (&["audit", "-p", "Work"][..], "invalid profile name 'Work'"),
            (
                &["-p", "a", "audit", "-p", "b"][..],
                "gives the profile again",
            ),
            (
                &["--native", "audit"][..],
                "--native is not an option of sv2 audit",
            ),
        ] {
            let e = p(bad).expect_err(&format!("{bad:?}"));
            assert!(e.contains(says), "{bad:?}: {e}");
        }
    }

    #[test]
    fn subcommands() {
        assert_eq!(p(&[]), Ok(Cmd::Help(Topic::Short)));
        assert_eq!(p(&["--help"]), Ok(Cmd::Help(Topic::Short)));
        assert_eq!(p(&["--version"]), Ok(Cmd::Version));
        assert_eq!(p(&["install"]), Ok(Cmd::Install));
        assert_eq!(p(&["uninstall"]), Ok(UNINSTALL));
        assert_eq!(
            p(&["host", "user", "allow", "sam"]),
            Ok(Cmd::UserAllow("sam".into()))
        );
        assert_eq!(
            p(&["host", "user", "deny", "sam"]),
            Ok(Cmd::UserDeny("sam".into()))
        );
        assert_eq!(
            p(&["profile", "add", "work"]),
            Ok(Cmd::ProfileAdd {
                name: "work".into(),
                policy: None,
                settings: vec![],
                browser: None,
                toggles: vec![],
                scope: None,
                writes: vec![],
            })
        );
        assert_eq!(
            p(&["profile", "remove", "work"]),
            Ok(Cmd::ProfileRemove("work".into(), Loss::Nothing))
        );
        assert_eq!(p(&["profile", "list"]), Ok(Cmd::ProfileList));
        // Bare, it lists.
        assert_eq!(p(&["profile"]), Ok(Cmd::ProfileList));
        assert_eq!(
            p(&["profile", "show", "work"]),
            Ok(Cmd::ProfileShow("work".into()))
        );
        assert_eq!(p(&["doctor"]), Ok(Cmd::Doctor));
        assert_eq!(p(&["repair", "x"]), Ok(Cmd::Repair("x".into())));
        // The path is not an option list and not an agent line.
        assert_eq!(
            p(&["repair", "--profile"]),
            Ok(Cmd::Repair("--profile".into()))
        );
        assert_eq!(
            p(&["profile", "repair", "--profile"]),
            Ok(Cmd::Repair("--profile".into()))
        );
    }

    #[test]
    fn profile_repair_is_repair_with_no_warning() {
        for words in [&["repair", "x"][..], &["profile", "repair", "x"]] {
            let (args, warning) = take_moved(os(words));
            assert_eq!(args, os(words), "{words:?}");
            assert!(warning.is_none(), "{words:?}");
            assert_eq!(p(words), Ok(Cmd::Repair("x".into())), "{words:?}");
        }
        // Only in full: the verbs of `profile` keep their shortcuts.
        assert!(p(&["profile", "rep", "x"]).is_err());
        assert_eq!(
            p(&["profile", "r", "x"]).unwrap_err(),
            "'r' is short for 'remove', which must be written in full"
        );
        // The usage, the help and the page are repair's.
        let e = |v: &[&str]| parse(&os(v), &["shell"]).unwrap_err();
        assert_eq!(e(&["profile", "repair"]), e(&["repair"]));
        assert_eq!(e(&["repair"]).command, Some("repair"));
        let page = Ok(Cmd::Help(Topic::Command("repair")));
        for words in [
            &["help", "repair"][..],
            &["help", "profile", "repair"],
            &["help", "prof", "repair"],
            &["repair", "--help"],
            &["profile", "repair", "--help"],
            &["profile", "repair", "x", "-h"],
        ] {
            assert_eq!(p(words), page, "{words:?}");
        }
        assert!(p(&["help", "profile", "repair", "x"]).is_err());
    }

    #[test]
    fn host_install_and_uninstall_are_the_commands_with_no_warning() {
        let all = || {
            Ok(Cmd::Uninstall {
                all_profiles: true,
                loss: Loss::Nothing,
            })
        };
        for (words, want) in [
            (&["install"][..], Ok(Cmd::Install)),
            (&["host", "install"], Ok(Cmd::Install)),
            (&["ho", "install"], Ok(Cmd::Install)),
            (&["uninstall"], Ok(UNINSTALL)),
            (&["host", "uninstall"], Ok(UNINSTALL)),
            (&["uninstall", "--all-profiles"], all()),
            (&["host", "uninstall", "--all-profiles"], all()),
        ] {
            let (args, warning) = take_moved(os(words));
            assert_eq!(args, os(words), "{words:?}");
            assert!(warning.is_none(), "{words:?}");
            assert_eq!(p(words), want, "{words:?}");
        }
        // Only in full: the verbs of `host` keep their shortcuts.
        for short in ["i", "inst", "un", "uninstal"] {
            assert!(p(&["host", short]).is_err(), "{short}");
        }
        assert_eq!(
            p(&["host", "u", "allow", "sam"]),
            Ok(Cmd::UserAllow("sam".into()))
        );
        // The usage, the help and the page are the command's.
        let e = |v: &[&str]| parse(&os(v), &["shell"]).unwrap_err();
        for c in ["install", "uninstall"] {
            assert_eq!(e(&["host", c, "x"]), e(&[c, "x"]));
            assert_eq!(e(&[c, "x"]).command, Some(c));
            let page = Ok(Cmd::Help(Topic::Command(c)));
            for words in [
                &["help", c][..],
                &["help", "host", c],
                &[c, "--help"],
                &["host", c, "--help"],
                &["host", c, "x", "-h"],
            ] {
                assert_eq!(p(words), page, "{words:?}");
            }
            assert!(p(&["help", "host", c, "x"]).is_err());
            // It takes no option of `run`, by either name.
            assert!(p(&["-p", "work", c]).is_err());
            assert!(p(&["-p", "work", "host", c]).is_err());
        }
    }

    #[test]
    fn profile_policies() {
        assert_eq!(
            p(&["profile", "add", "work", "--policy", "offline"]),
            Ok(Cmd::ProfileAdd {
                name: "work".into(),
                policy: Some("offline".into()),
                settings: vec![],
                browser: None,
                toggles: vec![],
                scope: None,
                writes: vec![],
            })
        );
        assert_eq!(
            p(&["profile", "set", "work", "--policy", "mine"]),
            Ok(Cmd::ProfileSet {
                name: "work".into(),
                policy: Some("mine".into()),
                settings: vec![],
                browser: None,
                toggles: vec![],
                scope: None,
                writes: vec![],
            })
        );
        for bad in [
            &["profile", "set", "work"][..],
            &["profile", "set", "work", "mine"][..],
            &["profile", "set", "work", "--policy"][..],
            &["profile", "add", "work", "--policy"][..],
            &["profile", "add", "work", "--policy", "a", "b"][..],
            &["profile", "add", "work", "--pol", "a"][..],
        ] {
            assert!(p(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn profile_keeps_options_of_run() {
        let refused =
            |v: &[&str]| parse(&os(v), &["shell"]).map_err(|e| (e.error.obelus(), text(&e)));
        use settings::{
            WriteChange::*, WriteKind::*, WriteScope::*, AUDIT_OFF, NATIVE, PBCOPY_DECLINE,
        };
        let scoped = |toggles: Toggles, scope, writes: Vec<settings::WriteChange>| {
            Ok(Cmd::ProfileSet {
                name: "work".into(),
                policy: None,
                settings: vec![],
                browser: None,
                toggles,
                scope,
                writes,
            })
        };
        let set = |toggles: Toggles, writes| scoped(toggles, None, writes);
        // A toggle alone is enough for set; -D is --pbcopy=decline.
        assert_eq!(
            p(&["profile", "set", "work", "--native"]),
            set(vec![(&NATIVE, true)], vec![])
        );
        // --audit-recorder=off keeps the recorder off; --audit-recorder=on turns it on again.
        assert_eq!(
            p(&["profile", "set", "work", "--audit-recorder=off"]),
            set(vec![(&AUDIT_OFF, true)], vec![])
        );
        assert_eq!(
            p(&["profile", "add", "work", "--audit-recorder=on"]),
            Ok(Cmd::ProfileAdd {
                name: "work".into(),
                policy: None,
                settings: vec![],
                browser: None,
                toggles: vec![(&AUDIT_OFF, false)],
                scope: None,
                writes: vec![],
            })
        );
        assert!(p(&[
            "profile",
            "set",
            "work",
            "--audit-recorder=off",
            "--audit-recorder=on"
        ])
        .is_err());
        assert!(p(&["profile", "set", "work", "--audit-recorder"]).is_err());
        // The write scope alone is enough too, either way.
        assert_eq!(
            p(&["profile", "set", "work", "-D", "--write-scope=project"]),
            scoped(vec![(&PBCOPY_DECLINE, true)], Some(Project), vec![])
        );
        assert_eq!(
            p(&["profile", "set", "work", "--write-scope=workspace"]),
            scoped(vec![], Some(Workspace), vec![])
        );
        assert_eq!(
            p(&["profile", "set", "work", "--pbcopy=default", "--no-native"]),
            set(vec![(&PBCOPY_DECLINE, false), (&NATIVE, false)], vec![])
        );
        // Paths, as often as wanted, with '=' or not, in the order given,
        // as given: where they are is for when the profile is changed.
        assert_eq!(
            p(&[
                "profile",
                "set",
                "work",
                "--write-dir",
                "../lib//a/",
                "--write-repo=/Users/sandvault/pat/work/tools",
                "--write-scope=project",
                "--no-write-dir=my lib",
                "--write-dir",
                "b",
                "--no-write-repo",
                "t",
            ]),
            scoped(
                vec![],
                Some(Project),
                vec![
                    Add(Dir, "../lib//a/".into()),
                    Add(Repo, "/Users/sandvault/pat/work/tools".into()),
                    Remove(Dir, "my lib".into()),
                    Add(Dir, "b".into()),
                    Remove(Repo, "t".into()),
                ]
            )
        );
        // And on a new profile.
        assert_eq!(
            p(&[
                "profile",
                "add",
                "new",
                "--native",
                "--write-dir=lib",
                "--write-scope=project"
            ]),
            Ok(Cmd::ProfileAdd {
                name: "new".into(),
                policy: None,
                settings: vec![],
                browser: None,
                toggles: vec![(&NATIVE, true)],
                scope: Some(Project),
                writes: vec![Add(Dir, "lib".into())],
            })
        );
        // A write scope missing or unknown names both.
        for bad in [
            &["profile", "set", "work", "--write-scope"][..],
            &["profile", "add", "new", "--write-scope=", "--native"][..],
            &["profile", "set", "work", "--write-scope=repo"][..],
            &[
                "profile",
                "set",
                "work",
                "--native",
                "--write-scope",
                "project",
            ][..],
        ] {
            let e = refused(bad).unwrap_err();
            assert_eq!(e.0, "indecisive surveyor", "{bad:?}");
            assert!(
                e.1.contains("--write-scope=workspace or --write-scope=project"),
                "{}",
                e.1
            );
        }
        // A path a profile cannot keep.
        let e = refused(&["profile", "set", "work", "--write-dir", "a\tb"]).unwrap_err();
        assert_eq!(e.0, "crumpled bindweed");
        let e = refused(&["profile", "set", "work", "--no-write-repo= x"]).unwrap_err();
        assert_eq!(e.0, "crumpled bindweed");
        assert!(e.1.contains("a space at either end"), "{}", e.1);
        for bad in [
            // A toggle twice, either way.
            &["profile", "set", "work", "--native", "--native"][..],
            &["profile", "set", "work", "--native", "--no-native"][..],
            &["profile", "set", "work", "-D", "--pbcopy=decline"][..],
            // The write scope twice.
            &[
                "profile",
                "set",
                "work",
                "--write-scope=project",
                "--write-scope=project",
            ][..],
            // Gone: --write-scope took their place.
            &["profile", "set", "work", "--write-workspace"][..],
            &["profile", "add", "new", "--no-write-workspace"][..],
            // A path missing, or empty.
            &["profile", "set", "work", "--write-dir"][..],
            &["profile", "set", "work", "--native", "--no-write-dir"][..],
            &["profile", "set", "work", "--write-repo="][..],
            // Not options of a profile.
            &["profile", "set", "work", "--native=yes"][..],
            &["profile", "set", "work", "--pbcopy"][..],
            &["profile", "set", "work", "--write-dirs", "x"][..],
        ] {
            assert!(p(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn profile_settings() {
        let sims = &settings::SIMULATORS;
        assert_eq!(
            p(&["profile", "set", "work", "--simulators=2"]),
            Ok(Cmd::ProfileSet {
                name: "work".into(),
                policy: None,
                settings: vec![(sims, Some(2))],
                browser: None,
                toggles: vec![],
                scope: None,
                writes: vec![],
            })
        );
        assert_eq!(
            p(&[
                "profile",
                "set",
                "work",
                "--simulators",
                "3",
                "--policy=mine"
            ]),
            Ok(Cmd::ProfileSet {
                name: "work".into(),
                policy: Some("mine".into()),
                settings: vec![(sims, Some(3))],
                browser: None,
                toggles: vec![],
                scope: None,
                writes: vec![],
            })
        );
        assert_eq!(
            p(&[
                "profile",
                "add",
                "work",
                "--policy",
                "mine",
                "--simulators=1"
            ]),
            Ok(Cmd::ProfileAdd {
                name: "work".into(),
                policy: Some("mine".into()),
                settings: vec![(sims, Some(1))],
                browser: None,
                toggles: vec![],
                scope: None,
                writes: vec![],
            })
        );
        // Out of range: said with the range.
        let e = p(&["profile", "set", "work", "--simulators=0"]).unwrap_err();
        assert!(
            e.contains("--simulators must be a number from 1 to 16, or default, not '0'"),
            "{e}"
        );
        // The limit of one xcodebuild test run, and back to Xcode's own.
        let tests = &settings::TEST_SIMULATORS;
        assert_eq!(
            p(&["profile", "set", "work", "--test-simulators=1"]),
            Ok(Cmd::ProfileSet {
                name: "work".into(),
                policy: None,
                settings: vec![(tests, Some(1))],
                browser: None,
                toggles: vec![],
                scope: None,
                writes: vec![],
            })
        );
        assert_eq!(
            p(&[
                "profile",
                "add",
                "work",
                "--test-simulators",
                "default",
                "--simulators=2"
            ]),
            Ok(Cmd::ProfileAdd {
                name: "work".into(),
                policy: None,
                settings: vec![(tests, None), (sims, Some(2))],
                browser: None,
                toggles: vec![],
                scope: None,
                writes: vec![],
            })
        );
        for bad in [
            &["profile", "set", "work", "--simulators=17"][..],
            &["profile", "set", "work", "--simulators=two"][..],
            &["profile", "set", "work", "--simulators"][..],
            &["profile", "set", "work", "--simulators="][..],
            &["profile", "set", "work", "--simulators=1", "--simulators=2"][..],
            &["profile", "set", "work", "--policy=a", "--policy=b"][..],
            &["profile", "add", "work", "--simulators=1", "x"][..],
            &["profile", "set", "work", "--test-simulators=0"][..],
            &["profile", "set", "work", "--test-simulators=none"][..],
            &[
                "profile",
                "set",
                "work",
                "--test-simulators=1",
                "--test-simulators=default",
            ][..],
        ] {
            assert!(p(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn policy_commands() {
        assert_eq!(p(&["policy", "list"]), Ok(Cmd::PolicyList(Listed::All)));
        // Bare, it lists.
        assert_eq!(p(&["policy"]), Ok(Cmd::PolicyList(Listed::All)));
        for (word, what) in [
            ("all", Listed::All),
            ("policies", Listed::Policies),
            ("components", Listed::Components),
            // Shortened, as a verb may be.
            ("a", Listed::All),
            ("p", Listed::Policies),
            ("comp", Listed::Components),
        ] {
            assert_eq!(
                p(&["policy", "list", word]),
                Ok(Cmd::PolicyList(what)),
                "{word}"
            );
        }
        assert_eq!(Listed::WORDS.len(), 3);
        for word in Listed::WORDS {
            assert!(Listed::from_word(word).is_some(), "{word}");
        }
        assert_eq!(
            p(&["policy", "show", "mine"]),
            Ok(Cmd::PolicyShow {
                name: "mine".into(),
                expanded: false
            })
        );
        assert_eq!(
            p(&["policy", "show", "mine", "--expanded"]),
            Ok(Cmd::PolicyShow {
                name: "mine".into(),
                expanded: true
            })
        );
        assert_eq!(
            p(&["policy", "check", "mine"]),
            Ok(Cmd::PolicyCheck("mine".into()))
        );
        assert_eq!(
            p(&["policy", "edit", "mine"]),
            Ok(Cmd::PolicyEdit("mine".into()))
        );
        assert_eq!(
            p(&["policy", "new", "mine", "--from", "default"]),
            Ok(Cmd::PolicyNew {
                name: "mine".into(),
                from: Some("default".into())
            })
        );
        assert_eq!(
            p(&["policy", "rename", "a", "b"]),
            Ok(Cmd::PolicyRename {
                old: "a".into(),
                new: "b".into()
            })
        );
        assert_eq!(
            p(&["policy", "new", "mine", "--again"]),
            Ok(Cmd::PolicyNewAgain("mine".into()))
        );
        assert!(p(&["policy", "new", "mine", "--again", "x"]).is_err());
        assert!(p(&["policy", "new", "mine", "--from"]).is_err());
        // `re` could be rename or remove.
        assert!(p(&["policy", "re", "a"]).is_err());
        for bad in [
            &["policy", "bogus"][..],
            &["policy", "list", "x"][..],
            &["policy", "list", "policy-x"][..],
            &["policy", "list", ""][..],
            &["policy", "list", "all", "policies"][..],
            &["policy", "show"][..],
            &["policy", "show", "a", "--exp"][..],
            &["policy", "rename", "a"][..],
            &["policy", "remove"][..],
        ] {
            assert!(p(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn uninstall_removes_profiles_only_when_told_to() {
        assert_eq!(p(&["uninstall"]), Ok(UNINSTALL));
        assert_eq!(
            p(&["uninstall", "--all-profiles"]),
            Ok(Cmd::Uninstall {
                all_profiles: true,
                loss: Loss::Nothing
            })
        );
        // Not shortened, not guessed at, not repeated.
        for bad in [
            &["uninstall", "--all"][..],
            &["uninstall", "--all-p"][..],
            &["uninstall", "all-profiles"][..],
            &["uninstall", "-a"][..],
            &["uninstall", "--all-profiles", "--all-profiles"][..],
            &["uninstall", "--all-profiles", "x"][..],
        ] {
            assert!(p(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn agent_and_browser_verbs() {
        let new = |kind, name: &str, from: Option<&str>| {
            Ok(Cmd::Def(
                kind,
                DefVerb::New {
                    name: name.into(),
                    from: from.map(Into::into),
                },
            ))
        };
        let (agent, browser) = (DefKind::Agent, DefKind::Browser);
        assert_eq!(p(&["agent", "new", "codex"]), new(agent, "codex", None));
        assert_eq!(
            p(&["agent", "new", "mine", "--from", "claude"]),
            new(agent, "mine", Some("claude"))
        );
        assert_eq!(p(&["ag", "n", "codex"]), new(agent, "codex", None));
        // `a` could be agent or audit since audit came.
        assert!(p(&["a", "n", "codex"]).is_err());
        assert_eq!(
            p(&["browser", "new", "lite", "--from", "moli"]),
            new(browser, "lite", Some("moli"))
        );
        assert_eq!(p(&["agent", "list"]), Ok(Cmd::Def(agent, DefVerb::List)));
        // Bare, it lists.
        assert_eq!(p(&["agent"]), Ok(Cmd::Def(agent, DefVerb::List)));
        assert_eq!(p(&["browser"]), Ok(Cmd::Def(browser, DefVerb::List)));
        assert_eq!(p(&["ag"]), Ok(Cmd::Def(agent, DefVerb::List)));
        assert_eq!(p(&["browser", "l"]), Ok(Cmd::Def(browser, DefVerb::List)));
        assert_eq!(
            p(&["browser", "describe", "moli"]),
            Ok(Cmd::Def(browser, DefVerb::Describe("moli".into())))
        );
        assert_eq!(
            p(&["agent", "d", "claude"]),
            Ok(Cmd::Def(agent, DefVerb::Describe("claude".into())))
        );
        // The names are checked where the definition is read or made, not
        // here: the name of a new agent matches no existing one.
        assert_eq!(
            p(&["agent", "new", "Bad Name"]),
            new(agent, "Bad Name", None)
        );
        for bad in [
            &["agent", "bogus"][..],
            &["agent", "new"][..],
            &["agent", "list", "x"][..],
            &["agent", "describe"][..],
            &["agent", "describe", "a", "b"][..],
            &["agent", "new", "a", "b"][..],
            &["agent", "new", "a", "--from"][..],
            &["agent", "new", "a", "--from", "b", "c"][..],
            &["agent", "new", "--from", "b", "a"][..],
            &["browser", "new"][..],
            &["browser", "remove", "x"][..],
        ] {
            assert!(p(bad).is_err(), "{bad:?}");
        }
        assert_eq!(
            p(&["browser", "list", "x"]),
            Err("wrong arguments for sv2 browser list".into())
        );
    }

    #[test]
    fn migrate() {
        let m = |profile: &str, explicit: bool, from: Option<&str>, dry_run: bool| {
            Ok(Cmd::Migrate(crate::migrate::Request {
                profile: profile.into(),
                explicit,
                from: from.map(OsString::from),
                dry_run,
            }))
        };
        assert_eq!(p(&["profile", "migrate"]), m("default", false, None, false));
        assert_eq!(
            p(&["profile", "migrate", "work"]),
            m("work", true, None, false)
        );
        assert_eq!(
            p(&["profile", "migrate", "default"]),
            m("default", true, None, false)
        );
        assert_eq!(
            p(&["profile", "migrate", "--dry-run", "x", "--from", "/a b"]),
            m("x", true, Some("/a b"), true)
        );
        assert_eq!(
            p(&["profile", "mi", "--dry-run"]),
            m("default", false, None, true)
        );
        for bad in [
            &["profile", "migrate", "a", "b"][..],
            &["profile", "migrate", "--from"],
            &["profile", "migrate", "Work"],
            &["profile", "migrate", "--force"],
        ] {
            assert!(p(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn deploy_key() {
        let key = |profile: &str, write: bool| {
            Ok(Cmd::DeployKey {
                profile: profile.into(),
                repo: "octocat/Hello-World".into(),
                write,
            })
        };
        assert_eq!(
            p(&["github", "key", "octocat/Hello-World"]),
            key("default", false)
        );
        assert_eq!(
            p(&["github", "key", "octocat/Hello-World", "--write"]),
            key("default", true)
        );
        assert_eq!(
            p(&[
                "github",
                "key",
                "-p",
                "work",
                "--write",
                "octocat/Hello-World"
            ]),
            key("work", true)
        );
        assert_eq!(
            p(&["github", "key", "octocat/Hello-World", "--profile=work"]),
            key("work", false)
        );
        for bad in [
            &["github", "key"][..],
            &["github", "key", "--write"][..],
            &["github", "key", "a/b", "c/d"][..],
            &["github", "key", "a/b", "--force"][..],
            &["github", "key", "a/b", "-w"][..],
            &["github", "key", "a/b", "-p"][..],
            &["github", "key", "a/b", "-p", "Bad"][..],
        ] {
            assert!(p(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn gh_token() {
        let token = |profile: &str, verb, owner: Option<&str>, days: Option<&str>, open| {
            Ok(Cmd::GhToken {
                profile: profile.into(),
                verb,
                owner: owner.map(Into::into),
                days: days.map(Into::into),
                open_browser: open,
                classic: false,
            })
        };
        // Bare, it only looks; login must be typed.
        assert_eq!(
            p(&["github", "token"]),
            token("default", TokenVerb::Status, None, None, true)
        );
        assert_eq!(
            p(&["github", "token", "-p", "work"]),
            token("work", TokenVerb::Status, None, None, true)
        );
        assert_eq!(
            p(&["github", "token", "login"]),
            token("default", TokenVerb::Login, None, None, true)
        );
        assert_eq!(
            p(&["github", "token", "status", "-p", "work"]),
            token("work", TokenVerb::Status, None, None, true)
        );
        assert_eq!(
            p(&[
                "github",
                "token",
                "--owner",
                "octo-org",
                "--days",
                "30",
                "--no-browser",
                "login"
            ]),
            token(
                "default",
                TokenVerb::Login,
                Some("octo-org"),
                Some("30"),
                false
            )
        );
        assert_eq!(
            p(&["github", "token", "logout"]),
            token("default", TokenVerb::Logout, None, None, true)
        );
        let classic = |profile: &str, open| {
            Ok(Cmd::GhToken {
                profile: profile.into(),
                verb: TokenVerb::Login,
                owner: None,
                days: None,
                open_browser: open,
                classic: true,
            })
        };
        assert_eq!(
            p(&["github", "token", "login", "--classic"]),
            classic("default", true)
        );
        // Not a login unless login is typed.
        assert_eq!(
            p(&["github", "token", "--classic"]),
            Err(
                "--classic is for login, which must be typed: sv2 github token login --classic"
                    .into()
            )
        );
        assert_eq!(
            p(&[
                "github",
                "token",
                "login",
                "--classic",
                "-p",
                "work",
                "--no-browser"
            ]),
            classic("work", false)
        );
        for bad in [
            &["github", "token", "status", "--classic"][..],
            &["github", "token", "logout", "--classic"][..],
            &["github", "token", "--classic", "url"][..],
            &["github", "token", "--classic", "--owner=acme"][..],
            &["github", "token", "--classic", "--days=7"][..],
        ] {
            assert!(p(bad).is_err(), "{bad:?}");
        }
        let url = |repo: Option<&str>, days: Option<&str>| {
            Ok(Cmd::GhTokenUrl {
                repo: repo.map(Into::into),
                days: days.map(Into::into),
            })
        };
        assert_eq!(p(&["github", "token", "url"]), url(None, None));
        assert_eq!(
            p(&["github", "token", "url", "a/b"]),
            url(Some("a/b"), None)
        );
        assert_eq!(
            p(&["github", "token", "--days", "30", "url", "a/b"]),
            url(Some("a/b"), Some("30"))
        );
        assert_eq!(
            p(&["github", "token", "url", "a/b", "--days", "30"]),
            url(Some("a/b"), Some("30"))
        );
        // The form does not depend on the profile.
        assert_eq!(
            p(&["github", "token", "-p", "work", "url"]),
            url(None, None)
        );
        for bad in [
            &["github", "token", "url", "a/b", "c/d"][..],
            &["github", "token", "url", "-x"][..],
            &["github", "token", "login", "url"][..],
            &["github", "token", "--owner", "o", "url", "a/b"][..],
            &["github", "token", "--no-browser", "url"][..],
            &["github", "token", "revoke"][..],
            &["github", "token", "login", "status"][..],
            &["github", "token", "--owner"][..],
            &["github", "token", "--days"][..],
            &["github", "token", "--token", "x"][..],
        ] {
            assert!(p(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn repo() {
        use crate::repos::Verb;
        let repo = |profile: &str, verb| {
            Ok(Cmd::Repo {
                profile: profile.into(),
                verb,
            })
        };
        let remove = |loss| Verb::Remove {
            name: "app".into(),
            loss,
        };
        assert_eq!(p(&["repo"]), repo("default", Verb::List));
        assert_eq!(p(&["repo", "list", "-p", "work"]), repo("work", Verb::List));
        assert_eq!(p(&["-p", "work", "repo"]), repo("work", Verb::List));
        let clone = |dir: Option<&str>| Verb::Clone {
            name: "app".into(),
            dir: dir.map(PathBuf::from),
        };
        assert_eq!(p(&["repo", "clone", "app"]), repo("default", clone(None)));
        assert_eq!(
            p(&["repo", "clone", "app", "a dir"]),
            repo("default", clone(Some("a dir")))
        );
        assert_eq!(
            p(&["repo", "remove", "app"]),
            repo("default", remove(Loss::Nothing))
        );
        assert_eq!(
            p(&["repo", "remove", "--discard-ignored", "app"]),
            repo("default", remove(Loss::Ignored))
        );
        // The one that loses more wins.
        assert_eq!(
            p(&["repo", "remove", "app", "--force", "--discard-ignored"]),
            repo("default", remove(Loss::Everything))
        );
        // It deletes: written in full, and only with a name.
        for bad in [
            &["repo", "rem", "app"][..],
            &["repo", "remove"],
            &["repo", "remove", "a", "b"],
            &["repo", "remove", "--other", "a"],
            &["repo", "list", "--force"],
            &["repo", "clone", "--force", "a", "b"],
            &["repo", "clone", "a", "--force"],
            &["uninstall", "--force"],
        ] {
            assert!(p(bad).is_err(), "{bad:?}");
        }
        assert_eq!(
            p(&["profile", "remove", "work", "--force"]),
            Ok(Cmd::ProfileRemove("work".into(), Loss::Everything))
        );
        assert_eq!(
            p(&["uninstall", "--all-profiles", "--discard-ignored"]),
            Ok(Cmd::Uninstall {
                all_profiles: true,
                loss: Loss::Ignored
            })
        );
    }

    #[test]
    fn clipboard() {
        let clip = |profile: &str, verb| {
            Ok(Cmd::Clipboard {
                profile: profile.into(),
                verb,
            })
        };
        assert_eq!(
            p(&["clipboard", "copy"]),
            clip("default", ClipboardVerb::Copy)
        );
        assert_eq!(
            p(&["clipboard", "paste", "-p", "work"]),
            clip("work", ClipboardVerb::Paste { force: false })
        );
        for forced in [
            &["clipboard", "paste", "--force"][..],
            &["clipboard", "--force", "paste"],
        ] {
            assert_eq!(
                p(forced),
                clip("default", ClipboardVerb::Paste { force: true })
            );
        }
        assert_eq!(
            p(&["clip", "--profile=work", "copy"]),
            clip("work", ClipboardVerb::Copy)
        );
        for bad in [
            &["clipboard"][..],
            &["clipboard", "in"][..],
            &["clipboard", "copy", "paste"][..],
            &["clipboard", "copy", "--force"][..],
            &["clipboard", "paste", "--force", "--force"][..],
            &["clipboard", "paste", "-f"][..],
            &["clipboard", "-p", "Bad", "copy"][..],
        ] {
            assert!(p(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn subcommand_arity() {
        for bad in [
            &["install", "x"][..],
            &["uninstall", "--all"][..],
            &["host", "user"][..],
            &["host", "user", "allow"][..],
            &["host", "user", "allow", "a", "b"][..],
            &["host", "user", "list"][..],
            &["profile", "bogus"][..],
            &["profile", "add"][..],
            &["profile", "list", "x"][..],
            &["profile", "repair"][..],
            &["profile", "repair", "a", "b"][..],
            &["repair"][..],
            &["repair", "a", "b"][..],
        ] {
            assert!(p(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn run_and_shorthand_are_the_same() {
        assert_eq!(p(&["run", "shell"]), Ok(run("default", &[])));
        assert_eq!(p(&["shell"]), Ok(run("default", &[])));
        assert_eq!(
            p(&["run", "--profile", "work", "shell"]),
            Ok(run("work", &[]))
        );
        assert_eq!(p(&["--profile", "work", "shell"]), Ok(run("work", &[])));
        assert_eq!(p(&["--profile=work", "shell"]), Ok(run("work", &[])));
    }

    /// -b=NAME and --browser=NAME are parsed, whatever follows `=`, so
    /// that `run` refuses them naming the profile; bare, they are refused
    /// here.
    #[test]
    fn a_browser_is_an_option_before_the_agent() {
        let with = |browser: &str| Cmd::Run {
            profile: "default".into(),
            native: false,
            browser: Some(browser.into()),
            ios: false,
            pbcopy_decline: false,
            audit_off: false,
            writes: Writes::default(),
            agent: "shell".into(),
            args: vec![],
        };
        assert_eq!(p(&["-b=moli", "shell"]), Ok(with("moli")));
        assert_eq!(
            p(&["run", "--browser=lightpanda", "s"]),
            Ok(with("lightpanda"))
        );
        assert_eq!(p(&["-b=moli", "-b=chrome", "shell"]), Ok(with("chrome")));
        for odd in ["", "Chrome", "../x", "a b"] {
            assert_eq!(p(&[&format!("-b={odd}"), "shell"]), Ok(with(odd)));
        }
        // Bare, it does not take the next word.
        for bare in ["-b", "--browser"] {
            let e = p(&[bare, "chrome", "shell"]).unwrap_err();
            assert!(
                e.starts_with(&format!("{bare} is gone: a profile now has a browser")),
                "{e}"
            );
        }
        assert!(p(&["shell", "-b"]).is_ok());
        // The old options are gone.
        for gone in [
            "--chrome",
            "--lightpanda",
            "--moli",
            "--browsers=chrome",
            "-bchrome",
        ] {
            assert!(p(&[gone, "shell"]).is_err(), "{gone}");
        }
        // After the agent it is the agent's.
        assert_eq!(p(&["shell", "-b=x"]), Ok(run("default", &["-b=x"])));
    }

    #[test]
    fn ios_is_an_option_before_the_agent() {
        let with = |browser: Option<&str>| Cmd::Run {
            profile: "default".into(),
            native: false,
            browser: browser.map(Into::into),
            ios: true,
            pbcopy_decline: false,
            audit_off: false,
            writes: Writes::default(),
            agent: "shell".into(),
            args: vec![],
        };
        assert_eq!(p(&["--ios", "shell"]), Ok(with(None)));
        assert_eq!(p(&["run", "--ios", "--ios", "s"]), Ok(with(None)));
        // With a browser, in either order.
        assert_eq!(
            p(&["--ios", "-b=chrome", "shell"]),
            Ok(with(Some("chrome")))
        );
        assert_eq!(
            p(&["--browser=lightpanda", "--ios", "shell"]),
            Ok(with(Some("lightpanda")))
        );
        // After the agent it is the agent's; it is not shortened, takes
        // no value, and has no short form (v1's -i).
        assert_eq!(p(&["shell", "--ios"]), Ok(run("default", &["--ios"])));
        for bad in ["--io", "--ios=yes", "-i", "--ios-gui"] {
            assert!(p(&[bad, "shell"]).is_err(), "{bad}");
        }
    }

    #[test]
    fn writes_are_options_before_the_agent() {
        use settings::WriteScope::*;
        let with = |dirs: &[&str], repos: &[&str], scope| Cmd::Run {
            profile: "default".into(),
            native: false,
            browser: None,
            ios: false,
            pbcopy_decline: false,
            audit_off: false,
            writes: Writes {
                scope,
                dirs: os(dirs),
                repos: os(repos),
            },
            agent: "shell".into(),
            args: vec![],
        };
        assert_eq!(
            p(&["--write-dir", "a b", "shell"]),
            Ok(with(&["a b"], &[], None))
        );
        assert_eq!(
            p(&["--write-dir=../x", "shell"]),
            Ok(with(&["../x"], &[], None))
        );
        assert_eq!(
            p(&["--write-repo", "../lib", "--write-repo=/r", "shell"]),
            Ok(with(&[], &["../lib", "/r"], None))
        );
        // Repeatable, in the order written.
        assert_eq!(
            p(&[
                "run",
                "--write-dir",
                "/a",
                "--write-repo",
                "c",
                "--write-dir=b",
                "s"
            ]),
            Ok(with(&["/a", "b"], &["c"], None))
        );
        assert_eq!(
            p(&["--write-scope=workspace", "shell"]),
            Ok(with(&[], &[], Some(Workspace)))
        );
        assert_eq!(
            p(&["--write-scope=project", "--write-dir", "x", "shell"]),
            Ok(with(&["x"], &[], Some(Project)))
        );
        assert_eq!(
            p(&["-p", "default", "run", "--write-scope=project", "shell"]),
            Ok(with(&[], &[], Some(Project)))
        );
        // Missing, unknown or twice: refused, naming both.
        let refused = |v: &[&str]| {
            parse(&os(v), &["shell"])
                .map_err(|e| (e.error.obelus(), e.error.message().to_string()))
                .unwrap_err()
        };
        for bad in [
            &["--write-scope", "shell"][..],
            &["--write-scope=", "shell"][..],
            &["--write-scope=repo", "shell"][..],
            &["run", "--write-scope=Workspace", "shell"][..],
        ] {
            let (obelus, message) = refused(bad);
            assert_eq!(obelus, "wobbly theodolite", "{bad:?}");
            assert!(
                message.contains("--write-scope=workspace or --write-scope=project"),
                "{message}"
            );
        }
        assert_eq!(
            refused(&["--write-scope=project", "--write-scope=workspace", "shell"]).0,
            "doubtful cartographer"
        );
        // After the agent they are the agent's.
        assert_eq!(
            p(&["shell", "--write-dir", "x"]),
            Ok(run("default", &["--write-dir", "x"]))
        );
        for bad in [
            &["--write-dir"][..],
            &["--write-repo"][..],
            &["--write-dir=", "shell"][..],
            &["--write-repo=", "shell"][..],
            &["--write-dirs", "x", "shell"][..],
            &["--write-repository=x", "shell"][..],
            // Gone: --write-scope took their place.
            &["--write-workspace", "shell"][..],
            &["--no-write-workspace", "shell"][..],
            &["--write-workspace=yes", "shell"][..],
            &["--write-work", "shell"][..],
            // --allow-write is gone: --write-dir took its place.
            &["--allow-write", "x", "shell"][..],
            &["--allow-write=x", "shell"][..],
        ] {
            assert!(p(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn pbcopy_decline_is_an_option_before_the_agent() {
        let with = |profile: &str| Cmd::Run {
            profile: profile.into(),
            native: false,
            browser: None,
            ios: false,
            pbcopy_decline: true,
            audit_off: false,
            writes: Writes::default(),
            agent: "shell".into(),
            args: vec![],
        };
        assert_eq!(p(&["--pbcopy=decline", "shell"]), Ok(with("default")));
        assert_eq!(p(&["-D", "shell"]), Ok(with("default")));
        assert_eq!(
            p(&["run", "-D", "--pbcopy=decline", "s"]),
            Ok(with("default"))
        );
        assert_eq!(p(&["-p", "work", "-D", "s"]), Ok(with("work")));
        // After the agent it is the agent's; it is not shortened and
        // takes no value.
        assert_eq!(p(&["shell", "-D"]), Ok(run("default", &["-D"])));
        for bad in [
            "--pbcopy",
            "--pbcopy=",
            "--pbcopy=copy",
            "--pbcopy=d",
            "--pbcopy-decline",
            "--clipboard=copy",
            "--clipboard",
            "-D=decline",
            "-C",
            "-c",
            "--osc52",
        ] {
            assert!(p(&[bad, "shell"]).is_err(), "{bad}");
        }
        assert_eq!(
            p(&["--pbcopy", "shell"]),
            Err("--pbcopy takes its mode after '=': --pbcopy=decline".into())
        );
        assert_eq!(
            p(&["--pbcopy=copy", "shell"]),
            Err("unknown pbcopy mode 'copy': the only one is decline".into())
        );
    }

    #[test]
    fn audit_off_is_an_option_before_the_agent() {
        let with = |profile: &str, agent: &str| Cmd::Run {
            profile: profile.into(),
            native: false,
            browser: None,
            ios: false,
            pbcopy_decline: false,
            audit_off: true,
            writes: Writes::default(),
            agent: agent.into(),
            args: vec![],
        };
        assert_eq!(
            p(&["--audit-recorder=off", "shell"]),
            Ok(with("default", "shell"))
        );
        assert_eq!(
            p(&["run", "--audit-recorder=off", "-p", "work", "s"]),
            Ok(with("work", "shell"))
        );
        assert_eq!(
            p(&["-p", "work", "run", "--audit-recorder=off", "shell"]),
            Ok(with("work", "shell"))
        );
        // After the agent it is the agent's.
        assert_eq!(
            p(&["shell", "--audit-recorder=off"]),
            Ok(run("default", &["--audit-recorder=off"]))
        );
        let refused = |v: &[&str]| {
            let e = parse(&os(v), &["shell"]).unwrap_err();
            (e.error.obelus().to_string(), text(&e))
        };
        assert_eq!(
            refused(&["--audit-recorder", "shell"]),
            (
                "sleepy gondolier".into(),
                "--audit-recorder takes its setting after '=': --audit-recorder=off".into()
            )
        );
        // On is the default: the command line has nothing to turn on.
        assert_eq!(
            refused(&["--audit-recorder=on", "shell"]),
            (
                "truant metronome".into(),
                "sv2 run takes only --audit-recorder=off: the recorder is on unless the profile keeps it off, which sv2 profile set PROFILE --audit-recorder=on undoes".into()
            )
        );
        for bad in [
            "--audit-recorder=",
            "--audit-recorder=no",
            "--audit-recorder=OFF",
        ] {
            assert_eq!(refused(&[bad, "shell"]).0, "wistful chronicler", "{bad}");
        }
        for bad in ["--no-audit-recorder", "--audit-off", "-A"] {
            assert!(p(&[bad, "shell"]).is_err(), "{bad}");
        }
        // Only sv2 run takes it.
        assert_eq!(
            text(&parse(&os(&["--audit-recorder=off", "audit"]), &["shell"]).unwrap_err()),
            "--audit-recorder is not an option of sv2 audit"
        );
    }

    #[test]
    fn native_is_an_option_before_the_agent() {
        // shell has nothing to install, so another agent.
        let p = |v: &[&str]| parse(&os(v), &["shell", "claude"]).map_err(|e| text(&e));
        let native = |profile: &str| Cmd::Run {
            profile: profile.into(),
            native: true,
            browser: None,
            ios: false,
            pbcopy_decline: false,
            audit_off: false,
            writes: Writes::default(),
            agent: "claude".into(),
            args: vec![],
        };
        assert_eq!(p(&["run", "--native", "claude"]), Ok(native("default")));
        assert_eq!(p(&["--native", "claude"]), Ok(native("default")));
        assert_eq!(p(&["--native", "-p", "work", "cla"]), Ok(native("work")));
        assert_eq!(p(&["-p", "work", "--native", "cla"]), Ok(native("work")));
        // After the agent it is the agent's argument.
        assert_eq!(p(&["shell", "--native"]), Ok(run("default", &["--native"])));
        // It is not shortened, and takes no value.
        assert!(p(&["--nat", "claude"]).is_err());
        assert!(p(&["--native=yes", "claude"]).is_err());
    }

    #[test]
    fn everything_after_the_agent_is_passed_unchanged() {
        let args = ["--profile", "x", "--", "-h", "install", "a b", "$HOME", ""];
        let mut line = vec!["shell"];
        line.extend(args);
        assert_eq!(p(&line), Ok(run("default", &args)));
        let mut line = vec!["run", "--profile", "work", "shell"];
        line.extend(args);
        assert_eq!(p(&line), Ok(run("work", &args)));
    }

    #[test]
    fn options_only_before_the_agent() {
        assert!(p(&["run", "--bogus", "shell"]).is_err());
        assert!(p(&["--no-sandbox", "shell"]).is_err());
        assert!(p(&["run", "--profile"]).is_err());
        assert!(p(&["run", "--profile", "work"]).is_err());
        assert!(p(&["run"]).is_err());
        for bad in ["Work", "a-b", "", "../x", "abcdefghijklmnopq"] {
            assert!(p(&["run", "--profile", bad, "shell"]).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn unknown_names_are_errors_and_never_run() {
        let err = p(&["claude"]).unwrap_err();
        assert!(err.contains("unknown command or agent"), "{err}");
        assert!(p(&["run", "claude"]).is_err());
        assert!(p(&["/bin/sh"]).is_err());
        assert!(p(&["run", "/bin/sh"]).is_err());
        assert!(p(&["run", "../shell"]).is_err());
    }

    /// An agent named like a subcommand cannot change what the subcommand
    /// does; it is reachable only through `sv2 run NAME`.
    #[test]
    fn subcommands_win_over_agents() {
        let everything = SUBCOMMANDS;
        assert_eq!(parse(&os(&["install"]), everything), Ok(Cmd::Install));
        assert_eq!(parse(&os(&["uninstall"]), everything), Ok(UNINSTALL));
        assert_eq!(parse(&os(&["doctor"]), everything), Ok(Cmd::Doctor));
        assert_eq!(
            parse(&os(&["run", "host"]), everything),
            Ok(run_agent("host"))
        );
        for name in SUBCOMMANDS {
            assert!(
                !matches!(parse(&os(&[name]), everything), Ok(Cmd::Run { .. })),
                "{name} was treated as an agent"
            );
        }
        // Nor does a prefix reach the agent past the subcommand.
        assert_eq!(parse(&os(&["ins"]), everything), Ok(Cmd::Install));
        assert!(parse(&os(&["gi", "k", "a/b"]), everything).is_ok());
    }

    #[test]
    fn a_prefix_that_fits_one_name_is_that_name() {
        for short in ["s", "sh", "she", "shel", "shell"] {
            assert_eq!(p(&[short]), Ok(run("default", &[])), "{short}");
            assert_eq!(p(&["run", short]), Ok(run("default", &[])), "{short}");
            assert_eq!(p(&["ru", "-p", "work", short]), Ok(run("work", &[])));
            assert_eq!(p(&["-p", "work", short]), Ok(run("work", &[])));
        }
        // What follows the agent is still passed unchanged.
        assert_eq!(p(&["s", "s", "ru"]), Ok(run("default", &["s", "ru"])));
        assert_eq!(p(&["i"]), Ok(Cmd::Install));
        assert_eq!(p(&["hel"]), Ok(Cmd::Help(Topic::Short)));
        assert_eq!(p(&["do"]), Ok(Cmd::Doctor));
        assert_eq!(p(&["repa", "x"]), Ok(Cmd::Repair("x".into())));
        assert!(p(&["pr", "m"]).is_ok());
        assert_eq!(
            p(&["ho", "us", "a", "sam"]),
            Ok(Cmd::UserAllow("sam".into()))
        );
        assert_eq!(
            p(&["ho", "us", "d", "sam"]),
            Ok(Cmd::UserDeny("sam".into()))
        );
        assert!(p(&["g", "t", "status"]).is_ok());
        assert_eq!(
            p(&["pr", "a", "work"]),
            Ok(Cmd::ProfileAdd {
                name: "work".into(),
                policy: None,
                settings: vec![],
                browser: None,
                toggles: vec![],
                scope: None,
                writes: vec![],
            })
        );
        assert_eq!(p(&["pr", "l"]), Ok(Cmd::ProfileList));
        assert_eq!(p(&["po", "l"]), Ok(Cmd::PolicyList(Listed::All)));
        // Arity is checked as for the whole word.
        assert!(p(&["i", "x"]).is_err());
        assert!(p(&["pr", "l", "x"]).is_err());
        // Not a prefix: a longer word, another case, the empty word.
        for bad in ["shells", "S", "", "hell"] {
            assert!(p(&[bad]).is_err(), "{bad:?}");
            assert!(p(&["run", bad]).is_err(), "{bad:?}");
        }
        assert!(p(&["profile", ""]).is_err());
    }

    #[test]
    fn an_ambiguous_prefix_runs_nothing() {
        let err = p(&["h"]).unwrap_err();
        assert_eq!(err, "'h' is ambiguous: it could be host, help");
        let err = p(&["r", "x"]).unwrap_err();
        assert_eq!(err, "'r' is ambiguous: it could be run, repo, repair");
        // Among agents, and between an agent and a subcommand.
        let agents = &["shell", "shout", "pi", "sh"][..];
        let err = text(&parse(&os(&["s"]), agents).unwrap_err());
        assert_eq!(err, "'s' is ambiguous: it could be shell, shout, sh");
        assert_eq!(parse(&os(&["run", "sho"]), agents), Ok(run_agent("shout")));
        let err = text(&parse(&os(&["p", "list"]), agents).unwrap_err());
        assert_eq!(err, "'p' is ambiguous: it could be profile, policy, pi");
        // After `run` only an agent can follow; after options, as without.
        assert_eq!(parse(&os(&["run", "p"]), agents), Ok(run_agent("pi")));
        let err = text(&parse(&os(&["-p", "work", "p"]), agents).unwrap_err());
        assert_eq!(err, "'p' is ambiguous: it could be profile, policy, pi");
        // A whole name is itself, though longer names start with it.
        assert_eq!(parse(&os(&["sh"]), agents), Ok(run_agent("sh")));
        assert_eq!(parse(&os(&["pi"]), agents), Ok(run_agent("pi")));
        // An agent named like a subcommand is one name, not two.
        assert_eq!(parse(&os(&["ins"]), &["install"]), Ok(Cmd::Install));
    }

    #[test]
    fn commands_that_delete_are_written_in_full() {
        for short in ["un", "unin", "uninstal"] {
            let err = p(&[short]).unwrap_err();
            assert!(
                err.contains("'uninstall', which must be written in full"),
                "{err}"
            );
        }
        for short in ["rem", "remov"] {
            let err = p(&["profile", short, "work"]).unwrap_err();
            assert!(
                err.contains("'remove', which must be written in full"),
                "{err}"
            );
        }
        assert_eq!(p(&["uninstall"]), Ok(UNINSTALL));
        assert_eq!(
            p(&["pr", "remove", "work"]),
            Ok(Cmd::ProfileRemove("work".into(), Loss::Nothing))
        );
        for short in ["rem", "remov"] {
            let err = p(&["policy", short, "mine"]).unwrap_err();
            assert!(
                err.contains("'remove', which must be written in full"),
                "{err}"
            );
        }
        assert_eq!(
            p(&["policy", "remove", "mine"]),
            Ok(Cmd::PolicyRemove("mine".into()))
        );
        // An agent named `remove` is spelled out too: the list of
        // such words is one list, whatever the word names.
        assert!(parse(&os(&["run", "rem"]), &["remove"]).is_err());
        assert_eq!(
            parse(&os(&["run", "remove"]), &["remove"]),
            Ok(run_agent("remove"))
        );
    }

    fn help(topic: Topic) -> Result<Cmd, String> {
        Ok(Cmd::Help(topic))
    }

    #[test]
    fn help_topics() {
        use Topic::*;
        for v in [&[][..], &["-h"], &["--help"], &["help"], &["help", "help"]] {
            assert_eq!(p(v), help(Short), "{v:?}");
        }
        assert_eq!(p(&["help", "all"]), help(All));
        assert_eq!(p(&["help", "examples"]), help(Examples));
        // Shortened as a command is.
        assert_eq!(p(&["help", "ex"]), help(Examples));
        assert_eq!(p(&["help", "pol"]), help(Command("policy")));
        assert_eq!(p(&["help", "run"]), help(Command("run")));
        // An agent's page is the page of run.
        assert_eq!(p(&["help", "shell"]), help(Command("run")));
        for c in SUBCOMMANDS.iter().filter(|c| **c != "help") {
            assert_eq!(p(&["help", c]), help(Command(c)), "{c}");
        }
        // A verb with a page of its own has it, shortened or not; one
        // without has its command's.
        for page in PAGES {
            let words: Vec<&str> = page.split(' ').collect();
            assert_eq!(p(&["help", words[0], words[1]]), help(Command(page)));
        }
        assert_eq!(p(&["help", "ho", "us"]), help(Command("host user")));
        assert_eq!(p(&["help", "github", "t"]), help(Command("github token")));
        assert_eq!(p(&["help", "profile", "add"]), help(Command("profile")));
        assert_eq!(p(&["help", "policy", "show"]), help(Command("policy")));
        assert_eq!(p(&["help", "host", "zzz"]), help(Command("host")));
        // A verb after what has none, or after an old name.
        assert!(p(&["help", "run", "x"]).is_err());
        assert!(p(&["help", "shell", "x"]).is_err());
        assert!(p(&["help", "doctor", "x"]).is_err());
        assert!(p(&["help", "migrate", "x"]).is_err());
        assert!(p(&["help", "host", "user", "allow"]).is_err());
        // An old name, in full, is its new page; never a prefix of one.
        for (old, new) in MOVED {
            assert_eq!(p(&["help", old]), help(Command(new)), "{old}");
        }
        assert!(p(&["help", "mig"]).is_err());
        // A topic that is none, two topics, an ambiguous one.
        let e = parse(&os(&["help", "zzz"]), &["shell"]).unwrap_err();
        assert_eq!(text(&e), "no help for 'zzz'");
        assert!(e.more && !e.usage.is_empty());
        assert!(p(&["help", "all", "x"]).is_err());
        assert!(p(&["help", "a"]).is_err(), "all or agent");
        let e = parse(&os(&["help", "polcy"]), &["shell"]).unwrap_err();
        assert_eq!(e.suggestion.as_deref(), Some("policy"));
    }

    #[test]
    fn command_help_is_the_commands_page_but_an_agents_is_the_agents() {
        use Topic::Command;
        for c in SUBCOMMANDS.iter().filter(|c| !["help", "run"].contains(c)) {
            assert_eq!(p(&[c, "--help"]), help(Command(c)), "{c}");
            assert_eq!(p(&[c, "-h"]), help(Command(c)), "{c}");
        }
        assert_eq!(p(&["policy", "show", "--help"]), help(Command("policy")));
        // A verb with a page of its own.
        for page in PAGES {
            let words: Vec<&str> = page.split(' ').collect();
            assert_eq!(p(&[words[0], words[1], "--help"]), help(Command(page)));
        }
        assert_eq!(
            p(&["host", "user", "allow", "-h"]),
            help(Command("host user"))
        );
        assert_eq!(
            p(&["gi", "t", "login", "--help"]),
            help(Command("github token"))
        );
        assert_eq!(p(&["profile", "add", "--help"]), help(Command("profile")));
        assert_eq!(
            p(&["clipboard", "-p=work", "--help"]),
            help(Command("clipboard"))
        );
        // run reads its own options; after the agent it is the agent's.
        assert_eq!(p(&["run", "--help"]), help(Command("run")));
        assert_eq!(p(&["-p=work", "--help"]), help(Command("run")));
        assert_eq!(p(&["shell", "--help"]), Ok(run("default", &["--help"])));
        assert_eq!(p(&["run", "shell", "-h"]), Ok(run("default", &["-h"])));
    }

    #[test]
    fn a_profile_with_equals_like_the_other_options() {
        assert_eq!(p(&["-p=work", "shell"]), Ok(run("work", &[])));
        assert_eq!(p(&["run", "-p=work", "shell"]), Ok(run("work", &[])));
        assert_eq!(
            p(&["clipboard", "-p=work", "copy"]),
            Ok(Cmd::Clipboard {
                profile: "work".into(),
                verb: ClipboardVerb::Copy
            })
        );
        assert_eq!(
            p(&["github", "key", "-p=work", "a/b"]),
            Ok(Cmd::DeployKey {
                profile: "work".into(),
                repo: "a/b".into(),
                write: false
            })
        );
        assert!(p(&["-p=Bad", "shell"]).is_err());
        assert!(p(&["-p=", "shell"]).is_err());
        assert!(p(&["clipboard", "-p=", "copy"]).is_err());
    }

    fn warnings(v: &[&str]) -> (Vec<OsString>, bool) {
        take_policy_warnings(os(v))
    }

    /// `--no-policy-warnings` is taken out before the command, after a
    /// first `run`, and anywhere in `sv2 profile`; never from an agent's
    /// words.
    #[test]
    fn policy_warnings_are_taken_where_sv2_reads_options() {
        let n = "--no-policy-warnings";
        assert_eq!(
            warnings(&["profile", "list"]),
            (os(&["profile", "list"]), true)
        );
        assert_eq!(warnings(&[]), (os(&[]), true));
        assert_eq!(
            warnings(&[n, "profile", "set", "work", "--policy", "x"]),
            (os(&["profile", "set", "work", "--policy", "x"]), false)
        );
        assert_eq!(
            warnings(&["profile", "set", "work", "--policy", "x", n]),
            (os(&["profile", "set", "work", "--policy", "x"]), false)
        );
        assert_eq!(
            warnings(&["profile", "add", n, "work"]),
            (os(&["profile", "add", "work"]), false)
        );
        // With the profile's name after -p, which is not the command.
        assert_eq!(
            warnings(&["-p", "work", n, "shell"]),
            (os(&["-p", "work", "shell"]), false)
        );
        assert_eq!(
            warnings(&["-p", "profile", n, "shell"]),
            (os(&["-p", "profile", "shell"]), false)
        );
        assert_eq!(
            warnings(&["run", n, "-D", "shell"]),
            (os(&["run", "-D", "shell"]), false)
        );
        // An agent's words are the agent's, as are another command's.
        assert_eq!(warnings(&["claude", n]), (os(&["claude", n]), true));
        assert_eq!(
            warnings(&["run", "shell", n]),
            (os(&["run", "shell", n]), true)
        );
        assert_eq!(
            warnings(&["policy", "show", n]),
            (os(&["policy", "show", n]), true)
        );
        // What is left parses as without it.
        let (rest, on) = warnings(&[n, "profile", "set", "work", "--policy=x", n]);
        assert!(!on);
        assert_eq!(
            parse(&rest, &["shell"]).map_err(|e| text(&e)),
            parse(&os(&["profile", "set", "work", "--policy=x"]), &["shell"]).map_err(|e| text(&e))
        );
    }

    fn color(v: &[&str]) -> Result<(Vec<OsString>, When), String> {
        take_color(&os(v)).map_err(|e| text(&e))
    }

    #[test]
    fn color_is_taken_from_before_the_command() {
        assert_eq!(color(&["--help"]), Ok((os(&["--help"]), When::Auto)));
        assert_eq!(
            color(&["--color=never", "help", "all"]),
            Ok((os(&["help", "all"]), When::Never))
        );
        assert_eq!(
            color(&["-p", "work", "--color=always", "claude", "--color=never"]),
            Ok((os(&["-p", "work", "claude", "--color=never"]), When::Always))
        );
        assert_eq!(
            color(&["run", "--color=always", "-D", "shell"]),
            Ok((os(&["run", "-D", "shell"]), When::Always))
        );
        // The last one wins.
        assert_eq!(
            color(&["--color=always", "--color=auto"]),
            Ok((os(&[]), When::Auto))
        );
        // After a command it is the command's (and an error there).
        assert_eq!(
            color(&["policy", "--color=never", "list"]),
            Ok((os(&["policy", "--color=never", "list"]), When::Auto))
        );
        assert_eq!(
            color(&["--color", "never"]),
            Err("--color takes its mode after '=': --color=WHEN".into())
        );
        assert_eq!(
            color(&["--color=sometimes"]),
            Err("unknown color mode 'sometimes': use auto, always, never".into())
        );
    }

    #[test]
    fn a_mistake_says_what_is_wrong_and_shows_the_usage() {
        let e = |v: &[&str]| parse(&os(v), &["shell", "claude"]).unwrap_err();
        let wrong = e(&["clipboard"]);
        assert_eq!(text(&wrong), "sv2 clipboard needs a subcommand");
        assert_eq!((wrong.command, wrong.more), (Some("clipboard"), true));
        assert_eq!(
            text(&e(&["policy", "shw", "x"])),
            "unknown subcommand 'shw' for sv2 policy"
        );
        // Nothing after the subcommand: what it needs, and only its usage.
        let missing = e(&["pol", "sh"]);
        assert_eq!(text(&missing), "sv2 policy show needs a policy name");
        assert_eq!(missing.usage, ["sv2 policy show NAME [--expanded]"]);
        assert_eq!((missing.command, missing.more), (Some("policy"), true));
        let missing = e(&["profile", "add"]);
        assert_eq!(text(&missing), "sv2 profile add needs a profile name");
        assert_eq!(
            missing.usage,
            ["sv2 profile add NAME [--policy=POLICY] [SETTING]..."]
        );
        assert_eq!(
            text(&e(&["profile", "remove", "a", "b"])),
            "wrong arguments for sv2 profile remove"
        );
        assert_eq!(
            e(&["profile", "remove", "a", "b"]).usage,
            ["sv2 profile remove NAME [--discard-ignored|--force]"]
        );
        assert_eq!(
            text(&e(&["install", "x"])),
            "wrong arguments for sv2 install"
        );
        assert_eq!(text(&e(&["repair"])), "sv2 repair needs arguments");
        assert_eq!(e(&["repair"]).command, Some("repair"));
        assert_eq!(e(&["profile", "repair"]).command, Some("repair"));
        assert_eq!(text(&e(&["host"])), "sv2 host needs a subcommand");
        assert_eq!(
            text(&e(&["host", "user", "allow"])),
            "sv2 host user allow needs a user name"
        );
        assert_eq!(e(&["host", "user", "x"]).command, Some("host user"));
        assert_eq!(
            text(&e(&["github", "x"])),
            "unknown subcommand 'x' for sv2 github"
        );
        // An unknown name, with the nearest one there is.
        let unknown = e(&["cluade"]);
        assert_eq!(text(&unknown), "unknown command or agent 'cluade'");
        assert_eq!(unknown.suggestion.as_deref(), Some("claude"));
        assert_eq!((unknown.command, unknown.more), (None, true));
        assert_eq!(e(&["xyzzy"]).suggestion, None);
        let agent = e(&["run", "shelx"]);
        assert_eq!(text(&agent), "unknown agent 'shelx'");
        assert_eq!(agent.suggestion.as_deref(), Some("shell"));
        // -b without '=' names the command that sets a browser, and the
        // browsers.
        let b = e(&["-b", "chrome", "shell"]);
        assert!(b.browsers && !b.more && b.usage.len() == 1, "{b:?}");
    }

    /// The options of `run` may come before a command too; it takes those
    /// it has, and the profile once.
    #[test]
    fn options_before_a_command() {
        let p = |v: &[&str]| parse(&os(v), &["shell", "claude"]).map_err(|e| text(&e));
        let token = |profile: &str| Cmd::GhToken {
            profile: profile.into(),
            verb: TokenVerb::Status,
            owner: None,
            days: None,
            open_browser: true,
            classic: false,
        };
        assert_eq!(
            p(&["-p", "iostest", "github", "token"]),
            Ok(token("iostest"))
        );
        assert_eq!(p(&["--profile=work", "gi", "t"]), Ok(token("work")));
        assert_eq!(p(&["-p=work", "github", "token"]), Ok(token("work")));
        assert_eq!(
            p(&["-p", "work", "github", "key", "a/b", "--write"]),
            Ok(Cmd::DeployKey {
                profile: "work".into(),
                repo: "a/b".into(),
                write: true
            })
        );
        assert_eq!(
            p(&["-p", "work", "clipboard", "paste", "--force"]),
            Ok(Cmd::Clipboard {
                profile: "work".into(),
                verb: ClipboardVerb::Paste { force: true }
            })
        );
        // Run takes them all, before `run` and after it.
        assert_eq!(
            p(&["-p", "work", "run", "--native", "claude", "x"]),
            Ok(Cmd::Run {
                profile: "work".into(),
                native: true,
                browser: None,
                ios: false,
                pbcopy_decline: false,
                audit_off: false,
                writes: Writes::default(),
                agent: "claude".into(),
                args: os(&["x"]),
            })
        );
        // The profile once: before the command or after it.
        for v in [
            &["-p", "a", "github", "token", "-p", "b"][..],
            &["-p", "a", "github", "token", "--profile=a"],
            &["-p", "a", "clipboard", "copy", "-p", "a"],
            &["-p", "a", "run", "-p", "b", "shell"],
            &["-p=a", "run", "--profile", "a", "shell"],
        ] {
            let err = p(v).unwrap_err();
            assert!(err.contains("gives the profile again"), "{v:?}: {err}");
        }
        // Several after the command are as before: the last wins.
        assert_eq!(
            p(&["github", "token", "-p", "a", "-p", "work"]),
            Ok(token("work"))
        );
        assert!(p(&["-p", "BAD", "github", "token"]).is_err());
        // An option the command does not take, named with the command.
        let e = |v: &[&str]| parse(&os(v), &["shell"]).unwrap_err();
        let err = e(&["--native", "-p", "work", "github", "token"]);
        assert_eq!(text(&err), "--native is not an option of sv2 github");
        assert_eq!((err.command, err.more), (Some("github"), true));
        assert_eq!(
            text(&e(&["-p", "work", "-b=chrome", "clipboard", "copy"])),
            "-b is not an option of sv2 clipboard"
        );
        assert_eq!(
            text(&e(&["-p", "work", "doctor"])),
            "-p is not an option of sv2 doctor"
        );
        assert_eq!(
            text(&e(&["-D", "-p", "work", "policy", "list"])),
            "-D is not an option of sv2 policy"
        );
        assert_eq!(
            text(&e(&[
                "--profile=work",
                "host",
                "completions",
                "complete",
                ""
            ])),
            "--profile is not an option of sv2 host"
        );
        // Profile names its profile after the verb.
        assert_eq!(
            text(&e(&["-p", "work", "profile", "remove"])),
            "sv2 profile takes no -p: write the profile after the verb, \
             as in: sv2 profile remove work"
        );
        let err = e(&["--profile=work", "profile"]);
        assert_eq!(
            text(&err),
            "sv2 profile takes no --profile: write the profile after the verb, \
             as in: sv2 profile add|set|remove|migrate work"
        );
        assert_eq!(err.command, Some("profile"));
        assert_eq!(
            text(&e(&["--native", "profile", "list"])),
            "--native is not an option of sv2 profile"
        );
        // After options the word is looked up as without them.
        let unknown = e(&["-p", "work", "shelx"]);
        assert_eq!(text(&unknown), "unknown command or agent 'shelx'");
        assert_eq!(unknown.suggestion.as_deref(), Some("shell"));
        assert_eq!(
            parse(&os(&["-p", "default", "github"]), &["github"]).map_err(|e| text(&e)),
            Err("sv2 github needs a subcommand".into())
        );
        assert_eq!(
            parse(&os(&["-p", "default", "run", "github"]), &["github"]),
            Ok(run_agent("github"))
        );
        assert_eq!(
            p(&["-p", "work", "shell", "-p", "x"]),
            Ok(Cmd::Run {
                profile: "work".into(),
                native: false,
                browser: None,
                ios: false,
                pbcopy_decline: false,
                audit_off: false,
                writes: Writes::default(),
                agent: "shell".into(),
                args: os(&["-p", "x"]),
            })
        );
        // After `run` only an agent can follow, as before.
        assert_eq!(
            text(&e(&["run", "-p", "work", "github"])),
            "unknown agent 'github'"
        );
    }

    /// `--help` before a command is that command's; before an agent, or
    /// alone after other options, run's.
    #[test]
    fn help_before_a_command_is_the_commands() {
        let help = |page: &'static str| Ok(Cmd::Help(Topic::Command(page)));
        assert_eq!(p(&["--help"]), Ok(Cmd::Help(Topic::Short)));
        assert_eq!(p(&["-h"]), Ok(Cmd::Help(Topic::Short)));
        assert_eq!(p(&["--help", "github"]), help("github"));
        assert_eq!(
            p(&["-p", "work", "--help", "github", "token"]),
            help("github token")
        );
        assert_eq!(p(&["-h", "doctor"]), help("doctor"));
        assert_eq!(
            p(&["--native", "-h", "profile", "migrate"]),
            help("profile migrate")
        );
        assert_eq!(p(&["--help", "run", "shell"]), help("run"));
        assert_eq!(p(&["--help", "shell"]), help("run"));
        assert_eq!(p(&["-p", "work", "--help"]), help("run"));
        assert_eq!(p(&["--help", "help"]), Ok(Cmd::Help(Topic::Short)));
        // After the agent it is still the agent's.
        assert_eq!(
            p(&["-p", "work", "shell", "--help"]),
            Ok(run("work", &["--help"]))
        );
    }

    #[test]
    fn suggestions_are_within_two_edits() {
        let names = &["claude", "codex", "clipboard", "policy", "profile"][..];
        assert_eq!(suggest("cluade", names), Some("claude"));
        assert_eq!(suggest("codx", names), Some("codex"));
        assert_eq!(suggest("polcy", names), Some("policy"));
        assert_eq!(suggest("porfile", names), Some("profile"));
        assert_eq!(suggest("xyzzy", names), None);
        assert_eq!(distance("ab", "ba"), 1);
        assert_eq!(distance("", "abc"), 3);
        assert_eq!(distance("same", "same"), 0);
    }

    #[test]
    fn options_with_a_value_take_it_after_equals_or_a_space() {
        for v in [
            &["profile", "add", "work", "--policy=mine"][..],
            &["profile", "add", "work", "--policy", "mine"],
        ] {
            assert_eq!(
                p(v),
                Ok(Cmd::ProfileAdd {
                    name: "work".into(),
                    policy: Some("mine".into()),
                    settings: vec![],
                    browser: None,
                    toggles: vec![],
                    scope: None,
                    writes: vec![],
                }),
                "{v:?}"
            );
        }
        assert_eq!(
            p(&["profile", "set", "work", "--policy=mine"]),
            Ok(Cmd::ProfileSet {
                name: "work".into(),
                policy: Some("mine".into()),
                settings: vec![],
                browser: None,
                toggles: vec![],
                scope: None,
                writes: vec![],
            })
        );
        assert_eq!(
            p(&["policy", "new", "web", "--from=sv2/default"]),
            Ok(Cmd::PolicyNew {
                name: "web".into(),
                from: Some("sv2/default".into())
            })
        );
        assert_eq!(
            p(&["agent", "new", "mine", "--from=claude"]),
            Ok(Cmd::Def(
                DefKind::Agent,
                DefVerb::New {
                    name: "mine".into(),
                    from: Some("claude".into())
                }
            ))
        );
        match p(&["profile", "migrate", "--from=/old/place", "--dry-run"]) {
            Ok(Cmd::Migrate(r)) => {
                assert_eq!(r.from, Some(OsString::from("/old/place")));
                assert!(r.dry_run);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(
            p(&["github", "token", "--owner=acme", "--days=7", "status"]),
            Ok(Cmd::GhToken {
                profile: "default".into(),
                verb: TokenVerb::Status,
                owner: Some("acme".into()),
                days: Some("7".into()),
                open_browser: true,
                classic: false,
            })
        );
        assert_eq!(
            p(&["github", "token", "--days=30", "url", "a/b"]),
            Ok(Cmd::GhTokenUrl {
                repo: Some("a/b".into()),
                days: Some("30".into())
            })
        );
        // An empty value is no value.
        for bad in [
            &["profile", "add", "work", "--policy="][..],
            &["policy", "new", "web", "--from="],
            &["browser", "new", "b", "--from="],
            &["profile", "migrate", "--from="],
            &["github", "token", "--owner="],
            &["github", "token", "--days=", "url"],
        ] {
            assert!(p(bad).is_err(), "{bad:?}");
        }
        // Only the options named are split: --x=y stays one word (a name,
        // checked where it is used).
        assert!(p(&["policy", "new", "--x=y"]).is_ok());
    }

    #[test]
    fn checks_of_a_value_are_usage_errors() {
        let e = |v: &[&str]| parse(&os(v), &["shell", "claude"]).unwrap_err();
        for days in ["0", "367", "x", "-1"] {
            let wrong = e(&["github", "token", "--days", days]);
            assert_eq!(
                text(&wrong),
                "--days must be a number from 1 to 366",
                "{days}"
            );
            assert_eq!(wrong.command, Some("github token"));
        }
        assert!(p(&["github", "token", "--days=366"]).is_ok());
        assert!(p(&["github", "token", "--days=1", "url"]).is_ok());
        assert_eq!(
            text(&e(&["github", "token", "--owner=not an owner"])),
            "--owner must be a GitHub user or organization name"
        );
        let native = e(&["--native", "shell"]);
        assert_eq!(
            text(&native),
            "--native does not apply to shell: there is nothing to install"
        );
        assert_eq!(native.command, Some("run"));
        assert!(parse(&os(&["--native", "claude"]), &["shell", "claude"]).is_ok());
    }

    fn moved(v: &[&str]) -> (Vec<OsString>, Option<String>) {
        let (args, warning) = take_moved(os(v));
        (args, warning.map(|e| e.message().to_string()))
    }

    #[test]
    fn an_old_name_is_its_new_one_with_a_warning() {
        assert_eq!(
            moved(&["migrate"]),
            (
                os(&["profile", "migrate"]),
                Some(
                    "`sv2 migrate` is now `sv2 profile migrate`; the old name goes away in a later release"
                        .into()
                )
            )
        );
        // What follows is kept as it was, options too.
        let (args, warning) = moved(&["deploy-key", "-p", "work", "a/b", "--write"]);
        assert_eq!(args, os(&["github", "key", "-p", "work", "a/b", "--write"]));
        assert!(warning.unwrap().contains("sv2 github key"));
        // After options, which stay before it; a profile is not a command.
        let (args, warning) = moved(&["-p", "work", "gh-token", "login"]);
        assert_eq!(args, os(&["-p", "work", "github", "token", "login"]));
        assert!(warning.unwrap().contains("sv2 github token"));
        assert_eq!(
            moved(&["--profile=work", "-D", "deploy-key", "a/b"]).0,
            os(&["--profile=work", "-D", "github", "key", "a/b"])
        );
        assert_eq!(
            moved(&["-p", "migrate", "shell"]),
            (os(&["-p", "migrate", "shell"]), None)
        );
        assert_eq!(
            p(&["-p", "work", "github", "key", "a/b"]),
            parse(&moved(&["-p", "work", "deploy-key", "a/b"]).0, &["shell"]).map_err(|e| text(&e))
        );
        let (args, _) = moved(&["--native", "gh-token"]);
        assert_eq!(
            p(&args.iter().map(|a| a.to_str().unwrap()).collect::<Vec<_>>()),
            Err("--native is not an option of sv2 github".into())
        );
        for (old, new) in MOVED {
            let (args, warning) = moved(&[old, "x"]);
            let mut want: Vec<&str> = new.split(' ').collect();
            want.push("x");
            assert_eq!(args, os(&want), "{old}");
            assert!(warning.is_some(), "{old}");
            // The new words are a command the parser knows.
            let verb = want[1];
            assert!(SUBCOMMANDS.contains(&want[0]), "{new}");
            assert!(verbs_of(want[0]).unwrap().contains(&verb), "{new}");
            assert!(!SUBCOMMANDS.contains(old), "{old} is still a command");
        }
        // The scripts installed before the move ask at each TAB: no word.
        assert_eq!(
            moved(&["completions", "complete", "pol", ""]),
            (os(&["host", "completions", "complete", "pol", ""]), None)
        );
        assert!(moved(&["completions", "zsh"]).1.is_some());
        // Only the command word, and only in full.
        for v in [
            &["doc"][..],
            &["deploy"],
            &["run", "migrate"],
            &["-p", "work", "mig"],
            &["profile", "migrate"],
            &["doctor"],
            &[],
        ] {
            assert_eq!(moved(v), (os(v), None), "{v:?}");
        }
        // So a prefix of an old name is not one now.
        assert!(p(&["mig"]).is_err());
        assert!(p(&["deploy-key", "a/b"]).is_err());
    }

    /// Every mistake on the command line is reported with an obelus at the
    /// end of its message (docs/OBELUS.md), and no two places share one.
    #[test]
    fn completions() {
        assert_eq!(
            p(&["host", "completions", "zsh"]),
            Ok(Cmd::Completions(Shell::Zsh))
        );
        assert_eq!(
            p(&["host", "completions", "bash"]),
            Ok(Cmd::Completions(Shell::Bash))
        );
        assert_eq!(
            p(&["host", "completions", "f"]),
            Ok(Cmd::Completions(Shell::Fish))
        );
        assert_eq!(p(&["ho", "c", "zsh"]), Ok(Cmd::Completions(Shell::Zsh)));
        assert_eq!(
            p(&["host", "completions", "--help"]),
            Ok(Cmd::Help(Topic::Command("host completions")))
        );
        assert_eq!(
            p(&["host", "completions"]),
            Err("which shell? Name one of zsh, bash, fish".into())
        );
        assert_eq!(
            p(&["host", "completions", "tcsh"]),
            Err("no completions for the shell 'tcsh': there are zsh, bash, fish".into())
        );
        assert_eq!(
            p(&["host", "completions", "zsh", "x"]),
            Err("unexpected 'x' after the shell".into())
        );
    }

    #[test]
    fn the_words_to_complete_are_not_read_as_options() {
        let complete = |before: &[&str], current: &str| {
            Ok(Cmd::Complete {
                before: before.iter().map(|w| (*w).to_string()).collect(),
                current: current.into(),
            })
        };
        assert_eq!(p(&["host", "completions", "complete"]), complete(&[], ""));
        assert_eq!(
            p(&["host", "completions", "complete", ""]),
            complete(&[], "")
        );
        assert_eq!(
            p(&[
                "host",
                "completions",
                "complete",
                "policy",
                "--help",
                "-p",
                "s"
            ]),
            complete(&["policy", "--help", "-p"], "s")
        );
    }

    #[test]
    fn a_new_command_makes_its_prefix_ambiguous() {
        // `cl` was claude until clipboard came: an error, never the
        // other command (see resolve).
        let agents = ["shell", "claude"];
        let e = parse(&os(&["cl"]), &agents).unwrap_err();
        assert_eq!(text(&e), "'cl' is ambiguous: it could be clipboard, claude");
        assert!(matches!(
            parse(&os(&["cla"]), &agents),
            Ok(Cmd::Run { ref agent, .. }) if agent == "claude"
        ));
    }

    #[test]
    fn every_usage_error_ends_with_an_obelus() {
        let bad: &[&[&str]] = &[
            &["xyzzy"],
            &["h"],
            &["un"],
            &["host", "un"],
            &["host"],
            &["github"],
            &["run"],
            &["run", "shelx"],
            &["--bogus", "shell"],
            &["-p"],
            &["-p=Bad", "shell"],
            &["-b", "chrome", "shell"],
            &["profile", "set", "work", "--browser=Bad!"],
            &["--pbcopy", "shell"],
            &["--pbcopy=copy", "shell"],
            &["--native", "shell"],
            &["install", "x"],
            &["uninstall", "x"],
            &["host", "user"],
            &["host", "user", "allow"],
            &["host", "user", "deny", "a", "b"],
            &["profile", "bogus"],
            &["profile", "remove"],
            &["profile", "list", "x"],
            &["profile", "add", "w", "--policy="],
            &["policy", "bogus"],
            &["policy", "list", "x"],
            &["policy", "shw"],
            &["policy", "new", "web", "--from="],
            &["repair"],
            &["doctor", "x"],
            &["host", "completions"],
            &["host", "completions", "tcsh"],
            &["host", "completions", "zsh", "x"],
            &["profile", "migrate", "a", "b"],
            &["profile", "migrate", "--from"],
            &["profile", "migrate", "--from="],
            &["profile", "migrate", "--bogus"],
            &["profile", "migrate", "Bad"],
            &["github", "key"],
            &["github", "key", "a/b", "c/d"],
            &["github", "key", "--bogus", "a/b"],
            &["github", "key", "-p"],
            &["clipboard"],
            &["clipboard", "-p=", "copy"],
            &["github", "token", "--owner"],
            &["github", "token", "--bogus"],
            &["github", "token", "nonsense"],
            &["github", "token", "--days=0"],
            &["github", "token", "--owner=a b"],
            &["github", "token", "url", "--no-browser"],
            &["github", "token", "--classic"],
            &["agent", "bogus"],
            &["browser", "new", "b", "--from="],
            &["help", "zzz"],
            &["help", "all", "x"],
            &["help", "run", "x"],
            &["help", "doctor", "x"],
            &["help", "migrate", "x"],
            &["help", "host", "x", "y"],
        ];
        let mut seen = Vec::new();
        for v in bad {
            let e = parse(&os(v), &["shell", "claude"]).unwrap_err();
            let obelus = e.error.obelus();
            assert!(!obelus.is_empty(), "{v:?}: no obelus: {}", text(&e));
            seen.push((obelus.to_string(), *v));
        }
        for v in [&["--color"][..], &["--color=sometimes"]] {
            let e = take_color(&os(v)).unwrap_err();
            assert!(!e.error.obelus().is_empty(), "{v:?}");
        }
        // Distinct mistakes may share a place, but these cover many places.
        seen.sort();
        seen.dedup_by(|a, b| a.0 == b.0);
        assert!(seen.len() >= 35, "only {} places", seen.len());
    }

    /// `sv2 audit --session ID --save FILE` and `sv2 policy check NAME
    /// --replay FILE` (TASK-0120).
    #[test]
    fn save_and_replay() {
        use crate::audit::Request;
        let save = |file: &str, all, force| {
            Ok(Cmd::Audit(Request::Save {
                id: "0A1B".into(),
                file: PathBuf::from(file),
                all,
                force,
            }))
        };
        assert_eq!(
            p(&["audit", "--session", "0A1B", "--save", "d.json"]),
            save("d.json", false, false)
        );
        assert_eq!(
            p(&["audit", "--save=d.json", "--all", "--session=0A1B"]),
            save("d.json", true, false)
        );
        assert_eq!(
            p(&["audit", "--force", "--session=0A1B", "--save=d.json"]),
            save("d.json", false, true)
        );
        for (bad, says) in [
            (
                &["audit", "--save", "d.json"][..],
                "give it with --session ID",
            ),
            (
                &["audit", "watch", "--session", "0A1B", "--save", "d.json"][..],
                "give it with --session ID",
            ),
            (
                &["audit", "--session", "0A1B", "--save"][..],
                "--save needs a file",
            ),
            (
                &["audit", "--session", "0A1B", "--force"][..],
                "--force lets --save replace its FILE",
            ),
        ] {
            let e = p(bad).expect_err(&format!("{bad:?}"));
            assert!(e.contains(says), "{bad:?}: {e}");
        }
        let replay = Ok(Cmd::PolicyReplay {
            name: "mine".into(),
            file: PathBuf::from("d.json"),
        });
        assert_eq!(
            p(&["policy", "check", "mine", "--replay", "d.json"]),
            replay
        );
        assert_eq!(p(&["policy", "check", "mine", "--replay=d.json"]), replay);
        assert!(p(&["policy", "check", "mine", "--replay"]).is_err());
        assert!(p(&["policy", "check", "mine", "--replay="]).is_err());
    }
}

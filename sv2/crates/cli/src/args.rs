//! Command-line parsing.
//!
//! ```text
//! sv2 profile add NAME [--policy POLICY] | profile set NAME --policy POLICY
//! sv2 profile remove NAME | profile [list]
//! sv2 profile migrate [PROFILE] [--from PATH] [--dry-run]
//! sv2 profile repair PATH
//! sv2 policy [list [all | policies | components]]
//! sv2 policy show NAME [--expanded] | check NAME | edit NAME
//! sv2 policy new NAME [--from POLICY | --again] | rename OLD NEW
//! sv2 policy remove NAME
//! sv2 run [OPTIONS] NAME [ARGS...]   OPTIONS: --profile=NAME (-p=NAME, or
//!                                    with a space), --native,
//!                                    --browser=NAME (-b=NAME),
//!                                    --pbcopy=decline (-D); --ios is
//!                                    parsed so that `run` can refuse it
//! sv2 [OPTIONS] NAME [ARGS...]        shorthand for sv2 run
//! sv2 [--help | help [all | examples | COMMAND [VERB] | AGENT]]
//! sv2 COMMAND [VERB] --help
//! sv2 --color=auto|always|never ...  before the command, see `take_color`
//! sv2 agent [list] | describe NAME | new NAME [--from AGENT]
//! sv2 browser [list] | describe NAME | new NAME [--from BROWSER]
//! sv2 clipboard [--profile NAME] copy | paste [--force]
//! sv2 github key [--profile NAME] OWNER/REPO [--write]
//! sv2 github token [--profile NAME] [status] | logout    status is the default
//! sv2 github token [--profile NAME] [--owner NAME] [--days N] [--no-browser]
//!                  login
//! sv2 github token [--profile NAME] [--no-browser] login --classic
//! sv2 github token [--days N] url [OWNER/REPO]
//! sv2 host install | uninstall [--all-profiles]
//! sv2 host user allow USER | user deny USER
//! sv2 doctor
//! sv2 host completions zsh | bash | fish
//! sv2 host completions complete [WORDS...] CURRENT   for the scripts, unlisted
//! ```
//!
//! The commands that were at the top level before they moved into
//! `profile`, `github` and `host` still work for a while, named in full,
//! with a warning: see `MOVED`.
//!
//! Options come before NAME. Everything after NAME goes to the agent
//! unchanged. Subcommands always win over agent names, and a first argument
//! that is neither is an error: nothing is ever looked up on `PATH`.
//!
//! A subcommand, a verb after one, and an agent name may be
//! shortened to any prefix that fits exactly one name: `sv2 s` and `sv2 sh`
//! are `sv2 shell`. See `resolve` for the rules.

use std::ffi::OsString;

use sv2_common::{valid_profile, Error, Obelus, DEFAULT_PROFILE};

use crate::agent::{valid_agent_name, DefKind};
use crate::clipboard::Verb as ClipboardVerb;
use crate::color::When;
use crate::completions::Shell;
use crate::credentials::TokenVerb;
use crate::policies::Listed;
use crate::settings;

pub const SUBCOMMANDS: &[&str] = &[
    "profile",
    "policy",
    "run",
    "clipboard",
    "agent",
    "browser",
    "github",
    "host",
    "doctor",
    "help",
];

/// The verbs of a subcommand that have a help page of their own, as
/// "COMMAND VERB". With `SUBCOMMANDS`, every page there is.
pub const PAGES: &[&str] = &[
    "profile migrate",
    "profile repair",
    "github key",
    "github token",
    "host install",
    "host uninstall",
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
    ("install", "host install"),
    ("uninstall", "host uninstall"),
    ("user", "host user"),
    ("completions", "host completions"),
    ("migrate", "profile migrate"),
    ("repair", "profile repair"),
    ("deploy-key", "github key"),
    ("gh-token", "github token"),
];

/// `args` with a command's old name (`MOVED`) put as its new one, and the
/// warning to print; `args` unchanged and no warning otherwise.
pub fn take_moved(args: Vec<OsString>) -> (Vec<OsString>, Option<Error>) {
    let Some((old, new)) = args
        .first()
        .and_then(|w| MOVED.iter().find(|(old, _)| w == *old))
    else {
        return (args, None);
    };
    let quiet = *old == "completions" && args.get(1).is_some_and(|w| w == "complete");
    let warning = (!quiet).then(|| {
        Error::new(
            format!("`sv2 {old}` is now `sv2 {new}`; the old name goes away in a later release"),
            Obelus("bewildered signpost"),
        )
    });
    let mut out: Vec<OsString> = new.split(' ').map(OsString::from).collect();
    out.extend(args.into_iter().skip(1));
    (out, warning)
}

/// The verbs of a subcommand that has them.
fn verbs_of(command: &str) -> Option<&'static [&'static str]> {
    match command {
        "profile" => Some(PROFILE_VERBS),
        "policy" => Some(POLICY_VERBS),
        "agent" | "browser" => Some(DEF_VERBS),
        "github" => Some(GITHUB_VERBS),
        "host" => Some(HOST_VERBS),
        _ => None,
    }
}

/// The page of `command` and the verb `word` stands for: the verb's own,
/// when it has one, else the command's.
fn page_of(command: &'static str, word: Option<&str>) -> &'static str {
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
                Error::new(format!("wrong arguments for sv2 {command} {verb}"), obelus)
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
    },
    /// At least one of the two.
    ProfileSet {
        name: String,
        policy: Option<String>,
        settings: Changes,
    },
    ProfileRemove(String),
    ProfileList,
    /// What to list: both tables when the command line names neither.
    PolicyList(Listed),
    PolicyShow {
        name: String,
        /// What the helper would render, not the text.
        expanded: bool,
    },
    PolicyCheck(String),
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
        /// Start the browser of this definition in the sandbox for the
        /// session. Its name, checked for form only.
        browser: Option<String>,
        /// `--ios`, which a profile's policy replaced: parsed so that
        /// `run` refuses it with the command that gives the simulator.
        ios: bool,
        /// Make pbcopy in the session fail (SV_PBCOPY_DECLINE), so programs
        /// that fall back to OSC 52 copy to the host clipboard (#445).
        pbcopy_decline: bool,
        agent: String,
        args: Vec<OsString>,
    },
    Repair(OsString),
    /// Move a sandvault 1 workspace into a profile.
    Migrate(crate::migrate::Request),
    Doctor,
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

/// The options of `profile add` and `profile set` after the name:
/// `--policy NAME` and each setting's flag with a number, each at most once.
/// None for anything else; an error for a setting's value out of range.
fn profile_options(words: &[&str]) -> Result<Option<(Option<String>, Changes)>, UsageError> {
    let mut policy = None;
    let mut changes: Changes = Vec::new();
    for pair in words.chunks(2) {
        let [flag, value] = pair else {
            return Ok(None);
        };
        if *flag == "--policy" && policy.is_none() {
            policy = Some((*value).to_string());
            continue;
        }
        match settings::by_flag(flag) {
            Some(s) if !changes.iter().any(|(c, _)| *c == s) => {
                let n = settings::parse_value(s, value, Obelus("frazzled abacus"))
                    .map_err(|e| UsageError::of("profile", e))?;
                changes.push((s, n));
            }
            _ => return Ok(None),
        }
    }
    Ok(Some((policy, changes)))
}

pub const USER_VERBS: &[&str] = &["allow", "deny"];
pub const DEF_VERBS: &[&str] = &["list", "describe", "new"];
pub const PROFILE_VERBS: &[&str] = &["add", "set", "remove", "list", "migrate", "repair"];
pub const GITHUB_VERBS: &[&str] = &["key", "token"];
pub const HOST_VERBS: &[&str] = &["install", "uninstall", "user", "completions"];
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

/// `[OPTIONS] NAME [ARGS...]`, for both `sv2 run` and the shorthand.
/// `shorthand` is true when nothing came before the options: then a
/// command in place of the agent was most likely written in the wrong order.
fn parse_run(args: &[OsString], agents: &[&str], shorthand: bool) -> Result<Cmd, UsageError> {
    let run = |error: Error| UsageError::of("run", error);
    let mut profile = DEFAULT_PROFILE.to_string();
    let mut native = false;
    let mut browser = None;
    let mut ios = false;
    let mut pbcopy_decline = false;
    let mut i = 0;
    while i < args.len() {
        let Some(a) = args[i].to_str() else { break };
        if !a.starts_with('-') {
            break;
        }
        if a == "-h" || a == "--help" {
            return Ok(Cmd::Help(Topic::Command("run")));
        } else if a == "--profile" || a == "-p" {
            i += 1;
            let value = args.get(i).ok_or_else(|| {
                run(Error::new(
                    format!("{a} needs a profile name"),
                    Obelus("perplexed kettle"),
                ))
            })?;
            profile = utf8(value, "profile name")?;
        } else if let Some(value) = a
            .strip_prefix("--profile=")
            .or_else(|| a.strip_prefix("-p="))
        {
            profile = value.to_string();
        } else if a == "--native" {
            native = true;
        } else if a == "--browser" || a == "-b" {
            // Only with "=": a bare -b is kept free to mean a default
            // browser one day, which "-b NAME" would make ambiguous.
            return Err(UsageError {
                usage: vec!["sv2 -b=BROWSER AGENT", "sv2 --browser=BROWSER AGENT"],
                browsers: true,
                more: false,
                ..run(Error::new(
                    format!("{a} takes its browser after '=': {a}=BROWSER"),
                    Obelus("haphazard seahorse"),
                ))
            });
        } else if let Some(wanted) = a
            .strip_prefix("--browser=")
            .or_else(|| a.strip_prefix("-b="))
        {
            let wanted = wanted.to_string();
            if !valid_agent_name(&wanted) {
                return Err(Error::new(
                    format!("'{wanted}' is not a browser's name"),
                    Obelus("twitchy seahorse"),
                )
                .into());
            }
            if let Some(b) = browser.as_ref().filter(|b| **b != wanted) {
                return Err(Error::new(
                    format!("{b} and {wanted} are two browsers: use one"),
                    Obelus("tipsy doorknob"),
                )
                .into());
            }
            browser = Some(wanted);
        } else if a == "--ios" {
            ios = true;
        } else if a == "--pbcopy=decline" || a == "-D" {
            pbcopy_decline = true;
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
            if let (true, Ok(Some(command))) = (shorthand, resolve(&agent, SUBCOMMANDS)) {
                let (options, rest) = (&args[..i], &args[i + 1..]);
                return Err(misplaced_command(&agent, command, options, rest, &profile));
            }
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
    if native && agent == "shell" {
        return Err(run(Error::new(
            "--native does not apply to shell: there is nothing to install",
            Obelus("jaunty mandolin"),
        )));
    }
    Ok(Cmd::Run {
        profile,
        native,
        browser,
        ios,
        pbcopy_decline,
        agent,
        args: args[i + 1..].to_vec(),
    })
}

/// Commands that read `-p NAME` among their own words.
const TAKES_PROFILE: &[&str] = &["github", "clipboard"];

/// `sv2 -p work github token`: options first make the line the run
/// shorthand, so `word` (which stands for `command`) was read as an agent.
/// The error names the command and shows the line in the order it reads:
/// `sv2 github token -p work`. Options the command does not take are left
/// out of that line rather than shown somewhere they would fail.
fn misplaced_command(
    word: &str,
    command: &'static str,
    options: &[OsString],
    rest: &[OsString],
    profile: &str,
) -> UsageError {
    let words = |w: &[OsString]| -> Vec<String> {
        w.iter()
            .map(|a| crate::credentials::shell_word(&a.to_string_lossy()))
            .collect()
    };
    let mut line = vec!["sv2".to_string(), command.to_string()];
    if command == "run" {
        // Every option that made this the shorthand is one of run's.
        line.extend(words(options));
        line.extend(words(rest));
    } else {
        line.extend(words(rest));
        if TAKES_PROFILE.contains(&command) && profile != DEFAULT_PROFILE {
            line.extend(["-p".to_string(), profile.to_string()]);
        }
    }
    let what = if word == command {
        format!("'{word}' is a command, not an agent")
    } else {
        format!("'{word}' is short for the command '{command}', not an agent")
    };
    UsageError::of(
        command,
        Error::new(
            format!("{what}: write it first, as in: {}", line.join(" ")),
            Obelus("backwards palanquin"),
        ),
    )
}

/// The words of a command that takes options anywhere: `-p NAME`,
/// `--profile NAME`, `-p=NAME` and `--profile=NAME` are taken out, and the
/// rest is returned with the profile.
fn take_profile(
    command: &'static str,
    rest: &[OsString],
) -> Result<(String, Vec<String>), UsageError> {
    let mut profile = DEFAULT_PROFILE.to_string();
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

fn parse_deploy_key(rest: &[OsString]) -> Result<Cmd, UsageError> {
    let (profile, words) = take_profile("github key", rest)?;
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

fn parse_clipboard(rest: &[OsString]) -> Result<Cmd, UsageError> {
    let (profile, words) = take_profile("clipboard", rest)?;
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

fn parse_gh_token(rest: &[OsString]) -> Result<Cmd, UsageError> {
    let wrong = |error: Error| UsageError::of("github token", error);
    let (profile, words) = take_profile("github token", rest)?;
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

/// `sv2 host VERB ...`, with `verb` the one the first of `rest` stands for.
fn parse_host(verb: Option<&str>, rest: &[OsString]) -> Result<Cmd, UsageError> {
    let after = rest.get(1..).unwrap_or(&[]);
    match verb {
        Some("install") => none(
            after,
            "host install",
            &[],
            after,
            Obelus("lumbering lobster"),
        )
        .map(|()| Cmd::Install),
        Some("uninstall") => match after.iter().map(|a| a.to_str()).collect::<Vec<_>>()[..] {
            [] => Ok(Cmd::Uninstall {
                all_profiles: false,
            }),
            // Written in full, like the verb: it deletes sandbox homes.
            [Some("--all-profiles")] => Ok(Cmd::Uninstall { all_profiles: true }),
            _ => Err(bad_use(
                "host uninstall",
                &[],
                after,
                Obelus("grumpy parsnip"),
            )),
        },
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

/// `agents` is every agent name there is. Nothing else is ever run.
pub fn parse(args: &[OsString], agents: &[&str]) -> Result<Cmd, UsageError> {
    let Some(first) = args.first() else {
        return Ok(Cmd::Help(Topic::Short));
    };
    let first = utf8(first, "command")?;
    let rest = &args[1..];
    match first.as_str() {
        "-h" | "--help" => return Ok(Cmd::Help(Topic::Short)),
        "-V" | "--version" => return Ok(Cmd::Version),
        // Shorthand: `sv2 --profile work shell`.
        s if s.starts_with('-') => return parse_run(args, agents, true),
        _ => {}
    }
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
    let completing = name == "host"
        && rest.first().is_some_and(|a| a == "completions")
        && rest.get(1).is_some_and(|a| a == "complete");
    let asks_help = !completing && rest.iter().any(|a| a == "--help" || a == "-h");
    if asks_help && name != "run" && name != "help" {
        if let Some(command) = SUBCOMMANDS.iter().find(|s| **s == name) {
            let verb = rest.first().and_then(|a| a.to_str());
            return Ok(Cmd::Help(Topic::Command(page_of(command, verb))));
        }
    }
    let verb = |verbs: &[&'static str]| match rest.first().and_then(|a| a.to_str()) {
        Some(word) => resolve(word, verbs),
        None => Ok(None),
    };
    match name {
        "help" => parse_help(rest, agents),
        "host" => parse_host(verb(HOST_VERBS)?, rest),
        "doctor" => {
            none(rest, "doctor", &[], rest, Obelus("gregarious bandicoot")).map(|()| Cmd::Doctor)
        }
        "github" => match verb(GITHUB_VERBS)? {
            Some("key") => parse_deploy_key(&rest[1..]),
            Some("token") => parse_gh_token(&rest[1..]),
            _ => Err(bad_use(
                "github",
                GITHUB_VERBS,
                rest,
                Obelus("befuddled lighthouse"),
            )),
        },
        "profile" => {
            // PATH may be any bytes, so these two come before the words
            // are read as text.
            match verb(PROFILE_VERBS)? {
                Some("migrate") => return parse_migrate(&rest[1..]),
                Some("repair") => {
                    return match &rest[1..] {
                        [path] => Ok(Cmd::Repair(path.clone())),
                        _ => Err(bad_use(
                            "profile repair",
                            &[],
                            &rest[1..],
                            Obelus("testy macaroon"),
                        )),
                    }
                }
                _ => {}
            }
            let words: Option<Vec<&str>> = rest.iter().map(|a| a.to_str()).collect();
            let words = words.ok_or_else(|| {
                Error::new("an argument is not valid UTF-8", Obelus("wistful nutmeg"))
            })?;
            let mut flags = vec!["--policy"];
            flags.extend(settings::ALL.iter().map(|s| s.flag));
            let after = split_equals("profile", words.get(1..).unwrap_or(&[]), &flags)?;
            let verb = verb(PROFILE_VERBS)?;
            let options = match (verb, &after[..]) {
                (Some("add" | "set"), [name, rest @ ..]) => profile_options(rest)?
                    .filter(|o| verb == Some("add") || o.0.is_some() || !o.1.is_empty())
                    .map(|(policy, settings)| ((*name).to_string(), policy, settings)),
                _ => None,
            };
            match (verb, options) {
                // Bare, it only looks: `sv2 profile` lists.
                _ if rest.is_empty() => Ok(Cmd::ProfileList),
                (Some("add"), Some((name, policy, settings))) => Ok(Cmd::ProfileAdd {
                    name,
                    policy,
                    settings,
                }),
                (Some("set"), Some((name, policy, settings))) => Ok(Cmd::ProfileSet {
                    name,
                    policy,
                    settings,
                }),
                (Some("remove"), _) => exactly_one(
                    &rest[1..],
                    "profile",
                    PROFILE_VERBS,
                    rest,
                    Obelus("giddy okapi"),
                )
                .map(Cmd::ProfileRemove),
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
            let after = split_equals("policy", words.get(1..).unwrap_or(&[]), &["--from"])?;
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
        "run" => parse_run(rest, agents, false),
        "clipboard" => parse_clipboard(rest),
        "agent" | "browser" => {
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
        // Shorthand: `sv2 shell`. `parse_run` reads the same word again and,
        // among agents alone, finds the same one.
        _ => parse_run(args, agents, false),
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
            agent: "shell".into(),
            args: os(args),
        }
    }

    #[test]
    fn subcommands() {
        assert_eq!(p(&[]), Ok(Cmd::Help(Topic::Short)));
        assert_eq!(p(&["--help"]), Ok(Cmd::Help(Topic::Short)));
        assert_eq!(p(&["--version"]), Ok(Cmd::Version));
        assert_eq!(p(&["host", "install"]), Ok(Cmd::Install));
        assert_eq!(p(&["host", "uninstall"]), Ok(UNINSTALL));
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
                settings: vec![]
            })
        );
        assert_eq!(
            p(&["profile", "remove", "work"]),
            Ok(Cmd::ProfileRemove("work".into()))
        );
        assert_eq!(p(&["profile", "list"]), Ok(Cmd::ProfileList));
        // Bare, it lists.
        assert_eq!(p(&["profile"]), Ok(Cmd::ProfileList));
        assert_eq!(p(&["doctor"]), Ok(Cmd::Doctor));
        assert_eq!(p(&["profile", "repair", "x"]), Ok(Cmd::Repair("x".into())));
        // The path is not an option list and not an agent line.
        assert_eq!(
            p(&["profile", "repair", "--profile"]),
            Ok(Cmd::Repair("--profile".into()))
        );
    }

    #[test]
    fn profile_policies() {
        assert_eq!(
            p(&["profile", "add", "work", "--policy", "offline"]),
            Ok(Cmd::ProfileAdd {
                name: "work".into(),
                policy: Some("offline".into()),
                settings: vec![]
            })
        );
        assert_eq!(
            p(&["profile", "set", "work", "--policy", "mine"]),
            Ok(Cmd::ProfileSet {
                name: "work".into(),
                policy: Some("mine".into()),
                settings: vec![]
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
    fn profile_settings() {
        let sims = &settings::SIMULATORS;
        assert_eq!(
            p(&["profile", "set", "work", "--simulators=2"]),
            Ok(Cmd::ProfileSet {
                name: "work".into(),
                policy: None,
                settings: vec![(sims, Some(2))]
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
                settings: vec![(sims, Some(3))]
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
                settings: vec![(sims, Some(1))]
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
                settings: vec![(tests, Some(1))]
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
                settings: vec![(tests, None), (sims, Some(2))]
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
        assert_eq!(p(&["host", "uninstall"]), Ok(UNINSTALL));
        assert_eq!(
            p(&["host", "uninstall", "--all-profiles"]),
            Ok(Cmd::Uninstall { all_profiles: true })
        );
        // Not shortened, not guessed at, not repeated.
        for bad in [
            &["host", "uninstall", "--all"][..],
            &["host", "uninstall", "--all-p"][..],
            &["host", "uninstall", "all-profiles"][..],
            &["host", "uninstall", "-a"][..],
            &["host", "uninstall", "--all-profiles", "--all-profiles"][..],
            &["host", "uninstall", "--all-profiles", "x"][..],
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
        assert_eq!(p(&["a", "n", "codex"]), new(agent, "codex", None));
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
            &["host", "install", "x"][..],
            &["host", "uninstall", "--all"][..],
            &["host", "user"][..],
            &["host", "user", "allow"][..],
            &["host", "user", "allow", "a", "b"][..],
            &["host", "user", "list"][..],
            &["profile", "bogus"][..],
            &["profile", "add"][..],
            &["profile", "list", "x"][..],
            &["profile", "repair"][..],
            &["profile", "repair", "a", "b"][..],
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

    #[test]
    fn a_browser_is_an_option_before_the_agent() {
        let with = |browser: &str| Cmd::Run {
            profile: "default".into(),
            native: false,
            browser: Some(browser.into()),
            ios: false,
            pbcopy_decline: false,
            agent: "shell".into(),
            args: vec![],
        };
        // Two forms, both with "=". Which names are browsers is the
        // definitions' to say, later; here only the form is checked.
        assert_eq!(p(&["-b=moli", "shell"]), Ok(with("moli")));
        assert_eq!(
            p(&["run", "--browser=lightpanda", "s"]),
            Ok(with("lightpanda"))
        );
        assert_eq!(p(&["--browser=x-1", "shell"]), Ok(with("x-1")));
        // The same one twice is still one.
        assert_eq!(
            p(&["-b=chrome", "--browser=chrome", "shell"]),
            Ok(with("chrome"))
        );
        assert_eq!(
            p(&["-b=moli", "-b=chrome", "shell"]),
            Err("moli and chrome are two browsers: use one".into())
        );
        // Never the name in the next word: a bare -b is kept free for a
        // default browser, so it is an error now, and takes no next word.
        assert_eq!(
            p(&["-b", "chrome", "shell"]),
            Err("-b takes its browser after '=': -b=BROWSER".into())
        );
        assert_eq!(
            p(&["--browser", "shell"]),
            Err("--browser takes its browser after '=': --browser=BROWSER".into())
        );
        assert!(p(&["-b"]).is_err());
        assert!(p(&["shell", "-b"]).is_ok());
        for bad in ["-b=", "--browser=", "-b=Chrome", "-b=../x", "--browser=a b"] {
            assert!(p(&[bad, "shell"]).is_err(), "{bad}");
        }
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
    fn pbcopy_decline_is_an_option_before_the_agent() {
        let with = |profile: &str| Cmd::Run {
            profile: profile.into(),
            native: false,
            browser: None,
            ios: false,
            pbcopy_decline: true,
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
    fn native_is_an_option_before_the_agent() {
        // shell has nothing to install, so another agent.
        let p = |v: &[&str]| parse(&os(v), &["shell", "claude"]).map_err(|e| text(&e));
        let native = |profile: &str| Cmd::Run {
            profile: profile.into(),
            native: true,
            browser: None,
            ios: false,
            pbcopy_decline: false,
            agent: "claude".into(),
            args: vec![],
        };
        assert_eq!(p(&["run", "--native", "claude"]), Ok(native("default")));
        assert_eq!(p(&["--native", "claude"]), Ok(native("default")));
        assert_eq!(p(&["--native", "-p", "work", "cl"]), Ok(native("work")));
        assert_eq!(p(&["-p", "work", "--native", "cl"]), Ok(native("work")));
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
        assert_eq!(
            parse(&os(&["host", "install"]), everything),
            Ok(Cmd::Install)
        );
        assert_eq!(
            parse(&os(&["host", "uninstall"]), everything),
            Ok(UNINSTALL)
        );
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
        assert_eq!(parse(&os(&["ho", "i"]), everything), Ok(Cmd::Install));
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
        assert_eq!(p(&["ho", "i"]), Ok(Cmd::Install));
        assert_eq!(p(&["hel"]), Ok(Cmd::Help(Topic::Short)));
        assert_eq!(p(&["do"]), Ok(Cmd::Doctor));
        assert_eq!(p(&["pr", "rep", "x"]), Ok(Cmd::Repair("x".into())));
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
                settings: vec![]
            })
        );
        assert_eq!(p(&["pr", "l"]), Ok(Cmd::ProfileList));
        assert_eq!(p(&["po", "l"]), Ok(Cmd::PolicyList(Listed::All)));
        // Arity is checked as for the whole word.
        assert!(p(&["ho", "i", "x"]).is_err());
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
        let err = p(&["host", "u"]).unwrap_err();
        assert_eq!(err, "'u' is ambiguous: it could be uninstall, user");
        let err = p(&["profile", "r", "x"]).unwrap_err();
        assert_eq!(err, "'r' is ambiguous: it could be remove, repair");
        // Among agents, and between an agent and a subcommand.
        let agents = &["shell", "shout", "pi", "sh"][..];
        let err = text(&parse(&os(&["s"]), agents).unwrap_err());
        assert_eq!(err, "'s' is ambiguous: it could be shell, shout, sh");
        assert_eq!(parse(&os(&["run", "sho"]), agents), Ok(run_agent("shout")));
        let err = text(&parse(&os(&["p", "list"]), agents).unwrap_err());
        assert_eq!(err, "'p' is ambiguous: it could be profile, policy, pi");
        // After `run` or an option only an agent can follow.
        assert_eq!(parse(&os(&["run", "p"]), agents), Ok(run_agent("pi")));
        assert_eq!(
            parse(&os(&["-p", "work", "p"]), agents),
            Ok(Cmd::Run {
                profile: "work".into(),
                native: false,
                browser: None,
                ios: false,
                pbcopy_decline: false,
                agent: "pi".into(),
                args: vec![]
            })
        );
        // A whole name is itself, though longer names start with it.
        assert_eq!(parse(&os(&["sh"]), agents), Ok(run_agent("sh")));
        assert_eq!(parse(&os(&["pi"]), agents), Ok(run_agent("pi")));
        // An agent named like a subcommand is one name, not two.
        assert_eq!(parse(&os(&["hos", "i"]), &["host"]), Ok(Cmd::Install));
    }

    #[test]
    fn commands_that_delete_are_written_in_full() {
        for short in ["un", "unin", "uninstal"] {
            let err = p(&["host", short]).unwrap_err();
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
        assert_eq!(p(&["host", "uninstall"]), Ok(UNINSTALL));
        assert_eq!(
            p(&["pr", "remove", "work"]),
            Ok(Cmd::ProfileRemove("work".into()))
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
        assert_eq!(
            text(&e(&["pol", "sh"])),
            "wrong arguments for sv2 policy show"
        );
        assert_eq!(
            text(&e(&["host", "install", "x"])),
            "wrong arguments for sv2 host install"
        );
        assert_eq!(
            text(&e(&["profile", "repair"])),
            "sv2 profile repair needs arguments"
        );
        assert_eq!(e(&["profile", "repair"]).command, Some("profile repair"));
        assert_eq!(text(&e(&["host"])), "sv2 host needs a subcommand");
        assert_eq!(
            text(&e(&["host", "user", "allow"])),
            "wrong arguments for sv2 host user allow"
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
        // -b without '=' names both spellings and the browsers.
        let b = e(&["-b", "chrome", "shell"]);
        assert!(b.browsers && !b.more && b.usage.len() == 2, "{b:?}");
    }

    /// Options first make the line the run shorthand; a command where the
    /// agent goes was written in the wrong order, and the error shows the
    /// right one.
    #[test]
    fn a_command_after_leading_options_shows_the_right_order() {
        let e = |v: &[&str]| parse(&os(v), &["shell", "claude"]).unwrap_err();
        let err = e(&["-p", "iostest", "github", "token"]);
        assert_eq!(
            text(&err),
            "'github' is a command, not an agent: write it first, as in: \
             sv2 github token -p iostest"
        );
        assert_eq!((err.command, err.more), (Some("github"), true));
        assert_eq!(err.suggestion, None);
        // A prefix of the command, the long option, and the words after it.
        assert_eq!(
            text(&e(&["--profile=work", "cli", "paste", "--force"])),
            "'cli' is short for the command 'clipboard', not an agent: \
             write it first, as in: sv2 clipboard paste --force -p work"
        );
        assert_eq!(
            text(&e(&["-p", "work", "github", "key", "a/b", "--write"])),
            "'github' is a command, not an agent: write it first, as in: \
             sv2 github key a/b --write -p work"
        );
        // Run takes the options before its agent.
        assert_eq!(
            text(&e(&["-p", "work", "--native", "run", "claude", "x y"])),
            "'run' is a command, not an agent: write it first, as in: \
             sv2 run -p work --native claude 'x y'"
        );
        // A command that takes no profile is shown without one.
        assert_eq!(
            text(&e(&["-p", "work", "doctor"])),
            "'doctor' is a command, not an agent: write it first, as in: sv2 doctor"
        );
        // An unknown agent is still one, with the nearest agent.
        let unknown = e(&["-p", "work", "shelx"]);
        assert_eq!(text(&unknown), "unknown agent 'shelx'");
        assert_eq!(unknown.suggestion.as_deref(), Some("shell"));
        // After `run` only an agent can follow, as before.
        assert_eq!(
            text(&e(&["run", "-p", "work", "github"])),
            "unknown agent 'github'"
        );
        // An agent is run as before, also one named like a command.
        assert_eq!(p(&["-p", "work", "shell"]), Ok(run("work", &[])));
        assert_eq!(
            parse(&os(&["-p", "default", "github"]), &["github"]),
            Ok(run_agent("github"))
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
                    settings: vec![]
                }),
                "{v:?}"
            );
        }
        assert_eq!(
            p(&["profile", "set", "work", "--policy=mine"]),
            Ok(Cmd::ProfileSet {
                name: "work".into(),
                policy: Some("mine".into()),
                settings: vec![]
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
        // Only the first word, and only in full.
        for v in [
            &["doc"][..],
            &["deploy"],
            &["run", "migrate"],
            &["-p", "work", "migrate"],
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
            &["host", "un"],
            &["host"],
            &["github"],
            &["run"],
            &["run", "shelx"],
            &["--bogus", "shell"],
            &["-p"],
            &["-p=Bad", "shell"],
            &["-b", "chrome", "shell"],
            &["-b=Bad!", "shell"],
            &["-b=moli", "-b=chrome", "shell"],
            &["--pbcopy", "shell"],
            &["--pbcopy=copy", "shell"],
            &["--native", "shell"],
            &["host", "install", "x"],
            &["host", "uninstall", "x"],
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
            &["profile", "repair"],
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
}

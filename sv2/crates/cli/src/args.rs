//! Command-line parsing.
//!
//! ```text
//! sv2 install | uninstall [--all-profiles]
//! sv2 user allow USER | user deny USER
//! sv2 profile add NAME [--policy POLICY] | profile set NAME --policy POLICY
//! sv2 profile remove NAME | profile list
//! sv2 policy list [all | policies | components]
//! sv2 policy show NAME [--expanded] | check NAME | edit NAME
//! sv2 policy new NAME [--from POLICY | --again] | rename OLD NEW
//! sv2 policy remove NAME
//! sv2 run [OPTIONS] NAME [ARGS...]   OPTIONS: --profile NAME, --native,
//!                                    --browser=NAME (-b=NAME), --ios,
//!                                    --pbcopy=decline (-D)
//! sv2 [OPTIONS] NAME [ARGS...]        shorthand for sv2 run
//! sv2 repair PATH | doctor
//! sv2 migrate [PROFILE] [--from PATH] [--dry-run]
//! sv2 agent new NAME [--from AGENT]
//! sv2 browser new NAME [--from BROWSER]
//! sv2 deploy-key [--profile NAME] OWNER/REPO [--write]
//! sv2 gh-token [--profile NAME] [--owner NAME] [--days N] [--no-browser]
//!              [login | status | logout]
//! sv2 gh-token [--days N] url [OWNER/REPO]
//! sv2 clipboard [--profile NAME] copy | paste [--force]
//! ```
//!
//! Options come before NAME. Everything after NAME goes to the agent
//! unchanged. Subcommands always win over agent names, and a first argument
//! that is neither is an error: nothing is ever looked up on `PATH`.
//!
//! A subcommand, a verb after `user` or `profile`, and an agent name may be
//! shortened to any prefix that fits exactly one name: `sv2 s` and `sv2 sh`
//! are `sv2 shell`. See `resolve` for the rules.

use std::ffi::OsString;

use sv2_common::{valid_profile, DEFAULT_PROFILE};

use crate::agent::{valid_agent_name, DefKind};
use crate::clipboard::Verb as ClipboardVerb;
use crate::credentials::TokenVerb;
use crate::policies::Listed;

pub const SUBCOMMANDS: &[&str] = &[
    "install",
    "uninstall",
    "user",
    "profile",
    "policy",
    "run",
    "repair",
    "migrate",
    "doctor",
    "deploy-key",
    "gh-token",
    "clipboard",
    "agent",
    "browser",
    "help",
];

#[derive(Debug, PartialEq, Eq)]
pub enum Cmd {
    Help,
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
    },
    ProfileSet {
        name: String,
        policy: String,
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
        /// Give the session an iOS simulator, run on the host.
        ios: bool,
        /// Make pbcopy in the session fail (SV2_PBCOPY_DECLINE), so programs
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

fn utf8(arg: &OsString, what: &str) -> Result<String, String> {
    arg.to_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("{what} is not valid UTF-8"))
}

fn exactly_one(rest: &[OsString], usage: &str) -> Result<String, String> {
    match rest {
        [one] => utf8(one, "argument"),
        _ => Err(format!("usage: {usage}")),
    }
}

fn none(rest: &[OsString], usage: &str) -> Result<(), String> {
    if rest.is_empty() {
        Ok(())
    } else {
        Err(format!("usage: {usage}"))
    }
}

const USER_VERBS: &[&str] = &["allow", "deny"];
const DEF_VERBS: &[&str] = &["list", "describe", "new"];
const PROFILE_VERBS: &[&str] = &["add", "set", "remove", "list"];
const POLICY_VERBS: &[&str] = &["list", "show", "check", "edit", "new", "rename", "remove"];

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
fn resolve<'a>(word: &str, names: &[&'a str]) -> Result<Option<&'a str>, String> {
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
        [one] if WRITTEN_IN_FULL.contains(one) => Err(format!(
            "'{word}' is short for '{one}', which must be written in full"
        )),
        [one] => Ok(Some(one)),
        many => Err(format!(
            "'{word}' is ambiguous: it could be {}",
            many.join(", ")
        )),
    }
}

/// `[OPTIONS] NAME [ARGS...]`, for both `sv2 run` and the shorthand.
fn parse_run(args: &[OsString], agents: &[&str]) -> Result<Cmd, String> {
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
        if a == "--profile" || a == "-p" {
            i += 1;
            let value = args
                .get(i)
                .ok_or_else(|| format!("{a} needs a profile name"))?;
            profile = utf8(value, "profile name")?;
        } else if let Some(value) = a.strip_prefix("--profile=") {
            profile = value.to_string();
        } else if a == "--native" {
            native = true;
        } else if a == "--browser" || a == "-b" {
            // Only with "=": a bare -b is kept free to mean a default
            // browser one day, which "-b NAME" would make ambiguous.
            return Err(format!("{a} takes its browser after '=': {a}=NAME"));
        } else if let Some(wanted) = a
            .strip_prefix("--browser=")
            .or_else(|| a.strip_prefix("-b="))
        {
            let wanted = wanted.to_string();
            if !valid_agent_name(&wanted) {
                return Err(format!("'{wanted}' is not a browser's name"));
            }
            if let Some(b) = browser.as_ref().filter(|b| **b != wanted) {
                return Err(format!("{b} and {wanted} are two browsers: use one"));
            }
            browser = Some(wanted);
        } else if a == "--ios" {
            ios = true;
        } else if a == "--pbcopy=decline" || a == "-D" {
            pbcopy_decline = true;
        } else if a == "--pbcopy" {
            return Err(format!("{a} takes its mode after '=': {a}=decline"));
        } else if let Some(mode) = a.strip_prefix("--pbcopy=") {
            return Err(format!(
                "unknown pbcopy mode '{mode}': the only one is decline"
            ));
        } else {
            return Err(format!("unknown option '{a}'"));
        }
        i += 1;
    }
    if !valid_profile(&profile) {
        return Err(format!(
            "invalid profile name '{profile}': use 1-16 characters from a-z and 0-9"
        ));
    }
    let agent = utf8(
        args.get(i)
            .ok_or("missing agent name; try: sv2 run shell")?,
        "agent name",
    )?;
    let agent = match resolve(&agent, agents)? {
        Some(name) if valid_agent_name(name) => name.to_string(),
        _ => return Err(format!("unknown agent '{agent}'")),
    };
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

/// The words of a command that takes options anywhere: `-p NAME`,
/// `--profile NAME` and `--profile=NAME` are taken out, and the rest is
/// returned with the profile.
fn take_profile(rest: &[OsString]) -> Result<(String, Vec<String>), String> {
    let mut profile = DEFAULT_PROFILE.to_string();
    let mut words = Vec::new();
    let mut it = rest.iter();
    while let Some(arg) = it.next() {
        let a = utf8(arg, "argument")?;
        if a == "-p" || a == "--profile" {
            let value = it
                .next()
                .ok_or_else(|| format!("{a} needs a profile name"))?;
            profile = utf8(value, "profile name")?;
        } else if let Some(value) = a.strip_prefix("--profile=") {
            profile = value.to_string();
        } else {
            words.push(a);
        }
    }
    if !valid_profile(&profile) {
        return Err(format!(
            "invalid profile name '{profile}': use 1-16 characters from a-z and 0-9"
        ));
    }
    Ok((profile, words))
}

fn parse_migrate(rest: &[OsString]) -> Result<Cmd, String> {
    const USAGE: &str = "usage: sv2 migrate [PROFILE] [--from PATH] [--dry-run]";
    let mut profile = None;
    let mut from = None;
    let mut dry_run = false;
    let mut it = rest.iter();
    while let Some(arg) = it.next() {
        match arg.to_str() {
            Some("--dry-run") => dry_run = true,
            Some("--from") => from = Some(it.next().ok_or("--from needs a path")?.clone()),
            Some(a) if a.starts_with('-') => return Err(format!("unknown option '{a}'; {USAGE}")),
            _ if profile.is_some() => return Err(USAGE.to_string()),
            _ => profile = Some(utf8(arg, "profile name")?),
        }
    }
    if let Some(p) = profile.as_deref().filter(|p| !valid_profile(p)) {
        return Err(format!(
            "invalid profile name '{p}': use 1-16 characters from a-z and 0-9"
        ));
    }
    Ok(Cmd::Migrate(crate::migrate::Request {
        explicit: profile.is_some(),
        profile: profile.unwrap_or_else(|| DEFAULT_PROFILE.to_string()),
        from,
        dry_run,
    }))
}

fn parse_deploy_key(rest: &[OsString]) -> Result<Cmd, String> {
    const USAGE: &str = "usage: sv2 deploy-key [--profile NAME] OWNER/REPO [--write]";
    let (profile, words) = take_profile(rest)?;
    let mut repo = None;
    let mut write = false;
    for w in words {
        match w.as_str() {
            "--write" => write = true,
            w if w.starts_with('-') => return Err(format!("unknown option '{w}'; {USAGE}")),
            _ if repo.is_some() => return Err(USAGE.to_string()),
            _ => repo = Some(w),
        }
    }
    Ok(Cmd::DeployKey {
        profile,
        repo: repo.ok_or(USAGE)?,
        write,
    })
}

fn parse_clipboard(rest: &[OsString]) -> Result<Cmd, String> {
    const USAGE: &str = "usage: sv2 clipboard [--profile NAME] copy | paste [--force]";
    let (profile, words) = take_profile(rest)?;
    // --force: paste a password too. Only for paste; copy has nothing to force.
    let verb = match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["copy"] => ClipboardVerb::Copy,
        ["paste"] => ClipboardVerb::Paste { force: false },
        ["paste", "--force"] | ["--force", "paste"] => ClipboardVerb::Paste { force: true },
        _ => return Err(USAGE.to_string()),
    };
    Ok(Cmd::Clipboard { profile, verb })
}

fn parse_gh_token(rest: &[OsString]) -> Result<Cmd, String> {
    const USAGE: &str = "usage: sv2 gh-token [--profile NAME] [--owner NAME] [--days N] [--no-browser] [login | status | logout]\n       sv2 gh-token [--days N] url [OWNER/REPO]";
    let (profile, words) = take_profile(rest)?;
    let (mut verb, mut owner, mut days, mut open_browser) = (None, None, None, true);
    let (mut url, mut repo) = (false, None);
    let mut it = words.into_iter();
    while let Some(w) = it.next() {
        let mut value = |name: &str| it.next().ok_or_else(|| format!("{name} needs a value"));
        match w.as_str() {
            "--owner" => owner = Some(value("--owner")?),
            "--days" => days = Some(value("--days")?),
            "--no-browser" => open_browser = false,
            "login" | "status" | "logout" if verb.is_none() && !url => {
                verb = Some(match w.as_str() {
                    "login" => TokenVerb::Login,
                    "status" => TokenVerb::Status,
                    _ => TokenVerb::Logout,
                });
            }
            "url" if verb.is_none() && !url => url = true,
            r if url && repo.is_none() && !r.starts_with('-') => repo = Some(w),
            _ => return Err(USAGE.to_string()),
        }
    }
    if url {
        // The form is the same for every profile: no sandbox is asked for
        // anything, and the owner is the repository's.
        if owner.is_some() || !open_browser {
            return Err(format!(
                "url takes no --owner or --no-browser: it only prints, and the owner is the repository's\n{USAGE}"
            ));
        }
        return Ok(Cmd::GhTokenUrl { repo, days });
    }
    Ok(Cmd::GhToken {
        profile,
        verb: verb.unwrap_or(TokenVerb::Login),
        owner,
        days,
        open_browser,
    })
}

/// `agents` is every agent name there is. Nothing else is ever run.
pub fn parse(args: &[OsString], agents: &[&str]) -> Result<Cmd, String> {
    let Some(first) = args.first() else {
        return Ok(Cmd::Help);
    };
    let first = utf8(first, "command")?;
    let rest = &args[1..];
    match first.as_str() {
        "-h" | "--help" => return Ok(Cmd::Help),
        "-V" | "--version" => return Ok(Cmd::Version),
        // Shorthand: `sv2 --profile work shell`.
        s if s.starts_with('-') => return parse_run(args, agents),
        _ => {}
    }
    // Subcommands come first in the list, so one always wins over an agent
    // of the same name; a prefix that fits a subcommand and an agent is
    // ambiguous and runs neither.
    let mut names = SUBCOMMANDS.to_vec();
    names.extend(agents);
    let Some(name) = resolve(&first, &names)? else {
        return Err(format!(
            "unknown command or agent '{first}'; see: sv2 --help"
        ));
    };
    let verb = |verbs: &[&'static str]| match rest.first().and_then(|a| a.to_str()) {
        Some(word) => resolve(word, verbs),
        None => Ok(None),
    };
    match name {
        "help" => Ok(Cmd::Help),
        "install" => none(rest, "sv2 install").map(|()| Cmd::Install),
        "uninstall" => match rest.iter().map(|a| a.to_str()).collect::<Vec<_>>()[..] {
            [] => Ok(Cmd::Uninstall {
                all_profiles: false,
            }),
            // Written in full, like the command: it deletes sandbox homes.
            [Some("--all-profiles")] => Ok(Cmd::Uninstall { all_profiles: true }),
            _ => Err("usage: sv2 uninstall [--all-profiles]".to_string()),
        },
        "user" => {
            const USAGE: &str = "sv2 user allow USER | sv2 user deny USER";
            match verb(USER_VERBS)? {
                Some("allow") => exactly_one(&rest[1..], USAGE).map(Cmd::UserAllow),
                Some("deny") => exactly_one(&rest[1..], USAGE).map(Cmd::UserDeny),
                _ => Err(format!("usage: {USAGE}")),
            }
        }
        "profile" => {
            const USAGE: &str = "sv2 profile add NAME [--policy POLICY] | sv2 profile set NAME --policy POLICY | sv2 profile remove NAME | sv2 profile list";
            let words: Option<Vec<&str>> = rest.iter().map(|a| a.to_str()).collect();
            let words = words.ok_or("an argument is not valid UTF-8")?;
            let after = words.get(1..).unwrap_or(&[]);
            match (verb(PROFILE_VERBS)?, after) {
                (Some("add"), [name]) => Ok(Cmd::ProfileAdd {
                    name: (*name).into(),
                    policy: None,
                }),
                (Some("add"), [name, "--policy", policy]) => Ok(Cmd::ProfileAdd {
                    name: (*name).into(),
                    policy: Some((*policy).into()),
                }),
                (Some("set"), [name, "--policy", policy]) => Ok(Cmd::ProfileSet {
                    name: (*name).into(),
                    policy: (*policy).into(),
                }),
                (Some("remove"), _) => exactly_one(&rest[1..], USAGE).map(Cmd::ProfileRemove),
                (Some("list"), _) => none(&rest[1..], USAGE).map(|()| Cmd::ProfileList),
                _ => Err(format!("usage: {USAGE}")),
            }
        }
        "policy" => {
            const USAGE: &str = "sv2 policy list [all | policies | components] | show NAME [--expanded] | check NAME | edit NAME | new NAME [--from POLICY | --again] | rename OLD NEW | remove NAME";
            let words: Option<Vec<&str>> = rest.iter().map(|a| a.to_str()).collect();
            let words = words.ok_or("an argument is not valid UTF-8")?;
            let after = words.get(1..).unwrap_or(&[]);
            let name = |n: &str| n.to_string();
            match (verb(POLICY_VERBS)?, after) {
                (Some("list"), []) => Ok(Cmd::PolicyList(Listed::All)),
                // Shortened as a verb may be: `sv2 policy list c`.
                (Some("list"), [what]) => resolve(what, Listed::WORDS)?
                    .and_then(Listed::from_word)
                    .map(Cmd::PolicyList)
                    .ok_or_else(|| format!("usage: {USAGE}")),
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
                _ => Err(format!("usage: {USAGE}")),
            }
        }
        "run" => parse_run(rest, agents),
        "repair" => match rest {
            [path] => Ok(Cmd::Repair(path.clone())),
            _ => Err("usage: sv2 repair PATH".to_string()),
        },
        "migrate" => parse_migrate(rest),
        "doctor" => none(rest, "sv2 doctor").map(|()| Cmd::Doctor),
        "deploy-key" => parse_deploy_key(rest),
        "gh-token" => parse_gh_token(rest),
        "clipboard" => parse_clipboard(rest),
        "agent" | "browser" => {
            let (kind, other) = if name == "agent" {
                (DefKind::Agent, "AGENT")
            } else {
                (DefKind::Browser, "BROWSER")
            };
            let usage =
                format!("usage: sv2 {name} list | describe NAME | new NAME [--from {other}]");
            let words: Option<Vec<&str>> = rest.iter().map(|a| a.to_str()).collect();
            let words = words.ok_or("an argument is not valid UTF-8")?;
            let verb = match (verb(DEF_VERBS)?, words.get(1..).unwrap_or(&[])) {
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
                _ => return Err(usage),
            };
            Ok(Cmd::Def(kind, verb))
        }
        // Shorthand: `sv2 shell`. `parse_run` reads the same word again and,
        // among agents alone, finds the same one.
        _ => parse_run(args, agents),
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

    fn p(v: &[&str]) -> Result<Cmd, String> {
        parse(&os(v), &["shell"])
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
        assert_eq!(p(&[]), Ok(Cmd::Help));
        assert_eq!(p(&["--help"]), Ok(Cmd::Help));
        assert_eq!(p(&["--version"]), Ok(Cmd::Version));
        assert_eq!(p(&["install"]), Ok(Cmd::Install));
        assert_eq!(p(&["uninstall"]), Ok(UNINSTALL));
        assert_eq!(
            p(&["user", "allow", "sam"]),
            Ok(Cmd::UserAllow("sam".into()))
        );
        assert_eq!(p(&["user", "deny", "sam"]), Ok(Cmd::UserDeny("sam".into())));
        assert_eq!(
            p(&["profile", "add", "work"]),
            Ok(Cmd::ProfileAdd {
                name: "work".into(),
                policy: None
            })
        );
        assert_eq!(
            p(&["profile", "remove", "work"]),
            Ok(Cmd::ProfileRemove("work".into()))
        );
        assert_eq!(p(&["profile", "list"]), Ok(Cmd::ProfileList));
        assert_eq!(p(&["doctor"]), Ok(Cmd::Doctor));
        assert_eq!(p(&["repair", "x"]), Ok(Cmd::Repair("x".into())));
        // The path is not an option list and not an agent line.
        assert_eq!(
            p(&["repair", "--profile"]),
            Ok(Cmd::Repair("--profile".into()))
        );
    }

    #[test]
    fn profile_policies() {
        assert_eq!(
            p(&["profile", "add", "work", "--policy", "offline"]),
            Ok(Cmd::ProfileAdd {
                name: "work".into(),
                policy: Some("offline".into())
            })
        );
        assert_eq!(
            p(&["profile", "set", "work", "--policy", "mine"]),
            Ok(Cmd::ProfileSet {
                name: "work".into(),
                policy: "mine".into()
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
    fn policy_commands() {
        assert_eq!(p(&["policy", "list"]), Ok(Cmd::PolicyList(Listed::All)));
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
            &["policy"][..],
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
            Ok(Cmd::Uninstall { all_profiles: true })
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
        assert_eq!(p(&["a", "n", "codex"]), new(agent, "codex", None));
        assert_eq!(
            p(&["browser", "new", "lite", "--from", "moli"]),
            new(browser, "lite", Some("moli"))
        );
        assert_eq!(p(&["agent", "list"]), Ok(Cmd::Def(agent, DefVerb::List)));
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
            &["agent"][..],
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
            Err("usage: sv2 browser list | describe NAME | new NAME [--from BROWSER]".into())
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
        assert_eq!(p(&["migrate"]), m("default", false, None, false));
        assert_eq!(p(&["migrate", "work"]), m("work", true, None, false));
        assert_eq!(p(&["migrate", "default"]), m("default", true, None, false));
        assert_eq!(
            p(&["migrate", "--dry-run", "x", "--from", "/a b"]),
            m("x", true, Some("/a b"), true)
        );
        assert_eq!(p(&["mi", "--dry-run"]), m("default", false, None, true));
        for bad in [
            &["migrate", "a", "b"][..],
            &["migrate", "--from"],
            &["migrate", "Work"],
            &["migrate", "--force"],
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
            p(&["deploy-key", "octocat/Hello-World"]),
            key("default", false)
        );
        assert_eq!(
            p(&["deploy-key", "octocat/Hello-World", "--write"]),
            key("default", true)
        );
        assert_eq!(
            p(&["deploy-key", "-p", "work", "--write", "octocat/Hello-World"]),
            key("work", true)
        );
        assert_eq!(
            p(&["deploy-key", "octocat/Hello-World", "--profile=work"]),
            key("work", false)
        );
        for bad in [
            &["deploy-key"][..],
            &["deploy-key", "--write"][..],
            &["deploy-key", "a/b", "c/d"][..],
            &["deploy-key", "a/b", "--force"][..],
            &["deploy-key", "a/b", "-w"][..],
            &["deploy-key", "a/b", "-p"][..],
            &["deploy-key", "a/b", "-p", "Bad"][..],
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
            })
        };
        assert_eq!(
            p(&["gh-token"]),
            token("default", TokenVerb::Login, None, None, true)
        );
        assert_eq!(
            p(&["gh-token", "status", "-p", "work"]),
            token("work", TokenVerb::Status, None, None, true)
        );
        assert_eq!(
            p(&[
                "gh-token",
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
            p(&["gh-token", "logout"]),
            token("default", TokenVerb::Logout, None, None, true)
        );
        let url = |repo: Option<&str>, days: Option<&str>| {
            Ok(Cmd::GhTokenUrl {
                repo: repo.map(Into::into),
                days: days.map(Into::into),
            })
        };
        assert_eq!(p(&["gh-token", "url"]), url(None, None));
        assert_eq!(p(&["gh-token", "url", "a/b"]), url(Some("a/b"), None));
        assert_eq!(
            p(&["gh-token", "--days", "30", "url", "a/b"]),
            url(Some("a/b"), Some("30"))
        );
        assert_eq!(
            p(&["gh-token", "url", "a/b", "--days", "30"]),
            url(Some("a/b"), Some("30"))
        );
        // The form does not depend on the profile.
        assert_eq!(p(&["gh-token", "-p", "work", "url"]), url(None, None));
        for bad in [
            &["gh-token", "url", "a/b", "c/d"][..],
            &["gh-token", "url", "-x"][..],
            &["gh-token", "login", "url"][..],
            &["gh-token", "--owner", "o", "url", "a/b"][..],
            &["gh-token", "--no-browser", "url"][..],
            &["gh-token", "revoke"][..],
            &["gh-token", "login", "status"][..],
            &["gh-token", "--owner"][..],
            &["gh-token", "--days"][..],
            &["gh-token", "--token", "x"][..],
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
            &["install", "x"][..],
            &["uninstall", "--all"][..],
            &["user"][..],
            &["user", "allow"][..],
            &["user", "allow", "a", "b"][..],
            &["user", "list"][..],
            &["profile"][..],
            &["profile", "add"][..],
            &["profile", "list", "x"][..],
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
            Err("-b takes its browser after '=': -b=NAME".into())
        );
        assert_eq!(
            p(&["--browser", "shell"]),
            Err("--browser takes its browser after '=': --browser=NAME".into())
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
        let native = |profile: &str| Cmd::Run {
            profile: profile.into(),
            native: true,
            browser: None,
            ios: false,
            pbcopy_decline: false,
            agent: "shell".into(),
            args: vec![],
        };
        assert_eq!(p(&["run", "--native", "shell"]), Ok(native("default")));
        assert_eq!(p(&["--native", "shell"]), Ok(native("default")));
        assert_eq!(p(&["--native", "-p", "work", "s"]), Ok(native("work")));
        assert_eq!(p(&["-p", "work", "--native", "s"]), Ok(native("work")));
        // After the agent it is the agent's argument.
        assert_eq!(p(&["shell", "--native"]), Ok(run("default", &["--native"])));
        // It is not shortened, and takes no value.
        assert!(p(&["--nat", "shell"]).is_err());
        assert!(p(&["--native=yes", "shell"]).is_err());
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
            parse(&os(&["run", "install"]), everything),
            Ok(run_agent("install"))
        );
        for name in SUBCOMMANDS {
            assert!(
                !matches!(parse(&os(&[name]), everything), Ok(Cmd::Run { .. })),
                "{name} was treated as an agent"
            );
        }
        // Nor does a prefix reach the agent past the subcommand.
        assert_eq!(parse(&os(&["inst"]), everything), Ok(Cmd::Install));
        assert_eq!(parse(&os(&["doc"]), everything), Ok(Cmd::Doctor));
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
        assert_eq!(p(&["h"]), Ok(Cmd::Help));
        assert_eq!(p(&["do"]), Ok(Cmd::Doctor));
        assert_eq!(p(&["rep", "x"]), Ok(Cmd::Repair("x".into())));
        assert_eq!(p(&["us", "a", "sam"]), Ok(Cmd::UserAllow("sam".into())));
        assert_eq!(p(&["us", "d", "sam"]), Ok(Cmd::UserDeny("sam".into())));
        assert_eq!(
            p(&["pr", "a", "work"]),
            Ok(Cmd::ProfileAdd {
                name: "work".into(),
                policy: None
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
        let err = p(&["r", "x"]).unwrap_err();
        assert_eq!(err, "'r' is ambiguous: it could be run, repair");
        let err = p(&["u"]).unwrap_err();
        assert_eq!(err, "'u' is ambiguous: it could be uninstall, user");
        // Among agents, and between an agent and a subcommand.
        let agents = &["shell", "shout", "pi", "sh"][..];
        let err = parse(&os(&["s"]), agents).unwrap_err();
        assert_eq!(err, "'s' is ambiguous: it could be shell, shout, sh");
        assert_eq!(parse(&os(&["run", "sho"]), agents), Ok(run_agent("shout")));
        let err = parse(&os(&["p", "list"]), agents).unwrap_err();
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
        assert_eq!(parse(&os(&["inst"]), &["install"]), Ok(Cmd::Install));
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
        for short in ["r", "rem", "remov"] {
            let err = p(&["profile", short, "work"]).unwrap_err();
            assert!(
                err.contains("'remove', which must be written in full"),
                "{err}"
            );
        }
        assert_eq!(p(&["uninstall"]), Ok(UNINSTALL));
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
        // An agent cannot make a prefix of `uninstall` mean something else...
        let err = parse(&os(&["un"]), &["unzip"]).unwrap_err();
        assert_eq!(err, "'un' is ambiguous: it could be uninstall, unzip");
        // ...and an agent named `remove` is spelled out too: the list of
        // such words is one list, whatever the word names.
        assert!(parse(&os(&["run", "rem"]), &["remove"]).is_err());
        assert_eq!(
            parse(&os(&["run", "remove"]), &["remove"]),
            Ok(run_agent("remove"))
        );
    }
}

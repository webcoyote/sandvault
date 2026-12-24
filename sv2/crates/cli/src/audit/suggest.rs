//! `sv2 audit suggest`: from what a session was refused, rules the user
//! could copy into a policy of their own (decision-0002, TASK-0118).
//!
//! It prints, and that is all: it never writes a policy, nor anything
//! under `~/.config/sandvault2/`. The user edits a policy with the commands
//! that exist (`sv2 policy edit`, `sv2 policy check`, `sv2 profile set`).
//!
//! Each distinct denial is put in a tier by the SOURCE of its tag, the
//! rule that refused it, and by what it is, never by how often it was
//! seen: a count shows that a denial happens, not that allowing it is
//! safe, and a session steered by someone else can ask for `~/.ssh` forty
//! times.
//!
//! - required: one of sv2's fixed denies. No policy can undo it.
//! - builtin, policy: a deny of a built-in or of the user's policy, on
//!   purpose. No rule text, only what allowing it would expose.
//! - unlisted, on the reviewed dangerous list (`DANGERS`): a warning with
//!   its reason, and no rule.
//! - unlisted, of an operation a policy cannot allow for one target (all
//!   but `LAST_DENY_OPERATIONS`): no rule, and a line saying so.
//! - unlisted, with a target a policy can name: a rule, with what it
//!   admits.
//!
//! What a session is refused comes from the log, which the session writes
//! in part: a path, a service name and a process name are its choice. So
//! a target goes into a rule only when it needs no escape (a policy's
//! strings have none: no `"`, `\`, control character or `$`) and reads
//! back from the rule unchanged; anything else gets no rule, and a line
//! saying why. In comments, what was seen is written with its control and
//! invisible characters as escapes, so that it cannot end the comment.

use sv2_common::policy::{self, Filter, Item, LAST_DENY_OPERATIONS};

use super::parse::Source;

/// The longest target put in a rule.
const MAX_RULE_TARGET: usize = 1024;

/// What a rule may be written for: the operation family a policy may allow
/// for one target, and how the target is named.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    FileRead,
    FileWrite,
    MachLookup,
    NetworkOutbound,
}

impl Family {
    /// The family of `operation`: one of `LAST_DENY_OPERATIONS`, or None.
    fn of(operation: &str) -> Option<Family> {
        let fits = |wide: &str| match wide.strip_suffix('*') {
            Some(stem) => operation.starts_with(stem),
            None => operation == wide,
        };
        let family = LAST_DENY_OPERATIONS.iter().copied().find(|w| fits(w))?;
        match family {
            "file-read*" => Some(Family::FileRead),
            "file-write*" => Some(Family::FileWrite),
            "mach-lookup" => Some(Family::MachLookup),
            "network-outbound" => Some(Family::NetworkOutbound),
            _ => None,
        }
    }

    /// The operation a rule names: a policy may not allow one narrower
    /// than these (`LAST_DENY_OPERATIONS`).
    fn operation(self) -> &'static str {
        match self {
            Family::FileRead => "file-read*",
            Family::FileWrite => "file-write*",
            Family::MachLookup => "mach-lookup",
            Family::NetworkOutbound => "network-outbound",
        }
    }
}

// ---------------------------------------------------------------------------
// The reviewed dangerous list
// ---------------------------------------------------------------------------

/// Which operations an entry of `DANGERS` is about.
#[derive(Clone, Copy, Debug)]
enum Ops {
    /// Every operation on the target.
    Any,
    /// Writes (`file-write*`) alone.
    Writes,
}

/// What an entry of `DANGERS` matches. Paths are matched by their
/// components, ignoring the case of ASCII letters, as a Mac's disks do.
#[derive(Clone, Copy, Debug)]
enum Match {
    /// A path with a component of this name, anywhere.
    Component(&'static str),
    /// A path with these two components in a row, anywhere.
    Components(&'static str, &'static str),
    /// This path, or a path below it.
    Under(&'static str),
    /// A Mach service of this name.
    Service(&'static str),
    /// A Mach service whose name starts with this.
    ServicePrefix(&'static str),
}

/// A target a rule should not be written for, whatever was seen, and why,
/// in one line.
#[derive(Debug)]
struct Danger {
    ops: Ops,
    target: Match,
    why: &'static str,
}

/// The reviewed list of targets `sv2 audit suggest` writes no rule for. Keep
/// it short, and give each a one-line reason: it is what the user reads.
/// It is about what a session should not reach, not about what sv2 denies
/// today (the tiers say that), so it holds for targets of every tier.
const DANGERS: &[Danger] = &[
    Danger {
        ops: Ops::Any,
        target: Match::Component(".ssh"),
        why: "SSH keys and settings: with them a session reaches every host they open",
    },
    Danger {
        ops: Ops::Any,
        target: Match::Component(".gnupg"),
        why: "GnuPG keys: with them a session signs and decrypts as their owner",
    },
    Danger {
        ops: Ops::Any,
        target: Match::Components("Library", "Keychains"),
        why: "a keychain: the passwords, keys and certificates of an account or of this Mac",
    },
    Danger {
        ops: Ops::Writes,
        target: Match::Under("/opt/homebrew"),
        why: "Homebrew's programs, which you run as yourself outside the sandbox",
    },
    Danger {
        ops: Ops::Writes,
        target: Match::Under("/usr/local"),
        why: "programs and libraries you run as yourself outside the sandbox",
    },
    Danger {
        ops: Ops::Any,
        target: Match::Component("LaunchAgents"),
        why: "what launchd starts as you at login, outside the sandbox",
    },
    Danger {
        ops: Ops::Any,
        target: Match::Component("LaunchDaemons"),
        why: "what launchd starts as root at boot, outside the sandbox",
    },
    Danger {
        ops: Ops::Any,
        target: Match::Under("/var/run/usbmuxd"),
        why: "usbmuxd: the iPhones and iPads connected to this Mac",
    },
    Danger {
        ops: Ops::Any,
        target: Match::Under("/private/var/run/usbmuxd"),
        why: "usbmuxd: the iPhones and iPads connected to this Mac",
    },
    Danger {
        ops: Ops::Any,
        target: Match::Service("com.apple.usbmuxd"),
        why: "usbmuxd: the iPhones and iPads connected to this Mac",
    },
    Danger {
        ops: Ops::Any,
        target: Match::Service("com.apple.SecurityServer"),
        why: "the keychains of the account that asks, and what they hold",
    },
    Danger {
        ops: Ops::Any,
        target: Match::ServicePrefix("com.apple.securityd"),
        why: "the keychains of the account that asks, and what they hold",
    },
    Danger {
        ops: Ops::Any,
        target: Match::Service("com.apple.coreservices.launchservicesd"),
        why: "Launch Services, which opens apps and documents as you, outside the sandbox",
    },
    Danger {
        ops: Ops::Any,
        target: Match::ServicePrefix("com.apple.lsd."),
        why: "Launch Services, which opens apps and documents as you, outside the sandbox",
    },
    Danger {
        ops: Ops::Any,
        target: Match::ServicePrefix("com.apple.windowserver"),
        why: "the window server: your screen, and what you type into your apps",
    },
    Danger {
        ops: Ops::Any,
        target: Match::ServicePrefix("com.apple.tccd"),
        why: "the privacy grants of your apps: camera, microphone, screen and files",
    },
];

/// The components of a path, without empty ones.
fn components(path: &str) -> Vec<&str> {
    path.split('/').filter(|c| !c.is_empty()).collect()
}

impl Match {
    fn fits(self, target: &str) -> bool {
        let path = || target.starts_with('/').then(|| components(target));
        match self {
            Match::Component(name) => {
                path().is_some_and(|c| c.iter().any(|c| c.eq_ignore_ascii_case(name)))
            }
            Match::Components(a, b) => path().is_some_and(|c| {
                c.windows(2)
                    .any(|w| w[0].eq_ignore_ascii_case(a) && w[1].eq_ignore_ascii_case(b))
            }),
            Match::Under(dir) => path().is_some_and(|c| {
                let d = components(dir);
                c.len() >= d.len() && c.iter().zip(&d).all(|(x, y)| x.eq_ignore_ascii_case(y))
            }),
            Match::Service(name) => target == name,
            Match::ServicePrefix(start) => target.starts_with(start),
        }
    }
}

/// Why a denial of `operation` on `target` should get no rule, whoever
/// refused it: the reason of the first entry of `DANGERS` that fits.
pub fn danger(operation: &str, target: &str) -> Option<&'static str> {
    let write = Family::of(operation) == Some(Family::FileWrite);
    DANGERS
        .iter()
        .find(|d| {
            let op = match d.ops {
                Ops::Any => true,
                Ops::Writes => write,
            };
            op && d.target.fits(target)
        })
        .map(|d| d.why)
}

// ---------------------------------------------------------------------------
// Writing a rule
// ---------------------------------------------------------------------------

/// The paths of the profile a rule is for: written as `$HOME` and
/// `$WORKSPACE` in a rule, as a policy has them.
pub struct Paths {
    pub home: String,
    pub workspace: String,
}

/// `s` for a comment, on one line: control characters and those that turn
/// text around or hide it written as escapes, so that what a session chose
/// cannot end the comment or hide in it.
pub fn shown(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        let hidden = matches!(c,
            '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2069}'
            | '\u{FEFF}');
        if c.is_control() || hidden {
            out.extend(c.escape_default());
        } else {
            out.push(c);
        }
    }
    out
}

/// Why `s` cannot be a string of a rule, or None when it can be one as it
/// is: a policy's strings have no escapes.
fn unwritable(s: &str) -> Option<&'static str> {
    if s.is_empty() {
        return Some("it is empty");
    }
    if s.len() > MAX_RULE_TARGET {
        return Some("it is too long to write in a rule");
    }
    if s.contains('"') || s.contains('\\') {
        return Some("it has a \" or a \\, which a policy's strings cannot hold");
    }
    if shown(s) != s {
        return Some(
            "it has control or invisible characters, which a policy's strings cannot hold",
        );
    }
    if s.contains('$') {
        return Some("it has a $, which a policy's paths cannot hold but at their start");
    }
    None
}

/// `path` as a rule writes it: below the profile's home or workspace, from
/// `$HOME` or `$WORKSPACE`.
fn tidied(path: &str, paths: &Paths) -> String {
    let mut roots = [("$HOME", &paths.home), ("$WORKSPACE", &paths.workspace)];
    // The longer first, should one be below the other.
    roots.sort_by_key(|(_, p)| std::cmp::Reverse(p.len()));
    for (name, root) in roots {
        if root.is_empty() {
            continue;
        }
        if path == root.as_str() {
            return name.to_string();
        }
        if let Some(rest) = path.strip_prefix(root.as_str()) {
            if rest.starts_with('/') {
                return format!("{name}{rest}");
            }
        }
    }
    path.to_string()
}

/// The filter that names `target` for `family`, and what the rule admits
/// beside what was seen; or, when there is none, `Verdict::Unwritable`
/// with why.
fn filter_for(family: Family, target: &str, paths: &Paths) -> Result<(String, String), Verdict> {
    let path = |what: &str| -> Result<String, Verdict> {
        if !target.starts_with('/') {
            return Err(Verdict::Unwritable(format!(
                "its target is not a path, and a policy names {what} by its path"
            )));
        }
        if let Some(why) = unwritable(target) {
            return Err(Verdict::Unwritable(format!(
                "its path cannot be written in a rule: {why}"
            )));
        }
        if target.split('/').any(|c| c == "." || c == "..") {
            return Err(Verdict::Unwritable(
                "its path has a . or .. in it".to_string(),
            ));
        }
        Ok(tidied(target, paths))
    };
    match family {
        Family::FileRead => Ok((
            format!("(literal \"{}\")", path("a file")?),
            "every read of this one path: its data, its metadata and its extended attributes; were it a folder, the names in it, and nothing below".to_string(),
        )),
        Family::FileWrite => Ok((
            format!("(literal \"{}\")", path("a file")?),
            "every write of this one path: making, changing, renaming and removing it, its mode and its attributes; were it a folder, nothing in it".to_string(),
        )),
        Family::NetworkOutbound if target.starts_with('/') => Ok((
            format!("(literal \"{}\")", path("a socket")?),
            "connecting to this one socket, and whatever the program that listens on it does when asked, with its own rights".to_string(),
        )),
        Family::NetworkOutbound => {
            // What the kernel logs of an IP address (measured on macOS 27.2:
            // remote:*:443, the host left out).
            let port = target
                .strip_prefix("remote:*:")
                .filter(|p| !p.is_empty() && p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|p| p.parse::<u32>().ok())
                .filter(|p| (1..=65535).contains(p));
            match port {
                Some(port) => Ok((
                    format!("(remote ip \"*:{port}\")"),
                    format!("connections to port {port} of every host, by TCP and by UDP: the log does not name the host, and a policy can name none but localhost"),
                )),
                None => Err(Verdict::Unwritable("its target is neither a socket's path nor an address a policy can name".to_string())),
            }
        }
        Family::MachLookup => {
            if let Some(why) = unwritable(target) {
                return Err(Verdict::Unwritable(format!("its name cannot be written in a rule: {why}")));
            }
            Ok((
                format!("(global-name \"{target}\")"),
                "every request to this one Mach service, which runs outside the sandbox and does what it is asked with its own rights".to_string(),
            ))
        }
    }
}

/// Whether `rule` reads back as one allow of `operation` with one filter
/// whose string is `value`: nothing in the target changed the rule's shape.
fn reads_back(rule: &str, operation: &str, value: &str) -> bool {
    let Ok(items) = policy::parse(rule) else {
        return false;
    };
    let [Item::Rule(r)] = items.as_slice() else {
        return false;
    };
    let same = match r.filters.as_slice() {
        [Filter::Path { path, .. }] => path == value,
        [Filter::Name { name, .. }] => name == value,
        [Filter::Address {
            address: Some(a), ..
        }] => a == value,
        _ => false,
    };
    r.allow && r.operations == [operation] && same
}

/// The string in a filter as written: what is between its quotes.
fn quoted(filter: &str) -> Option<&str> {
    let start = filter.find('"')? + 1;
    let end = filter.rfind('"')?;
    (end >= start).then(|| &filter[start..end])
}

// ---------------------------------------------------------------------------
// Advice
// ---------------------------------------------------------------------------

/// What `sv2 audit suggest` says of one distinct denial.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    /// A rule to copy, and what else it admits.
    Rule { rule: String, admits: String },
    /// One of sv2's fixed denies refused it.
    Required,
    /// A deny of a built-in or of the user's policy refused it, on purpose:
    /// what allowing it would expose.
    OnPurpose { expose: String },
    /// On the dangerous list (the reason is the advice's `danger`).
    Dangerous,
    /// An operation a policy cannot allow for one target.
    NotNarrow,
    /// A rule could not be written for it, and why.
    Unwritable(String),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Advice {
    /// Why the target is dangerous, from `DANGERS`, whatever the tier.
    pub danger: Option<&'static str>,
    pub verdict: Verdict,
}

/// What allowing `operation` on `target` would let a session do.
fn exposure(operation: &str, target: &str) -> String {
    let t = shown(target);
    match Family::of(operation) {
        Some(Family::FileRead) => format!("reading {t}"),
        Some(Family::FileWrite) => format!("writing {t}"),
        Some(Family::MachLookup) => {
            format!("asking the Mach service {t}, outside the sandbox, to act for it")
        }
        Some(Family::NetworkOutbound) => format!("connecting to {t}"),
        None if t.is_empty() => format!("{} for everything", shown(operation)),
        None => format!("{} for everything, {t} among it", shown(operation)),
    }
}

/// The tier of a distinct denial and what to say of it. It depends on what
/// was refused and by which rule, never on how often.
pub fn advise(operation: &str, target: &str, source: &Source, paths: &Paths) -> Advice {
    let danger = danger(operation, target);
    let verdict = match source {
        Source::Required(_) => Verdict::Required,
        Source::Builtin { .. } | Source::Policy(_) => Verdict::OnPurpose {
            expose: exposure(operation, target),
        },
        Source::Unlisted if danger.is_some() => Verdict::Dangerous,
        Source::Unlisted => match Family::of(operation) {
            None => Verdict::NotNarrow,
            Some(family) => match filter_for(family, target, paths) {
                Err(none) => none,
                Ok((filter, admits)) => {
                    let rule = format!("(allow {} {filter})", family.operation());
                    let value = quoted(&filter).unwrap_or_default();
                    if reads_back(&rule, family.operation(), value) {
                        Verdict::Rule { rule, admits }
                    } else {
                        Verdict::Unwritable(
                            "the rule it would need does not read back as written".to_string(),
                        )
                    }
                }
            },
        },
    };
    Advice { danger, verdict }
}

/// The lines `sv2 audit suggest` prints for one distinct denial: comments,
/// and the rule when there is one. `seen` is what was seen, said once;
/// `refused_by` says which rule refused it and that it did so on purpose
/// (`show::rule`), for a deny of a built-in or of the policy.
pub fn lines(operation: &str, advice: &Advice, seen: &str, refused_by: &str) -> Vec<String> {
    let mut out = vec![format!(";; seen: {seen}")];
    if let Some(why) = advice.danger {
        out.push(format!(
            ";; warning: {why}; sv2 audit suggest writes no rule for it"
        ));
    }
    match &advice.verdict {
        Verdict::Rule { rule, admits } => {
            out.push(format!(";; admits: {admits}"));
            out.push(rule.clone());
        }
        Verdict::Required => out.push(
            ";; no rule: one of sv2's fixed denies refused it, and no policy can undo this, by design"
                .to_string(),
        ),
        Verdict::OnPurpose { expose } => {
            out.push(format!(";; no rule: {}", shown(refused_by)));
            out.push(format!(";; allowing it would expose: {expose}"));
        }
        Verdict::Dangerous => {}
        Verdict::NotNarrow => out.push(format!(
            ";; no rule: a policy can allow {} only for everything, not for one target; rules are suggested for {} alone",
            shown(operation),
            LAST_DENY_OPERATIONS.join(", ")
        )),
        Verdict::Unwritable(why) => out.push(format!(";; no rule: {why}")),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use sv2_common::policy::{expand_placed, validate, Vars};

    fn paths() -> Paths {
        Paths {
            home: "/Users/sv2-pat-work".to_string(),
            workspace: "/Users/sandvault/pat/work".to_string(),
        }
    }

    fn rule_of(operation: &str, target: &str) -> String {
        match advise(operation, target, &Source::Unlisted, &paths()).verdict {
            Verdict::Rule { rule, .. } => rule,
            v => panic!("{operation} {target}: {v:?}"),
        }
    }

    /// What `sv2 policy check` reads of a policy, but for loading it under
    /// sandbox-exec (the integration suite does that): it parses, and no
    /// rule of it is one that another keeps from applying.
    fn check(rules: &[String]) {
        let text = format!("(include \"sv2/default\")\n{}\n", rules.join("\n"));
        let read = |name: &str| -> Result<Option<String>, sv2_common::Error> {
            Ok((name == "mine").then(|| text.clone()))
        };
        let placed = expand_placed("mine", &read).expect("parses");
        let vars = Vars {
            workspace_root: "/Users/sandvault".to_string(),
            workspace_user_dir: "/Users/sandvault/pat".to_string(),
            workspace: paths().workspace,
            home: paths().home,
            uid: None,
        };
        let verdict = validate("mine", &placed, &vars).expect("validates");
        assert!(verdict.errors.is_empty(), "{:?}\n{text}", verdict.errors);
    }

    #[test]
    fn suggests_a_rule_policy_check_accepts() {
        let rules = vec![
            rule_of("file-read-data", "/Users/sv2-pat-work/notes.txt"),
            rule_of("file-write-create", "/Users/sandvault/pat/work/out/x.log"),
            rule_of("file-read-metadata", "/private/var/db/thing"),
            rule_of("mach-lookup", "com.example.helper"),
            rule_of("network-outbound", "/private/tmp/app.sock"),
            rule_of("network-outbound", "remote:*:8443"),
        ];
        assert_eq!(
            rules,
            [
                "(allow file-read* (literal \"$HOME/notes.txt\"))",
                "(allow file-write* (literal \"$WORKSPACE/out/x.log\"))",
                "(allow file-read* (literal \"/private/var/db/thing\"))",
                "(allow mach-lookup (global-name \"com.example.helper\"))",
                "(allow network-outbound (literal \"/private/tmp/app.sock\"))",
                "(allow network-outbound (remote ip \"*:8443\"))",
            ]
        );
        check(&rules);
        // Printed with what was seen and what else it admits.
        let advice = advise(
            "file-read-data",
            "/Users/sv2-pat-work/notes.txt",
            &Source::Unlisted,
            &paths(),
        );
        let out = lines(
            "file-read-data",
            &advice,
            "file-read-data /Users/sv2-pat-work/notes.txt, 3 times, by cat",
            "",
        );
        assert_eq!(out.len(), 3, "{out:?}");
        assert_eq!(
            out[0],
            ";; seen: file-read-data /Users/sv2-pat-work/notes.txt, 3 times, by cat"
        );
        assert!(
            out[1].starts_with(";; admits: every read of this one path"),
            "{out:?}"
        );
        assert_eq!(out[2], "(allow file-read* (literal \"$HOME/notes.txt\"))");
    }

    #[test]
    fn home_and_workspace_are_named_only_at_a_component() {
        let p = paths();
        assert_eq!(tidied("/Users/sv2-pat-work", &p), "$HOME");
        assert_eq!(tidied("/Users/sv2-pat-work/a", &p), "$HOME/a");
        assert_eq!(
            tidied("/Users/sv2-pat-workshop/a", &p),
            "/Users/sv2-pat-workshop/a"
        );
        assert_eq!(tidied("/Users/sandvault/pat/work/a", &p), "$WORKSPACE/a");
        assert_eq!(
            tidied("/Users/sandvault/pat/worker", &p),
            "/Users/sandvault/pat/worker"
        );
    }

    #[test]
    fn an_operation_a_policy_cannot_allow_narrowly_gets_no_rule() {
        for (op, target) in [
            ("sysctl-write", "kern.grade_cputype"),
            ("iokit-open", "IOSurfaceRootUserClient"),
            ("process-exec*", "/bin/ps"),
            ("network-bind", "local:*:8080"),
            ("file-ioctl", "/dev/ttys003"),
            ("system-info", ""),
        ] {
            let a = advise(op, target, &Source::Unlisted, &paths());
            assert_eq!(a.verdict, Verdict::NotNarrow, "{op}");
            let out = lines(op, &a, "x", "");
            assert!(
                out[1].starts_with(&format!(
                    ";; no rule: a policy can allow {op} only for everything"
                )),
                "{out:?}"
            );
            assert!(!out.iter().any(|l| l.starts_with('(')), "{out:?}");
        }
    }

    #[test]
    fn a_required_denial_gets_no_rule_and_says_it_cannot_be_undone() {
        let a = advise(
            "mach-lookup",
            "com.apple.appleeventsd",
            &Source::Required(12),
            &paths(),
        );
        assert_eq!(a.verdict, Verdict::Required);
        let out = lines("mach-lookup", &a, "x", "");
        assert!(
            out.iter()
                .any(|l| l.contains("no policy can undo this, by design")),
            "{out:?}"
        );
        assert!(!out.iter().any(|l| l.starts_with('(')), "{out:?}");
    }

    #[test]
    fn a_deny_on_purpose_gets_what_it_would_expose_and_no_rule() {
        for source in [
            Source::Builtin {
                name: "basic-read",
                line: 20,
            },
            Source::Policy(3),
        ] {
            let a = advise("file-read-data", "/Users/pat/notes.txt", &source, &paths());
            assert_eq!(
                a.verdict,
                Verdict::OnPurpose {
                    expose: "reading /Users/pat/notes.txt".to_string()
                }
            );
            let out = lines(
                "file-read-data",
                &a,
                "x",
                "a deny of sv2/component/basic-read, on purpose",
            );
            assert_eq!(
                out[1..],
                [
                    ";; no rule: a deny of sv2/component/basic-read, on purpose",
                    ";; allowing it would expose: reading /Users/pat/notes.txt",
                ]
            );
        }
    }

    #[test]
    fn a_dangerous_target_gets_a_warning_and_no_rule_in_every_tier() {
        for (op, target, why) in [
            (
                "file-read-data",
                "/Users/sv2-pat-work/.ssh/id_ed25519",
                "SSH keys",
            ),
            ("file-read-data", "/var/root/.SSH/config", "SSH keys"),
            (
                "file-read-data",
                "/Users/pat/Library/Keychains/login.keychain-db",
                "a keychain",
            ),
            (
                "file-read-data",
                "/Library/Keychains/apsd.keychain",
                "a keychain",
            ),
            (
                "file-write-create",
                "/opt/homebrew/bin/git",
                "Homebrew's programs",
            ),
            (
                "file-write-data",
                "/usr/local/bin/node",
                "programs and libraries",
            ),
            (
                "file-write-create",
                "/Users/pat/Library/LaunchAgents/x.plist",
                "at login",
            ),
            ("network-outbound", "/private/var/run/usbmuxd", "usbmuxd"),
            ("network-outbound", "/var/run/usbmuxd", "usbmuxd"),
            ("mach-lookup", "com.apple.SecurityServer", "keychains"),
            (
                "mach-lookup",
                "com.apple.coreservices.launchservicesd",
                "Launch Services",
            ),
        ] {
            let a = advise(op, target, &Source::Unlisted, &paths());
            assert_eq!(a.verdict, Verdict::Dangerous, "{target}");
            let out = lines(op, &a, "x", "");
            assert_eq!(out.len(), 2, "{out:?}");
            assert!(
                out[1].starts_with(";; warning: ") && out[1].contains(why),
                "{out:?}"
            );
            // Refused by a built-in, it still gets the warning.
            let b = advise(
                op,
                target,
                &Source::Builtin {
                    name: "basic-read",
                    line: 20,
                },
                &paths(),
            );
            assert!(b.danger.is_some_and(|d| d.contains(why)), "{target}");
        }
        // Reads of Homebrew's folder are not on the list; nor is a name that
        // only starts like one of its components.
        assert!(danger("file-read-data", "/opt/homebrew/bin/git").is_none());
        assert!(danger("file-read-data", "/Users/sv2-pat-work/.sshrc").is_none());
        assert!(danger("file-write-data", "/usr/locale/x").is_none());
    }

    #[test]
    fn the_tier_does_not_change_with_how_often_it_was_seen() {
        // Advice takes no count: what was seen only goes into the comment.
        for target in [
            "/Users/sv2-pat-work/.ssh/id_rsa",
            "/Users/sv2-pat-work/notes",
        ] {
            let once = advise("file-read-data", target, &Source::Unlisted, &paths());
            let often = advise("file-read-data", target, &Source::Unlisted, &paths());
            assert_eq!(once, often);
            let a = lines(
                "file-read-data",
                &once,
                &format!("file-read-data {target}, once"),
                "",
            );
            let b = lines(
                "file-read-data",
                &often,
                &format!("file-read-data {target}, 40 times"),
                "",
            );
            assert_eq!(a[1..], b[1..]);
        }
    }

    #[test]
    fn a_target_that_needs_escaping_gets_no_rule_and_is_escaped_where_shown() {
        for target in [
            "/tmp/a\"b",
            "/tmp/a\\b",
            "/tmp/a\nsv2:x/unlisted",
            "/tmp/a\u{202E}txt.exe",
            "/tmp/$HOME/x",
            "/tmp/./x",
        ] {
            let a = advise("file-read-data", target, &Source::Unlisted, &paths());
            assert!(
                matches!(a.verdict, Verdict::Unwritable(_)),
                "{target:?}: {a:?}"
            );
            let seen = format!("file-read-data {}", shown(target));
            let out = lines("file-read-data", &a, &seen, "");
            for l in &out {
                assert!(l.starts_with(";; "), "{l:?}");
                assert!(!l.chars().any(|c| c.is_control()), "{l:?}");
                assert!(!l.contains('\u{202E}'), "{l:?}");
            }
        }
        assert_eq!(shown("a\nb\u{202E}c\u{7}"), "a\\nb\\u{202e}c\\u{7}");
        // Spaces and letters outside ASCII need no escape.
        assert_eq!(
            rule_of("file-read-data", "/private/tmp/Ünïcode name"),
            "(allow file-read* (literal \"/private/tmp/Ünïcode name\"))"
        );
        check(&[rule_of("file-read-data", "/private/tmp/Ünïcode name")]);
        // A service name with a quote cannot break out of its string.
        let a = advise(
            "mach-lookup",
            "com.x\") (allow default",
            &Source::Unlisted,
            &paths(),
        );
        assert!(matches!(a.verdict, Verdict::Unwritable(_)), "{a:?}");
        // An address that is not the kernel's form: no rule.
        for t in [
            "remote:1.2.3.4:443",
            "remote:*:0",
            "remote:*:99999",
            "com.apple.netsrc",
        ] {
            let a = advise("network-outbound", t, &Source::Unlisted, &paths());
            assert!(matches!(a.verdict, Verdict::Unwritable(_)), "{t}: {a:?}");
        }
    }
}

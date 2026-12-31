//! Policies: the rules of a sandbox profile, chosen by the host user.
//!
//! See website/site/content/docs/sv2/policies.md. A policy is a named list of rules
//! (`allow`, `deny`) and of includes of policies and components, in a
//! format that is rules only: the whole `sandbox-exec` language cannot be
//! checked (a file can redefine `deny`). This parser is shared: `sv2` uses
//! it to report the line of a mistake, the helper, as root, to decide. It
//! does no I/O.
//!
//! Every policy and component is named by a reference that says what it is
//! and whose (`Ref`): `sv2/default`, `sv2/component/network`, `reference`,
//! `component/tools`, `agent/orca`. The built-in components are the helper's own text and
//! are not held to the format: they keep a pattern for raw disks and
//! `/bin/ps` outside the sandbox.

use crate::shadow::{self, Place, Segment, Why};
use crate::{
    deny_message, local_port_rule, ssh_ports, Error, Obelus, PROFILE_PARAM_WRITE,
    SANDBOX_PROFILE_VERSION,
};

/// Text larger than this is refused before it is parsed, as a policy file of
/// the user's and as what `sv2` sends the helper.
pub const MAX_POLICY_BYTES: usize = 64 * 1024;

/// How deep includes of the user's own policies may go.
pub const MAX_INCLUDE_DEPTH: usize = 8;

/// The policy a profile has when none is set, and the one a profile from
/// before policies is on.
pub const DEFAULT_POLICY: &str = "sv2/default";

/// The built-in component that holds the iOS simulator's rule: a session of
/// a profile whose policy includes it gets the simulator's tools.
pub const IOS_SIMULATOR_COMPONENT: &str = "sv2/component/simulator";
/// What `xcodebuild test` needs beyond the simulator: the sleep assertion,
/// testmanagerd's socket and Xcode's service hub. sv2/default-ios includes
/// it; sv2/default does not.
pub const XCODE_TESTS_COMPONENT: &str = "sv2/component/xcode-tests";
/// The component that held that rule while `sv2 run --ios` asked for it per
/// session; now it grants nothing, so that a policy of the user's that
/// includes it still loads (`policies::drift` says what to change).
pub const IOS_STUB_COMPONENT: &str = "sv2/component/ios";
/// sv2/default with the simulator and what `xcodebuild test` needs.
pub const DEFAULT_IOS_POLICY: &str = "sv2/default-ios";
/// The component with ps, pgrep and pkill, which `sv2/default` leaves out.
pub const PROCESS_LIST_COMPONENT: &str = "sv2/component/process-list";
/// The network of sv2/default: every host, and host names.
pub const NETWORK_COMPONENT: &str = "sv2/component/network";
/// This Mac's own addresses only, and no host names: what sv2/no-internet
/// has in place of the network.
pub const LOCALHOST_COMPONENT: &str = "sv2/component/localhost";
/// sv2/default with sv2/component/localhost in place of the network.
pub const NO_INTERNET_POLICY: &str = "sv2/no-internet";
/// A mark, with no rules: a profile whose policy includes it may reach this
/// Mac's SSH ports, and sshd takes a login as its account from 127.0.0.1
/// and ::1 (`SshLogin::FromThisMac`).
pub const SSH_TO_SELF_COMPONENT: &str = "sv2/component/ssh-to-self";
/// A mark, with no rules: as `SSH_TO_SELF_COMPONENT`, from any address
/// (`SshLogin::FromAnywhere`).
pub const SSH_REMOTE_COMPONENT: &str = "sv2/component/ssh-remote";
/// sv2/default with `SSH_TO_SELF_COMPONENT`.
pub const SSH_TO_SELF_POLICY: &str = "sv2/default-ssh-to-self";
/// sv2/default with `SSH_REMOTE_COMPONENT`.
pub const SSH_REMOTE_POLICY: &str = "sv2/default-ssh-remote";

/// The field that says so, in what the helper tells of a profile.
pub const SSH_LOGIN_KEY: &str = "ssh login";

/// Whether sshd takes a login as a profile's account, and from where: what
/// its policy says by including `SSH_TO_SELF_COMPONENT` or
/// `SSH_REMOTE_COMPONENT`. Anything but `Refused` also leaves this Mac's
/// SSH ports open to its sessions, and a shell got by logging in is outside
/// sandbox-exec.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SshLogin {
    /// Every sandbox account's: no session reaches sshd, which refuses the
    /// account whoever connects.
    Refused,
    /// From 127.0.0.1 and ::1 only.
    FromThisMac,
    /// From any address, as for any other account of this Mac.
    FromAnywhere,
}

impl SshLogin {
    /// Where sshd takes a login from, after "login": as `sv2` and the
    /// helper say it.
    pub fn about(self) -> &'static str {
        match self {
            SshLogin::Refused => "refused",
            SshLogin::FromThisMac => "from this Mac only (127.0.0.1, ::1)",
            SshLogin::FromAnywhere => "from any address",
        }
    }
}

/// The operations the fixed last part of every profile denies, or one
/// they are under: its deny on raw disks and bpf names `file-read-data` and
/// `file-read-xattr`, under `file-read*`, and nothing is narrower than
/// those. A rule wins over one of a wider operation whatever their order
/// (measured on macOS 26.7.3: after `(allow file-read-data ...)`, a later
/// `(deny file-read* ...)` does not stop the read), so a policy may not
/// allow an operation narrower than one of these: it would undo the deny.
/// Decided with Pat on 2026-11-30 (TASK-0005).
pub const LAST_DENY_OPERATIONS: &[&str] = &[
    "file-read*",
    "file-write*",
    "mach-lookup",
    "network-outbound",
];

/// The filters a policy may use.
pub const FILTERS: &[&str] = &[
    "literal",
    "subpath",
    "prefix",
    "global-name",
    "global-name-prefix",
    "remote",
    "local",
];

/// The kinds `remote` and `local` take, as in `(remote tcp "*:443")`.
const ADDRESS_KINDS: &[&str] = &[
    "ip", "ip4", "ip6", "tcp", "tcp4", "tcp6", "udp", "udp4", "udp6",
];

/// The names a path may start with, and what the helper fills in for them.
pub const PATH_VARIABLES: &[&str] = &["$HOME", "$WORKSPACE"];
/// The name of the profile's account's UID, which may be anywhere in a path:
/// for a program that names a directory after its user's.
pub const UID_VARIABLE: &str = "$UID";

// ---------------------------------------------------------------------------
// Names
// ---------------------------------------------------------------------------

/// One name: 1-32 characters from a-z, 0-9 and `-`, starting with a letter
/// or digit. A file name in `~/.config/sandvault2/policies/` or
/// `.../components/`, without `.sb`. It has no `/`, so a name of the user's
/// can never be a reference to a built-in, whatever sv2 adds later.
pub fn valid_policy_name(s: &str) -> bool {
    let b = s.as_bytes();
    (1..=32).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// The name of an agent or a browser, as their definitions have it: like a
/// policy's, but up to 64 characters.
pub fn valid_definition_name(s: &str) -> bool {
    let b = s.as_bytes();
    (1..=64).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// A policy, which a profile can have, or a component, which a policy
/// includes and which is not a policy alone: `core` without a component
/// that reads files starts no program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Policy,
    Component,
}

/// Whose: the ones that ship with sv2, the user's own files, or the rules
/// that an agent's or a browser's definition brings (always a component).
/// `sv2` replaces an include of any but the first with its rules before it
/// sends a policy, so the helper knows no agent or browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Builtin,
    User,
    Agent,
    Browser,
}

impl Origin {
    /// What starts a reference to the rules of a definition.
    fn definition_prefix(self) -> Option<&'static str> {
        match self {
            Origin::Agent => Some("agent/"),
            Origin::Browser => Some("browser/"),
            Origin::Builtin | Origin::User => None,
        }
    }
}

/// What an include and `--policy` name: kind and origin are part of it.
///
/// | | policy | component |
/// |---|---|---|
/// | built in | `sv2/NAME` | `sv2/component/NAME` |
/// | the user's | `NAME` | `component/NAME` |
/// | a definition's | | `agent/NAME`, `browser/NAME` |
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ref {
    pub origin: Origin,
    pub kind: Kind,
    pub name: String,
}

const BUILTIN_PREFIX: &str = "sv2/";
const COMPONENT_PREFIX: &str = "component/";

impl Ref {
    /// None for anything that is not one of the forms.
    pub fn parse(s: &str) -> Option<Ref> {
        for origin in [Origin::Agent, Origin::Browser] {
            if let Some(name) = origin.definition_prefix().and_then(|p| s.strip_prefix(p)) {
                return valid_definition_name(name).then(|| Ref {
                    origin,
                    kind: Kind::Component,
                    name: name.to_string(),
                });
            }
        }
        let (origin, rest) = match s.strip_prefix(BUILTIN_PREFIX) {
            Some(rest) => (Origin::Builtin, rest),
            None => (Origin::User, s),
        };
        let (kind, name) = match rest.strip_prefix(COMPONENT_PREFIX) {
            Some(name) => (Kind::Component, name),
            None => (Kind::Policy, rest),
        };
        // The two words of the forms are not names, so that no name reads
        // like a prefix that was left off.
        let reserved = matches!(name, "sv2" | "component");
        (valid_policy_name(name) && !reserved).then(|| Ref {
            origin,
            kind,
            name: name.to_string(),
        })
    }

    pub fn is_component(&self) -> bool {
        self.kind == Kind::Component
    }

    pub fn is_builtin(&self) -> bool {
        self.origin == Origin::Builtin
    }

    /// The rules of an agent's or a browser's definition.
    pub fn is_definition(&self) -> bool {
        self.origin.definition_prefix().is_some()
    }
}

impl std::fmt::Display for Ref {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(prefix) = self.origin.definition_prefix() {
            return write!(f, "{prefix}{}", self.name);
        }
        if self.is_builtin() {
            f.write_str(BUILTIN_PREFIX)?;
        }
        if self.is_component() {
            f.write_str(COMPONENT_PREFIX)?;
        }
        f.write_str(&self.name)
    }
}

/// What a reference must look like, for messages.
pub const REF_FORMS: &str =
    "NAME or component/NAME for yours, sv2/NAME or sv2/component/NAME for sv2's (NAME not sv2 or component), agent/NAME or browser/NAME for the rules of a definition";

fn invalid_ref(s: &str) -> String {
    format!(
        "\"{s}\" does not name a policy or component: write {REF_FORMS}, NAME being 1-32 characters from a-z, 0-9 and -"
    )
}

// ---------------------------------------------------------------------------
// Built-in policies and components
// ---------------------------------------------------------------------------

/// A built-in policy or component, compiled in. Its kind is the directory
/// its file is in: `src/policies/` (lists of includes in the user's format,
/// so that they follow the components at every upgrade) or
/// `src/components/` (the helper's own rules, with `__NAME__` placeholders).
pub struct Builtin {
    /// The reference: `sv2/NAME` or `sv2/component/NAME`.
    pub reference: &'static str,
    /// NAME alone, as the file's first line names it.
    pub name: &'static str,
    pub text: &'static str,
    pub kind: Kind,
}

impl Builtin {
    pub fn is_component(&self) -> bool {
        self.kind == Kind::Component
    }

    /// What a component that no longer has rules says to include in its
    /// place, on a line of its own: `;; sv2-moved-to: REF`.
    pub fn moved_to(&self) -> Option<&'static str> {
        self.text
            .lines()
            .find_map(|l| l.strip_prefix(";; sv2-moved-to: "))
    }
}

macro_rules! builtin {
    (policy $name:literal) => {
        Builtin {
            reference: concat!("sv2/", $name),
            name: $name,
            text: include_str!(concat!("policies/", $name, ".sb")),
            kind: Kind::Policy,
        }
    };
    (component $name:literal) => {
        Builtin {
            reference: concat!("sv2/component/", $name),
            name: $name,
            text: include_str!(concat!("components/", $name, ".sb")),
            kind: Kind::Component,
        }
    };
}

/// Every built-in, in the order `sv2 policy list` shows them: the policies,
/// then the components. A unit test checks this against the two
/// directories.
pub const BUILTINS: &[Builtin] = &[
    builtin!(policy "default"),
    builtin!(policy "default-ps"),
    builtin!(policy "default-ios"),
    builtin!(policy "no-internet"),
    builtin!(policy "default-ssh-to-self"),
    builtin!(policy "default-ssh-remote"),
    builtin!(component "core"),
    builtin!(component "basic-read"),
    builtin!(component "workspace"),
    builtin!(component "network"),
    builtin!(component "localhost"),
    builtin!(component "tls"),
    builtin!(component "keychain"),
    builtin!(component "fsevents"),
    builtin!(component "chromium"),
    builtin!(component "chrome"),
    builtin!(component "simulator"),
    builtin!(component "xcode-tests"),
    builtin!(component "ios"),
    builtin!(component "process-list"),
    builtin!(component "orca"),
    builtin!(component "ssh-to-self"),
    builtin!(component "ssh-remote"),
];

/// Written before the policy's rules.
const FIRST: &str = include_str!("first.sb");
/// Written after them: the denies no policy may undo.
const LAST: &str = include_str!("last.sb");

/// The text of the fixed last part, as written (before its denies are
/// tagged): what a `required:LINE` tag counts the lines of.
pub fn last_part() -> &'static str {
    LAST
}

/// The built-in a reference names.
pub fn builtin(reference: &str) -> Option<&'static Builtin> {
    BUILTINS.iter().find(|b| b.reference == reference)
}

/// Whether a profile can be given `reference`: a valid reference to a
/// policy, not a component, which is a piece of a policy and not one alone.
/// `sv2` and the helper both ask.
pub fn check_settable(reference: &str) -> Result<Ref, Error> {
    let r = Ref::parse(reference)
        .ok_or_else(|| Error::new(invalid_ref(reference), Obelus("sluggish omelette")))?;
    if r.is_component() {
        return Err(Error::new(format!("{reference} is a component, not a policy: a profile with it alone could not run anything. Give the profile a policy ({}), or include {reference} in one of your own", BUILTINS
                .iter()
                .filter(|b| !b.is_component())
                .map(|b| b.reference)
                .collect::<Vec<_>>()
                .join(", ")), Obelus("tipsy sprocket")));
    }
    Ok(r)
}

// ---------------------------------------------------------------------------
// Parsed form
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Include { name: String, line: u32 },
    Rule(Rule),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub allow: bool,
    pub operations: Vec<String>,
    pub filters: Vec<Filter>,
    pub line: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Filter {
    /// `literal`, `subpath` or `prefix`, and the path as written: it may
    /// start with a name from `PATH_VARIABLES`, and have `UID_VARIABLE`.
    Path { kind: &'static str, path: String },
    /// `global-name` or `global-name-prefix`.
    Name { kind: &'static str, name: String },
    /// `remote` or `local`, a kind from `ADDRESS_KINDS`, and an address.
    Address {
        kind: &'static str,
        family: &'static str,
        address: Option<String>,
    },
}

/// A mistake in a policy, and the line it is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicyError {
    pub line: u32,
    /// What is wrong, with the obelus of the place that found it.
    pub error: Error,
}

impl PolicyError {
    /// The error as a user reads it: with its line, and its own obelus.
    pub fn to_error(&self) -> Error {
        let line = self.line;
        self.error.clone().context(|m| match line {
            0 => m.to_string(),
            _ => format!("line {line}: {m}"),
        })
    }
}

fn err<T>(line: u32, error: Error) -> Result<T, PolicyError> {
    Err(PolicyError { line, error })
}

// ---------------------------------------------------------------------------
// Tokens
// ---------------------------------------------------------------------------

#[derive(Debug, PartialEq, Eq)]
enum Tok {
    Open,
    Close,
    Str(String),
    Sym(String),
}

fn tokenize(text: &str) -> Result<Vec<(Tok, u32)>, PolicyError> {
    let mut out = Vec::new();
    let mut line: u32 = 1;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\n' => line += 1,
            ' ' | '\t' | '\r' => {}
            ';' => {
                // A comment, to the end of the line.
                while chars.peek().is_some_and(|c| *c != '\n') {
                    chars.next();
                }
            }
            '(' => out.push((Tok::Open, line)),
            ')' => out.push((Tok::Close, line)),
            '"' => {
                let start = line;
                let mut s = String::new();
                loop {
                    match chars.next() {
                        None => {
                            return err(
                                start,
                                Error::new(
                                    "a string is not closed with \"",
                                    Obelus("sassy bagpipe"),
                                ),
                            )
                        }
                        Some('"') => break,
                        Some('\\') => {
                            return err(
                                line,
                                Error::new(
                                    "a string may not contain a backslash",
                                    Obelus("reclusive pickle"),
                                ),
                            )
                        }
                        Some('\n') => {
                            return err(
                                line,
                                Error::new(
                                    "a string may not go on to the next line",
                                    Obelus("raucous flamingo"),
                                ),
                            )
                        }
                        Some(c) if c.is_control() => {
                            return err(
                                line,
                                Error::new(
                                    "a string may not contain a control character",
                                    Obelus("haphazard ferret"),
                                ),
                            )
                        }
                        Some(c) => s.push(c),
                    }
                }
                out.push((Tok::Str(s), start));
            }
            '#' => {
                return err(
                    line,
                    Error::new(
                        "# forms, such as the pattern #\"...\" of regex, are not part of a policy",
                        Obelus("mischievous flugelhorn"),
                    ),
                )
            }
            c if c.is_ascii_alphanumeric()
                || matches!(c, '-' | '*' | '_' | '.' | '=' | '?' | '!') =>
            {
                let mut s = String::from(c);
                while let Some(&n) = chars.peek() {
                    if n.is_ascii_alphanumeric()
                        || matches!(n, '-' | '*' | '_' | '.' | '=' | '?' | '!')
                    {
                        s.push(n);
                        chars.next();
                    } else {
                        break;
                    }
                }
                out.push((Tok::Sym(s), line));
            }
            c => {
                return err(
                    line,
                    Error::new(
                        format!("unexpected character '{}'", c.escape_default()),
                        Obelus("pensive pancake"),
                    ),
                )
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------

/// Parse the text of a policy. Refuses everything but `include`, `allow`
/// and `deny` with the filters in `FILTERS`, and text over
/// `MAX_POLICY_BYTES`.
pub fn parse(text: &str) -> Result<Vec<Item>, PolicyError> {
    if text.len() > MAX_POLICY_BYTES {
        return err(
            0,
            Error::new(
                format!(
                    "a policy may be at most {} KiB, and this one is {} bytes",
                    MAX_POLICY_BYTES / 1024,
                    text.len()
                ),
                Obelus("jaunty jackdaw"),
            ),
        );
    }
    let toks = tokenize(text)?;
    let mut p = Parser { toks, at: 0 };
    let mut items = Vec::new();
    while p.at < p.toks.len() {
        items.push(p.form()?);
    }
    Ok(items)
}

struct Parser {
    toks: Vec<(Tok, u32)>,
    at: usize,
}

impl Parser {
    fn next(&mut self, eof_line: u32, what: &str) -> Result<(Tok, u32), PolicyError> {
        if self.at >= self.toks.len() {
            return err(
                eof_line,
                Error::new(
                    format!("the text ends inside a form: expected {what}"),
                    Obelus("dawdling porcupine"),
                ),
            );
        }
        let t = std::mem::replace(&mut self.toks[self.at].0, Tok::Close);
        let line = self.toks[self.at].1;
        self.at += 1;
        Ok((t, line))
    }

    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at).map(|(t, _)| t)
    }

    fn close(&mut self, line: u32, form: &str) -> Result<(), PolicyError> {
        match self.next(line, ")")? {
            (Tok::Close, _) => Ok(()),
            (_, l) => err(
                l,
                Error::new(
                    format!("{form} has more in it than it may: expected )"),
                    Obelus("prim abacus"),
                ),
            ),
        }
    }

    /// One top-level form.
    fn form(&mut self) -> Result<Item, PolicyError> {
        let (t, line) = self.next(0, "(")?;
        match t {
            Tok::Open => {}
            Tok::Close => {
                return err(
                    line,
                    Error::new("a ) that closes nothing", Obelus("forlorn macaroon")),
                )
            }
            _ => {
                return err(
                    line,
                    Error::new(
                        "expected a form that starts with (",
                        Obelus("fretful turnip"),
                    ),
                )
            }
        }
        let (head, hline) = self.next(line, "include, allow or deny")?;
        let Tok::Sym(head) = head else {
            return err(
                hline,
                Error::new(
                    "a form starts with include, allow or deny",
                    Obelus("raucous mandolin"),
                ),
            );
        };
        match head.as_str() {
            "include" => {
                let (t, l) = self.next(line, "a policy or component")?;
                let Tok::Str(name) = t else {
                    return err(
                        l,
                        Error::new(
                            "include takes a policy or component in quotes",
                            Obelus("bumbling blunderbuss"),
                        ),
                    );
                };
                if Ref::parse(&name).is_none() {
                    return err(
                        l,
                        Error::new(invalid_ref(&name), Obelus("flustered barnacle")),
                    );
                }
                self.close(line, "include")?;
                Ok(Item::Include { name, line })
            }
            "allow" | "deny" => self.rule(head == "allow", line),
            "define" | "if" | "import" | "version" | "debug" | "trace" | "let" | "lambda"
            | "begin" | "set!" => err(
                hline,
                Error::new(
                    format!(
                        "{head} is not part of a policy, which holds only include, allow and deny"
                    ),
                    Obelus("obstinate alpaca"),
                ),
            ),
            _ => err(
                hline,
                Error::new(
                    format!("unknown form '{head}': a policy holds only include, allow and deny"),
                    Obelus("sheepish foghorn"),
                ),
            ),
        }
    }

    fn rule(&mut self, allow: bool, line: u32) -> Result<Item, PolicyError> {
        let word = if allow { "allow" } else { "deny" };
        let mut operations = Vec::new();
        let mut filters = Vec::new();
        loop {
            let (t, l) = self.next(line, "an operation, a filter or )")?;
            match t {
                Tok::Close => break,
                Tok::Sym(op) => {
                    if !filters.is_empty() {
                        return err(
                            l,
                            Error::new(
                                format!("the operation {op} comes after a filter"),
                                Obelus("sluggish basilisk"),
                            ),
                        );
                    }
                    check_operation(&op, allow, l)?;
                    operations.push(op);
                }
                Tok::Open => filters.push(self.filter(l)?),
                Tok::Str(_) => {
                    return err(
                        l,
                        Error::new(
                            "a string must be inside a filter, such as (subpath \"...\")",
                            Obelus("frisky hourglass"),
                        ),
                    )
                }
            }
        }
        if operations.is_empty() {
            return err(
                line,
                Error::new(
                    format!("{word} names no operation"),
                    Obelus("whimsical kumquat"),
                ),
            );
        }
        Ok(Item::Rule(Rule {
            allow,
            operations,
            filters,
            line,
        }))
    }

    /// A filter, after its `(`.
    fn filter(&mut self, line: u32) -> Result<Filter, PolicyError> {
        let (t, l) = self.next(line, "a filter")?;
        let Tok::Sym(name) = t else {
            return err(
                l,
                Error::new(
                    "a filter starts with its name, such as subpath",
                    Obelus("blithe saxophone"),
                ),
            );
        };
        let Some(kind) = FILTERS.iter().copied().find(|f| *f == name) else {
            return match name.as_str() {
                "with" => err(
                    l,
                    Error::new(
                        "a modifier such as (with no-sandbox) is not part of a policy",
                        Obelus("twitchy weasel"),
                    ),
                ),
                "regex" => err(
                    l,
                    Error::new(
                        "regex is not part of a policy: use literal, subpath or prefix",
                        Obelus("clumsy caravel"),
                    ),
                ),
                _ => err(
                    l,
                    Error::new(
                        format!(
                            "unknown filter '{name}': a policy may use only {}",
                            FILTERS.join(", ")
                        ),
                        Obelus("nonchalant pangolin"),
                    ),
                ),
            };
        };
        let filter = match kind {
            "literal" | "subpath" | "prefix" => {
                let path = self.string_arg(l, kind)?;
                check_path(&path, l)?;
                Filter::Path { kind, path }
            }
            "global-name" | "global-name-prefix" => {
                let name = self.string_arg(l, kind)?;
                if name.is_empty() {
                    return err(
                        l,
                        Error::new(format!("{kind} needs a name"), Obelus("twitchy wombat")),
                    );
                }
                Filter::Name { kind, name }
            }
            _ => {
                let (t, fl) = self.next(l, "ip, tcp or udp")?;
                let Tok::Sym(family) = t else {
                    return err(
                        fl,
                        Error::new(
                            format!("{kind} takes ip, tcp or udp first"),
                            Obelus("mirthful clarinet"),
                        ),
                    );
                };
                let Some(family) = ADDRESS_KINDS.iter().copied().find(|k| *k == family) else {
                    return err(
                        fl,
                        Error::new(
                            format!(
                                "{kind} takes one of {}, not '{family}'",
                                ADDRESS_KINDS.join(", ")
                            ),
                            Obelus("petulant mongoose"),
                        ),
                    );
                };
                let address = match self.peek() {
                    Some(Tok::Str(_)) => {
                        let (Tok::Str(a), al) = self.next(l, "an address")? else {
                            unreachable!()
                        };
                        check_address(&a, al)?;
                        Some(a)
                    }
                    _ => None,
                };
                Filter::Address {
                    kind,
                    family,
                    address,
                }
            }
        };
        self.close(l, kind)?;
        Ok(filter)
    }

    fn string_arg(&mut self, line: u32, kind: &str) -> Result<String, PolicyError> {
        match self.next(line, "a string")? {
            (Tok::Str(s), _) => Ok(s),
            (_, l) => err(
                l,
                Error::new(
                    format!("{kind} takes one string in quotes"),
                    Obelus("restless croquet"),
                ),
            ),
        }
    }
}

fn check_operation(op: &str, allow: bool, line: u32) -> Result<(), PolicyError> {
    if op == "default" {
        return err(
            line, Error::new("the operation default is not part of a policy: every profile starts from (deny default)", Obelus("giddy porcupine")));
    }
    let stem = op.strip_suffix('*').unwrap_or(op);
    if stem.is_empty()
        || op.len() > 64
        || !stem
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return err(
            line,
            Error::new(
                format!("'{op}' is not an operation"),
                Obelus("fickle inkwell"),
            ),
        );
    }
    if allow {
        for wide in LAST_DENY_OPERATIONS {
            let wide_stem = wide.trim_end_matches('*');
            if op != *wide && op.starts_with(wide_stem) {
                return err(
                    line, Error::new(format!("a policy may not allow {op}: it would undo the deny on {wide} that every profile ends with; allow {wide} instead"), Obelus("listless locket")));
            }
        }
    }
    Ok(())
}

/// Absolute, or starting with `$HOME` or `$WORKSPACE`; `$UID` anywhere, not
/// run into a longer name; no other `$`, and no
/// `.` or `..` component, which never match a path the sandbox checks.
fn check_path(path: &str, line: u32) -> Result<(), PolicyError> {
    let rest = PATH_VARIABLES
        .iter()
        .find_map(|v| {
            path.strip_prefix(v)
                .filter(|r| r.is_empty() || r.starts_with('/'))
        })
        .unwrap_or(path);
    let stray = rest.split('$').skip(1).any(|after| {
        after
            .strip_prefix(&UID_VARIABLE[1..])
            .is_none_or(|r| r.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'))
    });
    if stray {
        return err(
            line,
            Error::new(
                format!(
                    "\"{path}\": a path may start with $HOME or $WORKSPACE, have $UID in it, and have no other $"
                ),
                Obelus("quizzical wheelbarrow"),
            ),
        );
    }
    if rest.len() == path.len() && !path.starts_with('/') {
        return err(
            line,
            Error::new(
                format!("\"{path}\" is not an absolute path: start it with /, $HOME or $WORKSPACE"),
                Obelus("fastidious gramophone"),
            ),
        );
    }
    if rest.split('/').any(|c| c == "." || c == "..") {
        return err(
            line,
            Error::new(
                format!("\"{path}\" has a . or .. in it"),
                Obelus("lofty cabbage"),
            ),
        );
    }
    Ok(())
}

/// `HOST:PORT`, HOST `*` or `localhost`, PORT `*` or a number: what
/// `sandbox-exec` accepts (measured: a host name is refused).
fn check_address(address: &str, line: u32) -> Result<(), PolicyError> {
    let ok = address.split_once(':').is_some_and(|(host, port)| {
        matches!(host, "*" | "localhost")
            && (port == "*"
                || (!port.is_empty()
                    && port.len() <= 5
                    && port.bytes().all(|b| b.is_ascii_digit())
                    && port.parse::<u32>().is_ok_and(|p| (1..=65535).contains(&p))))
    });
    if ok {
        Ok(())
    } else {
        err(
            line, Error::new(format!("\"{address}\" is not an address: write *:PORT or localhost:PORT, with PORT a number or *"), Obelus("indignant omelette")))
    }
}

// ---------------------------------------------------------------------------
// Writing the parsed form back
// ---------------------------------------------------------------------------

impl Filter {
    fn sbpl(&self, vars: Option<&Vars>) -> String {
        match self {
            Filter::Path { kind, path } => {
                let path = match vars {
                    Some(v) => v.fill(path),
                    None => path.clone(),
                };
                format!("({kind} \"{path}\")")
            }
            Filter::Name { kind, name } => format!("({kind} \"{name}\")"),
            Filter::Address {
                kind,
                family,
                address: Some(a),
            } => format!("({kind} {family} \"{a}\")"),
            Filter::Address {
                kind,
                family,
                address: None,
            } => format!("({kind} {family})"),
        }
    }
}

impl Rule {
    /// `source`: for a deny, the SOURCE of its tag (`deny_message`); None
    /// in the policy's own text, which has no tags.
    fn sbpl(&self, vars: Option<&Vars>, source: Option<&str>) -> String {
        let mut s = format!("({}", if self.allow { "allow" } else { "deny" });
        for op in &self.operations {
            s.push(' ');
            s.push_str(op);
        }
        if let (false, Some(source)) = (self.allow, source) {
            s.push(' ');
            s.push_str(&deny_message(source));
        }
        for f in &self.filters {
            s.push(' ');
            s.push_str(&f.sbpl(vars));
        }
        s.push(')');
        s
    }
}

/// The items as text in the policy format, one form a line: what `sv2`
/// sends the helper, and what the helper keeps. Parses to the same items
/// (but for line numbers).
pub fn to_text(items: &[Item]) -> String {
    let mut out = String::new();
    for item in items {
        match item {
            Item::Include { name, .. } => out.push_str(&format!("(include \"{name}\")")),
            Item::Rule(r) => out.push_str(&r.sbpl(None, None)),
        }
        out.push('\n');
    }
    out
}

// ---------------------------------------------------------------------------
// Includes of the user's own policies
// ---------------------------------------------------------------------------

/// A mistake in a policy of the user's, and which one it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpandError {
    pub policy: String,
    pub error: PolicyError,
}

/// The error as a user reads it: the policy, the line, and the obelus of
/// the place that found the mistake.
impl From<ExpandError> for Error {
    fn from(e: ExpandError) -> Error {
        let policy = e.policy;
        e.error
            .to_error()
            .context(|m| format!("policy {policy}, {m}"))
    }
}

/// The key of a comment that accepts a finding of `validate` for the rule or
/// the include on the line below it: `;; sv2-accept: never-applies`. Only
/// comments may stand between the two.
pub const ACCEPT_KEY: &str = "sv2-accept:";

/// An item of a policy of the user's, with where it was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    pub item: Item,
    /// The policy or component whose text it is in; the item's line is a
    /// line of that text.
    pub policy: String,
    /// The findings accepted for it: by an `sv2-accept` above it, or above
    /// an include of the user's that it came through.
    pub accept: Vec<Why>,
}

fn item_line(item: &Item) -> u32 {
    match item {
        Item::Include { line, .. } => *line,
        Item::Rule(r) => r.line,
    }
}

/// The findings a policy's text accepts, each with the line of the item it
/// is written above. `items` are what `text` parses to.
fn accepts(text: &str, items: &[Item]) -> Result<Vec<(u32, Why)>, PolicyError> {
    let words_of = |l: &str| -> Option<String> {
        let comment = l.trim_start().strip_prefix(';')?;
        let said = comment
            .trim_start_matches(';')
            .trim()
            .strip_prefix(ACCEPT_KEY)?;
        Some(said.to_string())
    };
    let is_comment = |l: &&str| l.trim_start().starts_with(';');
    let number = |index: usize| u32::try_from(index + 1).unwrap_or(u32::MAX);
    let known: Vec<&str> = Why::ALL.iter().map(|w| w.word()).collect();
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let Some(words) = words_of(l) else { continue };
        let line = number(i);
        if words.trim().is_empty() {
            return err(
                line,
                Error::new(
                    format!("{ACCEPT_KEY} names what it accepts: {}", known.join(" or ")),
                    Obelus("bashful thimble"),
                ),
            );
        }
        let below = lines[i + 1..]
            .iter()
            .position(|l| !is_comment(l))
            .map(|n| number(i + 1 + n))
            .filter(|n| items.iter().any(|item| item_line(item) == *n));
        let Some(below) = below else {
            return err(
                line, Error::new(format!("{ACCEPT_KEY} goes on the line above a rule or an include, with nothing but comments between"), Obelus("lofty saxophone")));
        };
        for word in words.split_whitespace() {
            let Some(why) = Why::from_word(word) else {
                return err(
                    line,
                    Error::new(
                        format!("{ACCEPT_KEY} takes {}, not '{word}'", known.join(" or ")),
                        Obelus("prim quokka"),
                    ),
                );
            };
            out.push((below, why));
        }
    }
    Ok(out)
}

/// The key of a comment that warns of what a policy or component gives:
/// `;; sv2-caveat: TEXT`, one caveat a line, anywhere in the text. A policy
/// has the caveats of its own text and of everything it includes. `sv2`
/// prints them when a profile is given the policy (unless it is given
/// `--no-policy-warnings`), and `sv2 policy show` lists them.
pub const CAVEAT_KEY: &str = "sv2-caveat:";

/// The longest a caveat may be, in bytes.
pub const MAX_CAVEAT_BYTES: usize = 600;

/// The caveats a text says, in its order, each with its line. A key with
/// nothing after it, or more than `MAX_CAVEAT_BYTES`, is an error at its
/// line. Only comments count: a caveat is never part of a rule.
pub fn caveats_in(text: &str) -> Result<Vec<(u32, String)>, PolicyError> {
    let mut out = Vec::new();
    for (i, l) in text.lines().enumerate() {
        let Some(comment) = l.trim_start().strip_prefix(';') else {
            continue;
        };
        let Some(said) = comment
            .trim_start_matches(';')
            .trim()
            .strip_prefix(CAVEAT_KEY)
        else {
            continue;
        };
        let line = u32::try_from(i + 1).unwrap_or(u32::MAX);
        let said = said.trim();
        if said.is_empty() {
            return err(
                line,
                Error::new(
                    format!("{CAVEAT_KEY} needs what to warn of after it, on the same line"),
                    Obelus("jaunty barnacle"),
                ),
            );
        }
        if said.len() > MAX_CAVEAT_BYTES {
            return err(
                line,
                Error::new(
                    format!(
                        "the caveat is {} bytes, and one may be at most {MAX_CAVEAT_BYTES}; split it over two {CAVEAT_KEY} lines",
                        said.len()
                    ),
                    Obelus("verbose gazebo"),
                ),
            );
        }
        if said.chars().any(char::is_control) {
            return err(
                line,
                Error::new(
                    "a caveat may not have control characters",
                    Obelus("twitchy semaphore"),
                ),
            );
        }
        out.push((line, said.to_string()));
    }
    Ok(out)
}

/// A caveat, with the policy or component whose text says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caveat {
    pub from: String,
    pub text: String,
}

/// The caveats of the policy or component `name`: of its own text, then of
/// each include in its order, at any depth, built-ins among them. A caveat
/// said again, by another include or the same one twice, is listed once,
/// where it is first said. With both SSH marks, `SSH_REMOTE_COMPONENT`
/// decides (`Kept::ssh_login`), so what only the other says is left out: it
/// is not true of the policy. `read` gives the text of one of the user's, as
/// for `expand_placed`; a built-in's is sv2's own.
pub fn caveats(
    name: &str,
    read: &dyn Fn(&str) -> Result<Option<String>, Error>,
) -> Result<Vec<Caveat>, ExpandError> {
    fn walk(
        name: &str,
        read: &dyn Fn(&str) -> Result<Option<String>, Error>,
        seen: &mut Vec<String>,
        depth: usize,
        out: &mut Vec<Caveat>,
    ) -> Result<(), ExpandError> {
        if seen.iter().any(|s| s == name) || depth > MAX_INCLUDE_DEPTH {
            return Ok(());
        }
        seen.push(name.to_string());
        let fail = |error: PolicyError| ExpandError {
            policy: name.to_string(),
            error,
        };
        let text = match builtin(name) {
            Some(b) => b.text.to_string(),
            // A built-in sv2 does not have: expanding the policy says so.
            None if name.starts_with(BUILTIN_PREFIX) => return Ok(()),
            None => match read(name) {
                Ok(Some(t)) => t,
                Ok(None) => return Ok(()),
                Err(e) => return Err(fail(PolicyError { line: 0, error: e })),
            },
        };
        for (_, said) in caveats_in(&text).map_err(fail)? {
            if !out.iter().any(|c| c.text == said) {
                out.push(Caveat {
                    from: name.to_string(),
                    text: said,
                });
            }
        }
        // The helper's own components are not in the user's format; only
        // the includes of a text that parses are followed.
        let items = if name.starts_with(BUILTIN_PREFIX) {
            parse(&text).unwrap_or_default()
        } else {
            parse(&text).map_err(fail)?
        };
        for item in items {
            if let Item::Include { name: inc, .. } = item {
                walk(&inc, read, seen, depth + 1, out)?;
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    let mut seen = Vec::new();
    walk(name, read, &mut seen, 0, &mut out)?;
    if seen.iter().any(|s| s == SSH_REMOTE_COMPONENT) {
        let remote = builtin(SSH_REMOTE_COMPONENT).map_or("", |b| b.text);
        let remote = caveats_in(remote).unwrap_or_default();
        out.retain(|c| c.from != SSH_TO_SELF_COMPONENT || remote.iter().any(|(_, t)| *t == c.text));
    }
    Ok(out)
}

/// The policy `name` of the user's, with every include of another of the
/// user's policies replaced in place by its items, to `MAX_INCLUDE_DEPTH`.
/// Includes of built-ins stay as references: the helper has its own copy,
/// which follows it at every upgrade. `read` gives the text of the user's
/// policy or component a reference names, or None when there is none.
pub fn expand_user_includes(
    name: &str,
    read: &dyn Fn(&str) -> Result<Option<String>, Error>,
) -> Result<Vec<Item>, ExpandError> {
    let placed = expand_placed(name, read)?;
    Ok(placed.into_iter().map(|p| p.item).collect())
}

/// As `expand_user_includes`, each item with where it was written and the
/// findings accepted for it: what `validate` needs to say whose rule a
/// finding is about.
pub fn expand_placed(
    name: &str,
    read: &dyn Fn(&str) -> Result<Option<String>, Error>,
) -> Result<Vec<Placed>, ExpandError> {
    let mut stack = Vec::new();
    let placed = expand_one(name, read, &mut stack, &[])?;
    let items: Vec<Item> = placed.iter().map(|p| p.item.clone()).collect();
    let total = to_text(&items).len();
    if total > MAX_POLICY_BYTES {
        return Err(ExpandError {
            policy: name.to_string(),
            error: PolicyError {
                line: 0,
                error: Error::new(format!("with its includes it is {total} bytes, and the helper takes at most {} KiB", MAX_POLICY_BYTES / 1024), Obelus("gleeful camshaft")),
            },
        });
    }
    Ok(placed)
}

fn expand_one(
    name: &str,
    read: &dyn Fn(&str) -> Result<Option<String>, Error>,
    stack: &mut Vec<String>,
    inherited: &[Why],
) -> Result<Vec<Placed>, ExpandError> {
    let fail = |line, error: Error| ExpandError {
        policy: name.to_string(),
        error: PolicyError { line, error },
    };
    let wrap = |error| ExpandError {
        policy: name.to_string(),
        error,
    };
    let text = read(name).map_err(|e| fail(0, e))?.ok_or_else(|| {
        fail(
            0,
            Error::new("there is no such policy", Obelus("bashful scallop")),
        )
    })?;
    let items = parse(&text).map_err(wrap)?;
    let accepted = accepts(&text, &items).map_err(wrap)?;
    // A caveat that cannot be printed is a mistake of the file's, said as
    // its others are.
    caveats_in(&text).map_err(wrap)?;
    stack.push(name.to_string());
    let mut out = Vec::new();
    for item in items {
        let mut accept = inherited.to_vec();
        for (_, why) in accepted.iter().filter(|(l, _)| *l == item_line(&item)) {
            if !accept.contains(why) {
                accept.push(*why);
            }
        }
        let place = |item| Placed {
            item,
            policy: name.to_string(),
            accept: accept.clone(),
        };
        match item {
            Item::Include { name: inc, line } if inc.starts_with(BUILTIN_PREFIX) => {
                if builtin(&inc).is_none() {
                    return Err(fail(
                        line,
                        Error::new(
                            format!("includes \"{inc}\", which sv2 does not have"),
                            Obelus("sneezy cassowary"),
                        ),
                    ));
                }
                out.push(place(Item::Include { name: inc, line }));
            }
            Item::Include { name: inc, line } => {
                if stack.contains(&inc) {
                    return Err(fail(
                        line,
                        Error::new(
                            format!(
                                "includes \"{inc}\", which includes it back: {} -> {inc}",
                                stack.join(" -> ")
                            ),
                            Obelus("forlorn flagon"),
                        ),
                    ));
                }
                if stack.len() >= MAX_INCLUDE_DEPTH {
                    return Err(fail(
                        line,
                        Error::new(
                            format!("includes go deeper than {MAX_INCLUDE_DEPTH} policies"),
                            Obelus("pompous lobster"),
                        ),
                    ));
                }
                match read(&inc) {
                    Ok(Some(_)) => {}
                    Ok(None) => {
                        return Err(fail(
                            line,
                            Error::new(missing_include(&inc), Obelus("gregarious cormorant")),
                        ))
                    }
                    Err(e) => return Err(fail(line, e)),
                }
                out.extend(expand_one(&inc, read, stack, &accept)?);
            }
            other => out.push(place(other)),
        }
    }
    stack.pop();
    Ok(out)
}

/// Why an include of one of the user's names finds nothing, and the
/// built-in of that name, if sv2 has one: the likeliest meaning.
fn missing_include(inc: &str) -> String {
    let what = if inc.starts_with(COMPONENT_PREFIX) {
        "component"
    } else {
        "policy"
    };
    let builtin_ref = format!("{BUILTIN_PREFIX}{inc}");
    match builtin(&builtin_ref) {
        Some(_) => format!(
            "includes \"{inc}\", and you have no {what} of that name; sv2's is \"{builtin_ref}\""
        ),
        None => format!("includes \"{inc}\", and you have no {what} of that name"),
    }
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

/// The paths a profile's rules are filled in with.
pub struct Vars {
    pub workspace_root: String,
    pub workspace_user_dir: String,
    pub workspace: String,
    pub home: String,
    /// The UID of the profile's account, `$UID`; None where there is no
    /// account behind the render (the helper's check of a policy, `sv2
    /// policy show` before `sv2 profile add`), and `UID_STAND_IN` is
    /// filled in. A profile's stored file always has its account's.
    pub uid: Option<u32>,
}

/// What `$UID` is filled in with when there is no account: a name no
/// account's directory has, so that a rule with it matches nothing real.
pub const UID_STAND_IN: &str = "UID";

impl Vars {
    /// `$HOME` and `$WORKSPACE` at the start of a path of the user's, and
    /// `$UID` anywhere in it.
    fn fill(&self, path: &str) -> String {
        let uid = self
            .uid
            .map_or_else(|| UID_STAND_IN.to_string(), |u| u.to_string());
        let path = &path.replace(UID_VARIABLE, &uid);
        if let Some(rest) = path.strip_prefix("$HOME") {
            format!("{}{rest}", self.home)
        } else if let Some(rest) = path.strip_prefix("$WORKSPACE") {
            format!("{}{rest}", self.workspace)
        } else {
            path.to_string()
        }
    }
}

/// The values go inside SBPL string literals, so they must not contain a
/// quote or a backslash. The name validators already guarantee that; this is
/// the check at the point of use.
fn sbpl_safe(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-' | b'/'))
}

/// Fill the `__NAME__` placeholders of the helper's own text.
fn fill_placeholders(text: &str, subs: &[(&str, String)]) -> Result<String, Error> {
    let mut out = text.to_string();
    for (key, value) in subs {
        out = out.replace(key, value);
    }
    if let Some(at) = out.find("__") {
        let rest = &out[at..];
        let end = rest[2..].find("__").map_or(rest.len(), |e| e + 4);
        return Err(Error::new(
            format!(
                "a built-in policy has an unfilled placeholder {}",
                &rest[..end.min(rest.len())]
            ),
            Obelus("lofty colander"),
        ));
    }
    Ok(out)
}

/// The SOURCE of the tag of a deny with no filter on `default`: whatever no
/// rule allowed.
pub const SOURCE_UNLISTED: &str = "unlisted";

/// The SOURCE of the tag of a deny of a built-in: `builtin:NAME:LINE`.
fn source_builtin(name: &str, line: u32) -> String {
    format!("builtin:{name}:{line}")
}

/// The SOURCE of the tag of a fixed deny, of the first or the last part:
/// `required:LINE`.
fn source_required(line: u32) -> String {
    format!("required:{line}")
}

/// Give every deny of the helper's own text (the fixed parts, a component)
/// its tag: `(deny default)` is `unlisted`, any other deny `source(LINE)`,
/// LINE being the line of the text that the deny starts on. A deny must
/// start its line, so that none is missed: one elsewhere is an error.
fn tag_denies(text: &str, source: &dyn Fn(u32) -> String) -> Result<String, Error> {
    let mut out = String::with_capacity(text.len() + 256);
    for (i, line) in text.split_inclusive('\n').enumerate() {
        let number = u32::try_from(i + 1).unwrap_or(u32::MAX);
        let code = line.split(';').next().unwrap_or("");
        let trimmed = code.trim_start();
        let Some(after) = trimmed.strip_prefix("(deny") else {
            if code.contains("(deny") {
                return Err(Error::new(
                    format!("line {number} of a built-in has a deny that does not start its line, which would not be tagged"),
                    Obelus("tangled kazoo"),
                ));
            }
            out.push_str(line);
            continue;
        };
        if !after.starts_with([' ', '\n', '\r']) || after[1..].contains("(deny") {
            return Err(Error::new(
                format!("line {number} of a built-in has a deny that sv2 cannot tag"),
                Obelus("rumpled harmonium"),
            ));
        }
        // The operations end where the first filter starts, or the rule
        // ends, or the line does.
        let start = code.len() - trimmed.len() + "(deny".len();
        let ops_len = line[start..]
            .find(['(', ')', ';', '\n', '\r'])
            .unwrap_or(line.len() - start);
        let ops = line[start..start + ops_len].trim();
        if ops.is_empty() {
            return Err(Error::new(
                format!("line {number} of a built-in has a deny whose operations are not on its first line"),
                Obelus("gangly ocarina"),
            ));
        }
        let message = deny_message(&if ops == "default" {
            SOURCE_UNLISTED.to_string()
        } else {
            source(number)
        });
        let at = start + line[start..start + ops_len].trim_end().len();
        out.push_str(&line[..at]);
        out.push(' ');
        out.push_str(&message);
        out.push_str(&line[at..]);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// The policy the helper keeps
// ---------------------------------------------------------------------------

/// The first line of the file the helper keeps beside a profile's rendered
/// one: `;; sv2-policy-name: NAME`. The rest is the policy's text as `sv2`
/// sent it, includes of the user's own policies already replaced.
const KEPT_HEADER: &str = ";; sv2-policy-name: ";

/// The key of the line in a rendered file that says which policy it was
/// rendered from: `;; sv2-policy: NAME FINGERPRINT`, the fingerprint being
/// that of the kept file's whole text. The helper compares the two before a
/// session; `sv2 doctor` reads it too.
pub const RENDERED_POLICY_KEY: &str = ";; sv2-policy: ";

/// A policy as the helper keeps it for a profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    pub name: String,
    pub items: Vec<Item>,
}

impl Kept {
    /// The policy of a profile that has none kept: one from before policies.
    pub fn default_policy() -> Kept {
        Kept {
            name: DEFAULT_POLICY.to_string(),
            items: vec![Item::Include {
                name: DEFAULT_POLICY.to_string(),
                line: 1,
            }],
        }
    }

    /// The text of the kept file.
    pub fn text(&self) -> String {
        format!("{KEPT_HEADER}{}\n{}", self.name, to_text(&self.items))
    }

    /// Read a kept file back. Anything but what `text` writes is refused.
    pub fn parse(text: &str) -> Result<Kept, Error> {
        let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
        let name = first
            .strip_prefix(KEPT_HEADER)
            .filter(|n| Ref::parse(n).is_some_and(|r| !r.is_component()))
            .ok_or_else(|| {
                Error::new(
                    "the kept policy does not start with its name",
                    Obelus("sneezy unicycle"),
                )
            })?;
        let items =
            parse(rest).map_err(|e| e.to_error().context(|m| format!("the kept policy: {m}")))?;
        Ok(Kept {
            name: name.to_string(),
            items,
        })
    }

    pub fn fingerprint(&self) -> u64 {
        fingerprint(&self.text())
    }

    /// Whether it includes the built-in `reference`, directly or through a
    /// built-in policy.
    pub fn includes(&self, reference: &str) -> bool {
        builtins_included(&self.items).contains(&reference)
    }

    /// Whether sshd is to take a login as the account of a profile with
    /// this policy, and from where. `SSH_REMOTE_COMPONENT` wins over
    /// `SSH_TO_SELF_COMPONENT`.
    pub fn ssh_login(&self) -> SshLogin {
        let included = builtins_included(&self.items);
        if included.contains(&SSH_REMOTE_COMPONENT) {
            SshLogin::FromAnywhere
        } else if included.contains(&SSH_TO_SELF_COMPONENT) {
            SshLogin::FromThisMac
        } else {
            SshLogin::Refused
        }
    }
}

/// FNV-1a. It tells two texts written by sv2 apart; it is not a defence
/// against anyone who chooses the text, and nothing relies on it being one.
pub fn fingerprint(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

fn policy_line(name: &str, fingerprint: u64) -> String {
    format!("{name} {fingerprint:016x}")
}

/// The policy a rendered file says it was rendered from: its name and the
/// fingerprint of the kept text. None for a file without the line.
pub fn rendered_policy(profile_text: &str) -> Option<(String, u64)> {
    profile_text.lines().find_map(|line| {
        let (name, hex) = line.strip_prefix(RENDERED_POLICY_KEY)?.split_once(' ')?;
        if Ref::parse(name).is_none() || hex.len() != 16 {
            return None;
        }
        Some((name.to_string(), u64::from_str_radix(hex, 16).ok()?))
    })
}

/// Where a part of a rendered profile is from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The fixed first part.
    First,
    /// The fixed last part.
    Last,
    /// A rule the policy has itself, not through an include of a built-in.
    Own,
    /// A built-in policy or component, by its reference.
    Builtin(&'static str),
}

/// A piece of a rendered profile. A profile is its parts, one after the
/// other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub source: Source,
    /// Which of the policy's items it is rendered for; None for the fixed
    /// parts.
    pub item: Option<usize>,
    pub text: String,
    /// The line that the first line of `text` is, in what it is from: 0
    /// where `text` starts with an empty line of its own.
    pub line: u32,
}

/// What a profile's `sandbox-exec` file says: the fixed first part, the
/// rules of the policy with built-in includes replaced in place, and the
/// fixed last part with one rule for each SSH port of this Mac.
///
/// The policy's items are as the helper keeps them: includes of the user's
/// own already replaced (`expand_user_includes`). An include of anything but
/// a built-in the helper has is an error.
pub fn render(kept: &Kept, vars: &Vars, found_ssh_ports: &[u16]) -> Result<String, Error> {
    let parts = parts(kept, vars, found_ssh_ports)?;
    Ok(parts.into_iter().map(|p| p.text).collect())
}

/// The parts `render` joins, each with where it is from.
pub fn parts(kept: &Kept, vars: &Vars, found_ssh_ports: &[u16]) -> Result<Vec<Part>, Error> {
    let items = &kept.items;
    if Ref::parse(&kept.name).is_none_or(|r| r.is_component()) {
        return Err(Error::new(
            "cannot render a policy with an invalid name",
            Obelus("mellow bagpipe"),
        ));
    }
    for (key, value) in [
        ("workspace root", &vars.workspace_root),
        ("workspace user directory", &vars.workspace_user_dir),
        ("workspace", &vars.workspace),
        ("home", &vars.home),
    ] {
        if !sbpl_safe(value) {
            return Err(Error::new(
                format!("unsafe value for the {key} in a sandbox profile"),
                Obelus("drowsy bumblebee"),
            ));
        }
    }
    let subs = [
        ("__PROFILE_VERSION__", SANDBOX_PROFILE_VERSION.to_string()),
        ("__POLICY__", policy_line(&kept.name, kept.fingerprint())),
        ("__WORKSPACE_ROOT__", vars.workspace_root.clone()),
        ("__WORKSPACE_USER_DIR__", vars.workspace_user_dir.clone()),
        ("__WORKSPACE__", vars.workspace.clone()),
        ("__HOME__", vars.home.clone()),
    ];
    let mut out = vec![Part {
        source: Source::First,
        item: None,
        text: tag_denies(&fill_placeholders(FIRST, &subs)?, &source_required)?,
        line: 1,
    }];
    let mut stack = Vec::new();
    render_items(items, None, vars, &subs, &mut stack, &mut out)?;

    const RULES: &str = "__SSH_PORT_RULES__";
    if LAST.matches(RULES).count() != 1 {
        return Err(Error::new(
            format!("the last part of a profile needs {RULES} once"),
            Obelus("obstinate cobbler"),
        ));
    }
    // A policy that lets sshd take a login as the account leaves the ports
    // open: said in the file, for whoever reads it.
    let rules: Vec<String> = match kept.ssh_login() {
        SshLogin::Refused => ssh_ports(found_ssh_ports.iter().copied())
            .into_iter()
            .map(ssh_port_rule)
            .collect(),
        open => vec![format!(
            "{SSH_OPEN_KEY}{} (sshd: login {})",
            kept.name,
            open.about()
        )],
    };
    let last = fill_placeholders(
        &tag_denies(LAST, &source_required)?.replace(RULES, &rules.join("\n")),
        &subs,
    )?;
    out.push(Part {
        source: Source::Last,
        item: None,
        text: format!("\n{last}"),
        line: 0,
    });
    Ok(out)
}

/// The line written in place of the SSH port rules of a profile whose
/// policy lets sshd take a login as its account: `;; sv2-ssh-open: NAME
/// (...)`. The helper checks the kept policy, not this line.
pub const SSH_OPEN_KEY: &str = ";; sv2-ssh-open: ";

/// The rule of the last part that closes `port` of this Mac, tagged with
/// the line of the placeholder it is written in place of.
pub fn ssh_port_rule(port: u16) -> String {
    let line = LAST
        .lines()
        .position(|l| l.contains("__SSH_PORT_RULES__"))
        .map_or(0, |i| u32::try_from(i + 1).unwrap_or(u32::MAX));
    local_port_rule(port, &source_required(line))
}

/// `top` is which of the policy's items these are rendered for; None for
/// the policy's items themselves.
fn render_items(
    items: &[Item],
    top: Option<usize>,
    vars: &Vars,
    subs: &[(&str, String)],
    stack: &mut Vec<&'static str>,
    out: &mut Vec<Part>,
) -> Result<(), Error> {
    for (index, item) in items.iter().enumerate() {
        let item_index = Some(top.unwrap_or(index));
        match item {
            Item::Rule(r) => {
                let tag = match stack.last().and_then(|b| builtin(b)) {
                    Some(b) => source_builtin(b.name, r.line),
                    None => format!("policy:{}", r.line),
                };
                out.push(Part {
                    source: stack.last().map_or(Source::Own, |b| Source::Builtin(b)),
                    item: item_index,
                    text: format!("{}\n", r.sbpl(Some(vars), Some(&tag))),
                    line: r.line,
                });
            }
            Item::Include { name, .. } => {
                if !name.starts_with(BUILTIN_PREFIX) {
                    return Err(Error::new(format!("the policy includes \"{name}\", one of the user's, which sv2 replaces with its rules before it sends a policy"), Obelus("perplexed trombone")));
                }
                let b = builtin(name).ok_or_else(|| {
                    Error::new(
                        format!("the policy includes \"{name}\", which this helper does not have"),
                        Obelus("dawdling lozenge"),
                    )
                })?;
                if stack.contains(&b.reference) || stack.len() >= MAX_INCLUDE_DEPTH {
                    return Err(Error::new(
                        format!("{} includes itself", b.reference),
                        Obelus("wistful puffin"),
                    ));
                }
                // An empty line before what an include brings, and for a
                // component its text after it.
                let mut part = Part {
                    source: Source::Builtin(b.reference),
                    item: item_index,
                    text: "\n".to_string(),
                    line: 0,
                };
                if !b.is_component() {
                    out.push(part);
                    let inner = parse(b.text)
                        .map_err(|e| e.to_error().context(|m| format!("{}: {m}", b.reference)))?;
                    stack.push(b.reference);
                    render_items(&inner, item_index, vars, subs, stack, out)?;
                    stack.pop();
                } else {
                    let text = fill_placeholders(b.text, subs)?;
                    let name = b.name;
                    part.text
                        .push_str(&tag_denies(&text, &|line| source_builtin(name, line))?);
                    out.push(part);
                }
            }
        }
    }
    Ok(())
}

/// Whether a policy names its account's UID: a rule of it has a path with
/// `$UID`. No built-in has one.
pub fn uses_uid(items: &[Item]) -> bool {
    items.iter().any(|item| match item {
        Item::Include { .. } => false,
        Item::Rule(r) => r
            .filters
            .iter()
            .any(|f| matches!(f, Filter::Path { path, .. } if path.contains(UID_VARIABLE))),
    })
}

/// The references of the built-ins a policy includes, directly or through
/// a built-in policy.
pub fn builtins_included(items: &[Item]) -> Vec<&'static str> {
    let mut found = Vec::new();
    fn walk(items: &[Item], found: &mut Vec<&'static str>, depth: usize) {
        for item in items {
            if let Item::Include { name, .. } = item {
                if let Some(b) = builtin(name) {
                    if !found.contains(&b.reference) {
                        found.push(b.reference);
                        if !b.is_component() && depth < MAX_INCLUDE_DEPTH {
                            if let Ok(inner) = parse(b.text) {
                                walk(&inner, found, depth + 1);
                            }
                        }
                    }
                }
            }
        }
    }
    walk(items, &mut found, 0);
    found
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

/// What `validate` says of a policy: rules that parse and load and do not do
/// what they seem to (crate::shadow).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Verdict {
    /// Rules that another rule keeps from applying, each with what to do
    /// about it. A policy with one is not set, and not saved.
    pub errors: Vec<String>,
    /// Built-in rules that a rule of the policy's own overrides, which is
    /// what a policy is for: said, so that the author sees what the rule
    /// reaches, and not refused.
    pub notes: Vec<String>,
}

/// Where a rule is, for a message: "mine, line 3", "sv2/component/core,
/// line 12".
fn place_of(parts: &[Part], placed: &[Placed], at: Place) -> String {
    let part = &parts[at.segment];
    match part.source {
        Source::First => "the part every profile starts with".to_string(),
        Source::Last => "the part every profile ends with".to_string(),
        Source::Builtin(reference) => format!("{reference}, line {}", at.line),
        Source::Own => match part.item.and_then(|i| placed.get(i)) {
            Some(p) => format!("{}, line {}", p.policy, at.line),
            None => format!("line {}", at.line),
        },
    }
}

/// Read a policy for rules that another rule keeps from applying.
///
/// `name` is the policy's own, `placed` its items with the user's includes
/// replaced (`expand_placed`), and `vars` the paths of the profile it is
/// read for. The rules are read as rendered, between the fixed parts:
///
/// - A rule of the policy's own that never applies, or that does not undo
///   a rule on a narrower operation, is an error. So is a built-in rule
///   that another built-in rule keeps from applying: the order of the
///   includes did that.
/// - A built-in rule that a rule of the policy's own overrides is a note.
/// - An `sv2-accept` above the rule, or above the include that brings it,
///   accepts an error, and it is not said.
pub fn validate(name: &str, placed: &[Placed], vars: &Vars) -> Result<Verdict, Error> {
    let kept = Kept {
        name: name.to_string(),
        items: placed.iter().map(|p| p.item.clone()).collect(),
    };
    let parts = parts(&kept, vars, &[])?;
    // The first directory a session writes in the workspace is a parameter
    // (sv2/component/workspace), which the check cannot compare. The helper
    // always passes it, and it can be the whole workspace, so it is read as
    // that: a rule before it on a directory of the workspace does nothing
    // in any session, whether the session writes there (the later allow
    // wins) or not (nothing else allows it). The others match only
    // themselves.
    let first_write = format!("(subpath (param \"{PROFILE_PARAM_WRITE}0\"))");
    let widest = format!("(subpath \"{}\")", vars.workspace);
    let texts: Vec<String> = parts
        .iter()
        .map(|p| p.text.replace(&first_write, &widest))
        .collect();
    let segments: Vec<Segment> = parts
        .iter()
        .zip(&texts)
        .map(|(p, text)| Segment { text, line: p.line })
        .collect();
    let found = shadow::findings(&segments).map_err(|e| {
        let from = match parts[e.segment].source {
            Source::First | Source::Last => "a fixed part of every profile",
            Source::Own => "a rule of the policy",
            Source::Builtin(reference) => reference,
        };
        e.error
            .context(|m| format!("cannot read the rules for those that do nothing: {from}: {m}"))
    })?;

    let place = |at: Place| place_of(&parts, placed, at);
    let own = |at: Place| parts[at.segment].source == Source::Own;
    let mut verdict = Verdict::default();
    let mut at = 0;
    while at < found.len() {
        // The findings about one rule, for one operation and the same of
        // its filters: one message.
        let first = &found[at];
        let same =
            |f: &&shadow::Finding| f.why == first.why && f.at == first.at && f.rule == first.rule;
        let group: Vec<&shadow::Finding> = found[at..].iter().take_while(same).collect();
        at += group.len();

        let (why, rule) = (first.why, &first.rule);
        let item = parts[first.at.segment].item;
        let accepted = item
            .and_then(|i| placed.get(i))
            .is_some_and(|p| p.accept.contains(&why));
        let accept_line = format!(";; {ACCEPT_KEY} {}", why.word());
        let said = |f: &shadow::Finding| format!("{}, in {}", f.by, place(f.by_at));

        if own(first.at) {
            if accepted {
                continue;
            }
            let here = place(first.at);
            let by: Vec<String> = group.iter().map(|f| said(f)).collect();
            let by = by.join(" and ");
            let last = parts[first.by_at.segment].source == Source::Last;
            verdict.errors.push(match why {
                Why::Shadowed if last => format!(
                    "{here}: {rule} never applies: {by}, matches all that it does, and no rule of a policy comes after that part. Take the rule out; or, to keep it, write on the line above it: {accept_line}"
                ),
                Why::Shadowed => format!(
                    "{here}: {rule} never applies: {by}, comes later and matches all that it does, and the last rule that matches wins. Write the rule after that one; or, to keep it as it is, write on the line above it: {accept_line}"
                ),
                Why::Outranked => format!(
                    "{here}: {rule} does not undo {by}: a rule on a narrower operation wins whatever the order. Name the narrower operations in the rule; or, to keep it as it is, write on the line above it: {accept_line}"
                ),
            });
            continue;
        }

        // A built-in rule. Where a rule of the policy's own is what wins,
        // that is the policy at work.
        let rule_at = place(first.at);
        for f in group.iter().filter(|f| own(f.by_at)) {
            let here = place(f.by_at);
            verdict.notes.push(match why {
                Why::Shadowed => format!("{here}: {} overrides {rule} in {rule_at}", f.by),
                Why::Outranked => format!(
                    "{here}: {} holds against {rule} in {rule_at}, which comes later: a rule on a narrower operation wins whatever the order",
                    f.by
                ),
            });
        }
        // Where another built-in rule wins, the order of the includes did
        // it, and the include is the line to change.
        let by: Vec<String> = group
            .iter()
            .filter(|f| !own(f.by_at))
            .map(|f| said(f))
            .collect();
        if by.is_empty() || accepted {
            continue;
        }
        let by = by.join(" and ");
        let include = item.and_then(|i| placed.get(i)).map(|p| match &p.item {
            Item::Include { name, line } => {
                format!("{}, line {line}, (include \"{name}\"): ", p.policy)
            }
            Item::Rule(r) => format!("{}, line {}: ", p.policy, r.line),
        });
        let (include, how) = match include {
            Some(include) => (
                include,
                format!(
                    " Change the order of the includes; or, to keep it, write on the line above this include: {accept_line}"
                ),
            ),
            None => (String::new(), String::new()),
        };
        verdict.errors.push(match why {
            Why::Shadowed => format!(
                "{include}{rule}, in {rule_at}, never applies: {by}, comes later and matches all that it does, and the last rule that matches wins.{how}"
            ),
            Why::Outranked => format!(
                "{include}{rule}, in {rule_at}, does not undo {by}: a rule on a narrower operation wins whatever the order.{how}"
            ),
        });
    }
    Ok(verdict)
}

#[cfg(test)]
mod tests;

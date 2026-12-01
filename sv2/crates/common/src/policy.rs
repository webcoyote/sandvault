//! Policies: the rules of a sandbox profile, chosen by the host user.
//!
//! See docs/SANDVAULT2-POLICIES.md. A policy is a named list of rules
//! (`allow`, `deny`) and of includes of policies and components, in a
//! format that is rules only: the whole `sandbox-exec` language cannot be
//! checked (a file can redefine `deny`). This parser is shared: `sv2` uses
//! it to report the line of a mistake, the helper, as root, to decide. It
//! does no I/O.
//!
//! Every policy and component is named by a reference that says what it is
//! and whose (`Ref`): `sv2/default`, `sv2/component/network`, `reference`,
//! `component/tools`. The built-in components are the helper's own text and
//! are not held to the format: they keep a pattern for raw disks, the
//! condition on `--ios`, and `/bin/ps` outside the sandbox.

use crate::{local_port_rule, ssh_ports, PROFILE_PARAM_IOS, SANDBOX_PROFILE_VERSION};

/// Text larger than this is refused before it is parsed, as a policy file of
/// the user's and as what `sv2` sends the helper.
pub const MAX_POLICY_BYTES: usize = 64 * 1024;

/// How deep includes of the user's own policies may go.
pub const MAX_INCLUDE_DEPTH: usize = 8;

/// The policy a profile has when none is set, and the one a profile from
/// before policies is on.
pub const DEFAULT_POLICY: &str = "sv2/default";

/// The built-in component that holds the iOS simulator's rule: `launch`
/// refuses `--ios` on a profile whose policy does not include it.
pub const IOS_COMPONENT: &str = "sv2/component/ios";

/// The operations the fixed last part of every profile denies. A rule wins
/// over one of a wider operation whatever their order (measured on macOS
/// 26.7.3: after `(allow file-read-data ...)`, a later `(deny file-read*
/// ...)` does not stop the read), so a policy may not allow an operation
/// narrower than one of these: it would undo the deny. Decided with Pat on
/// 2026-11-30 (TASK-0005).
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

/// A policy, which a profile can have, or a component, which a policy
/// includes and which is not a policy alone: `core` without a component
/// that reads files starts no program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Policy,
    Component,
}

/// Whose: the ones that ship with sv2, or the user's own files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Builtin,
    User,
}

/// What an include and `--policy` name: kind and origin are part of it.
///
/// | | policy | component |
/// |---|---|---|
/// | built in | `sv2/NAME` | `sv2/component/NAME` |
/// | the user's | `NAME` | `component/NAME` |
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ref {
    pub origin: Origin,
    pub kind: Kind,
    pub name: String,
}

const BUILTIN_PREFIX: &str = "sv2/";
const COMPONENT_PREFIX: &str = "component/";

impl Ref {
    /// None for anything that is not one of the four forms.
    pub fn parse(s: &str) -> Option<Ref> {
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
}

impl std::fmt::Display for Ref {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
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
    "NAME or component/NAME for yours, sv2/NAME or sv2/component/NAME for sv2's (NAME not sv2 or component)";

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
    builtin!(component "core"),
    builtin!(component "basic-read"),
    builtin!(component "workspace"),
    builtin!(component "network"),
    builtin!(component "tls"),
    builtin!(component "keychain"),
    builtin!(component "fsevents"),
    builtin!(component "chromium"),
    builtin!(component "chrome"),
    builtin!(component "ios"),
];

/// Written before the policy's rules.
const FIRST: &str = include_str!("first.sb");
/// Written after them: the denies no policy may undo.
const LAST: &str = include_str!("last.sb");

/// The built-in a reference names.
pub fn builtin(reference: &str) -> Option<&'static Builtin> {
    BUILTINS.iter().find(|b| b.reference == reference)
}

/// Whether a profile can be given `reference`: a valid reference to a
/// policy, not a component, which is a piece of a policy and not one alone.
/// `sv2` and the helper both ask.
pub fn check_settable(reference: &str) -> Result<Ref, String> {
    let r = Ref::parse(reference).ok_or_else(|| invalid_ref(reference))?;
    if r.is_component() {
        return Err(format!(
            "{reference} is a component, not a policy: a profile with it alone could not run anything. Give the profile a policy ({}), or include {reference} in one of your own",
            BUILTINS
                .iter()
                .filter(|b| !b.is_component())
                .map(|b| b.reference)
                .collect::<Vec<_>>()
                .join(", ")
        ));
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
    /// start with a name from `PATH_VARIABLES`.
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
    pub message: String,
}

impl std::fmt::Display for PolicyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.line == 0 {
            write!(f, "{}", self.message)
        } else {
            write!(f, "line {}: {}", self.line, self.message)
        }
    }
}

fn err<T>(line: u32, message: impl Into<String>) -> Result<T, PolicyError> {
    Err(PolicyError {
        line,
        message: message.into(),
    })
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
                        None => return err(start, "a string is not closed with \""),
                        Some('"') => break,
                        Some('\\') => return err(line, "a string may not contain a backslash"),
                        Some('\n') => return err(line, "a string may not go on to the next line"),
                        Some(c) if c.is_control() => {
                            return err(line, "a string may not contain a control character")
                        }
                        Some(c) => s.push(c),
                    }
                }
                out.push((Tok::Str(s), start));
            }
            '#' => {
                return err(
                    line,
                    "# forms, such as the pattern #\"...\" of regex, are not part of a policy",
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
                    format!("unexpected character '{}'", c.escape_default()),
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
            format!(
                "a policy may be at most {} KiB, and this one is {} bytes",
                MAX_POLICY_BYTES / 1024,
                text.len()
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
                format!("the text ends inside a form: expected {what}"),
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
            (_, l) => err(l, format!("{form} has more in it than it may: expected )")),
        }
    }

    /// One top-level form.
    fn form(&mut self) -> Result<Item, PolicyError> {
        let (t, line) = self.next(0, "(")?;
        match t {
            Tok::Open => {}
            Tok::Close => return err(line, "a ) that closes nothing"),
            _ => return err(line, "expected a form that starts with ("),
        }
        let (head, hline) = self.next(line, "include, allow or deny")?;
        let Tok::Sym(head) = head else {
            return err(hline, "a form starts with include, allow or deny");
        };
        match head.as_str() {
            "include" => {
                let (t, l) = self.next(line, "a policy or component")?;
                let Tok::Str(name) = t else {
                    return err(l, "include takes a policy or component in quotes");
                };
                if Ref::parse(&name).is_none() {
                    return err(l, invalid_ref(&name));
                }
                self.close(line, "include")?;
                Ok(Item::Include { name, line })
            }
            "allow" | "deny" => self.rule(head == "allow", line),
            "define" | "if" | "import" | "version" | "debug" | "trace" | "let" | "lambda"
            | "begin" | "set!" => err(
                hline,
                format!("{head} is not part of a policy, which holds only include, allow and deny"),
            ),
            _ => err(
                hline,
                format!("unknown form '{head}': a policy holds only include, allow and deny"),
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
                        return err(l, format!("the operation {op} comes after a filter"));
                    }
                    check_operation(&op, allow, l)?;
                    operations.push(op);
                }
                Tok::Open => filters.push(self.filter(l)?),
                Tok::Str(_) => {
                    return err(
                        l,
                        "a string must be inside a filter, such as (subpath \"...\")",
                    )
                }
            }
        }
        if operations.is_empty() {
            return err(line, format!("{word} names no operation"));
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
            return err(l, "a filter starts with its name, such as subpath");
        };
        let Some(kind) = FILTERS.iter().copied().find(|f| *f == name) else {
            return match name.as_str() {
                "with" => err(
                    l,
                    "a modifier such as (with no-sandbox) is not part of a policy",
                ),
                "regex" => err(
                    l,
                    "regex is not part of a policy: use literal, subpath or prefix",
                ),
                _ => err(
                    l,
                    format!(
                        "unknown filter '{name}': a policy may use only {}",
                        FILTERS.join(", ")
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
                    return err(l, format!("{kind} needs a name"));
                }
                Filter::Name { kind, name }
            }
            _ => {
                let (t, fl) = self.next(l, "ip, tcp or udp")?;
                let Tok::Sym(family) = t else {
                    return err(fl, format!("{kind} takes ip, tcp or udp first"));
                };
                let Some(family) = ADDRESS_KINDS.iter().copied().find(|k| *k == family) else {
                    return err(
                        fl,
                        format!(
                            "{kind} takes one of {}, not '{family}'",
                            ADDRESS_KINDS.join(", ")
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
            (_, l) => err(l, format!("{kind} takes one string in quotes")),
        }
    }
}

fn check_operation(op: &str, allow: bool, line: u32) -> Result<(), PolicyError> {
    if op == "default" {
        return err(
            line,
            "the operation default is not part of a policy: every profile starts from (deny default)",
        );
    }
    let stem = op.strip_suffix('*').unwrap_or(op);
    if stem.is_empty()
        || op.len() > 64
        || !stem
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return err(line, format!("'{op}' is not an operation"));
    }
    if allow {
        for wide in LAST_DENY_OPERATIONS {
            let wide_stem = wide.trim_end_matches('*');
            if op != *wide && op.starts_with(wide_stem) {
                return err(
                    line,
                    format!(
                        "a policy may not allow {op}: it would undo the deny on {wide} that every profile ends with; allow {wide} instead"
                    ),
                );
            }
        }
    }
    Ok(())
}

/// Absolute, or starting with `$HOME` or `$WORKSPACE`; no other `$`, and no
/// `.` or `..` component, which never match a path the sandbox checks.
fn check_path(path: &str, line: u32) -> Result<(), PolicyError> {
    let rest = PATH_VARIABLES
        .iter()
        .find_map(|v| {
            path.strip_prefix(v)
                .filter(|r| r.is_empty() || r.starts_with('/'))
        })
        .unwrap_or(path);
    if rest.contains('$') {
        return err(
            line,
            format!("\"{path}\": a path may start with $HOME or $WORKSPACE, and have no other $"),
        );
    }
    if rest.len() == path.len() && !path.starts_with('/') {
        return err(
            line,
            format!("\"{path}\" is not an absolute path: start it with /, $HOME or $WORKSPACE"),
        );
    }
    if rest.split('/').any(|c| c == "." || c == "..") {
        return err(line, format!("\"{path}\" has a . or .. in it"));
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
            line,
            format!("\"{address}\" is not an address: write *:PORT or localhost:PORT, with PORT a number or *"),
        )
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
    fn sbpl(&self, vars: Option<&Vars>) -> String {
        let mut s = format!("({}", if self.allow { "allow" } else { "deny" });
        for op in &self.operations {
            s.push(' ');
            s.push_str(op);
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
            Item::Rule(r) => out.push_str(&r.sbpl(None)),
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

impl std::fmt::Display for ExpandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "policy {}, {}", self.policy, self.error)
    }
}

/// The policy `name` of the user's, with every include of another of the
/// user's policies replaced in place by its items, to `MAX_INCLUDE_DEPTH`.
/// Includes of built-ins stay as references: the helper has its own copy,
/// which follows it at every upgrade. `read` gives the text of the user's
/// policy or component a reference names, or None when there is none.
pub fn expand_user_includes(
    name: &str,
    read: &dyn Fn(&str) -> Result<Option<String>, String>,
) -> Result<Vec<Item>, ExpandError> {
    let mut stack = Vec::new();
    let items = expand_one(name, read, &mut stack)?;
    let total = to_text(&items).len();
    if total > MAX_POLICY_BYTES {
        return Err(ExpandError {
            policy: name.to_string(),
            error: PolicyError {
                line: 0,
                message: format!(
                    "with its includes it is {total} bytes, and the helper takes at most {} KiB",
                    MAX_POLICY_BYTES / 1024
                ),
            },
        });
    }
    Ok(items)
}

fn expand_one(
    name: &str,
    read: &dyn Fn(&str) -> Result<Option<String>, String>,
    stack: &mut Vec<String>,
) -> Result<Vec<Item>, ExpandError> {
    let fail = |line, message: String| ExpandError {
        policy: name.to_string(),
        error: PolicyError { line, message },
    };
    let text = read(name)
        .map_err(|e| fail(0, e))?
        .ok_or_else(|| fail(0, "there is no such policy".to_string()))?;
    let items = parse(&text).map_err(|error| ExpandError {
        policy: name.to_string(),
        error,
    })?;
    stack.push(name.to_string());
    let mut out = Vec::new();
    for item in items {
        match item {
            Item::Include { name: inc, line } if inc.starts_with(BUILTIN_PREFIX) => {
                if builtin(&inc).is_none() {
                    return Err(fail(
                        line,
                        format!("includes \"{inc}\", which sv2 does not have"),
                    ));
                }
                out.push(Item::Include { name: inc, line });
            }
            Item::Include { name: inc, line } => {
                if stack.contains(&inc) {
                    return Err(fail(
                        line,
                        format!(
                            "includes \"{inc}\", which includes it back: {} -> {inc}",
                            stack.join(" -> ")
                        ),
                    ));
                }
                if stack.len() >= MAX_INCLUDE_DEPTH {
                    return Err(fail(
                        line,
                        format!("includes go deeper than {MAX_INCLUDE_DEPTH} policies"),
                    ));
                }
                match read(&inc) {
                    Ok(Some(_)) => {}
                    Ok(None) => return Err(fail(line, missing_include(&inc))),
                    Err(e) => return Err(fail(line, e)),
                }
                out.extend(expand_one(&inc, read, stack)?);
            }
            other => out.push(other),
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
}

impl Vars {
    /// `$HOME` and `$WORKSPACE` at the start of a path of the user's.
    fn fill(&self, path: &str) -> String {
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
fn fill_placeholders(text: &str, subs: &[(&str, String)]) -> Result<String, String> {
    let mut out = text.to_string();
    for (key, value) in subs {
        out = out.replace(key, value);
    }
    if let Some(at) = out.find("__") {
        let rest = &out[at..];
        let end = rest[2..].find("__").map_or(rest.len(), |e| e + 4);
        return Err(format!(
            "a built-in policy has an unfilled placeholder {}",
            &rest[..end.min(rest.len())]
        ));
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
    pub fn parse(text: &str) -> Result<Kept, String> {
        let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
        let name = first
            .strip_prefix(KEPT_HEADER)
            .filter(|n| Ref::parse(n).is_some_and(|r| !r.is_component()))
            .ok_or("the kept policy does not start with its name")?;
        let items = parse(rest).map_err(|e| format!("the kept policy: {e}"))?;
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

/// What a profile's `sandbox-exec` file says: the fixed first part, the
/// rules of the policy with built-in includes replaced in place, and the
/// fixed last part with one rule for each SSH port of this Mac.
///
/// The policy's items are as the helper keeps them: includes of the user's
/// own already replaced (`expand_user_includes`). An include of anything but
/// a built-in the helper has is an error.
pub fn render(kept: &Kept, vars: &Vars, found_ssh_ports: &[u16]) -> Result<String, String> {
    let items = &kept.items;
    if Ref::parse(&kept.name).is_none_or(|r| r.is_component()) {
        return Err("cannot render a policy with an invalid name".to_string());
    }
    for (key, value) in [
        ("workspace root", &vars.workspace_root),
        ("workspace user directory", &vars.workspace_user_dir),
        ("workspace", &vars.workspace),
        ("home", &vars.home),
    ] {
        if !sbpl_safe(value) {
            return Err(format!("unsafe value for the {key} in a sandbox profile"));
        }
    }
    let subs = [
        ("__PROFILE_VERSION__", SANDBOX_PROFILE_VERSION.to_string()),
        ("__POLICY__", policy_line(&kept.name, kept.fingerprint())),
        ("__IOS_PARAM__", PROFILE_PARAM_IOS.to_string()),
        ("__WORKSPACE_ROOT__", vars.workspace_root.clone()),
        ("__WORKSPACE_USER_DIR__", vars.workspace_user_dir.clone()),
        ("__WORKSPACE__", vars.workspace.clone()),
        ("__HOME__", vars.home.clone()),
    ];
    let mut out = fill_placeholders(FIRST, &subs)?;
    let mut stack = Vec::new();
    render_items(items, vars, &subs, &mut stack, &mut out)?;

    const RULES: &str = "__SSH_PORT_RULES__";
    if LAST.matches(RULES).count() != 1 {
        return Err(format!("the last part of a profile needs {RULES} once"));
    }
    let rules: Vec<String> = ssh_ports(found_ssh_ports.iter().copied())
        .into_iter()
        .map(local_port_rule)
        .collect();
    let last = fill_placeholders(&LAST.replace(RULES, &rules.join("\n")), &subs)?;
    out.push('\n');
    out.push_str(&last);
    Ok(out)
}

fn render_items(
    items: &[Item],
    vars: &Vars,
    subs: &[(&str, String)],
    stack: &mut Vec<&'static str>,
    out: &mut String,
) -> Result<(), String> {
    for item in items {
        match item {
            Item::Rule(r) => {
                out.push_str(&r.sbpl(Some(vars)));
                out.push('\n');
            }
            Item::Include { name, .. } => {
                if !name.starts_with(BUILTIN_PREFIX) {
                    return Err(format!(
                        "the policy includes \"{name}\", one of the user's, which sv2 replaces with its rules before it sends a policy"
                    ));
                }
                let b = builtin(name).ok_or_else(|| {
                    format!("the policy includes \"{name}\", which this helper does not have")
                })?;
                if stack.contains(&b.reference) || stack.len() >= MAX_INCLUDE_DEPTH {
                    return Err(format!("{} includes itself", b.reference));
                }
                out.push('\n');
                if !b.is_component() {
                    let inner = parse(b.text).map_err(|e| format!("{}: {e}", b.reference))?;
                    stack.push(b.reference);
                    render_items(&inner, vars, subs, stack, out)?;
                    stack.pop();
                } else {
                    out.push_str(&fill_placeholders(b.text, subs)?);
                }
            }
        }
    }
    Ok(())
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
// Warnings
// ---------------------------------------------------------------------------

/// One rule as `warnings` sees it, in the order the profile will have it.
struct Seen {
    allow: bool,
    operations: Vec<String>,
    /// The rule, for a rule of the user's; None for a component's.
    text: Option<String>,
    /// Where it comes from: the user's policy, or a built-in component.
    from: String,
}

/// The operations each `(allow` or `(deny` of a component's text names:
/// enough to warn by, not a parser of the helper's own language.
fn component_rules(text: &str, from: &str, out: &mut Vec<Seen>) {
    let code: String = text
        .lines()
        .map(|l| l.split(';').next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join(" ");
    for (word, allow) in [("(allow ", true), ("(deny ", false)] {
        for (at, _) in code.match_indices(word) {
            let operations = code[at + word.len()..]
                .split_whitespace()
                .take_while(|w| !w.starts_with('(') && !w.starts_with(')'))
                .map(|w| w.trim_end_matches(')').to_string())
                .collect();
            out.push(Seen {
                allow,
                operations,
                text: None,
                from: from.to_string(),
            });
        }
    }
}

fn flatten(
    items: &[Item],
    from: &str,
    out: &mut Vec<Seen>,
    order: &mut Vec<&'static str>,
    depth: usize,
) {
    for item in items {
        match item {
            Item::Rule(r) => out.push(Seen {
                allow: r.allow,
                operations: r.operations.clone(),
                text: Some(r.sbpl(None)),
                from: from.to_string(),
            }),
            Item::Include { name, .. } => {
                let Some(b) = builtin(name) else { continue };
                order.push(b.reference);
                if b.is_component() {
                    component_rules(b.text, b.reference, out);
                } else if depth < MAX_INCLUDE_DEPTH {
                    if let Ok(inner) = parse(b.text) {
                        flatten(&inner, b.reference, out, order, depth + 1);
                    }
                }
            }
        }
    }
}

/// Rules that parse and load and do not do what they seem to, for
/// `sv2 policy check` to say. `items` are a policy with the user's includes
/// replaced (`expand_user_includes`).
///
/// - `sv2/component/workspace` before `sv2/component/basic-read`: the deny on
///   /Users in basic-read comes later and closes the sandbox's own home and
///   workspace to reading.
/// - A deny of a wildcard operation after an allow of a narrower one under
///   it: the narrower operation wins whatever the order, so the deny does
///   not undo the allow. `(deny network*)` after `sv2/default` leaves the
///   network open.
pub fn warnings(items: &[Item]) -> Vec<String> {
    let mut seen = Vec::new();
    let mut order = Vec::new();
    flatten(items, "the policy", &mut seen, &mut order, 0);
    let mut out = Vec::new();

    let at = |r: &str| order.iter().position(|o| *o == r);
    if let (Some(w), Some(r)) = (
        at("sv2/component/workspace"),
        at("sv2/component/basic-read"),
    ) {
        if w < r {
            out.push(
                "sv2/component/workspace comes before sv2/component/basic-read, whose deny on /Users then closes the sandbox's own home and workspace to reading: include basic-read first".to_string(),
            );
        }
    }

    for (i, deny) in seen.iter().enumerate() {
        let Some(text) = deny.text.as_ref().filter(|_| !deny.allow) else {
            continue;
        };
        for wide in deny.operations.iter().filter(|o| o.ends_with('*')) {
            let stem = wide.trim_end_matches('*');
            let mut narrower: Vec<(String, String)> = Vec::new();
            for allow in seen[..i].iter().filter(|s| s.allow) {
                for op in &allow.operations {
                    if op != wide && op.starts_with(stem) && !narrower.iter().any(|(o, _)| o == op)
                    {
                        narrower.push((op.clone(), allow.from.clone()));
                    }
                }
            }
            if narrower.is_empty() {
                continue;
            }
            let list: Vec<String> = narrower
                .iter()
                .map(|(op, from)| format!("{op} (allowed by {from})"))
                .collect();
            out.push(format!(
                "{text} does not undo the earlier allows of {}: a narrower operation wins whatever the order. Deny those operations by name, or leave out what allows them",
                list.join(", ")
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests;

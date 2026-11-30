//! Policies: the rules of a sandbox profile, chosen by the host user.
//!
//! See docs/SANDVAULT2-POLICIES.md. A policy is a named list of rules
//! (`allow`, `deny`) and of includes of other policies, in a format that is
//! rules only: the whole `sandbox-exec` language cannot be checked (a file
//! can redefine `deny`). This parser is shared: `sv2` uses it to report the
//! line of a mistake, the helper, as root, to decide. It does no I/O.
//!
//! The built-in policies are the helper's own text and are not held to the
//! format: they keep a pattern for raw disks, the condition on `--ios`, and
//! `/bin/ps` outside the sandbox.

use crate::{local_port_rule, ssh_ports, PROFILE_PARAM_IOS, SANDBOX_PROFILE_VERSION};

/// Text larger than this is refused before it is parsed, as a policy file of
/// the user's and as what `sv2` sends the helper.
pub const MAX_POLICY_BYTES: usize = 64 * 1024;

/// How deep includes of the user's own policies may go.
pub const MAX_INCLUDE_DEPTH: usize = 8;

/// The policy a profile has when none is set, and the one a profile from
/// before policies is on.
pub const DEFAULT_POLICY: &str = "default";

/// The built-in policy that holds the iOS simulator's rule: `launch`
/// refuses `--ios` on a profile whose policy does not include it.
pub const IOS_POLICY: &str = "ios-simulator";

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

/// Policy names: 1-32 characters from a-z, 0-9 and `-`, starting with a
/// letter or digit. They are file names in `~/.config/sandvault2/policies/`
/// and words on the helper's command line.
pub fn valid_policy_name(s: &str) -> bool {
    let b = s.as_bytes();
    (1..=32).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

// ---------------------------------------------------------------------------
// Built-in policies
// ---------------------------------------------------------------------------

/// What a built-in is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A policy a profile can have: a list of includes of components, in the
    /// user's format, so that it follows them at every upgrade.
    Policy,
    /// A piece of a policy, which is included in one and is not one alone:
    /// `core` without a component that reads files starts no program. The
    /// helper's own rules, with `__NAME__` placeholders, not held to the
    /// user's format.
    Component,
}

/// A built-in policy or component, compiled in.
pub struct Builtin {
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
    ($name:literal, $kind:ident) => {
        Builtin {
            name: $name,
            text: include_str!(concat!("policies/", $name, ".sb")),
            kind: Kind::$kind,
        }
    };
}

/// Every built-in, in the order `sv2 policy list` shows them: the policies,
/// then the components.
pub const BUILTINS: &[Builtin] = &[
    builtin!("default", Policy),
    builtin!("core", Component),
    builtin!("read-all", Component),
    builtin!("workspace", Component),
    builtin!("network", Component),
    builtin!("tls", Component),
    builtin!("keychain", Component),
    builtin!("file-watching", Component),
    builtin!("chromium", Component),
    builtin!("chrome", Component),
    builtin!("ios-simulator", Component),
];

/// Written before the policy's rules.
const FIRST: &str = include_str!("policies/first.sb");
/// Written after them: the denies no policy may undo.
const LAST: &str = include_str!("policies/last.sb");

pub fn builtin(name: &str) -> Option<&'static Builtin> {
    BUILTINS.iter().find(|b| b.name == name)
}

/// Whether a profile can be given the policy `name`: a valid name, and not
/// a built-in component, which is a piece of a policy and not one alone.
/// `sv2` and the helper both ask.
pub fn check_settable(name: &str) -> Result<(), String> {
    if !valid_policy_name(name) {
        return Err(format!(
            "invalid policy name '{name}': use 1-32 characters from a-z, 0-9 and -, starting with a letter or digit"
        ));
    }
    match builtin(name) {
        Some(b) if b.is_component() => Err(format!(
            "{name} is a component of policies, not a policy: a profile with it alone could not run anything. Give the profile a policy ({}), or include {name} in one of your own",
            BUILTINS
                .iter()
                .filter(|b| !b.is_component())
                .map(|b| b.name)
                .collect::<Vec<_>>()
                .join(", ")
        )),
        _ => Ok(()),
    }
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
                let (t, l) = self.next(line, "the name of a policy")?;
                let Tok::Str(name) = t else {
                    return err(l, "include takes the name of a policy in quotes");
                };
                if !valid_policy_name(&name) {
                    return err(
                        l,
                        format!(
                            "\"{name}\" is not a policy name: 1-32 characters from a-z, 0-9 and -"
                        ),
                    );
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
/// Includes of built-in policies stay as names: the helper has its own
/// copy, which follows it at every upgrade. `read` gives the text of a
/// policy of the user's, or None when there is no such policy.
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
            Item::Include { name: inc, line } if builtin(&inc).is_none() => {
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
                    Ok(None) => {
                        return Err(fail(
                            line,
                            format!(
                                "includes \"{inc}\", which is neither a built-in policy nor one of yours"
                            ),
                        ))
                    }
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
            .filter(|n| valid_policy_name(n))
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

    /// The built-in policies it includes, directly or through another.
    pub fn includes(&self, builtin_name: &str) -> bool {
        builtins_included(&self.items).contains(&builtin_name)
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
        if !valid_policy_name(name) || hex.len() != 16 {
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
/// own policies already replaced (`expand_user_includes`). An include of a
/// name that is not a built-in policy is an error: the helper has no such
/// policy.
pub fn render(kept: &Kept, vars: &Vars, found_ssh_ports: &[u16]) -> Result<String, String> {
    let items = &kept.items;
    if !valid_policy_name(&kept.name) {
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
                let b = builtin(name).ok_or_else(|| {
                    format!("the policy includes \"{name}\", which this helper does not have")
                })?;
                if stack.contains(&b.name) || stack.len() >= MAX_INCLUDE_DEPTH {
                    return Err(format!("built-in policy {} includes itself", b.name));
                }
                out.push('\n');
                if !b.is_component() {
                    let inner =
                        parse(b.text).map_err(|e| format!("built-in policy {}: {e}", b.name))?;
                    stack.push(b.name);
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

/// The names of built-in policies a policy includes, directly or through
/// another built-in one.
pub fn builtins_included(items: &[Item]) -> Vec<&'static str> {
    let mut found = Vec::new();
    fn walk(items: &[Item], found: &mut Vec<&'static str>, depth: usize) {
        for item in items {
            if let Item::Include { name, .. } = item {
                if let Some(b) = builtin(name) {
                    if !found.contains(&b.name) {
                        found.push(b.name);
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

#[cfg(test)]
mod tests;

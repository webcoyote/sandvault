//! Rules of a `sandbox-exec` profile that another rule keeps from applying.
//!
//! A profile with such a rule loads and runs, and nothing says that the
//! rule does nothing. In `sv` the deny on raw disks and bpf stood before
//! the write allow on all of /dev: the allow won, and only the devices'
//! permissions refused a write (issue 435). `findings` reads a profile as
//! text and names such rules. It goes by two facts, both measured on macOS
//! and recorded where they were measured (issue 435, `last.sb`):
//!
//! - Of the rules that name one operation, the last that matches wins. So a
//!   rule does nothing where a later rule of the other action, on the same
//!   operation, matches all that it does: `Why::Shadowed`.
//! - A rule on a narrower operation (`file-read-data` under `file-read*`)
//!   wins over one on the wider operation whatever their order. So a rule
//!   on a wide operation does not undo an earlier rule of the other action
//!   on a narrower one, where the two overlap: `Why::Outranked`. Only that
//!   order is reported. The other, a wide rule and then its narrower
//!   exception, is how a profile is meant to be written.
//!
//! Whether one filter matches all that another does is decided for a rule
//! with no filter, `literal`, `subpath`, `prefix`, a `regex` that starts
//! with `^` and literal text, `global-name`, `global-name-prefix`, `remote`
//! and `local`. Any other filter matches only itself, and two rules are
//! never taken together. So the check misses cases; it does not make them
//! up. A form it cannot follow (`define`, `import`) is an error, not a
//! pass.
//!
//! It reads text and runs nothing: what a rule does to a real program is
//! for the probes (tests/profile-probes.sh, scripts/tests-sv1) to say.
//!
//! A profile is given in segments, each with the line it starts on in the
//! file it is from, so that a finding names a place someone can open: a
//! component and its line, not a line of the rendered text.
//!
//! Who uses it: `policy::validate`, for `sv2 policy check` and the commands
//! that set a policy; and the tests, which hold every built-in policy
//! (`policy/tests.rs`) and the profile `sv` writes (below) to having no
//! finding. What users are told of it is "Rules that do nothing" in
//! website/site/content/docs/sv2/policies.md.

use crate::Error;
use std::fmt;
use std::iter::Peekable;
use std::str::Chars;

use crate::Obelus;

// ---------------------------------------------------------------------------
// The text of a profile
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
enum Sexp {
    /// A form, and the line its `(` is on.
    List(Vec<Sexp>, u32),
    Str(String),
    /// `#"..."`, the pattern of `regex`, as written.
    Pattern(String),
    Atom(String),
}

impl Sexp {
    fn text(&self) -> String {
        match self {
            Sexp::List(items, _) => {
                let inner: Vec<String> = items.iter().map(Sexp::text).collect();
                format!("({})", inner.join(" "))
            }
            Sexp::Str(s) => format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")),
            Sexp::Pattern(p) => format!("#\"{p}\""),
            Sexp::Atom(a) => a.clone(),
        }
    }
}

/// The rest of a string, after its opening quote. A pattern keeps its
/// backslashes, which are the pattern's own.
fn quoted(chars: &mut Peekable<Chars>, line: &mut u32, pattern: bool) -> Result<String, Error> {
    let start = *line;
    let mut s = String::new();
    loop {
        let Some(c) = chars.next() else {
            return Err(Error::new(
                format!("line {start}: a string is not closed with \""),
                Obelus("lofty weasel"),
            ));
        };
        match c {
            '"' => return Ok(s),
            '\\' => {
                let Some(next) = chars.next() else {
                    return Err(Error::new(
                        format!("line {start}: a string is not closed with \""),
                        Obelus("wistful platypus"),
                    ));
                };
                if pattern || !matches!(next, '"' | '\\') {
                    s.push('\\');
                }
                s.push(next);
                if next == '\n' {
                    *line += 1;
                }
            }
            c => {
                if c == '\n' {
                    *line += 1;
                }
                s.push(c);
            }
        }
    }
}

/// The forms of a piece of a profile, comments left out. `first_line` is
/// the line its first line is.
fn read(text: &str, first_line: u32) -> Result<Vec<Sexp>, Error> {
    let mut top = Vec::new();
    let mut open: Vec<(Vec<Sexp>, u32)> = Vec::new();
    let mut line = first_line;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let item = match c {
            '\n' => {
                line += 1;
                continue;
            }
            c if c.is_whitespace() => continue,
            ';' => {
                while chars.peek().is_some_and(|c| *c != '\n') {
                    chars.next();
                }
                continue;
            }
            '(' => {
                open.push((Vec::new(), line));
                continue;
            }
            ')' => {
                let Some((items, start)) = open.pop() else {
                    return Err(Error::new(
                        format!("line {line}: a ) that closes nothing"),
                        Obelus("peckish crankshaft"),
                    ));
                };
                Sexp::List(items, start)
            }
            '"' => Sexp::Str(quoted(&mut chars, &mut line, false)?),
            '#' if chars.peek() == Some(&'"') => {
                chars.next();
                Sexp::Pattern(quoted(&mut chars, &mut line, true)?)
            }
            c => {
                let mut atom = String::from(c);
                while let Some(&next) = chars.peek() {
                    if next.is_whitespace() || matches!(next, '(' | ')' | '"' | ';') {
                        break;
                    }
                    atom.push(next);
                    chars.next();
                }
                Sexp::Atom(atom)
            }
        };
        match open.last_mut() {
            Some((items, _)) => items.push(item),
            None => top.push(item),
        }
    }
    match open.last() {
        Some((_, start)) => Err(Error::new(
            format!("line {start}: a ( that is not closed"),
            Obelus("sneezy kumquat"),
        )),
        None => Ok(top),
    }
}

// ---------------------------------------------------------------------------
// Rules and filters
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PathKind {
    Literal,
    Subpath,
    Prefix,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum What {
    /// A rule with no filter: everything of the operation.
    Any,
    Path(PathKind, String),
    Pattern(String),
    /// `global-name`, or `global-name-prefix` when `prefix`.
    Name {
        prefix: bool,
        name: String,
    },
    /// `remote` or `local`; a host or port that is not given is `*`.
    Address {
        remote: bool,
        family: String,
        host: String,
        port: String,
    },
    /// A filter this check does not know: it matches only itself.
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Filter {
    /// As written, comments and line breaks left out; empty for `Any`.
    text: String,
    what: What,
}

struct Rule {
    allow: bool,
    operations: Vec<String>,
    /// Never empty: a rule with no filter has `Any`.
    filters: Vec<Filter>,
    at: Place,
}

impl Rule {
    /// The rule as it would read with this one operation and these of its
    /// filters.
    fn text(&self, operation: &str, filters: &[&Filter]) -> String {
        let mut s = format!("({} {operation}", if self.allow { "allow" } else { "deny" });
        for f in filters.iter().filter(|f| f.what != What::Any) {
            s.push(' ');
            s.push_str(&f.text);
        }
        s.push(')');
        s
    }
}

const FAMILIES: &[&str] = &[
    "ip", "ip4", "ip6", "tcp", "tcp4", "tcp6", "udp", "udp4", "udp6",
];

fn filter(form: &Sexp) -> Filter {
    let what = match form {
        Sexp::List(items, _) => match items.as_slice() {
            [Sexp::Atom(kind), Sexp::Str(arg)] => match kind.as_str() {
                "literal" => What::Path(PathKind::Literal, arg.clone()),
                "subpath" => What::Path(PathKind::Subpath, arg.clone()),
                "prefix" => What::Path(PathKind::Prefix, arg.clone()),
                "regex" => What::Pattern(arg.clone()),
                "global-name" | "global-name-prefix" => What::Name {
                    prefix: kind == "global-name-prefix",
                    name: arg.clone(),
                },
                _ => What::Other,
            },
            [Sexp::Atom(kind), Sexp::Pattern(arg)] if kind == "regex" => What::Pattern(arg.clone()),
            [Sexp::Atom(kind), Sexp::Atom(family), rest @ ..]
                if matches!(kind.as_str(), "remote" | "local")
                    && FAMILIES.contains(&family.as_str()) =>
            {
                let address = match rest {
                    [] => Some(("*", "*")),
                    [Sexp::Str(a)] => a.rsplit_once(':'),
                    _ => None,
                };
                match address {
                    Some((host, port)) => What::Address {
                        remote: kind == "remote",
                        family: family.clone(),
                        host: host.to_string(),
                        port: port.to_string(),
                    },
                    None => What::Other,
                }
            }
            _ => What::Other,
        },
        _ => What::Other,
    };
    Filter {
        text: form.text(),
        what,
    }
}

fn rule(allow: bool, items: &[Sexp], at: Place) -> Result<Rule, Error> {
    let line = at.line;
    let mut operations = Vec::new();
    let mut filters = Vec::new();
    for item in items {
        match item {
            Sexp::Atom(op) if filters.is_empty() => operations.push(op.clone()),
            // A modifier, as in (with no-sandbox): it says what a rule
            // does, not what it matches.
            Sexp::List(inner, _) if matches!(inner.first(), Some(Sexp::Atom(a)) if a == "with") => {
            }
            Sexp::List(..) => filters.push(filter(item)),
            other => {
                return Err(Error::new(
                    format!(
                        "line {line}: {} is not where an operation or a filter may be",
                        other.text()
                    ),
                    Obelus("dapper cauldron"),
                ))
            }
        }
    }
    if operations.is_empty() {
        return Err(Error::new(
            format!("line {line}: a rule names no operation"),
            Obelus("pensive gondola"),
        ));
    }
    if filters.is_empty() {
        filters.push(Filter {
            text: String::new(),
            what: What::Any,
        });
    }
    Ok(Rule {
        allow,
        operations,
        filters,
        at,
    })
}

/// The rules of one top-level form, in the order the profile has them.
fn collect(form: &Sexp, segment: usize, rules: &mut Vec<Rule>) -> Result<(), Error> {
    let Sexp::List(items, line) = form else {
        return Err(Error::new(
            format!("{} is outside every form", form.text()),
            Obelus("cranky porcupine"),
        ));
    };
    let Some(Sexp::Atom(head)) = items.first() else {
        return Err(Error::new(
            format!("line {line}: a form does not start with a name"),
            Obelus("gallant basilisk"),
        ));
    };
    match head.as_str() {
        "version" => {}
        "allow" | "deny" => {
            let at = Place {
                segment,
                line: *line,
            };
            rules.push(rule(head == "allow", &items[1..], at)?);
        }
        // Every branch is read, whatever the condition: a rule that only
        // some sessions have still has its place among the others.
        "if" | "when" | "unless" | "begin" => {
            let skip = if head == "begin" { 1 } else { 2 };
            for inner in items.iter().skip(skip) {
                collect(inner, segment, rules)?;
            }
        }
        _ => {
            return Err(Error::new(format!("line {line}: ({head} ...) is not a form this check can follow, so it cannot say which rules apply"), Obelus("restless mandolin")))
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// What matches what
// ---------------------------------------------------------------------------

/// What every path that `pattern` matches starts with: the literal text
/// after a leading `^`. None for a pattern that is not anchored there, or
/// that has a `|` outside every group, whose second branch is not anchored.
fn anchored_start(pattern: &str) -> Option<String> {
    let rest = pattern.strip_prefix('^')?;
    let (mut depth, mut in_class, mut chars) = (0u32, false, rest.chars());
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '[' => in_class = true,
            ']' => in_class = false,
            '(' if !in_class => depth += 1,
            ')' if !in_class => depth = depth.saturating_sub(1),
            '|' if !in_class && depth == 0 => return None,
            _ => {}
        }
    }
    let mut start = String::new();
    let mut chars = rest.chars().peekable();
    while let Some(c) = chars.next() {
        let literal = match c {
            '\\' => match chars.next() {
                Some(next) if next.is_ascii_punctuation() => next,
                _ => break,
            },
            '.' | '[' | ']' | '(' | ')' | '*' | '+' | '?' | '{' | '}' | '$' | '^' | '|' => break,
            c => c,
        };
        // The next character may say that this one need not be there.
        if matches!(chars.peek(), Some('?' | '*' | '{')) {
            break;
        }
        start.push(literal);
    }
    Some(start)
}

/// What every path below the directory `dir` starts with.
fn below(dir: &str) -> String {
    format!("{}/", dir.trim_end_matches('/'))
}

fn family_covers(a: &str, b: &str) -> bool {
    a == b
        || match a {
            "ip" => true,
            "ip4" => matches!(b, "tcp4" | "udp4"),
            "ip6" => matches!(b, "tcp6" | "udp6"),
            "tcp" => matches!(b, "tcp4" | "tcp6"),
            "udp" => matches!(b, "udp4" | "udp6"),
            _ => false,
        }
}

/// Whether `a` matches everything `b` does. False where that is not known.
fn covers(a: &Filter, b: &Filter) -> bool {
    if a.what == What::Any || a.text == b.text {
        return true;
    }
    match (&a.what, &b.what) {
        (What::Path(PathKind::Subpath, dir), What::Path(kind, path)) => {
            path.starts_with(&below(dir)) || (*kind != PathKind::Prefix && path == dir)
        }
        (What::Path(PathKind::Prefix, start), What::Path(_, path)) => path.starts_with(start),
        (What::Path(PathKind::Subpath, dir), What::Pattern(p)) => {
            anchored_start(p).is_some_and(|s| s.starts_with(&below(dir)))
        }
        (What::Path(PathKind::Prefix, start), What::Pattern(p)) => {
            anchored_start(p).is_some_and(|s| s.starts_with(start))
        }
        (What::Name { prefix: true, name }, What::Name { name: other, .. }) => {
            other.starts_with(name)
        }
        (
            What::Address {
                remote,
                family,
                host,
                port,
            },
            What::Address {
                remote: b_remote,
                family: b_family,
                host: b_host,
                port: b_port,
            },
        ) => {
            remote == b_remote
                && family_covers(family, b_family)
                && (host == "*" || host == b_host)
                && (port == "*" || port == b_port)
        }
        _ => false,
    }
}

/// Whether `wide` is an operation that `operation` is under, as
/// `file-read-data` is under `file-read*`, and everything under `default`.
fn wider(wide: &str, operation: &str) -> bool {
    wide != operation
        && (wide == "default"
            || wide
                .strip_suffix('*')
                .is_some_and(|stem| operation.starts_with(stem)))
}

// ---------------------------------------------------------------------------
// Findings
// ---------------------------------------------------------------------------

/// A piece of a profile's text. The pieces are given in the order the
/// profile has them, and a form does not go from one into the next.
#[derive(Clone, Copy, Debug)]
pub struct Segment<'a> {
    pub text: &'a str,
    /// The line its first line is, in the file it is from.
    pub line: u32,
}

/// Where a rule is: which segment, and its line in that segment's file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub segment: usize,
    pub line: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// A later rule of the other action, on the same operation, matches all
    /// that this one does.
    Shadowed,
    /// An earlier rule of the other action, on a narrower operation,
    /// matches some of what this one does.
    Outranked,
}

impl Why {
    pub const ALL: [Why; 2] = [Why::Shadowed, Why::Outranked];

    /// The word for it where a policy accepts a finding: `sv2-accept:`.
    pub fn word(self) -> &'static str {
        match self {
            Why::Shadowed => "never-applies",
            Why::Outranked => "does-not-undo",
        }
    }

    pub fn from_word(word: &str) -> Option<Why> {
        Why::ALL.into_iter().find(|w| w.word() == word)
    }
}

/// One rule, for one of its operations and the filters named, and the rule
/// that keeps it from applying there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub why: Why,
    pub at: Place,
    /// The rule, with the one operation and the filters the finding is
    /// about.
    pub rule: String,
    pub by_at: Place,
    /// The other rule, with the operations and the filters it wins by.
    pub by: String,
}

/// For a profile that is one file: the lines, and not the segments.
impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (line, by_line) = (self.at.line, self.by_at.line);
        let Finding { rule, by, .. } = self;
        match self.why {
            Why::Shadowed => write!(
                f,
                "line {line}: {rule} never applies: {by} on line {by_line} comes later and matches all that it does, and the last rule that matches wins"
            ),
            Why::Outranked => write!(
                f,
                "line {line}: {rule} does not undo {by} on line {by_line}: a rule on a narrower operation wins whatever the order"
            ),
        }
    }
}

/// Text this check cannot read as a profile: which segment, and why, with
/// the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unreadable {
    pub segment: usize,
    /// What could not be read, with the obelus of the place that found it.
    pub error: Error,
}

/// The later rule that wins over `rules[at]` on `operation` wherever
/// `filter` matches, and the filter it does so with: the last one that
/// names the operation and matches all that `filter` does, if its action is
/// the other one.
fn shadow<'a>(
    rules: &'a [Rule],
    at: usize,
    operation: &str,
    filter: &Filter,
) -> Option<(usize, &'a Filter)> {
    rules
        .iter()
        .enumerate()
        .skip(at + 1)
        .rev()
        .filter(|(_, later)| later.operations.iter().any(|o| o == operation))
        .find_map(|(i, later)| {
            let by = later.filters.iter().find(|g| covers(g, filter))?;
            Some((i, by))
        })
        .filter(|(i, _)| rules[*i].allow != rules[at].allow)
}

/// One finding for each later rule that wins over `rules[at]` on
/// `operation`, with the filters it wins over.
fn shadowed(rules: &[Rule], at: usize, operation: &str, out: &mut Vec<Finding>) {
    let rule = &rules[at];
    // The later rule, the filters it wins over, and those it does so with.
    let mut winners: Vec<(usize, Vec<&Filter>, Vec<&Filter>)> = Vec::new();
    for filter in &rule.filters {
        let Some((later, by)) = shadow(rules, at, operation, filter) else {
            continue;
        };
        let i = winners
            .iter()
            .position(|w| w.0 == later)
            .unwrap_or_else(|| {
                winners.push((later, Vec::new(), Vec::new()));
                winners.len() - 1
            });
        winners[i].1.push(filter);
        if !winners[i].2.contains(&by) {
            winners[i].2.push(by);
        }
    }
    for (later, lost, by) in winners {
        out.push(Finding {
            why: Why::Shadowed,
            at: rule.at,
            rule: rule.text(operation, &lost),
            by_at: rules[later].at,
            by: rules[later].text(operation, &by),
        });
    }
}

/// The findings for the narrower operations that earlier rules of the other
/// action name where `rules[at]` matches. For each such operation, the
/// first rule that names it and that no later rule has undone; the
/// operations one rule wins by with the same filters are one finding.
fn outranked(rules: &[Rule], at: usize, operation: &str, out: &mut Vec<Finding>) {
    let rule = &rules[at];
    let overlap = |f: &Filter, g: &Filter| covers(g, f) || covers(f, g);
    let mut seen: Vec<&str> = Vec::new();
    for (before, earlier) in rules[..at].iter().enumerate() {
        if earlier.allow == rule.allow {
            continue;
        }
        // The operations, and the filters of the earlier rule they win by.
        let mut wins: Vec<(Vec<&str>, Vec<&Filter>)> = Vec::new();
        for narrow in &earlier.operations {
            if !wider(operation, narrow) || seen.contains(&narrow.as_str()) {
                continue;
            }
            let by: Vec<&Filter> = earlier
                .filters
                .iter()
                .filter(|g| rule.filters.iter().any(|f| overlap(f, g)))
                .filter(|g| shadow(rules, before, narrow, g).is_none())
                .collect();
            if by.is_empty() {
                continue;
            }
            seen.push(narrow);
            match wins.iter_mut().find(|w| w.1 == by) {
                Some(w) => w.0.push(narrow),
                None => wins.push((vec![narrow], by)),
            }
        }
        for (narrow, by) in wins {
            let lost: Vec<&Filter> = rule
                .filters
                .iter()
                .filter(|f| by.iter().any(|g| overlap(f, g)))
                .collect();
            out.push(Finding {
                why: Why::Outranked,
                at: rule.at,
                rule: rule.text(operation, &lost),
                by_at: earlier.at,
                by: earlier.text(&narrow.join(" "), &by),
            });
        }
    }
}

/// The rules of a profile that another rule keeps from applying, in the
/// order of the profile. An error for text that is not a profile, or has a
/// form this check cannot follow.
pub fn findings(segments: &[Segment]) -> Result<Vec<Finding>, Unreadable> {
    let mut rules = Vec::new();
    for (segment, s) in segments.iter().enumerate() {
        let unreadable = |error| Unreadable { segment, error };
        for form in read(s.text, s.line).map_err(unreadable)? {
            collect(&form, segment, &mut rules).map_err(unreadable)?;
        }
    }
    let mut out = Vec::new();
    for (at, rule) in rules.iter().enumerate() {
        for operation in &rule.operations {
            shadowed(&rules, at, operation, &mut out);
            outranked(&rules, at, operation, &mut out);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The findings of a profile that is one piece of text.
    fn whole(text: &str) -> Result<Vec<Finding>, Unreadable> {
        findings(&[Segment { text, line: 1 }])
    }

    /// The findings as (why, rule, by), without places.
    fn found(profile: &str) -> Vec<(Why, String, String)> {
        whole(profile)
            .unwrap()
            .into_iter()
            .map(|f| (f.why, f.rule, f.by))
            .collect()
    }

    fn nothing() -> Vec<(Why, String, String)> {
        Vec::new()
    }

    /// The rules of issue 435 as `sv` had them: the deny, and further down the
    /// write allow on all of /dev.
    const ISSUE_435: &str = r##"(version 1)
(allow default)
(deny file-write*
    (subpath "/"))
;; Block raw disk and packet-capture devices regardless of the broader
;; /dev write allow below.
(deny file-read* file-write*
    (regex #"^/dev/r?disk")
    (regex #"^/private/dev/r?disk")
    (regex #"^/dev/bpf"))
(allow file-write*
    (subpath "/private/var/folders")
    (subpath "/dev"))
"##;

    #[test]
    fn finds_the_deny_of_issue_435() {
        // The write half of the deny, for the two patterns under /dev. The read
        // half stands (no later rule allows reading there), and so does the
        // pattern under /private/dev, which the allow does not reach.
        let all = whole(ISSUE_435).unwrap();
        assert_eq!(all.len(), 1, "{all:?}");
        assert_eq!(
            (all[0].why, all[0].at.line, all[0].by_at.line),
            (Why::Shadowed, 7, 11)
        );
        assert_eq!(
            all[0].to_string(),
            "line 7: (deny file-write* (regex #\"^/dev/r?disk\") (regex #\"^/dev/bpf\")) never applies: (allow file-write* (subpath \"/dev\")) on line 11 comes later and matches all that it does, and the last rule that matches wins"
        );

        // As it was fixed: the deny after the allow.
        let (head, allow) = ISSUE_435.split_once("(allow file-write*").unwrap();
        let (head, deny) = head.split_once(";; Block raw disk").unwrap();
        let fixed = format!("{head}(allow file-write*{allow};; Block raw disk{deny}");
        assert!(
            fixed.find("(subpath \"/dev\")").unwrap() < fixed.find("(deny file-read*").unwrap()
        );
        assert_eq!(found(&fixed), nothing());
    }

    /// The shapes both profiles are made of, a wide rule and then a narrower
    /// one of the other action, one profile a paragraph. The last: the same
    /// action twice is no harm, whatever matches what.
    const EXCEPTIONS: &str = r##"
(deny default)
(allow file-read*)
(deny file-read* (subpath "/Users"))
(allow file-read* (literal "/Users") (subpath "/Users/sv2-pat-work"))

(allow default)
(deny mach-lookup)
(allow mach-lookup (global-name-prefix "com.apple.cfprefsd") (global-name "com.apple.trustd.agent"))
(deny mach-lookup (global-name "com.apple.appleeventsd"))

(deny file-read* (subpath "/Library/Keychains"))
(allow file-read* (literal "/Library/Keychains/System.keychain"))

(allow network-outbound (remote ip))
(deny network-outbound (remote tcp "localhost:22"))

(allow file-write* (literal "/dev/null") (regex #"^/dev/ttys[0-9]") (subpath "/dev/fd"))
(deny file-read* file-write* (regex #"^/dev/r?disk") (regex #"^/dev/bpf"))

(allow process-info*)
(allow process*)
(allow process-exec (literal "/bin/ps") (with no-sandbox))
"##;

    #[test]
    fn an_exception_after_its_rule_is_not_a_finding() {
        let profiles: Vec<&str> = EXCEPTIONS.trim().split("\n\n").collect();
        assert_eq!(profiles.len(), 6);
        for text in profiles {
            assert_eq!(found(text), nothing(), "{text}");
        }
    }

    /// One case a line: an earlier rule, a later one, and whether the
    /// earlier one is shadowed by it or stands.
    const PAIRS: &str = r##"
;; No filter matches everything, and a filter does not match it.
(deny mach-lookup) | (allow mach-lookup) | shadowed
(deny mach-lookup (global-name "a.b")) | (allow mach-lookup) | shadowed
(allow mach-lookup) | (deny mach-lookup (global-name "a.b")) | stands
;; Paths: a directory and what is below it, not what only starts with its
;; name.
(deny file-read* (literal "/a/b")) | (allow file-read* (subpath "/a")) | shadowed
(deny file-read* (subpath "/a")) | (allow file-read* (subpath "/a")) | shadowed
(deny file-read* (subpath "/a/b")) | (allow file-read* (subpath "/")) | shadowed
(deny file-read* (subpath "/ab")) | (allow file-read* (subpath "/a")) | stands
(deny file-read* (subpath "/a")) | (allow file-read* (subpath "/a/b")) | stands
(deny file-read* (subpath "/a")) | (allow file-read* (literal "/a")) | stands
(deny file-read* (literal "/a")) | (allow file-read* (literal "/a")) | shadowed
(deny file-read* (literal "/a")) | (allow file-read* (literal "/a/b")) | stands
(deny file-read* (subpath "/ab")) | (allow file-read* (prefix "/a")) | shadowed
(deny file-read* (prefix "/a")) | (allow file-read* (subpath "/a")) | stands
(deny file-read* (prefix "/a/")) | (allow file-read* (subpath "/a")) | shadowed
;; Patterns: by the literal text they start with.
(deny file-write* (regex #"^/dev/bpf")) | (allow file-write* (subpath "/dev")) | shadowed
(deny file-write* (regex #"^/dev/r?disk")) | (allow file-write* (subpath "/dev")) | shadowed
(deny file-write* (regex #"^/dev/bpf")) | (allow file-write* (prefix "/dev/b")) | shadowed
(deny file-write* (regex #"^/dev/bpf")) | (allow file-write* (subpath "/dev/bpf")) | stands
(deny file-write* (regex #"^/private/dev/r?disk")) | (allow file-write* (subpath "/dev")) | stands
(deny file-write* (regex #"/dev/bpf")) | (allow file-write* (subpath "/dev")) | stands
(deny file-write* (regex "^/dev/bpf")) | (allow file-write* (subpath "/dev")) | shadowed
;; A pattern matches only itself.
(deny file-write* (literal "/dev/bpf0")) | (allow file-write* (regex #"^/dev/bpf")) | stands
(deny file-write* (regex #"^/dev/bpf")) | (allow file-write* (regex #"^/dev/bpf")) | shadowed
;; Mach names.
(deny mach-lookup (global-name "a.b.c")) | (allow mach-lookup (global-name-prefix "a.b.")) | shadowed
(deny mach-lookup (global-name-prefix "a.b.c")) | (allow mach-lookup (global-name-prefix "a.b.")) | shadowed
(deny mach-lookup (global-name-prefix "a.b.")) | (allow mach-lookup (global-name "a.b.")) | stands
(deny mach-lookup (global-name "a.b")) | (allow mach-lookup (global-name "a.c")) | stands
;; Addresses.
(deny network-outbound (remote tcp "localhost:22")) | (allow network-outbound (remote ip)) | shadowed
(deny network-outbound (remote tcp "localhost:22")) | (allow network-outbound (remote tcp "*:22")) | shadowed
(deny network-outbound (remote tcp "localhost:22")) | (allow network-outbound (remote tcp "*:443")) | stands
(deny network-outbound (remote tcp "localhost:22")) | (allow network-outbound (remote udp)) | stands
(deny network-outbound (remote tcp "localhost:22")) | (allow network-outbound (local ip)) | stands
(deny network-outbound (remote tcp "*:22")) | (allow network-outbound (remote tcp "localhost:22")) | stands
;; A path is not an address, and a filter this check does not know matches
;; only itself.
(deny network-outbound (literal "/private/var/run/mDNSResponder")) | (allow network-outbound (remote ip)) | stands
(deny file-read* (extension "a")) | (allow file-read* (subpath "/")) | stands
(deny file-read* (extension "a")) | (allow file-read* (extension "a")) | shadowed
;; Only on the operation both name.
(deny file-read* (literal "/a/b")) | (allow file-write* (subpath "/a")) | stands
;; The same action twice shadows nothing, and an allow is shadowed as a
;; deny is.
(deny file-read* (literal "/a/b")) | (deny file-read* (subpath "/a")) | stands
(allow file-read* (subpath "/Users/sv2-pat-work")) | (deny file-read* (subpath "/Users")) | shadowed
"##;

    #[test]
    fn a_later_rule_that_matches_all_of_an_earlier_one_shadows_it() {
        let mut cases = 0;
        for case in PAIRS.lines().filter(|l| l.starts_with('(')) {
            let parts: Vec<&str> = case.split(" | ").collect();
            let [earlier, later, expect] = parts[..] else {
                panic!("not a case: {case}");
            };
            let expect = match expect {
                "shadowed" => vec![(Why::Shadowed, earlier.to_string(), later.to_string())],
                "stands" => nothing(),
                _ => panic!("not a case: {case}"),
            };
            assert_eq!(found(&format!("{earlier}\n{later}")), expect, "{case}");
            cases += 1;
        }
        assert_eq!(cases, 39);

        // Of a rule with several operations and filters, only the ones the
        // later rule matches.
        let several = r##"
            (deny file-read* file-write* (literal "/a/b") (literal "/c"))
            (allow file-write* (subpath "/a") (subpath "/d"))"##;
        assert_eq!(
            found(several),
            [(
                Why::Shadowed,
                "(deny file-write* (literal \"/a/b\"))".to_string(),
                "(allow file-write* (subpath \"/a\"))".to_string()
            )]
        );
    }

    fn one(why: Why, rule: &str, by: &str) -> Vec<(Why, String, String)> {
        vec![(why, rule.to_string(), by.to_string())]
    }

    #[test]
    fn the_last_rule_that_matches_decides() {
        // Denied, allowed, denied again: the first deny does nothing, and no
        // harm comes of it. The allow is the one that never applies.
        let again = r##"
            (deny file-write* (literal "/dev/bpf0"))
            (allow file-write* (subpath "/dev"))
            (deny file-write* (regex #"^/dev/bpf"))
            (deny file-write* (subpath "/dev"))"##;
        assert_eq!(
            found(again),
            one(
                Why::Shadowed,
                "(allow file-write* (subpath \"/dev\"))",
                "(deny file-write* (subpath \"/dev\"))"
            )
        );
        // A rule inside a condition has its place like any other.
        let condition = r##"
            (deny mach-lookup (global-name "a.b"))
            (if (string=? (param "X") "1")
                (allow mach-lookup (global-name-prefix "a.")))"##;
        assert_eq!(
            found(condition),
            one(
                Why::Shadowed,
                "(deny mach-lookup (global-name \"a.b\"))",
                "(allow mach-lookup (global-name-prefix \"a.\"))"
            )
        );
    }

    /// One profile a paragraph: in none does a wide rule fail to undo a
    /// narrower one. The two do not overlap; the wide rule comes first
    /// (twice); the actions are the same; a later rule has undone the
    /// narrower one.
    const NOT_OUTRANKED: &str = r##"
(allow file-read-data (subpath "/a"))
(deny file-read* (subpath "/b"))

(deny file-read* (subpath "/Users"))
(allow file-read-data (subpath "/Users/x"))

(deny default)
(allow signal)

(allow process-info*)
(allow process*)

(allow file-read-data (subpath "/a"))
(deny file-read-data (subpath "/a"))
(deny file-read* (subpath "/a"))
"##;

    #[test]
    fn a_wide_rule_does_not_undo_an_earlier_narrower_one() {
        // As measured for last.sb: the earlier allow still reads.
        let read = r##"
            (allow file-read-data (subpath "/Users/x"))
            (deny file-read* (subpath "/Users"))"##;
        assert_eq!(
            found(read),
            one(
                Why::Outranked,
                "(deny file-read* (subpath \"/Users\"))",
                "(allow file-read-data (subpath \"/Users/x\"))"
            )
        );
        // The other way round, a narrower deny and then a wide allow.
        let write = r##"
            (deny file-write-data (literal "/a/b"))
            (allow file-write* (subpath "/a"))"##;
        assert_eq!(
            found(write),
            one(
                Why::Outranked,
                "(allow file-write* (subpath \"/a\"))",
                "(deny file-write-data (literal \"/a/b\"))"
            )
        );
        // As measured for the SSH ports: (deny network*) left port 22 open.
        // One finding for each narrower operation.
        let network = r##"
            (allow network-outbound (remote ip))
            (allow network-bind (local ip))
            (allow network-outbound (literal "/private/var/run/mDNSResponder"))
            (deny network*)"##;
        let by: Vec<String> = found(network)
            .into_iter()
            .map(|(why, rule, by)| {
                assert_eq!((why, rule.as_str()), (Why::Outranked, "(deny network*)"));
                by
            })
            .collect();
        assert_eq!(
            by,
            [
                "(allow network-outbound (remote ip))",
                "(allow network-bind (local ip))"
            ]
        );
        assert_eq!(
            found("(allow signal)\n(deny default)"),
            one(Why::Outranked, "(deny default)", "(allow signal)")
        );
        // The operations one earlier rule wins by are one finding, with the
        // filters of each rule that overlap.
        let sockets = r##"
            (allow network-bind network-outbound (subpath "/a") (subpath "/b"))
            (deny network* (subpath "/a/x") (remote ip))"##;
        assert_eq!(
            found(sockets),
            one(
                Why::Outranked,
                "(deny network* (subpath \"/a/x\"))",
                "(allow network-bind network-outbound (subpath \"/a\"))"
            )
        );

        let profiles: Vec<&str> = NOT_OUTRANKED.trim().split("\n\n").collect();
        assert_eq!(profiles.len(), 5);
        for text in profiles {
            let got: Vec<_> = found(text)
                .into_iter()
                .filter(|(why, ..)| *why == Why::Outranked)
                .collect();
            assert_eq!(got, nothing(), "{text}");
        }
    }

    #[test]
    fn the_start_of_a_pattern() {
        for (pattern, start) in [
            ("^/dev/r?disk", Some("/dev/")),
            ("^/dev/bpf", Some("/dev/bpf")),
            ("^/dev/ttys[0-9]", Some("/dev/ttys")),
            ("^/dev/(r?disk|bpf)", Some("/dev/")),
            ("^/a\\.b/c*", Some("/a.b/")),
            ("^/a/b{2}", Some("/a/")),
            ("^/a/b$", Some("/a/b")),
            ("^/a/\\d", Some("/a/")),
            ("^", Some("")),
            // Not anchored, or only its first branch is.
            ("/dev/bpf", None),
            ("^/dev/bpf|/etc", None),
            ("^/dev/[a|b]", Some("/dev/")),
        ] {
            assert_eq!(
                anchored_start(pattern).as_deref(),
                start,
                "pattern {pattern}"
            );
        }
    }

    #[test]
    fn what_it_cannot_follow_is_an_error() {
        for (text, words) in [
            (
                "(version 1)\n(define (home p) (subpath p))\n(allow file-read* (home \"/x\"))",
                "line 2: (define ...) is not a form this check can follow",
            ),
            (
                "(import \"system.sb\")",
                "line 1: (import ...) is not a form",
            ),
            ("(allow file-read*", "line 1: a ( that is not closed"),
            ("(allow file-read*))", "line 1: a ) that closes nothing"),
            (
                "(allow file-read* (literal \"/a))",
                "line 1: a string is not closed",
            ),
            (
                "(allow (subpath \"/a\"))",
                "line 1: a rule names no operation",
            ),
            (
                "(allow file-read* (subpath \"/a\") file-write*)",
                "line 1: file-write* is not where",
            ),
            ("(allow file-read* \"/a\")", "line 1: \"/a\" is not where"),
            ("allow", "allow is outside every form"),
            (
                "((allow file-read*))",
                "line 1: a form does not start with a name",
            ),
        ] {
            let e = whole(text).unwrap_err().error.message().to_string();
            assert!(e.contains(words), "{text}: {e}");
        }
        // Comments, and what is in strings, are not forms.
        let quiet = r##"
            ;; (define x)
            (version 1) ; (import "a")
            (allow file-read* (literal "/a;(b") (literal "/c\"d"))"##;
        assert_eq!(found(quiet), nothing());
    }

    /// The profile `sv` writes, with the two names bash fills in, and the
    /// line of `sv` its first line is on.
    fn sv_profile() -> (String, u32) {
        const START: &str = "heredoc SANDBOX_PROFILE_CONTENT << EOF\n";
        let sv = include_str!("../../../../sv");
        assert_eq!(sv.matches(START).count(), 1, "the profile of sv has moved");
        let (before, rest) = sv.split_once(START).unwrap();
        let (body, _) = rest.split_once("\nEOF\n").unwrap();
        let body = body
            .replace("$SHARED_WORKSPACE", "/Users/Shared/sv-pat")
            .replace("$SANDVAULT_USER", "sandvault-pat");
        // Nothing else for bash to fill in, in a rule or in a comment (the
        // heredoc is not quoted), or this text is not what sv writes.
        for line in body.lines() {
            assert!(
                !line.contains('$') && !line.contains('`'),
                "sv fills in more than this test does: {line}"
            );
        }
        assert!(body.starts_with(";; Sandbox profile for sandvault\n(version 1)\n"));
        (body, u32::try_from(before.lines().count()).unwrap() + 2)
    }

    /// No rule of the profile `sv` writes is kept from applying. The lines in
    /// a failure are those of `sv`.
    #[test]
    fn no_rule_of_sv_is_kept_from_applying() {
        let (text, line) = sv_profile();
        let all = findings(&[Segment { text: &text, line }]).unwrap();
        let said: Vec<String> = all.iter().map(Finding::to_string).collect();
        assert!(all.is_empty(), "in sv:\n{}", said.join("\n"));
    }

    /// The check above can fail: with the deny on raw disks and bpf moved back
    /// before the write allow on /dev, where issue 435 found it, it is found.
    #[test]
    fn the_deny_of_sv_moved_before_its_allow_is_found() {
        const DENY: &str = "(deny file-read* file-write*\n";
        const ALLOW: &str = "(allow file-write*\n";
        let (text, _) = sv_profile();
        let deny_at = text.find(DENY).expect("the deny on raw disks and bpf");
        let deny_end = deny_at + text[deny_at..].find("\n\n").unwrap() + 1;
        let allow_at = text.find(ALLOW).expect("the write allow");
        assert!(allow_at < deny_at);
        let moved = format!(
            "{}{}{}{}",
            &text[..allow_at],
            &text[deny_at..deny_end],
            &text[allow_at..deny_at],
            &text[deny_end..]
        );
        assert_eq!(
            found(&moved),
            one(
                Why::Shadowed,
                "(deny file-write* (regex #\"^/dev/r?disk\") (regex #\"^/dev/bpf\"))",
                "(allow file-write* (subpath \"/dev\"))"
            )
        );
    }

    /// A finding names the segment each rule is in and the line in that
    /// segment's own file, and so does text that cannot be read.
    #[test]
    fn places_are_a_segment_and_its_own_line() {
        let segments = [
            Segment {
                text: ";; first\n(deny default)\n",
                line: 1,
            },
            // Starts with a line of its own, so its first line is line 1.
            Segment {
                text: "\n;; a component\n(deny file-write*\n    (literal \"/a/b\"))\n",
                line: 0,
            },
            Segment {
                text: "(allow file-write* (subpath \"/a\"))\n",
                line: 40,
            },
        ];
        let all = findings(&segments).unwrap();
        assert_eq!(all.len(), 1, "{all:?}");
        assert_eq!(
            (all[0].at, all[0].by_at),
            (
                Place {
                    segment: 1,
                    line: 2
                },
                Place {
                    segment: 2,
                    line: 40
                }
            )
        );
        // A form does not go from one segment into the next.
        let split = [
            Segment {
                text: "(deny default)\n",
                line: 1,
            },
            Segment {
                text: "\n\n(deny file-write*\n",
                line: 7,
            },
            Segment {
                text: "(literal \"/a\"))\n",
                line: 1,
            },
        ];
        let e = findings(&split).unwrap_err();
        assert_eq!(e.segment, 1);
        assert_eq!(
            (e.error.message(), e.error.obelus()),
            ("line 9: a ( that is not closed", "sneezy kumquat")
        );
    }

    #[test]
    fn the_words_a_policy_accepts_a_finding_by() {
        for why in Why::ALL {
            assert_eq!(Why::from_word(why.word()), Some(why));
        }
        assert_eq!(Why::Shadowed.word(), "never-applies");
        assert_eq!(Why::Outranked.word(), "does-not-undo");
        assert_eq!(Why::from_word("never"), None);
    }
}

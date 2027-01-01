//! What a command says it did: a block of a header and `key: value`
//! fields, the one shape of every informational message of `sv2` and
//! `sv2-helper`.
//!
//! ```text
//! sv2: Add workspace default
//!   account:     sv2-pat-default
//!   workspace:   /Users/sandvault/pat/default
//! ```
//!
//! The helper does not print its blocks: it writes them to standard output
//! encoded, one record a line (`encode`), and `sv2` reads them back
//! (`decode`), adds what it did itself to the same block, and draws it
//! (`cli/src/said.rs`), so that one command says one block whichever
//! process did the work.
//!
//! Each piece of a value has a look, which `sv2` turns into a color; what
//! is said reads the same without.

/// How a piece of a value looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Plain,
    /// A profile, account, policy, agent, browser or setting: green.
    Name,
    /// A file or directory: cyan.
    Path,
    /// A number: bold.
    Count,
    /// What is there for context, and the old value of a change: dim.
    Dim,
    /// A check that passed (doctor's ✓).
    Ok,
    /// Worth knowing, nothing broken (doctor's ·).
    Note,
    /// What to be careful of (a policy's caveats): yellow.
    Warn,
    /// Something to put right (doctor's ✗), and its line: red.
    Problem,
    /// A command to copy, in backticks: never broken across lines.
    Command,
}

impl Look {
    const ALL: [(Look, char); 10] = [
        (Look::Plain, 'p'),
        (Look::Name, 'n'),
        (Look::Path, 'f'),
        (Look::Count, 'c'),
        (Look::Dim, 'd'),
        (Look::Ok, 'o'),
        (Look::Note, 'i'),
        (Look::Warn, 'w'),
        (Look::Problem, 'x'),
        (Look::Command, 'k'),
    ];

    fn code(self) -> char {
        Look::ALL
            .iter()
            .find(|(l, _)| *l == self)
            .map_or('p', |(_, c)| *c)
    }

    fn of(code: char) -> Option<Look> {
        Look::ALL.iter().find(|(_, c)| *c == code).map(|(l, _)| *l)
    }
}

/// Text in pieces, each with its look.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Value(pub Vec<(Look, String)>);

impl Value {
    pub fn new() -> Value {
        Value(Vec::new())
    }

    pub fn add(mut self, look: Look, s: impl Into<String>) -> Value {
        let s = s.into();
        if !s.is_empty() {
            self.0.push((look, s));
        }
        self
    }

    pub fn plain(self, s: impl Into<String>) -> Value {
        self.add(Look::Plain, s)
    }
    pub fn name(self, s: impl Into<String>) -> Value {
        self.add(Look::Name, s)
    }
    pub fn path(self, s: impl Into<String>) -> Value {
        self.add(Look::Path, s)
    }
    pub fn count(self, n: impl Into<String>) -> Value {
        self.add(Look::Count, n)
    }
    pub fn dim(self, s: impl Into<String>) -> Value {
        self.add(Look::Dim, s)
    }
    /// `command`, in backticks, kept on one line.
    pub fn command(self, command: impl AsRef<str>) -> Value {
        self.add(Look::Command, format!("`{}`", command.as_ref()))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Without looks.
    pub fn to_plain(&self) -> String {
        self.0.iter().map(|(_, s)| s.as_str()).collect()
    }
}

impl From<&str> for Value {
    fn from(s: &str) -> Value {
        Value::new().plain(s)
    }
}

impl From<String> for Value {
    fn from(s: String) -> Value {
        Value::new().plain(s)
    }
}

/// One `key: value` line, and the lines that continue it under the value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub key: String,
    /// The first is on the key's line; each other starts a line of its own
    /// under it.
    pub lines: Vec<Value>,
}

/// A header and its fields.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Block {
    /// What was done, capitalized: `Add workspace`.
    pub action: String,
    /// What it was done to: `default`. Empty when nothing is named.
    pub name: String,
    /// After the name, dim: `(sessions started from now on)`.
    pub note: String,
    pub fields: Vec<Field>,
}

impl Block {
    pub fn new(action: impl Into<String>, name: impl Into<String>) -> Block {
        Block {
            action: action.into(),
            name: name.into(),
            ..Block::default()
        }
    }

    pub fn note(mut self, note: impl Into<String>) -> Block {
        self.note = note.into();
        self
    }

    /// A field; nothing when `value` is empty.
    pub fn field(mut self, key: &str, value: impl Into<Value>) -> Block {
        self.push(key, value);
        self
    }

    pub fn push(&mut self, key: &str, value: impl Into<Value>) {
        let value = value.into();
        if !value.is_empty() {
            self.fields.push(Field {
                key: key.to_string(),
                lines: vec![value],
            });
        }
    }

    /// A line of its own under the last field, or a field of `key` when
    /// there is none of that key yet.
    pub fn more(&mut self, key: &str, value: impl Into<Value>) {
        let value = value.into();
        match self.fields.last_mut() {
            Some(f) if f.key == key => f.lines.push(value),
            _ => self.push(key, value),
        }
    }

    /// The field of `key`, to add to.
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Field> {
        self.fields.iter_mut().find(|f| f.key == key)
    }

    /// `other`'s fields after this one's.
    pub fn extend(&mut self, other: Block) {
        self.fields.extend(other.fields);
    }
}

// ---------------------------------------------------------------------------
// Between the helper and sv2
// ---------------------------------------------------------------------------

/// The start of every encoded record, so that a line that is not one
/// (something a tool the helper ran printed) is told apart.
const MARK: &str = "\x1esv2:";

/// `blocks`, one record a line: `H` (action, name, note), `F` (a field's
/// key and first line) and `L` (a line more of the field before it).
/// Pieces are `look` code and text; tabs, newlines and backslashes in the
/// text are escaped.
pub fn encode(blocks: &[Block]) -> String {
    let mut out = String::new();
    for b in blocks {
        out.push_str(&format!(
            "{MARK}H\t{}\t{}\t{}\n",
            escape(&b.action),
            escape(&b.name),
            escape(&b.note)
        ));
        for f in &b.fields {
            for (i, line) in f.lines.iter().enumerate() {
                let kind = if i == 0 { 'F' } else { 'L' };
                out.push_str(&format!("{MARK}{kind}\t{}", escape(&f.key)));
                for (look, s) in &line.0 {
                    out.push_str(&format!("\t{}{}", look.code(), escape(s)));
                }
                out.push('\n');
            }
        }
    }
    out
}

/// The blocks of `text`, and its lines that are not records, in order.
pub fn decode(text: &str) -> (Vec<Block>, Vec<String>) {
    let mut blocks: Vec<Block> = Vec::new();
    let mut other = Vec::new();
    for line in text.lines() {
        let Some(record) = line.strip_prefix(MARK) else {
            other.push(line.to_string());
            continue;
        };
        let mut parts = record.split('\t');
        match (parts.next(), blocks.last_mut()) {
            (Some("H"), _) => {
                let mut next = || unescape(parts.next().unwrap_or(""));
                let (action, name, note) = (next(), next(), next());
                blocks.push(Block {
                    action,
                    name,
                    note,
                    fields: Vec::new(),
                });
            }
            (Some(kind @ ("F" | "L")), Some(block)) => {
                let key = unescape(parts.next().unwrap_or(""));
                let mut value = Value::new();
                for piece in parts {
                    let mut chars = piece.chars();
                    let look = chars.next().and_then(Look::of).unwrap_or(Look::Plain);
                    value.0.push((look, unescape(chars.as_str())));
                }
                match block.fields.last_mut() {
                    Some(f) if kind == "L" => f.lines.push(value),
                    _ => block.fields.push(Field {
                        key,
                        lines: vec![value],
                    }),
                }
            }
            _ => other.push(line.to_string()),
        }
    }
    (blocks, other)
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(c) => out.push(c),
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_come_back_as_they_went() {
        let mut b = Block::new("Remove workspace", "default").note("(a\tnote)");
        b.push(
            "account",
            Value::new().name("sv2-pat-default").plain(" deleted"),
        );
        b.push(
            "workspace",
            Value::new().path("/Users/x y\\z").plain(" kept"),
        );
        b.more(
            "workspace",
            Value::new().dim("(`sv2 profile add default` reuses it)"),
        );
        let blocks = vec![b, Block::new("Waiting", "")];
        let text = format!("noise\n{}tail\n", encode(&blocks));
        let (back, other) = decode(&text);
        assert_eq!(back, blocks);
        assert_eq!(other, ["noise", "tail"]);
    }

    #[test]
    fn a_line_with_a_newline_stays_one_record() {
        let b = Block::new("Add policy", "a\nb").field("path", Value::new().path("/x\n/y"));
        let text = encode(std::slice::from_ref(&b));
        assert_eq!(text.lines().count(), 2, "{text}");
        assert_eq!(decode(&text).0, [b]);
    }

    #[test]
    fn an_empty_value_is_no_field() {
        let b = Block::new("Add", "x")
            .field("browser", "")
            .field("policy", "web");
        assert_eq!(b.fields.len(), 1);
        assert_eq!(b.fields[0].key, "policy");
    }
}

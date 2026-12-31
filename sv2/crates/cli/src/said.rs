//! Draws the blocks of `sv2_common::said`: what a command did, as a header
//! and aligned `key: value` lines, on standard error.
//!
//! ```text
//! sv2: Remove workspace default
//!   account:     sv2-pat-default deleted
//!   workspace:   /Users/sandvault/pat/default kept: not empty
//!                (`sv2 profile add default` reuses it)
//! ```
//!
//! Keys are aligned to one column, the same in every block unless a key is
//! longer. A value is not wrapped: it is written short enough to fit 80
//! columns, and a longer one is left to the terminal to wrap. Colors
//! follow `color.rs`: names green, paths cyan, counts bold, warnings
//! yellow, context dim.

use std::io::Write;

pub use sv2_common::said::{Block, Field, Look, Value};

use crate::report::{Look as Shown, Mark, Stream, Style, Text};

/// Where values start: after `  ` and the key, its colon and spaces, as
/// for the longest key most blocks have (`write scope:`).
const VALUE_COLUMN: usize = 15;

/// Print `block` on standard error.
pub fn say(block: &Block) {
    say_all(std::slice::from_ref(block));
}

/// Print `blocks` on standard error, in order.
pub fn say_all(blocks: &[Block]) {
    print(blocks, Stream::Err);
}

/// Print `blocks` on `stream`: standard output for what a command was
/// asked to show (`profile show`, `doctor`).
pub fn print(blocks: &[Block], stream: Stream) {
    let style = Style::of(stream);
    let text: String = lines(blocks, style.color)
        .into_iter()
        .map(|l| l + "\n")
        .collect();
    let _ = match stream {
        Stream::Out => std::io::stdout().lock().write_all(text.as_bytes()),
        Stream::Err => std::io::stderr().lock().write_all(text.as_bytes()),
    };
}

/// A mark of `sv2 doctor` (`✓`, `·`, `✗`), or what stands for it when the
/// locale cannot show it.
#[allow(dead_code)] // Until doctor uses it.
pub fn mark(look: Look) -> Value {
    let style = Style::of(Stream::Err);
    let m = match look {
        Look::Problem => Mark::Failed,
        Look::Note => Mark::Info,
        _ => Mark::Done,
    };
    Value::new().add(look, style.mark(m).to_plain())
}

/// The lines of `blocks`.
pub fn lines(blocks: &[Block], color: bool) -> Vec<String> {
    let mut out = Vec::new();
    for b in blocks {
        let mut head = Text::new().plain("sv2: ").plain(b.action.as_str());
        if !b.name.is_empty() {
            head = head.plain(" ").add(Shown::Good, b.name.as_str());
        }
        if !b.note.is_empty() {
            head = head.plain(" ").dim(b.note.as_str());
        }
        out.push(head.render(color));
        let column = b
            .fields
            .iter()
            .map(|f| 2 + f.key.chars().count() + 2)
            .max()
            .unwrap_or(0)
            .max(VALUE_COLUMN);
        for f in &b.fields {
            let key = format!("  {}:", f.key);
            for (n, value) in f.lines.iter().enumerate() {
                let lead = if n == 0 {
                    format!("{key:<column$}")
                } else {
                    " ".repeat(column)
                };
                out.push(format!("{lead}{}", shown(value).render(color)));
            }
        }
    }
    out
}

/// `value` as the terminal shows it.
fn shown(value: &Value) -> Text {
    let mut text = Text::new();
    for (look, s) in &value.0 {
        let look = match look {
            Look::Command | Look::Plain => Shown::Plain,
            Look::Name | Look::Ok => Shown::Good,
            Look::Path => Shown::Path,
            Look::Count => Shown::Bold,
            Look::Dim | Look::Note => Shown::Dim,
            Look::Warn => Shown::Warn,
            Look::Problem => Shown::Bad,
        };
        text.push(look, s.as_str());
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(blocks: &[Block]) -> String {
        lines(blocks, false).join("\n")
    }

    #[test]
    fn keys_align_and_values_start_in_one_column() {
        let b = Block::new("Add workspace", "default")
            .field("account", Value::new().name("sv2-pat-default"))
            .field("write scope", Value::new().name("project"));
        assert_eq!(
            plain(&[b]),
            "sv2: Add workspace default\n\
             \x20 account:     sv2-pat-default\n\
             \x20 write scope: project"
        );
    }

    #[test]
    fn a_longer_key_moves_the_column_for_its_block() {
        let b = Block::new("Check", "")
            .field("a longer key here", "x")
            .field("k", "y");
        assert_eq!(
            plain(&[b]),
            "sv2: Check\n  a longer key here: x\n  k:                 y"
        );
    }

    #[test]
    fn more_lines_of_a_field_are_under_its_value() {
        let mut b = Block::new("Remove workspace", "default");
        b.push(
            "workspace",
            Value::new()
                .path("/Users/sandvault/pat/default")
                .plain(" kept"),
        );
        b.more(
            "workspace",
            Value::new().dim("(`sv2 profile add default` reuses it)"),
        );
        assert_eq!(
            plain(&[b]),
            "sv2: Remove workspace default\n\
             \x20 workspace:   /Users/sandvault/pat/default kept\n\
             \x20              (`sv2 profile add default` reuses it)"
        );
    }

    #[test]
    fn colors_are_the_looks_of_the_pieces() {
        let b = Block::new("Change settings", "default")
            .note("(sessions started from now on)")
            .field(
                "browser",
                Value::new().dim("moli-lite →").plain(" ").name("chrome"),
            )
            .field("workspace", Value::new().path("/w"))
            .field("permissions", Value::new().count("3").plain(" fixed"));
        let text = lines(&[b], true).join("\n");
        assert!(
            text.starts_with("sv2: Change settings \x1b[32mdefault\x1b[0m \x1b[2m(sessions"),
            "{text:?}"
        );
        assert!(
            text.contains("\x1b[2mmoli-lite →\x1b[0m \x1b[32mchrome\x1b[0m"),
            "{text:?}"
        );
        assert!(text.contains("\x1b[36m/w\x1b[0m"), "{text:?}");
        assert!(text.contains("\x1b[1m3\x1b[0m fixed"), "{text:?}");
        // The same without color.
        assert!(!lines(
            &[Block::new("A", "b").field("k", Value::new().name("v"))],
            false
        )
        .join("")
        .contains('\x1b'));
    }
}

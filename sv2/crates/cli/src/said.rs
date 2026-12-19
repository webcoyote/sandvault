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
//! longer. A value is wrapped at its spaces to fit 80 columns (or a
//! narrower terminal), its lines under the value column; a path or a
//! command longer than a line is kept whole. Colors follow `color.rs`:
//! names green, paths cyan, counts bold, context dim.

use std::io::Write;

pub use sv2_common::said::{Block, Field, Look, Value};

use crate::report::{Look as Shown, Mark, Stream, Style, Text};

/// Where values start: after `  ` and the key, its colon and spaces, as
/// for the longest key most blocks have (`write scope:`).
const VALUE_COLUMN: usize = 15;

/// The widest a block is drawn, whatever the terminal.
const MAX_WIDTH: usize = 80;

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
    let width = style.width.min(MAX_WIDTH);
    let text: String = lines(blocks, width, style.color)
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

/// The lines of `blocks`, at most `width` columns but for a word longer
/// than a line.
pub fn lines(blocks: &[Block], width: usize, color: bool) -> Vec<String> {
    let mut out = Vec::new();
    for b in blocks {
        let mut head = Text::new().plain("sv2: ").plain(b.action.as_str());
        if !b.name.is_empty() {
            head = head.plain(" ").add(Shown::Good, b.name.as_str());
        }
        if !b.note.is_empty() {
            head = head.plain(" ").dim(b.note.as_str());
        }
        for (i, line) in head.wrap(width, 0, 5).into_iter().enumerate() {
            let lead = if i == 0 { "" } else { "     " };
            out.push(format!("{lead}{}", line.render(color)));
        }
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
                let text = shown(value);
                for (i, line) in text.wrap(width, column, column).into_iter().enumerate() {
                    let lead = if n == 0 && i == 0 {
                        format!("{key:<column$}")
                    } else {
                        " ".repeat(column)
                    };
                    let line = line.render(color).replace(KEEP, " ");
                    out.push(format!("{lead}{line}"));
                }
            }
        }
    }
    out
}

/// What stands for a space of a command while it is wrapped, so that
/// the command is one word.
const KEEP: char = '\u{1f}';

/// `value` as the terminal shows it.
fn shown(value: &Value) -> Text {
    let mut text = Text::new();
    for (look, s) in &value.0 {
        if *look == Look::Command {
            text.push(Shown::Plain, s.replace(' ', &KEEP.to_string()));
            continue;
        }
        let look = match look {
            Look::Command | Look::Plain => Shown::Plain,
            Look::Name | Look::Ok => Shown::Good,
            Look::Path => Shown::Path,
            Look::Count => Shown::Bold,
            Look::Dim | Look::Note => Shown::Dim,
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
        lines(blocks, 80, false).join("\n")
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
    fn a_long_value_wraps_under_the_value_column() {
        let mut b = Block::new("Remove workspace", "default");
        b.push(
            "account",
            Value::new()
                .plain("sv2-reserved kept: keeps /Users/sandvault from becoming a new")
                .plain(" account's home folder"),
        );
        let text = plain(&[b]);
        assert_eq!(
            text,
            "sv2: Remove workspace default\n\
             \x20 account:     sv2-reserved kept: keeps /Users/sandvault from becoming a new\n\
             \x20              account's home folder"
        );
        assert!(text.lines().all(|l| l.chars().count() <= 80), "{text}");
    }

    #[test]
    fn a_path_longer_than_a_line_is_kept_whole_on_a_line_of_its_own() {
        let long = format!("/private/var/folders/{}", "x".repeat(70));
        let mut b = Block::new("Remove workspace", "w");
        b.push(
            "temporaries",
            Value::new()
                .path(long.as_str())
                .plain(" kept: macOS protects it"),
        );
        let text = plain(&[b]);
        assert!(text.contains(&format!("  temporaries: {long}\n")), "{text}");
        assert!(
            text.ends_with("\n               kept: macOS protects it"),
            "{text}"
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
        let text = lines(&[b], 80, true).join("\n");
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
            80,
            false
        )
        .join("")
        .contains('\x1b'));
    }

    #[test]
    fn a_command_is_never_broken() {
        let b = Block::new("Add deploy key", "default").field(
            "add it",
            Value::new().command(
                "gh repo deploy-key add /Users/pat/.config/sandvault2/keys/x.pub --repo acme/api",
            ),
        );
        let text = plain(&[b]);
        assert!(
            text.ends_with("  add it:      `gh repo deploy-key add /Users/pat/.config/sandvault2/keys/x.pub --repo acme/api`"),
            "{text}"
        );
        let b = Block::new("Add policy", "web").field(
            "apply",
            Value::new()
                .plain("then run, to apply it to every profile you have, the command ")
                .command("sv2 profile set PROFILE --policy=web"),
        );
        let text = plain(&[b]);
        assert!(
            text.ends_with("\n               `sv2 profile set PROFILE --policy=web`"),
            "{text}"
        );
    }

    #[test]
    fn a_narrow_terminal_wraps_sooner() {
        let b = Block::new("Add", "x").field("k", "one two three four five six");
        let text = lines(&[b], 30, false).join("\n");
        assert!(text.lines().all(|l| l.chars().count() <= 30), "{text}");
    }
}

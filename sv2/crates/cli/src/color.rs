//! Whether `sv2` colors what it prints: one answer, for the help, the
//! reports of `migrate`, `repair` and `doctor`, `gh-token login` and the questions of
//! `sv2 policy new` alike.
//!
//! The first rule that applies decides, for stdout and stderr separately:
//!
//! 1. `--color=always` or `--color=never` on the command line;
//! 2. `NO_COLOR` set and not empty: no color (no-color.org);
//! 3. `CLICOLOR_FORCE` set and not `0`: color, also in a pipe;
//! 4. `TERM=dumb`: no color;
//! 5. color only when the stream is a terminal.
//!
//! Nothing depends on color: what is printed reads the same without it.

use std::io::IsTerminal;
use std::sync::OnceLock;

use crate::report::Stream;

/// What `--color=WHEN` asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    Auto,
    Always,
    Never,
}

impl When {
    pub const WORDS: &'static [&'static str] = &["auto", "always", "never"];

    pub fn from_word(word: &str) -> Option<When> {
        match word {
            "auto" => Some(When::Auto),
            "always" => Some(When::Always),
            "never" => Some(When::Never),
            _ => None,
        }
    }
}

static WHEN: OnceLock<When> = OnceLock::new();

/// Record what the command line asked for, once, at the start, and tell
/// the `console` crate (the policy questions) the same answer.
pub fn set(when: When) {
    let _ = WHEN.set(when);
    console::set_colors_enabled(enabled(Stream::Out));
    console::set_colors_enabled_stderr(enabled(Stream::Err));
}

/// Whether to color what goes to `stream`.
pub fn enabled(stream: Stream) -> bool {
    let tty = match stream {
        Stream::Out => std::io::stdout().is_terminal(),
        Stream::Err => std::io::stderr().is_terminal(),
    };
    let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    decide(
        WHEN.get().copied().unwrap_or(When::Auto),
        set("NO_COLOR").is_some(),
        set("CLICOLOR_FORCE").is_some_and(|v| v != "0"),
        std::env::var_os("TERM").is_some_and(|t| t == "dumb"),
        tty,
    )
}

fn decide(when: When, no_color: bool, force: bool, dumb: bool, tty: bool) -> bool {
    match when {
        When::Always => true,
        When::Never => false,
        When::Auto if no_color => false,
        When::Auto if force => true,
        When::Auto => tty && !dumb,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_rule_that_applies_decides() {
        use When::*;
        // (when, NO_COLOR, CLICOLOR_FORCE, TERM=dumb, terminal) -> color
        let cases = [
            (Always, true, false, true, false, true),
            (Never, false, true, false, true, false),
            (Auto, true, true, false, true, false),
            (Auto, false, true, true, false, true),
            (Auto, false, false, true, true, false),
            (Auto, false, false, false, true, true),
            (Auto, false, false, false, false, false),
        ];
        for (when, no_color, force, dumb, tty, want) in cases {
            assert_eq!(
                decide(when, no_color, force, dumb, tty),
                want,
                "{when:?} NO_COLOR={no_color} CLICOLOR_FORCE={force} dumb={dumb} tty={tty}"
            );
        }
    }

    #[test]
    fn the_words_of_color_when() {
        for w in When::WORDS {
            assert!(When::from_word(w).is_some(), "{w}");
        }
        assert_eq!(When::from_word("sometimes"), None);
        assert_eq!(When::from_word(""), None);
    }
}

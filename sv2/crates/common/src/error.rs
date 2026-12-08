//! An error a user sees: what went wrong, and the obelus of the place that
//! found it (docs/OBELUS.md).
//!
//! The two are kept apart until the error is shown, and joined in one place
//! only, `Error::shown`. So a message never holds an obelus, and an error
//! that is passed on with more said around it (`context`) still has the one
//! obelus of the place that found the problem: the innermost. There is no
//! way to make an `Error` without an obelus, and none to print one without
//! it.
//!
//! `Error` has no `Display` on purpose: `format!("{e}")` would put its text,
//! and not its obelus, into another message. Use `context` to pass it on, or
//! `message()` where the text alone is wanted (a test, a log).

use crate::Obelus;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    message: String,
    obelus: &'static str,
}

impl Error {
    /// What went wrong, without an obelus, and the place that found it.
    pub fn new(message: impl Into<String>, obelus: Obelus) -> Error {
        Error {
            message: message.into(),
            obelus: obelus.0,
        }
    }

    /// The text, without the obelus.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The two words of the obelus, without brackets.
    pub fn obelus(&self) -> &'static str {
        self.obelus
    }

    /// The same error with more said around it: `wrap` is given the text
    /// and returns the new one. The obelus stays the one of the place that
    /// found the problem.
    #[must_use]
    pub fn context(self, wrap: impl FnOnce(&str) -> String) -> Error {
        Error {
            message: wrap(&self.message),
            obelus: self.obelus,
        }
    }

    /// The error as a user reads it, the one place its text and its obelus
    /// are joined: `MESSAGE (two words)`. A message of several lines has the
    /// obelus at the end of its first line, because the last may end with
    /// something to copy (`;; sv2-accept: never-applies`).
    pub fn shown(&self) -> String {
        match self.message.split_once('\n') {
            Some((first, rest)) => format!("{first} ({})\n{rest}", self.obelus),
            None => format!("{} ({})", self.message, self.obelus),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_obelus_is_joined_only_when_shown() {
        let e = Error::new("cannot read /x: denied", Obelus("pensive lozenge"));
        assert_eq!(e.message(), "cannot read /x: denied");
        assert_eq!(e.obelus(), "pensive lozenge");
        assert_eq!(e.shown(), "cannot read /x: denied (pensive lozenge)");
    }

    #[test]
    fn context_keeps_the_innermost_obelus() {
        let e = Error::new("exit status: 1", Obelus("puzzled snorkel"))
            .context(|m| format!("Homebrew could not install chrome ({m})"))
            .context(|m| format!("{m}; going on without it"));
        assert_eq!(
            e.shown(),
            "Homebrew could not install chrome (exit status: 1); going on without it (puzzled snorkel)"
        );
    }

    #[test]
    fn several_lines_have_the_obelus_on_the_first() {
        let e = Error::new(
            "mine has a rule that does not do what it seems to:\n    mine, line 2: ;; sv2-accept: never-applies",
            Obelus("jittery platypus"),
        );
        assert_eq!(
            e.shown(),
            "mine has a rule that does not do what it seems to: (jittery platypus)\n    mine, line 2: ;; sv2-accept: never-applies"
        );
    }
}

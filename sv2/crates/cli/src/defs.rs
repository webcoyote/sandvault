//! `sv2 agent list|describe` and `sv2 browser list|describe`: what the
//! definitions say, for a person to read. Nothing here installs or runs
//! anything.

use crate::agent::{DefKind, Origin, Sources};
use crate::browser;
use sv2_common::Error;

/// What `shell` is, which has no definition.
const SHELL_DESCRIPTION: &str = "a login shell in the sandbox";

/// What `sv2 agent describe shell` says.
const SHELL_SUMMARY: &str = "\
A login shell (zsh) in the sandbox, as the sandbox account, in the
profile's workspace. With a command it runs that, then returns:

    sv2 shell
    sv2 shell ls -la

It is part of sv2 and has no definition.";

/// Lines of `(name, origin, description)`, in columns.
fn columns(rows: &[(String, &str, String)]) -> String {
    let name = rows.iter().map(|r| r.0.len()).max().unwrap_or(0);
    let from = rows.iter().map(|r| r.1.len()).max().unwrap_or(0);
    rows.iter()
        .map(|(n, o, d)| format!("{n:name$}  {o:from$}  {d}\n"))
        .collect()
}

/// A definition that cannot be read is listed, and said to be so: `sv2
/// doctor` has the reason.
const UNREADABLE: &str = "cannot be used; see: sv2 doctor";

/// One line for each definition of `sources`' kind; `shell` first among
/// agents.
pub fn list(sources: &Sources) -> String {
    let mut rows: Vec<(String, &str, String)> = Vec::new();
    if sources.kind == DefKind::Agent {
        rows.push(("shell".into(), "built-in", SHELL_DESCRIPTION.into()));
    }
    for name in sources.names() {
        let read = match sources.kind {
            DefKind::Agent => {
                if name == "shell" {
                    continue;
                }
                sources.load(&name).map(|d| (d.origin, d.description))
            }
            DefKind::Browser => browser::load(sources, &name).map(|b| (b.origin, b.description)),
        };
        rows.push(match read {
            Ok((origin, description)) => (name, origin.label(), description),
            Err(_) => (name, "", UNREADABLE.into()),
        });
    }
    columns(&rows)
}

/// The first line of `describe`: the name, where the definition is from,
/// and where it is.
fn header(name: &str, origin: Origin, dir: &std::path::Path) -> String {
    format!("{name} ({}): {}\n", origin.label(), dir.display())
}

/// What to include in a policy for the sandbox rules a definition brings.
fn rules_line(reference: &str, rules: Option<&String>) -> String {
    rules.map_or_else(String::new, |_| {
        format!("sandbox rules: (include \"{reference}\") in the profile's policy\n")
    })
}

/// What the agent `name` is: where its definition is, what a session of it
/// runs with (a bypass flag, its variables), and its summary.
pub fn describe_agent(sources: &Sources, name: &str) -> Result<String, Error> {
    if name == "shell" {
        return Ok(format!(
            "shell (built-in, part of sv2)\n\n{SHELL_SUMMARY}\n"
        ));
    }
    let d = sources.load(name)?;
    // What a session of it is trusted with, which it does not say itself.
    let trust = d
        .trust_line(&[])
        .map(|t| format!("runs with: {t}\n"))
        .unwrap_or_default();
    Ok(format!(
        "{}{trust}{}\n{}\n",
        header(&d.name, d.origin, &d.dir),
        rules_line(&format!("agent/{}", d.name), d.sandbox.as_ref()),
        d.summary
    ))
}

/// What the browser `name` is: where its definition is, and its summary.
pub fn describe_browser(sources: &Sources, name: &str) -> Result<String, Error> {
    let b = browser::load(sources, name)?;
    Ok(format!(
        "{}{}\n{}\n",
        header(&b.name, b.origin, &b.dir),
        rules_line(&format!("browser/{}", b.name), b.sandbox.as_ref()),
        b.summary
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::Definition;
    use crate::browser::Browser;
    use std::path::Path;

    /// The description and summary of each built-in, read without the
    /// check for a directory a sandbox could write.
    fn builtins() -> Vec<(String, String, String)> {
        let mut out = Vec::new();
        for (sub, file) in [("agents", "agent.toml"), ("browsers", "browser.toml")] {
            let root = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .join(sub);
            for entry in std::fs::read_dir(root).unwrap().flatten() {
                let (dir, name) = (entry.path(), entry.file_name().into_string().unwrap());
                let Ok(text) = std::fs::read_to_string(dir.join(file)) else {
                    continue;
                };
                let read = |f: &str| {
                    std::fs::read_to_string(dir.join(f))
                        .map_err(|e| crate::test_error(e.to_string()))
                };
                let (description, summary) = if sub == "agents" {
                    let d = Definition::parse(&name, &dir, &text, &read).unwrap();
                    (d.description, d.summary)
                } else {
                    let b = Browser::parse(&name, &dir, &text, &read).unwrap();
                    (b.description, b.summary)
                };
                out.push((format!("{sub}/{name}"), description, summary));
            }
        }
        assert_eq!(out.len(), 14, "the built-ins: 10 agents and 4 browsers");
        out
    }

    /// Every built-in describes itself in a line that fits the list, and
    /// summarises itself ending with its homepage.
    #[test]
    fn every_builtin_has_a_description_and_a_summary() {
        for (name, description, summary) in builtins() {
            assert!(
                !description.is_empty() && description.len() <= crate::agent::MAX_DESCRIPTION,
                "{name}"
            );
            let last = summary.lines().last().unwrap();
            assert!(last.starts_with("https://"), "{name}: {last}");
            assert!(!summary.ends_with('\n'), "{name}");
        }
    }

    #[test]
    fn describe_is_a_header_and_the_summary() {
        assert_eq!(
            header(
                "moli",
                Origin::DevCopy,
                Path::new("/h/.config/sandvault2/browsers/moli")
            ),
            "moli (dev copy): /h/.config/sandvault2/browsers/moli\n"
        );
    }

    #[test]
    fn a_list_is_in_columns() {
        let rows = vec![
            ("chrome".to_string(), "built-in", "one".to_string()),
            ("moli-lite".to_string(), "yours", "two".to_string()),
            ("broken".to_string(), "", UNREADABLE.to_string()),
        ];
        assert_eq!(
            columns(&rows),
            "chrome     built-in  one\nmoli-lite  yours     two\nbroken               cannot be used; see: sv2 doctor\n"
        );
    }
}

//! Browser definitions: what `NAME` in `sv2 profile set PROFILE
//! --browser=NAME` stands for.
//!
//! A definition is a directory holding `browser.toml` and the shell
//! scripts it names, which run inside the sandbox:
//!
//! ```toml
//! schema = 1
//!
//! [install.host]            # optional: installed on this Mac, as you
//! brew = { formula = "lightpanda-io/browser/lightpanda" }   # data only
//! binary = ["{brew}/bin/lightpanda"]    # where that leaves it
//! optional = false          # true: a failure is said, and the session goes on
//!
//! [install.guest]           # optional: run in the sandbox before `start`
//! script = "install.sh"
//!
//! [run]
//! start = "start.sh"        # runs in the sandbox, and execs the browser
//! ready = "server running\" address=127.0.0.1:{port}"   # in its log
//! told = "It is Lightpanda."    # for the agent, after what every browser gets
//!
//! [sandbox]                 # optional
//! rules = "sandbox.sb"      # what a policy gets with (include "browser/NAME")
//! ```
//!
//! They are found like agent definitions (`agent::Sources` of kind
//! `Browser`): the user's `~/.config/sandvault2/browsers/`, then the
//! built-ins, and one a sandbox could change is refused.
//!
//! `sv-browser run COMMAND` (guest/sv-browser.zsh) does what all browsers
//! share, in the session, for one command: it runs `install.sh` (unless
//! `SV_NO_BROWSER_INSTALL` is set: the script returns at once when there is
//! nothing to do), then starts `start.sh` with a `TMPDIR` of its own, its
//! standard output and error in a log, waits for `ready` to appear in that
//! log, and stops the process and removes the `TMPDIR` when the command
//! ends. So `start.sh` must `exec` the browser, listening on 127.0.0.1 on
//! a port of its choosing. sv2 gives the session the definition in its
//! environment (`Browser::session_env`).

use std::path::{Path, PathBuf};

use sv2_common::Error;
use sv2_common::Obelus;

use crate::agent::{self, Brew, Candidate, DefKind, Sources};

/// The schema this `sv2` reads.
pub const SCHEMA: u32 = 1;

/// What `sv2 browser new NAME` writes. `{name}` stands for its name.
pub const TEMPLATE: &[(&str, &str)] = &[
    ("browser.toml", include_str!("browser-template.toml")),
    ("start.sh", include_str!("browser-template-start.sh")),
];

/// What every agent with a browser is told, before the definition's own
/// line.
const PROMPT: &str = include_str!("browser-prompt.md");

/// Where `ready` has the port.
const PORT: &str = "{port}";

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    schema: u32,
    description: String,
    summary: String,
    #[serde(default)]
    install: InstallFile,
    run: RunFile,
    sandbox: Option<agent::SandboxFile>,
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct InstallFile {
    host: Option<HostFile>,
    guest: Option<GuestFile>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct HostFile {
    brew: Option<BrewFile>,
    binary: Vec<String>,
    #[serde(default)]
    optional: bool,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct BrewFile {
    formula: Option<String>,
    cask: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct GuestFile {
    script: String,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RunFile {
    start: String,
    ready: String,
    told: Option<String>,
}

/// What sv2 installs on this Mac before a session with the browser.
#[derive(Debug, PartialEq, Eq)]
pub struct HostInstall {
    pub brew: Option<Brew>,
    /// Where it leaves the program: below the Homebrew prefix, or absolute.
    pub binary: Vec<Candidate>,
    /// A failure is said, and the session goes on: the browser's own
    /// scripts have another way.
    pub optional: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Browser {
    pub name: String,
    /// The directory it was read from.
    pub dir: PathBuf,
    /// Where it was found.
    pub origin: agent::Origin,
    /// One line about it, for `sv2 browser list`.
    pub description: String,
    /// A few lines about it and its homepage, for `sv2 browser describe`.
    pub summary: String,
    pub host: Option<HostInstall>,
    /// The text of the install script, run in the sandbox.
    pub install: Option<String>,
    /// The text of the start script, run in the sandbox.
    pub start: String,
    /// The line of its log that says where it listens, `{port}` standing
    /// for the port.
    pub ready: String,
    pub told: Option<String>,
    /// The sandbox rules it brings, in the format of a policy. A profile
    /// has them only when its policy says (include "browser/NAME").
    pub sandbox: Option<String>,
}

/// Read the browser definition of `name` from `sources` (of kind Browser).
pub fn load(sources: &Sources, name: &str) -> Result<Browser, Error> {
    debug_assert_eq!(sources.kind, DefKind::Browser);
    let opened = sources.open(name)?;
    let mut b = Browser::parse(name, &opened.dir, &opened.text, &|f| opened.read_script(f))
        .map_err(|e| sources.in_dir(&opened.dir, e))?;
    b.origin = opened.origin;
    Ok(b)
}

impl Browser {
    /// `read_script` returns the text of a script in the definition
    /// directory, by file name.
    pub fn parse(
        name: &str,
        dir: &Path,
        text: &str,
        read_script: &dyn Fn(&str) -> Result<String, Error>,
    ) -> Result<Browser, Error> {
        let file: File = toml::from_str(text).map_err(|e| {
            Error::new(
                format!("cannot parse it: {}", e.to_string().trim_end()),
                Obelus("puzzled seahorse"),
            )
        })?;
        if file.schema != SCHEMA {
            return Err(Error::new(
                format!(
                    "it is written for schema {}, and this sv2 reads schema {SCHEMA}",
                    file.schema
                ),
                Obelus("frisky ocelot"),
            ));
        }
        agent::check_description(&file.description)?;
        let summary = agent::check_summary(&file.summary)?;
        let script = |key: &str, name: &str| {
            if agent::valid_script_name(name) {
                read_script(name)
            } else {
                Err(Error::new(format!("{key} '{name}' must be the name of a .sh file in the definition's directory"), Obelus("sheepish turnip")))
            }
        };
        let host = match file.install.host {
            None => None,
            Some(h) => {
                if h.binary.is_empty() || h.binary.len() > 8 {
                    return Err(Error::new(
                        "install.host.binary must list between 1 and 8 paths",
                        Obelus("languid figurine"),
                    ));
                }
                let binary = h
                    .binary
                    .iter()
                    .map(|s| match agent::parse_candidate(s)? {
                        c @ (Candidate::Brew(_) | Candidate::Absolute(_)) => Ok(c),
                        Candidate::Home(_) => Err(Error::new(format!("'{s}' in install.host.binary: the host's install is outside the sandbox home, so the path starts with {{brew}}/ or /"), Obelus("gallant chinchilla"))),
                    })
                    .collect::<Result<Vec<_>, Error>>()?;
                let brew = match h.brew {
                    None => None,
                    Some(BrewFile {
                        formula: Some(f),
                        cask: None,
                    }) => Some(Brew::Formula(f)),
                    Some(BrewFile {
                        formula: None,
                        cask: Some(c),
                    }) => Some(Brew::Cask(c)),
                    Some(_) => {
                        return Err(Error::new(
                            "brew must name one formula or one cask",
                            Obelus("amiable hedgehog"),
                        ))
                    }
                };
                if let Some(Brew::Formula(p) | Brew::Cask(p)) = &brew {
                    if !agent::valid_package(p) {
                        return Err(Error::new(
                            format!("'{p}' is not a plain Homebrew package name"),
                            Obelus("jittery colander"),
                        ));
                    }
                }
                Some(HostInstall {
                    brew,
                    binary,
                    optional: h.optional,
                })
            }
        };
        let install = match file.install.guest {
            None => None,
            Some(g) => Some(script("install.guest.script", &g.script)?),
        };
        let start = script("start", &file.run.start)?;
        let sandbox = match &file.sandbox {
            None => None,
            Some(s) => Some(s.read(read_script)?),
        };
        let ready = file.run.ready;
        if ready.matches(PORT).count() != 1 || ready.len() > 200 || !agent::plain_text(&ready, 200)
        {
            return Err(Error::new(
                format!("ready must be a line of plain text with {PORT} in it once"),
                Obelus("pompous camshaft"),
            ));
        }
        if let Some(told) = &file.run.told {
            if told.is_empty() || !agent::plain_text(told, 1000) {
                return Err(Error::new(
                    "told must be plain text, on one line",
                    Obelus("bashful cormorant"),
                ));
            }
        }
        Ok(Browser {
            name: name.to_string(),
            dir: dir.to_path_buf(),
            origin: agent::Origin::BuiltIn,
            description: file.description,
            summary,
            host,
            install,
            start,
            ready,
            told: file.run.told,
            sandbox,
        })
    }

    /// What the agent is told about it, for its system prompt.
    pub fn told(&self) -> String {
        let line = match &self.told {
            Some(t) => t.clone(),
            None => format!("It is {}.", self.name),
        };
        format!("{PROMPT}\n{line}\n")
    }

    /// A sed expression that prints the port from a line of the log with
    /// `ready` on it: the text around `{port}` is matched as it is.
    pub fn ready_sed(&self) -> String {
        let (before, after) = self.ready.split_once(PORT).unwrap_or((&self.ready, ""));
        format!(
            "s|.*{}\\([0-9][0-9]*\\){}.*|\\1|p",
            bre_literal(before),
            bre_literal(after)
        )
    }

    /// What a session of a profile with this browser is given, for
    /// `sv-browser` (guest/sv-browser.zsh) to start it: `NAME=VALUE`, for
    /// `/usr/bin/env`. `program` is the host's install, or empty.
    pub fn session_env(&self, program: &str) -> Vec<std::ffi::OsString> {
        [
            ("SV_BROWSER", self.name.as_str()),
            ("SV_BROWSER_PROGRAM", program),
            ("SV_BROWSER_READY", &self.ready_sed()),
            ("SV_BROWSER_INSTALL", self.install.as_deref().unwrap_or("")),
            ("SV_BROWSER_START", &self.start),
        ]
        .iter()
        .map(|(k, v)| std::ffi::OsString::from(format!("{k}={v}")))
        .collect()
    }

    /// Where the host's install leaves the program, in order. Those below
    /// the Homebrew prefix are left out on a Mac without Homebrew.
    pub fn host_paths(&self, brew: Option<&str>) -> Vec<String> {
        let Some(host) = &self.host else {
            return Vec::new();
        };
        host.binary
            .iter()
            .filter_map(|c| match c {
                Candidate::Brew(rest) => brew.map(|b| format!("{b}/{rest}")),
                Candidate::Absolute(rest) => Some(format!("/{rest}")),
                Candidate::Home(_) => None,
            })
            .collect()
    }
}

/// `text` as a basic regular expression that matches it and nothing else,
/// inside a sed `s|...|` command.
fn bre_literal(text: &str) -> String {
    let mut s = String::with_capacity(text.len());
    for c in text.chars() {
        if "\\.*[]^$|".contains(c) {
            s.push('\\');
        }
        s.push(c);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn parse(toml: &str) -> Result<Browser, Error> {
        Browser::parse("b", Path::new("/d"), toml, &|f| match f {
            "start.sh" => Ok("exec b serve".into()),
            "install.sh" => Ok("true".into()),
            other => Err(crate::test_error(format!("{other}: no such file"))),
        })
    }

    const MINIMAL: &str =
        "schema = 1\ndescription = \"d\"\nsummary = \"s\"\n[run]\nstart = \"start.sh\"\nready = \"listening on {port}\"\n";

    #[test]
    fn a_minimal_definition_is_a_start_script_and_a_ready_line() {
        let b = parse(MINIMAL).unwrap();
        assert_eq!(b.start, "exec b serve");
        assert_eq!(b.install, None);
        assert_eq!(b.host, None);
        assert!(b.told().ends_with("\nIt is b.\n"));
    }

    #[test]
    fn a_summary_keeps_its_lines() {
        let toml = MINIMAL.replace(
            "summary = \"s\"\n",
            "summary = '''\nFirst line.\n\n  indented\nhttps://x.example\n'''\n",
        );
        assert_eq!(
            parse(&toml).unwrap().summary,
            "First line.\n\n  indented\nhttps://x.example"
        );
    }

    #[test]
    fn host_and_guest_installs_are_read() {
        let b = parse(
            "schema = 1\ndescription = \"d\"\nsummary = \"s\"\n[install.host]\nbrew = { formula = \"node\" }\nbinary = [\"{brew}/bin/npx\"]\noptional = true\n\
             [install.guest]\nscript = \"install.sh\"\n\
             [run]\nstart = \"start.sh\"\nready = \"on {port}\"\ntold = \"It is B.\"\n",
        )
        .unwrap();
        assert_eq!(
            b.host,
            Some(HostInstall {
                brew: Some(Brew::Formula("node".into())),
                binary: vec![Candidate::Brew("bin/npx".into())],
                optional: true,
            })
        );
        assert_eq!(
            b.host_paths(Some("/opt/homebrew")),
            ["/opt/homebrew/bin/npx"]
        );
        assert!(b.host_paths(None).is_empty());
        assert_eq!(b.install.as_deref(), Some("true"));
        assert!(b.told().ends_with("\nIt is B.\n"));
    }

    #[test]
    fn bad_definitions_are_refused() {
        let run = "[run]\nstart = \"start.sh\"\nready = \"on {port}\"\n";
        for (toml, why) in [
            ("schema = 2\n[run]\nstart = \"start.sh\"\nready = \"{port}\"\n", "schema"),
            ("schema = 1\ndescription = \"d\"\nsummary = \"s\"\n", "run"),
            (&format!("schema = 1\n{run}"), "description"),
            (&format!("schema = 1\ndescription = \"d\"\n{run}"), "summary"),
            (&format!("schema = 1\ndescription = \"d\"\nsummary = \"{}\"\n{run}", "x".repeat(77)), "summary must be"),
            (&format!("schema = 1\ndescription = \"d\"\nsummary = \"a\\tb\"\n{run}"), "summary must be"),
            (&format!("schema = 1\ndescription = \"d\"\nsummary = \"a\\u001b[31mb\"\n{run}"), "summary must be"),
            (&format!("schema = 1\ndescription = \"d\"\nsummary = \"\\n\\n\"\n{run}"), "summary must be"),
            (&format!("schema = 1\ndescription = \" d\"\nsummary = \"s\"\n{run}"), "description must be"),
            ("schema = 1\ndescription = \"d\"\nsummary = \"s\"\n[run]\nstart = \"start.sh\"\nready = \"no port\"\n", "{port}"),
            ("schema = 1\ndescription = \"d\"\nsummary = \"s\"\n[run]\nstart = \"start.sh\"\nready = \"{port} {port}\"\n", "{port}"),
            ("schema = 1\ndescription = \"d\"\nsummary = \"s\"\n[run]\nstart = \"../x.sh\"\nready = \"{port}\"\n", ".sh file"),
            ("schema = 1\ndescription = \"d\"\nsummary = \"s\"\n[run]\nstart = \"missing.sh\"\nready = \"{port}\"\n", "no such file"),
            (&format!("schema = 1\ndescription = \"d\"\nsummary = \"s\"\n[install.host]\nbinary = [\"~/b\"]\n{run}"), "outside the sandbox home"),
            (&format!("schema = 1\ndescription = \"d\"\nsummary = \"s\"\n[install.host]\nbinary = []\n{run}"), "between 1 and 8"),
            (&format!("schema = 1\ndescription = \"d\"\nsummary = \"s\"\n[install.host]\nbrew = {{ formula = \"a b\" }}\nbinary = [\"/b\"]\n{run}"), "plain Homebrew"),
            (&format!("schema = 1\ndescription = \"d\"\nsummary = \"s\"\n[install.host]\nbrew = {{}}\nbinary = [\"/b\"]\n{run}"), "one formula or one cask"),
            (&format!("schema = 1\ndescription = \"d\"\nsummary = \"s\"\nextra = 1\n{run}"), "unknown field"),
            ("schema = 1\ndescription = \"d\"\nsummary = \"s\"\n[run]\nstart = \"start.sh\"\nready = \"{port}\"\ntold = \"two\\nlines\"\n", "one line"),
        ] {
            let err = parse(toml).unwrap_err();
            assert!(err.message().contains(why), "{toml}: {err:?}");
        }
    }

    /// What `sv2 browser new` writes is a definition sv2 reads.
    #[test]
    fn the_template_is_a_definition() {
        let files: Vec<(&str, String)> = TEMPLATE
            .iter()
            .map(|(f, text)| (*f, text.replace("{name}", "mine")))
            .collect();
        let toml = &files.iter().find(|(f, _)| *f == "browser.toml").unwrap().1;
        let b = Browser::parse("mine", Path::new("/d"), toml, &|f| {
            files
                .iter()
                .find(|(name, _)| *name == f)
                .map(|(_, text)| text.clone())
                .ok_or_else(|| crate::test_error(format!("{f}: no such file")))
        })
        .unwrap();
        assert!(
            b.start.contains("exec \"$HOME/.local/bin/mine\""),
            "{}",
            b.start
        );
        assert_eq!(b.host, None);
        assert_eq!(b.install, None);
    }

    /// The expression finds the port in a line of the log, whatever the
    /// text around it holds, and nothing in a line without it.
    #[test]
    fn ready_finds_the_port_with_sed() {
        let sed = |ready: &str, log: &str| {
            let mut b = parse(MINIMAL).unwrap();
            b.ready = ready.to_string();
            let out = Command::new("/usr/bin/sed")
                .args(["-n", &b.ready_sed()])
                .env("LC_ALL", "C")
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .spawn()
                .and_then(|mut c| {
                    use std::io::Write;
                    c.stdin.take().unwrap().write_all(log.as_bytes())?;
                    c.wait_with_output()
                })
                .unwrap();
            String::from_utf8(out.stdout).unwrap()
        };
        let chrome = "DevTools listening on ws://127.0.0.1:{port}/";
        assert_eq!(
            sed(
                chrome,
                "noise\nDevTools listening on ws://127.0.0.1:4242/devtools/browser/x\n"
            ),
            "4242\n"
        );
        // The dots are dots.
        assert_eq!(
            sed(chrome, "DevTools listening on ws://127x0x0x1:4242/\n"),
            ""
        );
        let lightpanda = "\"server running\" address=127.0.0.1:{port}";
        assert_eq!(
            sed(
                lightpanda,
                "$msg=\"server running\" address=127.0.0.1:5555 x=1\n"
            ),
            "5555\n"
        );
        // Characters sed would read as its own: | [ ] * ^ $ \.
        let odd = "a|b [c]* ^$ \\ :{port}!";
        assert_eq!(sed(odd, "x a|b [c]* ^$ \\ :77! y\n"), "77\n");
        assert_eq!(sed(odd, "x ab c ^$ \\ :77! y\n"), "");
    }
}

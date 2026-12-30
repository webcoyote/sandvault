//! A profile's settings: numbers the user gives a profile with
//! `sv2 profile set NAME --FLAG=N` (or `profile add`), its browser
//! (`--browser=BROWSER`), what its sessions write (`--write-scope`,
//! `--write-dir`, `--write-repo`), and options of `sv2 run` kept on
//! (`--native`, `--pbcopy=decline`, `--audit-recorder=off`), which sessions of the
//! profile are given.
//!
//! They are the host user's, kept in `~/.local/state/sandvault2/settings/
//! PROFILE`, one `key=value` line each, written only for a value the user
//! set. Nothing of the sandbox's is read or written for them. The numbers,
//! the browser and the options are no security control: a session is told them in its
//! environment, and is free to ignore them. The writes are what the
//! sandbox lets a session write, so the file must stay out of the
//! sandbox's reach, as it is: only the host user can write it.
//!
//! A numeric setting is one entry of `ALL`; the parser, the completions,
//! `help` and the file all read the list, so a second setting is one more
//! entry. The browser is a name, not a number, and has a field of its own
//! (`Settings::browser`, `browser=NAME` in the file).
//!
//! Each numeric flag also takes the word `default` (`DEFAULT_WORD`): the
//! setting is taken out of the file, and the profile has its default again.
//! `--browser` takes `none` (`NO_BROWSER_WORD`) instead, since a profile has
//! no browser unless given one, and `default` would read as "the default
//! browser".
//!
//! The writes are those of `sv2 run`'s options of the same names, kept:
//! each session of the profile has them and those of its command line.
//! `--write-dir PATH` and `--write-repo PATH` add one each (`write-dir=PATH`
//! and `write-repo=PATH` lines), and `--no-write-dir PATH` and
//! `--no-write-repo PATH` take one out. A path is
//! given as to `sv2 run`: relative to the current directory, or in full.
//! It is kept relative to the profile's workspace, as a session starts in
//! any directory of it, and one outside the workspace is refused.
//!
//! `--write-scope=project` holds its sessions to the project they start
//! in (`WriteScope`); the default, `workspace`, is the absence of a line,
//! so a profile of sv2 1.50.0 or before, which has no file, writes the
//! whole workspace as it did then. Only with `project` do the paths of
//! `--write-dir` and `--write-repo` count. The command line's
//! `--write-scope` wins over the profile's, either way.
//!
//! An option a profile keeps on or off is a `Toggle`, one entry of
//! `TOGGLES`: `--native` (`--no-native`), `--pbcopy=decline` or `-D`
//! (`--pbcopy=default`), and `--audit-recorder=off` (`--audit-recorder=on`). As with the
//! writes, a session has it when the profile or its command line gives it:
//! the command line cannot turn off what the profile keeps.

use std::path::{Component, Path, PathBuf};

use sv2_common::{Error, Obelus};

use crate::said::Value;

/// One numeric setting of a profile.
#[derive(Debug, PartialEq, Eq)]
pub struct Setting {
    /// The option of `profile add` and `profile set`, `--simulators`.
    pub flag: &'static str,
    /// Its name in the file.
    pub key: &'static str,
    /// What a profile has until the user sets it. None: nothing, and the
    /// session is left to the default of what it runs.
    pub default: Option<u32>,
    pub min: u32,
    pub max: u32,
    /// For help, after the flag: what it sets, short.
    pub about: &'static str,
}

/// How many simulators the sessions of a profile may use at once, through
/// `sv-simulator` (guest/sv-simulator.zsh): one device for each. One by
/// default: a booted simulator takes about 2 GB of memory, and a UI test
/// needs the device's one screen to itself.
pub const SIMULATORS: Setting = Setting {
    flag: "--simulators",
    key: "simulators",
    default: Some(1),
    min: 1,
    max: 16,
    about: "iOS simulators its sessions use at once",
};

/// The most simulators one `xcodebuild test` run of a session may use: it
/// clones the destination for parallel testing, up to 5 times on a Mac of
/// 10 or more cores, and sv-simulator does not see the clones. Given to the
/// session's account as Xcode's preference IDEMaxParallelTestingSimulators
/// (guest/launch.sh), which xcodebuild reads whatever its command line
/// (TASK-0092); 1 is no clones. Unset, the preference is deleted, and
/// Xcode's own number applies. A run's `-parallel-testing-worker-count`
/// overrides it.
pub const TEST_SIMULATORS: Setting = Setting {
    flag: "--test-simulators",
    key: "test-simulators",
    default: None,
    min: 1,
    max: 16,
    about: "simulators per xcodebuild test run",
};

/// Every setting, in the order help lists them.
pub const ALL: &[&Setting] = &[&SIMULATORS, &TEST_SIMULATORS];

/// The word a flag takes instead of a number: back to the default.
pub const DEFAULT_WORD: &str = "default";

/// The option that gives a profile its browser, `--browser=BROWSER`, and
/// the key of that in the file. `--browser=none` takes it out: the
/// profile has no browser.
pub const BROWSER_FLAG: &str = "--browser";
/// The word `--browser` takes instead of a name: no browser.
pub const NO_BROWSER_WORD: &str = "none";
const BROWSER_KEY: &str = "browser";

/// The browser `text` names, or None for `none`, or the error that says
/// what a name is.
pub fn parse_browser(text: &str, obelus: Obelus) -> Result<Option<String>, Error> {
    if text == NO_BROWSER_WORD {
        return Ok(None);
    }
    if crate::agent::valid_agent_name(text) {
        Ok(Some(text.to_string()))
    } else {
        Err(Error::new(
            format!("'{text}' is not a browser's name; sv2 browser list names them, and {BROWSER_FLAG}={NO_BROWSER_WORD} takes the profile's away"),
            obelus,
        ))
    }
}

/// The options that give a profile a directory to write, or take it out.
pub const WRITE_DIR_FLAG: &str = "--write-dir";
pub const NO_WRITE_DIR_FLAG: &str = "--no-write-dir";
/// The options that give a profile a git repository to write, or take it
/// out.
pub const WRITE_REPO_FLAG: &str = "--write-repo";
pub const NO_WRITE_REPO_FLAG: &str = "--no-write-repo";
const WRITE_DIR_KEY: &str = "write-dir";
const WRITE_REPO_KEY: &str = "write-repo";

/// The option of `sv2 run`, `profile add` and `profile set` that says how
/// much of the workspace a session writes: `--write-scope=SCOPE`.
pub const WRITE_SCOPE_FLAG: &str = "--write-scope";
const WRITE_SCOPE_KEY: &str = "write-scope";
/// The line of the file that a build of main before `--write-scope` wrote
/// for a profile that wrote the whole workspace: the default now.
const LEGACY_WRITE_WORKSPACE_LINE: &str = "write-workspace=yes";

/// How much of the workspace a session writes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WriteScope {
    /// All of it, wherever in it the session starts. The default.
    #[default]
    Workspace,
    /// Its project: the git repository it starts in (worktree and git
    /// directories), or the directory it starts in and below when that is
    /// in none; and the paths of `--write-dir` and `--write-repo`.
    Project,
}

impl WriteScope {
    /// Both, in the order help and errors name them.
    pub const ALL: [WriteScope; 2] = [WriteScope::Workspace, WriteScope::Project];

    /// The word after `--write-scope=`.
    pub fn word(self) -> &'static str {
        match self {
            WriteScope::Workspace => "workspace",
            WriteScope::Project => "project",
        }
    }

    /// `--write-scope=WORD`, as written on a command line.
    pub fn option(self) -> String {
        format!("{WRITE_SCOPE_FLAG}={}", self.word())
    }
}

/// The scope of `arg`, a word of a command line that starts with
/// `--write-scope`: None when it is another option (`--write-scoped`),
/// else the scope, or the error that names both.
pub fn parse_write_scope(arg: &str, obelus: Obelus) -> Option<Result<WriteScope, Error>> {
    let rest = arg.strip_prefix(WRITE_SCOPE_FLAG)?;
    let both = format!(
        "{} or {}",
        WriteScope::Workspace.option(),
        WriteScope::Project.option()
    );
    let given = match rest.strip_prefix('=') {
        Some(given) => given,
        None if rest.is_empty() => {
            return Some(Err(Error::new(
                format!("{WRITE_SCOPE_FLAG} takes its scope after '=': {both}"),
                obelus,
            )))
        }
        None => return None,
    };
    Some(
        WriteScope::ALL
            .into_iter()
            .find(|s| s.word() == given)
            .ok_or_else(|| {
                Error::new(format!("unknown write scope '{given}': use {both}"), obelus)
            }),
    )
}

/// An option of `sv2 run` a profile keeps on, so each of its sessions has
/// it. Its flags take no value.
#[derive(Debug, PartialEq, Eq)]
pub struct Toggle {
    /// The flag that turns it on, as `sv2 run` has it.
    pub on: &'static str,
    /// Another way to write `on`, or "".
    pub on_short: &'static str,
    /// The flag that turns it off.
    pub off: &'static str,
    /// Its line in the file when it is on.
    line: &'static str,
    /// For help, after "each session of the profile": what
    /// they do when it is on, and when it is off.
    pub about_on: &'static str,
    pub about_off: &'static str,
}

/// `--native`: an agent with an install of its own in the sandbox uses
/// it. Kept by a profile, it is for the agents that have one: `shell`, and
/// an agent without one, run as before instead of failing as they do with
/// the flag.
pub const NATIVE: Toggle = Toggle {
    on: "--native",
    on_short: "",
    off: "--no-native",
    line: "native=yes",
    about_on: "use an agent's own installer, when it has one",
    about_off: "use Homebrew's install of an agent, when it has one",
};

/// `--pbcopy=decline` (`-D`): the session's pbcopy fails, for programs
/// that then copy through the terminal (OSC 52).
pub const PBCOPY_DECLINE: Toggle = Toggle {
    on: "--pbcopy=decline",
    on_short: "-D",
    off: "--pbcopy=default",
    line: "pbcopy=decline",
    about_on: "have a pbcopy that fails (apps then copy with OSC 52)",
    about_off: "have a pbcopy that copies to the sandbox clipboard",
};

/// `--audit-recorder=off`: the session starts no recorder of its denials
/// (audit::recorder), so `sv2 audit` has of it only what macOS keeps in
/// its log. Its record says so (audit::Record::recorder_off). On by
/// default: the toggle keeps the recorder off.
pub const AUDIT_OFF: Toggle = Toggle {
    on: "--audit-recorder=off",
    on_short: "",
    off: "--audit-recorder=on",
    line: "audit-recorder=off",
    about_on: "record no denials; sv2 audit sees what macOS keeps",
    about_off: "record their denials as they run, for sv2 audit",
};

/// `--git=separate`: the host user and the agent each have a copy of a
/// project's git repository (sync.rs). `profile add` turns it on; a profile
/// from before it has no line in its file, and keeps the shared workspace.
pub const GIT_SEPARATE: Toggle = Toggle {
    on: "--git=separate",
    on_short: "",
    off: "--git=shared",
    line: "git=separate",
    about_on: "work in the sandbox's own copy of your git repository",
    about_off: "work on git repositories in the shared workspace",
};

impl Setting {
    /// Its key in what a command says: `--test-simulators` is
    /// `test simulators`.
    pub fn word(&self) -> String {
        self.flag.trim_start_matches('-').replace('-', " ")
    }
}

impl Toggle {
    /// Its key in what a command says, and its value when it is `on` or
    /// off: `native` is `on` or `off`, `pbcopy` is `decline` or `default`.
    pub fn word(&self, on: bool) -> (String, String) {
        let flag = if on { self.on } else { self.off };
        let bare = self.on.trim_start_matches('-');
        match flag.trim_start_matches('-').split_once('=') {
            Some((key, value)) => (key.to_string(), value.to_string()),
            None if on => (bare.to_string(), "on".into()),
            None => (bare.to_string(), "off".into()),
        }
    }
}

/// Every toggle, in the order help and the file list them.
pub const TOGGLES: &[&Toggle] = &[&NATIVE, &PBCOPY_DECLINE, &AUDIT_OFF, &GIT_SEPARATE];

/// The toggle `flag` turns on (true) or off.
pub fn toggle_by_flag(flag: &str) -> Option<(&'static Toggle, bool)> {
    TOGGLES.iter().copied().find_map(|t| {
        if flag == t.on || (!t.on_short.is_empty() && flag == t.on_short) {
            Some((t, true))
        } else if flag == t.off {
            Some((t, false))
        } else {
            None
        }
    })
}

/// What a path a profile writes names: a directory, or the git repository
/// it is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteKind {
    Dir,
    Repo,
}

impl WriteKind {
    /// The option that adds one.
    pub fn flag(self) -> &'static str {
        match self {
            WriteKind::Dir => WRITE_DIR_FLAG,
            WriteKind::Repo => WRITE_REPO_FLAG,
        }
    }

    /// The option that takes one out.
    pub fn no_flag(self) -> &'static str {
        match self {
            WriteKind::Dir => NO_WRITE_DIR_FLAG,
            WriteKind::Repo => NO_WRITE_REPO_FLAG,
        }
    }

    fn key(self) -> &'static str {
        match self {
            WriteKind::Dir => WRITE_DIR_KEY,
            WriteKind::Repo => WRITE_REPO_KEY,
        }
    }

    /// The option of `profile add` and `profile set` that is `flag`, and
    /// whether it adds (true) or takes out.
    pub fn by_flag(flag: &str) -> Option<(WriteKind, bool)> {
        [WriteKind::Dir, WriteKind::Repo]
            .into_iter()
            .find_map(|k| match flag {
                f if f == k.flag() => Some((k, true)),
                f if f == k.no_flag() => Some((k, false)),
                _ => None,
            })
    }
}

/// A change to what the sessions of a profile write, as `profile set`
/// is given it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteChange {
    /// `--write-dir PATH` or `--write-repo PATH`.
    Add(WriteKind, String),
    /// `--no-write-dir PATH` or `--no-write-repo PATH`.
    Remove(WriteKind, String),
}

/// Why a profile cannot keep a path.
#[derive(Debug, PartialEq, Eq)]
enum BadPath {
    /// A line break, a tab, or a space at either end: the file is lines
    /// of trimmed values.
    Spaces,
    /// `..`, which would read as leaving the workspace.
    Parent,
}

/// `text` with `.` and repeated slashes taken out, or why it cannot be
/// kept.
fn normal_write_path(text: &str) -> Result<String, BadPath> {
    if text.chars().any(char::is_control) || text.trim() != text {
        return Err(BadPath::Spaces);
    }
    let path = Path::new(text);
    if path.components().any(|c| c == Component::ParentDir) {
        return Err(BadPath::Parent);
    }
    let parts: Vec<&str> = path
        .components()
        .filter_map(|c| match c {
            Component::Normal(p) => p.to_str(),
            _ => None,
        })
        .collect();
    let joined = parts.join("/");
    Ok(if path.is_absolute() {
        format!("/{joined}")
    } else {
        joined
    })
}

/// `text`, a path given to `flag`, as given; or the error that says why a
/// profile cannot keep it. Where it is, from the current directory, and
/// whether that is in the workspace, are for `Settings::change_writes`.
pub fn parse_write_path(flag: &str, text: &str, obelus: Obelus) -> Result<String, Error> {
    match normal_write_path(text) {
        Err(BadPath::Spaces) => Err(Error::new(
            format!("{flag} {text:?}: a profile keeps no path with a line break or tab in it, or a space at either end"),
            obelus,
        )),
        _ => Ok(text.to_string()),
    }
}

/// `path` with `.` and `..` worked out by name, as the shell's `cd -L`
/// does: links are not followed, so a path that has gone can still be
/// taken out of a profile. At session start the path is resolved again,
/// links and all, and checked.
fn by_name(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

/// A path as the file keeps it: relative, and as `normal_write_path`
/// leaves it.
fn kept_write_path(text: &str) -> bool {
    !text.is_empty() && !text.starts_with('/') && normal_write_path(text).is_ok_and(|p| p == text)
}

/// The setting whose flag is `flag`.
pub fn by_flag(flag: &str) -> Option<&'static Setting> {
    ALL.iter().copied().find(|s| s.flag == flag)
}

/// The value of `text` for `setting`, when it is a number in its range.
pub fn value_of(setting: &Setting, text: &str) -> Option<u32> {
    if text.starts_with('+') {
        return None;
    }
    text.parse::<u32>()
        .ok()
        .filter(|n| (setting.min..=setting.max).contains(n))
}

/// The value of `text` for `setting`, or None for `default`, or the error
/// that says its range.
pub fn parse_value(setting: &Setting, text: &str, obelus: Obelus) -> Result<Option<u32>, Error> {
    if text == DEFAULT_WORD {
        return Ok(None);
    }
    match value_of(setting, text) {
        Some(n) => Ok(Some(n)),
        None => Err(Error::new(
            format!(
                "{} must be a number from {} to {}, or {DEFAULT_WORD}, not '{text}'",
                setting.flag, setting.min, setting.max
            ),
            obelus,
        )),
    }
}

/// The settings a profile has: those the user set, each once.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
    set: Vec<(&'static Setting, u32)>,
    /// The browser `sv-browser` starts in its sessions; none unless the
    /// user set one.
    pub browser: Option<String>,
    /// `--write-dir`: directories its sessions write, relative to its
    /// workspace, each once, in the order given.
    pub write_dirs: Vec<String>,
    /// `--write-repo`: paths in the git repositories its sessions write,
    /// relative to its workspace.
    pub write_repos: Vec<String>,
    /// The toggles it has on, in the order of `TOGGLES`.
    on: Vec<&'static Toggle>,
    /// `--write-scope`: kept in the file only when it is not the default.
    pub scope: WriteScope,
}

impl Settings {
    /// Its value, or the default when the user has not set it.
    pub fn get(&self, setting: &Setting) -> Option<u32> {
        self.set
            .iter()
            .find(|(s, _)| *s == setting)
            .map_or(setting.default, |(_, v)| Some(*v))
    }

    /// Set it to `value`, or take it out for None.
    pub fn set(&mut self, setting: &'static Setting, value: Option<u32>) {
        let Some(value) = value else {
            self.set.retain(|(s, _)| *s != setting);
            return;
        };
        match self.set.iter_mut().find(|(s, _)| *s == setting) {
            Some(entry) => entry.1 = value,
            None => self.set.push((setting, value)),
        }
    }

    /// What was set, in the order of `ALL`.
    pub fn entries(&self) -> Vec<(&'static Setting, u32)> {
        ALL.iter()
            .filter_map(|s| self.set.iter().find(|(x, _)| x == s).copied())
            .collect()
    }

    /// The file's text.
    pub fn text(&self) -> String {
        let mut text: String = self
            .entries()
            .iter()
            .map(|(s, v)| format!("{}={v}\n", s.key))
            .collect();
        if let Some(b) = &self.browser {
            text.push_str(&format!("{BROWSER_KEY}={b}\n"));
        }
        for t in &self.on {
            text.push_str(&format!("{}\n", t.line));
        }
        if self.scope != WriteScope::default() {
            text.push_str(&format!("{WRITE_SCOPE_KEY}={}\n", self.scope.word()));
        }
        for kind in [WriteKind::Dir, WriteKind::Repo] {
            for path in self.writes(kind) {
                text.push_str(&format!("{}={path}\n", kind.key()));
            }
        }
        text
    }

    /// Whether it has `toggle` on.
    pub fn has(&self, toggle: &Toggle) -> bool {
        self.on.contains(&toggle)
    }

    /// Turn `toggle` on or off; whether it was on.
    pub fn turn(&mut self, toggle: &'static Toggle, on: bool) -> bool {
        let was = self.has(toggle);
        self.on.retain(|t| *t != toggle);
        if on {
            self.on.push(toggle);
            self.on.sort_by_key(|t| TOGGLES.iter().position(|x| x == t));
        }
        was
    }

    /// Turn `toggle` on or off; what to tell the user of it.
    pub fn change_toggle(&mut self, toggle: &'static Toggle, on: bool, old: bool) -> Said {
        let was = self.turn(toggle, on);
        let (key, _) = toggle.word(true);
        let word = |on| toggle.word(on).1;
        (key, changed(old.then(|| word(was)), word(on)))
    }

    /// Give it `scope`; what to tell the user of it.
    pub fn change_scope(&mut self, scope: WriteScope, old: bool) -> Said {
        let was = std::mem::replace(&mut self.scope, scope);
        (
            "write scope".into(),
            changed(
                old.then(|| was.word().to_string()),
                scope.word().to_string(),
            ),
        )
    }

    /// When it keeps paths of `--write-dir` or `--write-repo` that count
    /// for nothing, as it writes the whole workspace: what to say of them.
    pub fn unused_writes(&self, profile: &str) -> Option<Said> {
        let none = self.write_dirs.is_empty() && self.write_repos.is_empty();
        if none || self.scope != WriteScope::Workspace {
            return None;
        }
        Some((
            "unused".into(),
            Value::new()
                .plain(format!(
                    "{WRITE_DIR_FLAG} and {WRITE_REPO_FLAG} paths, until "
                ))
                .command(format!(
                    "sv2 profile set {profile} {}",
                    WriteScope::Project.option()
                )),
        ))
    }

    /// The paths of `kind` it has.
    pub fn writes(&self, kind: WriteKind) -> &Vec<String> {
        match kind {
            WriteKind::Dir => &self.write_dirs,
            WriteKind::Repo => &self.write_repos,
        }
    }

    fn writes_mut(&mut self, kind: WriteKind) -> &mut Vec<String> {
        match kind {
            WriteKind::Dir => &mut self.write_dirs,
            WriteKind::Repo => &mut self.write_repos,
        }
    }

    /// The options of `sv2 run` it gives its sessions, as they would be
    /// written, for `profile list`: `-` for none.
    pub fn options_summary(&self) -> String {
        let mut parts: Vec<String> = self.on.iter().map(|t| t.on.to_string()).collect();
        if self.scope != WriteScope::default() {
            parts.push(self.scope.option());
        }
        for kind in [WriteKind::Dir, WriteKind::Repo] {
            parts.extend(
                self.writes(kind)
                    .iter()
                    .map(|p| format!("{}={p}", kind.flag())),
            );
        }
        if parts.is_empty() {
            "-".into()
        } else {
            parts.join(" ")
        }
    }

    /// Make `change` to the writes of `profile`, whose workspace is
    /// `workspace`; what to tell the user of it, or why it cannot be made.
    /// A relative path is from `cwd`, the directory `profile set` ran in,
    /// as `sv2 run --write-dir` takes it; it is kept from the workspace's
    /// top, as sessions start anywhere in it.
    pub fn change_writes(
        &mut self,
        profile: &str,
        workspace: &str,
        cwd: Option<&Path>,
        change: &WriteChange,
    ) -> Result<Said, Error> {
        let (kind, given, adding) = match change {
            WriteChange::Add(kind, path) => (*kind, path, true),
            WriteChange::Remove(kind, path) => (*kind, path, false),
        };
        let flag = if adding { kind.flag() } else { kind.no_flag() };
        let full = match cwd {
            _ if Path::new(given).is_absolute() => by_name(Path::new(given)),
            Some(cwd) => by_name(&cwd.join(given)),
            None => {
                return Err(Error::new(
                    format!("{flag} {given}: cannot tell which directory sv2 was started in, to find the path from; give it in full"),
                    Obelus("unmoored astrolabe"),
                ))
            }
        };
        // Relative to the workspace, as the file keeps it.
        let path = match full.strip_prefix(workspace).ok().and_then(Path::to_str) {
            Some(rest) => rest.to_string(),
            None => {
                return Err(Error::new(
                    format!("{flag} {given}: {} is not in the workspace of profile '{profile}' ({workspace}), and a session writes only in its workspace. Name a path in it", full.display()),
                    Obelus("wayward signpost"),
                ))
            }
        };
        if path.is_empty() {
            let instead = if adding {
                WriteScope::Workspace
            } else {
                WriteScope::Project
            };
            return Err(Error::new(
                format!("{flag} {given} names the whole workspace of profile '{profile}': use {} instead", instead.option()),
                Obelus("grandiose hatstand"),
            ));
        }
        let list = self.writes_mut(kind);
        let had = list.contains(&path);
        let key = match kind {
            WriteKind::Dir => "write dir",
            WriteKind::Repo => "write repo",
        };
        let shown = Value::new().path(format!("{workspace}/{path}"));
        if adding {
            if had {
                return Ok((key.into(), shown.dim(" (unchanged)")));
            }
            list.push(path.clone());
            return Ok((key.into(), shown.plain(" added")));
        }
        if !had {
            let kept = if list.is_empty() {
                "none".to_string()
            } else {
                list.join(", ")
            };
            return Err(Error::new(
                format!("profile '{profile}' has no {} {path} to take out (a relative path is from the current directory); its {} paths, from the top of its workspace: {kept}", kind.flag(), kind.flag()),
                Obelus("phantom coatrack"),
            ));
        }
        list.retain(|p| *p != path);
        Ok((key.into(), shown.plain(" removed")))
    }

    /// The file read back. A line that is not a known key with a value in
    /// range is left out, said in `skipped`: a file of a later sv2 may have
    /// settings this one does not know.
    pub fn parse(text: &str) -> (Settings, Vec<String>) {
        let mut out = Settings::default();
        let mut skipped = Vec::new();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let pair = line.split_once('=').map(|(k, v)| (k.trim(), v.trim()));
            if let Some((BROWSER_KEY, value)) = pair {
                if crate::agent::valid_agent_name(value) {
                    out.browser = Some(value.to_string());
                    continue;
                }
            }
            match pair {
                Some((WRITE_SCOPE_KEY, word)) => {
                    if let Some(scope) = WriteScope::ALL.into_iter().find(|s| s.word() == word) {
                        out.scope = scope;
                        continue;
                    }
                }
                // Written by a build of main before --write-scope: the
                // whole workspace, which is the default now.
                _ if line == LEGACY_WRITE_WORKSPACE_LINE => continue,
                _ => {}
            }
            if let Some(t) = TOGGLES
                .iter()
                .copied()
                .find(|t| pair.is_some_and(|(k, v)| t.line.split_once('=') == Some((k, v))))
            {
                out.turn(t, true);
                continue;
            }
            let write = [WriteKind::Dir, WriteKind::Repo]
                .into_iter()
                .find(|k| pair.is_some_and(|(key, _)| key == k.key()));
            if let (Some(kind), Some((_, value))) = (write, pair) {
                if kept_write_path(value) {
                    let list = out.writes_mut(kind);
                    if !list.iter().any(|p| p == value) {
                        list.push(value.to_string());
                    }
                    continue;
                }
            }
            let parsed = line.split_once('=').and_then(|(key, value)| {
                let s = ALL.iter().copied().find(|s| s.key == key.trim())?;
                let v = value_of(s, value.trim())?;
                Some((s, v))
            });
            match parsed {
                Some((s, v)) => out.set(s, Some(v)),
                None => skipped.push(line.to_string()),
            }
        }
        (out, skipped)
    }
}

/// Where the settings of `profile` are kept, under the host user's home.
fn file_in(home: &Path, profile: &str) -> PathBuf {
    home.join(".local/state/sandvault2/settings").join(profile)
}

/// The settings of `profile`: none set when there is no file.
pub fn load_from(home: &Path, profile: &str) -> Result<Settings, Error> {
    let path = file_in(home, profile);
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            let (settings, skipped) = Settings::parse(&text);
            for line in skipped {
                crate::warn(&Error::new(
                    format!(
                        "{}: '{line}' is not a setting this sv2 knows; left out",
                        path.display()
                    ),
                    Obelus("puzzled weathervane"),
                ));
            }
            Ok(settings)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(e) => Err(Error::new(
            format!("cannot read {}: {e}", path.display()),
            Obelus("dusty harpsichord"),
        )),
    }
}

/// Write the settings of `profile`: a temp file of a name of its own, then
/// a rename, so that a session that starts meanwhile reads the old or the
/// new, never half.
pub fn save_in(home: &Path, profile: &str, settings: &Settings) -> Result<(), Error> {
    let path = file_in(home, profile);
    let dir = path.parent().unwrap_or(home);
    let tmp = dir.join(format!(".{profile}.{}", std::process::id()));
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        std::fs::write(&tmp, settings.text())?;
        std::fs::rename(&tmp, &path)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        Error::new(
            format!("cannot write {}: {e}", path.display()),
            Obelus("tangled clothesline"),
        )
    })
}

/// The settings of the caller's `profile`.
pub fn load(profile: &str) -> Result<Settings, Error> {
    match crate::passwd_home() {
        Some(home) => load_from(&home, profile),
        None => Ok(Settings::default()),
    }
}

/// For `sv2 profile remove`: its settings go with it.
pub fn forget_profile(profile: &str) {
    if !sv2_common::valid_profile(profile) {
        return;
    }
    if let Some(home) = crate::passwd_home() {
        let _ = std::fs::remove_file(file_in(&home, profile));
    }
}

/// What `profile add` and `profile set` change in the settings file.
#[derive(Debug, Default)]
pub struct Changes {
    /// Numeric settings, each with its value; None takes it out.
    pub settings: Vec<(&'static Setting, Option<u32>)>,
    /// None: leave it; Some(None): take it out.
    pub browser: Option<Option<String>>,
    /// Toggles turned on (true) or off.
    pub toggles: Vec<(&'static Toggle, bool)>,
    /// None: leave it.
    pub scope: Option<WriteScope>,
    /// Paths added or taken out, in the order given.
    pub writes: Vec<WriteChange>,
}

impl Changes {
    /// Whether it changes nothing.
    pub fn is_empty(&self) -> bool {
        self.settings.is_empty()
            && self.browser.is_none()
            && self.toggles.is_empty()
            && self.scope.is_none()
            && self.writes.is_empty()
    }
}

/// Make `c`, in the order given, on the caller's `profile`, whose
/// workspace is `workspace`, keeping what else it had; what it has now, as
/// fields of what `profile add` or `profile set` says. With `old`, a change
/// shows what it was before (`set`); a new profile had nothing before
/// (`add`). A relative path of its writes is from `cwd`. Nothing is written
/// when a change cannot be made.
pub fn apply(
    profile: &str,
    workspace: &str,
    cwd: Option<&Path>,
    c: &Changes,
    old: bool,
) -> Result<Vec<Said>, Error> {
    let Changes {
        settings: changes,
        browser,
        toggles,
        scope,
        writes,
    } = c;
    let (browser, scope) = (browser.as_ref(), *scope);
    let home = crate::passwd_home().ok_or_else(|| {
        Error::new(
            "cannot find your home directory in the account record",
            Obelus("homeless tumbleweed"),
        )
    })?;
    let mut settings = load_from(&home, profile)?;
    let mut said: Vec<Said> = Vec::new();
    for (s, v) in changes {
        let was = settings.get(s);
        settings.set(s, *v);
        said.push((
            s.word(),
            changed(
                old.then(|| shown_number(was)),
                shown_number(settings.get(s)),
            ),
        ));
    }
    if let Some(b) = browser {
        let was = std::mem::replace(&mut settings.browser, b.clone());
        let word = |b: Option<String>| b.unwrap_or_else(|| "none".into());
        said.push((
            "browser".into(),
            changed(old.then(|| word(was)), word(b.clone())),
        ));
    }
    said.extend(
        toggles
            .iter()
            .map(|(t, on)| settings.change_toggle(t, *on, old)),
    );
    if let Some(scope) = scope {
        said.push(settings.change_scope(scope, old));
    }
    for w in writes {
        said.push(settings.change_writes(profile, workspace, cwd, w)?);
    }
    let added = writes.iter().any(|w| matches!(w, WriteChange::Add(..)));
    if added || scope.is_some() {
        said.extend(settings.unused_writes(profile));
    }
    save_in(&home, profile, &settings)?;
    Ok(said)
}

/// What a command says of one setting: its key and value.
pub type Said = (String, Value);

/// The value of a setting that was `old` (when it is to be shown) and is
/// `new`: `old → new`, dim before the arrow, or `new (unchanged)`.
fn changed(old: Option<String>, new: String) -> Value {
    match old {
        Some(old) if old == new => Value::new().name(new).dim(" (unchanged)"),
        Some(old) => Value::new().dim(format!("{old} →")).plain(" ").name(new),
        None => Value::new().name(new),
    }
}

/// A number of a setting, or `none`.
fn shown_number(v: Option<u32>) -> String {
    v.map_or_else(|| "none".into(), |v| v.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_values() {
        let s = Settings::default();
        assert_eq!(s.get(&SIMULATORS), Some(1));
        assert_eq!(s.get(&TEST_SIMULATORS), None);
        assert_eq!(s.text(), "");
        let mut s = s;
        s.set(&TEST_SIMULATORS, Some(1));
        s.set(&SIMULATORS, Some(3));
        s.set(&SIMULATORS, Some(2));
        assert_eq!(s.get(&SIMULATORS), Some(2));
        assert_eq!(s.get(&TEST_SIMULATORS), Some(1));
        // In the order of ALL, whatever the order they were set in.
        assert_eq!(s.text(), "simulators=2\ntest-simulators=1\n");
        // default: out of the file, and the default again.
        s.set(&TEST_SIMULATORS, None);
        assert_eq!(s.get(&TEST_SIMULATORS), None);
        s.set(&SIMULATORS, None);
        assert_eq!(s.get(&SIMULATORS), Some(1));
        assert_eq!(s.text(), "");
    }

    /// A field as it reads without color.
    fn shown((key, value): Said) -> String {
        format!("{key}: {}", value.to_plain())
    }

    #[test]
    fn a_change_shows_what_it_was_or_that_it_is_unchanged() {
        assert_eq!(changed(None, "2".into()).to_plain(), "2");
        assert_eq!(changed(Some("1".into()), "2".into()).to_plain(), "1 → 2");
        assert_eq!(
            changed(Some("2".into()), "2".into()).to_plain(),
            "2 (unchanged)"
        );
        assert_eq!(TEST_SIMULATORS.word(), "test simulators");
        assert_eq!(shown_number(None), "none");
        assert_eq!(NATIVE.word(true), ("native".into(), "on".into()));
        assert_eq!(NATIVE.word(false), ("native".into(), "off".into()));
        assert_eq!(
            PBCOPY_DECLINE.word(true),
            ("pbcopy".into(), "decline".into())
        );
        assert_eq!(
            PBCOPY_DECLINE.word(false),
            ("pbcopy".into(), "default".into())
        );
    }

    #[test]
    fn values_are_checked() {
        let ok = |t: &str| value_of(&SIMULATORS, t);
        assert_eq!(ok("1"), Some(1));
        assert_eq!(ok("16"), Some(16));
        for bad in ["0", "17", "-1", "+2", "two", "", " 2", "2.0"] {
            assert_eq!(ok(bad), None, "{bad:?}");
        }
        let o = Obelus("tested obelus");
        let e = parse_value(&SIMULATORS, "0", o).unwrap_err();
        assert_eq!(
            e.message(),
            "--simulators must be a number from 1 to 16, or default, not '0'"
        );
        assert_eq!(parse_value(&TEST_SIMULATORS, "1", o), Ok(Some(1)));
        assert_eq!(parse_value(&TEST_SIMULATORS, "default", o), Ok(None));
        assert!(parse_value(&TEST_SIMULATORS, "Default", o).is_err());
        assert!(parse_value(&TEST_SIMULATORS, "0", o).is_err());
    }

    #[test]
    fn the_file_reads_back_and_skips_what_it_does_not_know() {
        let (s, skipped) = Settings::parse("simulators=4\ntest-simulators=1\n");
        assert_eq!(s.get(&SIMULATORS), Some(4));
        assert_eq!(s.get(&TEST_SIMULATORS), Some(1));
        assert!(skipped.is_empty());
        let (s, skipped) =
            Settings::parse("later=2\n\nsimulators = 99\nsimulators=2\ntest-simulators=0\n");
        assert_eq!(s.get(&SIMULATORS), Some(2));
        assert_eq!(s.get(&TEST_SIMULATORS), None);
        assert_eq!(skipped, ["later=2", "simulators = 99", "test-simulators=0"]);
    }

    #[test]
    fn saved_and_loaded_in_a_home() {
        let home = std::env::temp_dir().join(format!("sv2-settings-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        assert_eq!(load_from(&home, "work").unwrap(), Settings::default());
        let mut s = Settings::default();
        s.set(&SIMULATORS, Some(2));
        s.set(&TEST_SIMULATORS, Some(1));
        save_in(&home, "work", &s).unwrap();
        assert_eq!(load_from(&home, "work").unwrap(), s);
        assert_eq!(load_from(&home, "other").unwrap().get(&SIMULATORS), Some(1));
        // Taken out again: the file no longer has it.
        s.set(&TEST_SIMULATORS, None);
        save_in(&home, "work", &s).unwrap();
        let back = load_from(&home, "work").unwrap();
        assert_eq!(back.get(&TEST_SIMULATORS), None);
        assert_eq!(back.get(&SIMULATORS), Some(2));
        // No temp file is left beside it.
        let names: Vec<_> = std::fs::read_dir(home.join(".local/state/sandvault2/settings"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["work"]);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn the_browser_is_kept_by_name() {
        let mut s = Settings::default();
        assert_eq!(s.browser, None);
        s.set(&SIMULATORS, Some(2));
        s.browser = Some("moli-lite".into());
        assert_eq!(s.text(), "simulators=2\nbrowser=moli-lite\n");
        let (back, skipped) = Settings::parse(&s.text());
        assert_eq!(back, s);
        assert!(skipped.is_empty());
        // A name that is not one is not read.
        let (back, skipped) = Settings::parse("browser=../x\nbrowser=\n");
        assert_eq!(back.browser, None);
        assert_eq!(skipped, ["browser=../x", "browser="]);
        let o = Obelus("rehearsed obelus");
        assert_eq!(parse_browser("chrome", o), Ok(Some("chrome".into())));
        assert_eq!(parse_browser("none", o), Ok(None));
        for bad in ["", "Chrome", "../x", "a b"] {
            let e = parse_browser(bad, o).unwrap_err();
            assert!(e.message().contains("is not a browser's name"), "{bad:?}");
        }
    }

    #[test]
    fn toggles_and_writes_are_kept_in_the_file() {
        let mut s = Settings::default();
        assert_eq!(s.options_summary(), "-");
        s.browser = Some("chrome".into());
        // Out of order: the file keeps the order of TOGGLES.
        assert!(!s.turn(&PBCOPY_DECLINE, true));
        assert!(!s.turn(&NATIVE, true));
        assert!(s.turn(&NATIVE, false));
        s.scope = WriteScope::Project;
        s.write_dirs = vec!["lib".into(), "my lib/a".into()];
        s.write_repos = vec!["tools".into()];
        let text = "browser=chrome\npbcopy=decline\nwrite-scope=project\nwrite-dir=lib\nwrite-dir=my lib/a\nwrite-repo=tools\n";
        assert_eq!(s.text(), text);
        assert_eq!(
            s.options_summary(),
            "--pbcopy=decline --write-scope=project --write-dir=lib --write-dir=my lib/a --write-repo=tools"
        );
        let (back, skipped) = Settings::parse(text);
        assert_eq!(back, s);
        assert!(skipped.is_empty());
        assert!(back.has(&PBCOPY_DECLINE) && !back.has(&NATIVE));
        assert_eq!(back.scope, WriteScope::Project);
        // What it does not keep is not read: a path in full, with '..',
        // empty, or not as the file writes it; a toggle with another value.
        let (back, skipped) = Settings::parse(
            "write-dir=/Users/x\nwrite-dir=../up\nwrite-dir=\nwrite-repo=a//b\nwrite-dir=./a\nnative=no\npbcopy=yes\nwrite-dir=ok\nwrite-dir=ok\nnative = yes\n",
        );
        assert_eq!(back.write_dirs, ["ok"]);
        assert!(back.write_repos.is_empty());
        assert!(back.has(&NATIVE));
        assert_eq!(
            skipped,
            [
                "write-dir=/Users/x",
                "write-dir=../up",
                "write-dir=",
                "write-repo=a//b",
                "write-dir=./a",
                "native=no",
                "pbcopy=yes",
            ]
        );
    }

    #[test]
    fn paths_a_profile_keeps() {
        let o = Obelus("drilled marionette");
        let ok = |t: &str| parse_write_path("--write-dir", t, o);
        // As given: the current directory and the workspace decide later.
        for given in ["lib", "./a//b/../c/", "/Users/x/", ".", "..", "my lib"] {
            assert_eq!(ok(given), Ok(given.into()));
        }
        for bad in [" a", "a ", "a\nb", "a\tb"] {
            assert_eq!(
                ok(bad).map_err(|e| e.obelus()),
                Err("drilled marionette"),
                "{bad:?}"
            );
        }
        assert_eq!(
            by_name(Path::new("/w/a/./b/../../c//d/")),
            PathBuf::from("/w/c/d")
        );
        assert_eq!(by_name(Path::new("/w/../../x")), PathBuf::from("/x"));
    }

    #[test]
    fn writes_change_in_the_workspace() {
        use WriteChange::*;
        let ws = "/Users/sandvault/pat/work";
        let app = format!("{ws}/app/src");
        let mut s = Settings::default();
        let mut change = |cwd: &str, c: WriteChange| {
            s.change_writes("work", ws, Some(Path::new(cwd)), &c)
                .map(shown)
                .map_err(|e| e.obelus())
        };
        // Relative: from the directory profile set ran in; kept from the
        // workspace's top.
        assert_eq!(
            change(&app, Add(WriteKind::Dir, "../../lib".into())),
            Ok("write dir: /Users/sandvault/pat/work/lib added".into())
        );
        // The same one, given from the top, in full, or another way.
        for (cwd, given) in [
            (ws.to_string(), "lib".to_string()),
            (app.clone(), format!("{ws}/lib")),
            (app.clone(), "./../.././lib/".to_string()),
        ] {
            assert_eq!(
                change(&cwd, Add(WriteKind::Dir, given.clone())),
                Ok("write dir: /Users/sandvault/pat/work/lib (unchanged)".into()),
                "{cwd} {given}"
            );
        }
        assert_eq!(
            change(&app, Add(WriteKind::Repo, ".".into())),
            Ok("write repo: /Users/sandvault/pat/work/app/src added".into())
        );
        // Outside the workspace, beside it with a name it starts, or from
        // a directory outside it.
        for (cwd, outside) in [
            (ws, "/Users/sandvault/pat/other"),
            (ws, "/Users/sandvault/pat/work2/x"),
            (ws, "/tmp"),
            (ws, ".."),
            (&app[..], "../../../work2"),
            ("/tmp", "lib"),
        ] {
            assert_eq!(
                change(cwd, Add(WriteKind::Dir, outside.into())),
                Err("wayward signpost"),
                "{cwd} {outside}"
            );
        }
        // The workspace itself.
        assert_eq!(
            change(&app, Add(WriteKind::Dir, ws.into())),
            Err("grandiose hatstand")
        );
        assert_eq!(
            change(ws, Add(WriteKind::Repo, ".".into())),
            Err("grandiose hatstand")
        );
        assert_eq!(
            change(&app, Remove(WriteKind::Dir, "../..".into())),
            Err("grandiose hatstand")
        );
        // Taken out: only one it has, of its kind, found the same way.
        assert_eq!(
            change(ws, Remove(WriteKind::Repo, "lib".into())),
            Err("phantom coatrack")
        );
        assert_eq!(
            change(&app, Remove(WriteKind::Dir, "lib".into())),
            Err("phantom coatrack")
        );
        assert_eq!(
            change(&app, Remove(WriteKind::Dir, "../../lib".into())),
            Ok("write dir: /Users/sandvault/pat/work/lib removed".into())
        );
        assert!(s.write_dirs.is_empty());
        assert_eq!(s.write_repos, ["app/src"]);
        let e = s
            .change_writes(
                "work",
                ws,
                Some(Path::new(ws)),
                &Remove(WriteKind::Repo, "x".into()),
            )
            .unwrap_err();
        assert_eq!(
            e.message(),
            "profile 'work' has no --write-repo x to take out (a relative path is from the current directory); its --write-repo paths, from the top of its workspace: app/src"
        );
        // Without a current directory, only a path in full.
        let none = |s: &mut Settings, given: &str| {
            s.change_writes("work", ws, None, &Add(WriteKind::Dir, given.into()))
                .map_err(|e| e.obelus())
        };
        assert_eq!(none(&mut s, "lib"), Err("unmoored astrolabe"));
        assert!(none(&mut s, &format!("{ws}/lib")).is_ok());
    }

    #[test]
    fn toggles_turn_on_and_off() {
        let mut s = Settings::default();
        assert_eq!(
            shown(s.change_toggle(&NATIVE, true, true)),
            "native: off → on"
        );
        assert_eq!(
            shown(s.change_toggle(&NATIVE, true, true)),
            "native: on (unchanged)"
        );
        assert_eq!(
            shown(s.change_toggle(&NATIVE, false, true)),
            "native: on → off"
        );
        assert_eq!(shown(s.change_toggle(&NATIVE, false, false)), "native: off");
        assert_eq!(toggle_by_flag("-D"), Some((&PBCOPY_DECLINE, true)));
        assert_eq!(
            toggle_by_flag("--pbcopy=decline"),
            Some((&PBCOPY_DECLINE, true))
        );
        assert_eq!(
            toggle_by_flag("--pbcopy=default"),
            Some((&PBCOPY_DECLINE, false))
        );
        for no in [
            "",
            "--pbcopy",
            "--native=yes",
            "-d",
            "--write-dir",
            "--write-workspace",
            "--no-write-workspace",
            "--write-scope=project",
        ] {
            assert_eq!(toggle_by_flag(no), None, "{no:?}");
        }
        assert_eq!(
            WriteKind::by_flag("--no-write-repo"),
            Some((WriteKind::Repo, false))
        );
        assert_eq!(
            WriteKind::by_flag("--write-dir"),
            Some((WriteKind::Dir, true))
        );
        assert_eq!(WriteKind::by_flag("--write-workspace"), None);
    }

    #[test]
    fn the_recorder_is_on_unless_a_profile_keeps_audit_off() {
        // On by default: the absence of a line.
        let mut s = Settings::default();
        assert!(!s.has(&AUDIT_OFF));
        assert_eq!(
            AUDIT_OFF.word(true),
            ("audit-recorder".into(), "off".into())
        );
        assert_eq!(
            AUDIT_OFF.word(false),
            ("audit-recorder".into(), "on".into())
        );
        assert_eq!(
            toggle_by_flag("--audit-recorder=off"),
            Some((&AUDIT_OFF, true))
        );
        assert_eq!(
            toggle_by_flag("--audit-recorder=on"),
            Some((&AUDIT_OFF, false))
        );
        for no in [
            "--audit-recorder",
            "--audit-recorder=",
            "--audit-recorder=no",
            "--no-audit-recorder",
            "-A",
        ] {
            assert_eq!(toggle_by_flag(no), None, "{no:?}");
        }
        assert_eq!(
            shown(s.change_toggle(&AUDIT_OFF, true, true)),
            "audit-recorder: on → off"
        );
        // Kept as one line, after the toggles before it in TOGGLES.
        s.turn(&NATIVE, true);
        assert_eq!(s.text(), "native=yes\naudit-recorder=off\n");
        assert_eq!(s.options_summary(), "--native --audit-recorder=off");
        let (back, skipped) =
            Settings::parse("audit-recorder=off\naudit-recorder=on\naudit-recorder=no\n");
        assert!(back.has(&AUDIT_OFF));
        assert_eq!(skipped, ["audit-recorder=on", "audit-recorder=no"]);
        assert_eq!(
            shown(s.change_toggle(&AUDIT_OFF, false, true)),
            "audit-recorder: off → on"
        );
        assert_eq!(s.text(), "native=yes\n");
    }

    #[test]
    fn the_write_scope_is_the_workspace_unless_kept() {
        // No file, an empty one, or one from before --write-scope: the
        // whole workspace, and nothing said of it.
        assert_eq!(Settings::default().scope, WriteScope::Workspace);
        for old in [
            "",
            "simulators=2\n",
            "write-workspace=yes\nnative=yes\n",
            "write-scope=workspace\n",
        ] {
            let (s, skipped) = Settings::parse(old);
            assert_eq!(s.scope, WriteScope::Workspace, "{old:?}");
            assert!(skipped.is_empty(), "{old:?}");
            assert!(!s.text().contains("write-"), "{old:?}");
            assert!(!s.options_summary().contains("--write-scope"), "{old:?}");
        }
        let (s, skipped) = Settings::parse("write-scope=project\n");
        assert_eq!(s.scope, WriteScope::Project);
        assert!(skipped.is_empty());
        assert_eq!(s.text(), "write-scope=project\n");
        assert_eq!(s.options_summary(), "--write-scope=project");
        // A scope this sv2 does not know is left out, and said.
        let (s, skipped) =
            Settings::parse("write-scope=repo\nwrite-workspace=no\nwrite-scope = project\n");
        assert_eq!(s.scope, WriteScope::Project);
        assert_eq!(skipped, ["write-scope=repo", "write-workspace=no"]);
    }

    #[test]
    fn the_write_scope_changes() {
        let mut s = Settings::default();
        assert_eq!(
            shown(s.change_scope(WriteScope::Workspace, true)),
            "write scope: workspace (unchanged)"
        );
        assert_eq!(
            shown(s.change_scope(WriteScope::Project, true)),
            "write scope: workspace → project"
        );
        assert_eq!(s.text(), "write-scope=project\n");
        assert_eq!(s.unused_writes("work"), None);
        s.write_dirs = vec!["lib".into()];
        assert_eq!(s.unused_writes("work"), None);
        assert_eq!(
            shown(s.change_scope(WriteScope::Workspace, false)),
            "write scope: workspace"
        );
        // Back to the default: nothing of it kept, the paths are.
        assert_eq!(s.text(), "write-dir=lib\n");
        assert_eq!(
            s.unused_writes("work").map(shown).as_deref(),
            Some("unused: --write-dir and --write-repo paths, until `sv2 profile set work --write-scope=project`")
        );
    }

    #[test]
    fn write_scope_words() {
        let o = Obelus("surveyed obelus");
        let scope =
            |a: &str| parse_write_scope(a, o).map(|r| r.map_err(|e| e.message().to_string()));
        assert_eq!(
            scope("--write-scope=workspace"),
            Some(Ok(WriteScope::Workspace))
        );
        assert_eq!(
            scope("--write-scope=project"),
            Some(Ok(WriteScope::Project))
        );
        assert_eq!(scope("--write-scoped"), None);
        assert_eq!(scope("--write-dir=x"), None);
        assert_eq!(
            scope("--write-scope"),
            Some(Err("--write-scope takes its scope after '=': --write-scope=workspace or --write-scope=project".into()))
        );
        for bad in ["", "Project", "repo", "workspace "] {
            assert_eq!(
                scope(&format!("--write-scope={bad}")),
                Some(Err(format!("unknown write scope '{bad}': use --write-scope=workspace or --write-scope=project"))),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn flags_are_found() {
        assert_eq!(by_flag("--simulators"), Some(&SIMULATORS));
        assert_eq!(by_flag("--test-simulators"), Some(&TEST_SIMULATORS));
        assert_eq!(by_flag("--policy"), None);
        for s in ALL {
            assert!(s.flag.starts_with("--") && s.min <= s.max);
            assert!(s.default.is_none_or(|d| s.min <= d && d <= s.max));
        }
    }
}

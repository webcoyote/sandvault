//! A profile's settings: numbers the user gives a profile with
//! `sv2 profile set NAME --FLAG=N` (or `profile add`), its browser
//! (`--browser=BROWSER`), what its sessions write besides their default
//! (`--write-dir`, `--write-repo`, `--write-workspace`), and options of
//! `sv2 run` kept on (`--native`, `--pbcopy=decline`), which sessions of
//! the profile are given.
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
//! kept relative to the profile's workspace, as a session starts in any
//! directory of it: one given in full is made relative, and one outside
//! the workspace is refused.
//!
//! An option a profile keeps on or off is a `Toggle`, one entry of
//! `TOGGLES`: `--write-workspace` (off: `--no-write-workspace`), `--native`
//! (`--no-native`) and `--pbcopy=decline` or `-D` (`--pbcopy=default`).
//! As with the writes, a session has it when the profile or its command
//! line gives it: the command line cannot turn off what the profile keeps.

use std::path::{Component, Path, PathBuf};

use sv2_common::{Error, Obelus};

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
    /// For help and `apply`, after "sessions started from now on": what
    /// they do when it is on, and when it is off.
    pub about_on: &'static str,
    pub about_off: &'static str,
}

/// `--write-workspace`: its sessions write the whole workspace.
pub const WRITE_WORKSPACE: Toggle = Toggle {
    on: "--write-workspace",
    on_short: "",
    off: "--no-write-workspace",
    line: "write-workspace=yes",
    about_on: "write the whole workspace",
    about_off: "write the git repository they start in, or the directory when it is in none",
};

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

/// Every toggle, in the order help and the file list them.
pub const TOGGLES: &[&Toggle] = &[&WRITE_WORKSPACE, &NATIVE, &PBCOPY_DECLINE];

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

/// `text`, a path given to `flag`, with `.` and repeated slashes taken out;
/// or the error that says why a profile cannot keep it. Whether it is in
/// the workspace is for `Settings::change_writes`, which knows which.
pub fn parse_write_path(flag: &str, text: &str, obelus: Obelus) -> Result<String, Error> {
    normal_write_path(text).map_err(|why| {
        let message = match why {
            BadPath::Spaces => format!("{flag} {text:?}: a profile keeps no path with a line break or tab in it, or a space at either end"),
            BadPath::Parent => format!("{flag} {text}: a profile keeps no path with '..' in it; name the directory from the top of the workspace, or in full"),
        };
        Error::new(message, obelus)
    })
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

    /// Turn `toggle` on or off for `profile`; what to tell the user of it.
    pub fn change_toggle(&mut self, profile: &str, toggle: &'static Toggle, on: bool) -> String {
        let was = self.turn(toggle, on);
        let Toggle {
            on: flag,
            about_on,
            about_off,
            ..
        } = toggle;
        match (was, on) {
            (true, true) => format!("profile '{profile}' already has {flag}"),
            (false, false) => format!("profile '{profile}' does not have {flag}"),
            (false, true) => format!("profile '{profile}' now has {flag}: sessions started from now on {about_on}"),
            (true, false) => format!("profile '{profile}' no longer has {flag}: sessions started from now on {about_off}, unless told to with {flag}"),
        }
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
    pub fn change_writes(
        &mut self,
        profile: &str,
        workspace: &str,
        change: &WriteChange,
    ) -> Result<String, Error> {
        let (kind, given, adding) = match change {
            WriteChange::Add(kind, path) => (*kind, path, true),
            WriteChange::Remove(kind, path) => (*kind, path, false),
        };
        let flag = if adding { kind.flag() } else { kind.no_flag() };
        // Relative to the workspace, as the file keeps it.
        let path = match Path::new(given).strip_prefix(workspace) {
            Ok(rest) if Path::new(given).is_absolute() => rest.to_str().unwrap_or("").to_string(),
            Err(_) if Path::new(given).is_absolute() => {
                return Err(Error::new(
                    format!("{flag} {given}: that is not in the workspace of profile '{profile}' ({workspace}), and a session writes only in its workspace. Name a path in it, from its top or in full"),
                    Obelus("wayward signpost"),
                ))
            }
            _ => given.clone(),
        };
        if path.is_empty() {
            return Err(Error::new(
                format!("{flag} {given} names the whole workspace of profile '{profile}': use {} instead", if adding { WRITE_WORKSPACE.on } else { WRITE_WORKSPACE.off }),
                Obelus("grandiose hatstand"),
            ));
        }
        let list = self.writes_mut(kind);
        let had = list.contains(&path);
        if adding {
            if had {
                return Ok(format!("profile '{profile}' already has {flag} {path}"));
            }
            list.push(path.clone());
            let what = match kind {
                WriteKind::Dir => format!("{workspace}/{path}"),
                WriteKind::Repo => format!("the git repository of {workspace}/{path}"),
            };
            return Ok(format!("profile '{profile}' now has {flag} {path}: sessions started from now on also write {what}"));
        }
        if !had {
            let kept = if list.is_empty() {
                "none".to_string()
            } else {
                list.join(", ")
            };
            return Err(Error::new(
                format!("profile '{profile}' has no {} {path} to take out; its {} paths, from the top of its workspace: {kept}", kind.flag(), kind.flag()),
                Obelus("phantom coatrack"),
            ));
        }
        list.retain(|p| *p != path);
        Ok(format!("profile '{profile}' no longer has {} {path}: sessions started from now on do not write it, unless told to", kind.flag()))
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

/// Set `changes`, `browser` (None: leave it; Some(None): take it out),
/// `toggles` and `writes`, in the order given, on the caller's `profile`, whose workspace
/// is `workspace`, keeping what else it had, and say what it has now. None
/// takes a setting out. Nothing is written when a change cannot be made.
pub fn apply(
    profile: &str,
    workspace: &str,
    changes: &[(&'static Setting, Option<u32>)],
    browser: Option<&Option<String>>,
    toggles: &[(&'static Toggle, bool)],
    writes: &[WriteChange],
) -> Result<(), Error> {
    let home = crate::passwd_home().ok_or_else(|| {
        Error::new(
            "cannot find your home directory in the account record",
            Obelus("homeless tumbleweed"),
        )
    })?;
    let mut settings = load_from(&home, profile)?;
    for (s, v) in changes {
        settings.set(s, *v);
    }
    if let Some(b) = browser {
        settings.browser.clone_from(b);
    }
    let mut said: Vec<String> = toggles
        .iter()
        .map(|(t, on)| settings.change_toggle(profile, t, *on))
        .collect();
    for w in writes {
        said.push(settings.change_writes(profile, workspace, w)?);
    }
    save_in(&home, profile, &settings)?;
    for (s, v) in changes {
        eprintln!("sv2: profile '{profile}' now has {}", described(s, *v));
    }
    if let Some(b) = browser {
        eprintln!(
            "sv2: profile '{profile}' now has {}",
            described_browser(b.as_deref())
        );
    }
    for line in said {
        eprintln!("sv2: {line}");
    }
    Ok(())
}

/// What `apply` says of the browser being `name`.
fn described_browser(name: Option<&str>) -> String {
    match name {
        Some(b) => format!("{BROWSER_FLAG}={b}: in sessions started from now on, sv-browser run COMMAND starts {b} for COMMAND"),
        None => format!("no {BROWSER_FLAG}: sessions started from now on have no browser"),
    }
}

/// What `apply` says of a setting being `value`.
fn described(s: &Setting, value: Option<u32>) -> String {
    match value.or(s.default) {
        Some(v) => format!(
            "{}={v}{}: {}; sessions started from now on have it",
            s.flag,
            if value.is_none() {
                " (the default)"
            } else {
                ""
            },
            s.about
        ),
        None => format!(
            "no {}: {}; sessions started from now on are left to the default",
            s.flag, s.about
        ),
    }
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

    #[test]
    fn what_apply_says() {
        assert_eq!(
            described(&TEST_SIMULATORS, Some(1)),
            "--test-simulators=1: simulators per xcodebuild test run; sessions started from now on have it"
        );
        assert_eq!(
            described(&TEST_SIMULATORS, None),
            "no --test-simulators: simulators per xcodebuild test run; sessions started from now on are left to the default"
        );
        assert!(described(&SIMULATORS, None).starts_with("--simulators=1 (the default): "));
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
        assert_eq!(
            described_browser(Some("chrome")),
            "--browser=chrome: in sessions started from now on, sv-browser run COMMAND starts chrome for COMMAND"
        );
        assert_eq!(
            described_browser(None),
            "no --browser: sessions started from now on have no browser"
        );
    }

    #[test]
    fn toggles_and_writes_are_kept_in_the_file() {
        let mut s = Settings::default();
        assert_eq!(s.options_summary(), "-");
        s.browser = Some("chrome".into());
        // Out of order: the file keeps the order of TOGGLES.
        assert!(!s.turn(&PBCOPY_DECLINE, true));
        assert!(!s.turn(&WRITE_WORKSPACE, true));
        assert!(!s.turn(&NATIVE, true));
        assert!(s.turn(&NATIVE, false));
        s.write_dirs = vec!["lib".into(), "my lib/a".into()];
        s.write_repos = vec!["tools".into()];
        let text = "browser=chrome\nwrite-workspace=yes\npbcopy=decline\nwrite-dir=lib\nwrite-dir=my lib/a\nwrite-repo=tools\n";
        assert_eq!(s.text(), text);
        assert_eq!(
            s.options_summary(),
            "--write-workspace --pbcopy=decline --write-dir=lib --write-dir=my lib/a --write-repo=tools"
        );
        let (back, skipped) = Settings::parse(text);
        assert_eq!(back, s);
        assert!(skipped.is_empty());
        assert!(back.has(&WRITE_WORKSPACE) && back.has(&PBCOPY_DECLINE) && !back.has(&NATIVE));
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
        assert_eq!(ok("lib"), Ok("lib".into()));
        assert_eq!(ok("./a//b/./c/"), Ok("a/b/c".into()));
        assert_eq!(ok("/Users/x/"), Ok("/Users/x".into()));
        assert_eq!(ok("."), Ok("".into()));
        assert_eq!(ok("my lib"), Ok("my lib".into()));
        for bad in ["..", "a/../b", "/x/..", " a", "a ", "a\nb", "a\tb"] {
            assert_eq!(
                ok(bad).map_err(|e| e.obelus()),
                Err("drilled marionette"),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn writes_change_in_the_workspace() {
        use WriteChange::*;
        let ws = "/Users/sandvault/pat/work";
        let mut s = Settings::default();
        let mut change = |c: WriteChange| s.change_writes("work", ws, &c).map_err(|e| e.obelus());
        assert_eq!(
            change(Add(WriteKind::Dir, "lib".into())),
            Ok("profile 'work' now has --write-dir lib: sessions started from now on also write /Users/sandvault/pat/work/lib".into())
        );
        // In full: kept from the workspace's top, so it is the same one.
        assert_eq!(
            change(Add(WriteKind::Dir, format!("{ws}/lib"))),
            Ok("profile 'work' already has --write-dir lib".into())
        );
        assert_eq!(
            change(Add(WriteKind::Repo, format!("{ws}/tools/src"))),
            Ok("profile 'work' now has --write-repo tools/src: sessions started from now on also write the git repository of /Users/sandvault/pat/work/tools/src".into())
        );
        // Outside the workspace, or beside it with a name it starts.
        for outside in [
            "/Users/sandvault/pat/other",
            "/Users/sandvault/pat/work2/x",
            "/tmp",
        ] {
            assert_eq!(
                change(Add(WriteKind::Dir, outside.into())),
                Err("wayward signpost"),
                "{outside}"
            );
        }
        // The workspace itself.
        assert_eq!(
            change(Add(WriteKind::Dir, ws.into())),
            Err("grandiose hatstand")
        );
        assert_eq!(
            change(Add(WriteKind::Repo, "".into())),
            Err("grandiose hatstand")
        );
        assert_eq!(
            change(Remove(WriteKind::Dir, ws.into())),
            Err("grandiose hatstand")
        );
        // Taken out: only one it has, of its kind.
        assert_eq!(
            change(Remove(WriteKind::Repo, "lib".into())),
            Err("phantom coatrack")
        );
        assert_eq!(
            change(Remove(WriteKind::Dir, format!("{ws}/lib"))),
            Ok("profile 'work' no longer has --write-dir lib: sessions started from now on do not write it, unless told to".into())
        );
        assert_eq!(
            change(Remove(WriteKind::Dir, "lib".into())),
            Err("phantom coatrack")
        );
        assert!(s.write_dirs.is_empty());
        assert_eq!(s.write_repos, ["tools/src"]);
        let e = s
            .change_writes("work", ws, &Remove(WriteKind::Repo, "x".into()))
            .unwrap_err();
        assert_eq!(
            e.message(),
            "profile 'work' has no --write-repo x to take out; its --write-repo paths, from the top of its workspace: tools/src"
        );
    }

    #[test]
    fn toggles_turn_on_and_off() {
        let mut s = Settings::default();
        assert_eq!(
            s.change_toggle("work", &NATIVE, true),
            "profile 'work' now has --native: sessions started from now on use an agent's own installer, when it has one"
        );
        assert_eq!(
            s.change_toggle("work", &NATIVE, true),
            "profile 'work' already has --native"
        );
        assert_eq!(
            s.change_toggle("work", &NATIVE, false),
            "profile 'work' no longer has --native: sessions started from now on use Homebrew's install of an agent, when it has one, unless told to with --native"
        );
        assert_eq!(
            s.change_toggle("work", &NATIVE, false),
            "profile 'work' does not have --native"
        );
        assert_eq!(toggle_by_flag("-D"), Some((&PBCOPY_DECLINE, true)));
        assert_eq!(
            toggle_by_flag("--pbcopy=decline"),
            Some((&PBCOPY_DECLINE, true))
        );
        assert_eq!(
            toggle_by_flag("--pbcopy=default"),
            Some((&PBCOPY_DECLINE, false))
        );
        assert_eq!(
            toggle_by_flag("--no-write-workspace"),
            Some((&WRITE_WORKSPACE, false))
        );
        for no in ["", "--pbcopy", "--native=yes", "-d", "--write-dir"] {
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

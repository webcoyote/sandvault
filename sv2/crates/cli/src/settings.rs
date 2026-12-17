//! A profile's settings: numbers the user gives a profile with
//! `sv2 profile set NAME --FLAG=N` (or `profile add`), and its browser
//! (`--browser=BROWSER`), which sessions of the profile are given.
//!
//! They are the host user's, kept in `~/.local/state/sandvault2/settings/
//! PROFILE`, one `key=value` line each, written only for a value the user
//! set. Nothing of the sandbox's is read or written for them, and none is a
//! security control: a session is told them in its environment, and is
//! free to ignore them.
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

use std::path::{Path, PathBuf};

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
        text
    }

    /// The file read back. A line that is not a known key with a value in
    /// range is left out, said in `skipped`: a file of a later sv2 may have
    /// settings this one does not know.
    pub fn parse(text: &str) -> (Settings, Vec<String>) {
        let mut out = Settings::default();
        let mut skipped = Vec::new();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if let Some((BROWSER_KEY, value)) =
                line.split_once('=').map(|(k, v)| (k.trim(), v.trim()))
            {
                if crate::agent::valid_agent_name(value) {
                    out.browser = Some(value.to_string());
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

/// Set `changes` and `browser` (None: leave it; Some(None): take it out)
/// on the caller's `profile`, keeping what else it had, and say what it has
/// now. None takes a setting out.
pub fn apply(
    profile: &str,
    changes: &[(&'static Setting, Option<u32>)],
    browser: Option<&Option<String>>,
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

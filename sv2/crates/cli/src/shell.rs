//! The command line a session runs.
//!
//! This is built here, as the host user, and executed by the helper as the
//! sandbox user under the sandbox profile. It is a vector the whole way; the
//! user's arguments are positional parameters of a fixed script and are never
//! parsed as shell text.
//!
//! The helper gives a session a fixed minimal environment and takes neither
//! environment nor paths from its caller. What the terminal needs (TERM,
//! locale) is therefore expressed here, through `/usr/bin/env`, which runs
//! as the sandbox user.
//!
//! Everything else a session needs before its program starts is done by the
//! guest launcher, `guest/launch.sh`: a script whose text is compiled into
//! `sv2` and passed on the command line. No copy of it is kept in the
//! sandbox home, so there is nothing there to unpack, to version, or for one
//! session to change for the next.

use std::ffi::{OsStr, OsString};

/// Forwarded when set: terminal type and colour support, and the locale, so
/// UTF-8 renders instead of falling back to "C".
pub const FORWARDED: &[&str] = &[
    "TERM",
    "COLORTERM",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "LC_COLLATE",
    "LC_MESSAGES",
    "LC_MONETARY",
    "LC_NUMERIC",
    "LC_TIME",
];

/// The guest launcher. See the file for what it does and what it is given.
pub const LAUNCHER: &str = include_str!("../../../guest/launch.sh");

/// The sandbox's own pbcopy and pbpaste. Every session is given its text, in
/// `SV_CLIPBOARD_SHIM`, and the launcher writes it onto `PATH`; see both
/// files.
pub const CLIPBOARD_SHIM: &str = include_str!("../../../guest/pbcopy.sh");

/// `SV_CLIPBOARD_SHIM=...`, for `/usr/bin/env`.
fn shim_env() -> OsString {
    OsString::from(format!("SV_CLIPBOARD_SHIM={CLIPBOARD_SHIM}"))
}

/// What the launcher is asked to do. See the launcher for each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind<'a> {
    /// A login zsh, or the arguments as a command in its environment.
    Shell,
    /// The first of `paths` that is a program: the places one install of
    /// the agent leaves it. When none is and `native` is set,
    /// `install_script` runs first. A `wrapper` that is not empty runs in
    /// the program's place, given its path and the arguments.
    Agent {
        name: &'a str,
        native: bool,
        install_script: &'a str,
        wrapper: &'a str,
        paths: &'a [String],
    },
    /// Unpack the archive on standard input into the sandbox home or the
    /// workspace.
    Unpack(crate::home::Target),
    /// Delete from the workspace what is the same as in the archive on
    /// standard input: the user's own files, before the profile is removed.
    Prune,
    /// The clipboard stand-in, run as `pbcopy` or `pbpaste`, with no login
    /// shell.
    Clipboard(&'static str),
}

impl Kind<'_> {
    /// The launcher's arguments between DIR and ARGS.
    fn words(&self) -> Vec<OsString> {
        let counted = |paths: &[String]| {
            let mut v = vec![OsString::from(paths.len().to_string())];
            v.extend(paths.iter().map(OsString::from));
            v
        };
        match self {
            Kind::Shell => vec!["shell".into()],
            Kind::Unpack(target) => vec!["unpack".into(), target.word().into()],
            Kind::Prune => vec!["prune".into()],
            Kind::Clipboard(name) => vec!["clipboard".into(), (*name).into()],
            Kind::Agent {
                name,
                native,
                install_script,
                wrapper,
                paths,
            } => {
                let mut v: Vec<OsString> = vec![
                    "agent".into(),
                    (*name).into(),
                    if *native { "1" } else { "0" }.into(),
                    (*install_script).into(),
                    (*wrapper).into(),
                ];
                v.extend(counted(paths));
                v
            }
        }
    }
}

/// `NAME=value` pairs for `/usr/bin/env`, from the host environment.
/// TERMINFO (set by terminals such as Ghostty to a directory in their app
/// bundle) is forwarded unless it is in the host home, which the sandbox
/// cannot read. `PATH` is not forwarded: the launcher sets it.
pub fn forwarded_env(
    get: &dyn Fn(&str) -> Option<OsString>,
    host_home: Option<&OsStr>,
) -> Vec<OsString> {
    let pair = |name: &str, value: &OsStr| {
        let mut s = OsString::from(name);
        s.push("=");
        s.push(value);
        s
    };
    let mut out = Vec::new();
    for name in FORWARDED {
        if let Some(v) = get(name).filter(|v| !v.is_empty()) {
            out.push(pair(name, &v));
        }
    }
    if let Some(v) = get("TERMINFO").filter(|v| !v.is_empty()) {
        let in_home =
            host_home.is_some_and(|h| !h.is_empty() && std::path::Path::new(&v).starts_with(h));
        if !in_home {
            out.push(pair("TERMINFO", &v));
        }
    }
    out
}

/// Start in the host's current directory when it is inside the workspace,
/// otherwise at the workspace root. Compares path components, so
/// `/Users/sandvault/pat/work2` is not "inside" `.../work`.
pub fn initial_dir(cwd: Option<&std::path::Path>, workspace: &str) -> OsString {
    match cwd {
        Some(c) if c.starts_with(workspace) => c.as_os_str().to_owned(),
        _ => OsString::from(workspace),
    }
}

/// The command for a session: the launcher, told where to start and what.
///
/// `args` go to the launcher as positional parameters and from there to the
/// program, unchanged.
pub fn argv(env: &[OsString], dir: &OsStr, kind: &Kind, args: &[OsString]) -> Vec<OsString> {
    argv_with(env, dir, &[], None, kind, args)
}

/// The same, with a browser started first: `browser` is its words for
/// the launcher (`Browser::launch_words`).
#[cfg(test)]
pub fn argv_with_browser(
    env: &[OsString],
    dir: &OsStr,
    browser: &[OsString],
    kind: &Kind,
    args: &[OsString],
) -> Vec<OsString> {
    argv_with(env, dir, browser, None, kind, args)
}

/// Where `xcrun` is; `sv2` gives the launcher this one.
pub const XCRUN: &str = "/usr/bin/xcrun";

/// What an agent is told about the simulator of `--ios`, for its system
/// prompt.
pub const IOS_TOLD: &str = include_str!("ios-prompt.md");

/// The same, with what the session has besides its program: a browser
/// (its words for the launcher, or none), an iOS simulator (`ios` is the
/// `xcrun` to make one with), both or neither.
pub fn argv_with(
    env: &[OsString],
    dir: &OsStr,
    browser: &[OsString],
    ios: Option<&str>,
    kind: &Kind,
    args: &[OsString],
) -> Vec<OsString> {
    let mut v: Vec<OsString> = vec!["/usr/bin/env".into()];
    v.extend(env.iter().cloned());
    v.push(shim_env());
    v.extend(["/bin/bash", "-c", LAUNCHER, "sv2-launch"].map(OsString::from));
    v.push(dir.to_owned());
    v.extend(browser.iter().cloned());
    if let Some(xcrun) = ios {
        v.extend(["ios", xcrun].map(OsString::from));
    }
    v.extend(kind.words());
    v.extend(args.iter().cloned());
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::Browser;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output, Stdio};

    fn os(v: &[&str]) -> Vec<OsString> {
        v.iter().map(OsString::from).collect()
    }

    #[test]
    fn forwards_only_the_listed_variables() {
        let get = |name: &str| -> Option<OsString> {
            match name {
                "TERM" => Some("xterm-ghostty".into()),
                "LANG" => Some("en_US.UTF-8".into()),
                "LC_ALL" => Some("".into()),
                "TERMINFO" => Some("/Applications/Ghostty.app/Contents/Resources/terminfo".into()),
                "PATH" => Some("/host/evil/bin".into()),
                "HOME" => Some("/Users/pat".into()),
                "SSH_AUTH_SOCK" => Some("/tmp/agent".into()),
                _ => None,
            }
        };
        let env = forwarded_env(&get, Some(OsStr::new("/Users/pat")));
        assert_eq!(
            env,
            os(&[
                "TERM=xterm-ghostty",
                "LANG=en_US.UTF-8",
                "TERMINFO=/Applications/Ghostty.app/Contents/Resources/terminfo",
            ])
        );
    }

    #[test]
    fn terminfo_in_the_host_home_is_dropped() {
        let get = |name: &str| -> Option<OsString> {
            (name == "TERMINFO").then(|| "/Users/pat/.terminfo".into())
        };
        let env = forwarded_env(&get, Some(OsStr::new("/Users/pat")));
        assert_eq!(env, os(&[]));
        // A sibling whose name merely starts with the home is not the home.
        let get = |name: &str| -> Option<OsString> {
            (name == "TERMINFO").then(|| "/Users/patricia/.terminfo".into())
        };
        let env = forwarded_env(&get, Some(OsStr::new("/Users/pat")));
        assert_eq!(env.len(), 1);
    }

    #[test]
    fn initial_directory() {
        let ws = "/Users/sandvault/pat/work";
        let d = |cwd: &str| initial_dir(Some(Path::new(cwd)), ws);
        assert_eq!(d("/Users/sandvault/pat/work"), OsString::from(ws));
        assert_eq!(
            d("/Users/sandvault/pat/work/repo/src"),
            OsString::from("/Users/sandvault/pat/work/repo/src")
        );
        assert_eq!(d("/Users/pat/src"), OsString::from(ws));
        assert_eq!(d("/Users/sandvault/pat/work2"), OsString::from(ws));
        assert_eq!(d("/Users/sandvault/pat/default"), OsString::from(ws));
        assert_eq!(initial_dir(None, ws), OsString::from(ws));
    }

    #[test]
    fn argv_shape() {
        let env = os(&["TERM=xterm"]);
        let v = argv(&env, OsStr::new("/ws"), &Kind::Shell, &os(&["tmux", "new"]));
        assert_eq!(
            v,
            os(&[
                "/usr/bin/env",
                "TERM=xterm",
                &format!("SV_CLIPBOARD_SHIM={CLIPBOARD_SHIM}"),
                "/bin/bash",
                "-c",
                LAUNCHER,
                "sv2-launch",
                "/ws",
                "shell",
                "tmux",
                "new"
            ])
        );
        // The helper requires an absolute command.
        assert!(v[0].to_str().unwrap().starts_with('/'));
        // A browser goes between the directory and the kind.
        let b = argv_with_browser(
            &env,
            OsStr::new("/ws"),
            &os(&["browser", "x", "/x", "READY", "INSTALL", "START"]),
            &Kind::Shell,
            &os(&["tmux"]),
        );
        assert_eq!(
            b[7..],
            os(&["/ws", "browser", "x", "/x", "READY", "INSTALL", "START", "shell", "tmux"])
        );
        // The launcher travels on every command line, and sudo logs it.
        // The limit was 16 KB until the simulator of --ios (2026-11-27),
        // and 24 KB until the PATH of later login shells (2026-12-13).
        // It is a tripwire against growth nobody notices, not a bound of
        // the system's, which takes about a megabyte. (Browsers' own code
        // is in their definitions, and travels only with a browser.)
        assert!(LAUNCHER.len() < 28 * 1024, "the launcher has grown large");
        // So does the text of pbcopy and pbpaste.
        assert!(
            CLIPBOARD_SHIM.len() < 4 * 1024,
            "the clipboard shim has grown large"
        );
    }

    /// A scratch home and starting directory for running the real launcher
    /// as the current user.
    struct Scratch {
        root: PathBuf,
        home: PathBuf,
        dir: PathBuf,
    }

    impl Scratch {
        fn new(tag: &str) -> Scratch {
            let root =
                std::env::temp_dir().join(format!("sv2-launch-test-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            // Resolved, so that it compares equal to what `pwd` prints.
            std::fs::create_dir_all(&root).unwrap();
            let root = root.canonicalize().unwrap();
            let home = root.join("home");
            let dir = root.join("dir with space");
            std::fs::create_dir_all(&home).unwrap();
            std::fs::create_dir_all(&dir).unwrap();
            Scratch { root, home, dir }
        }

        fn command(&self, v: &[OsString]) -> Command {
            let mut c = Command::new(&v[0]);
            c.args(&v[1..]).env_clear().env("HOME", &self.home);
            c
        }

        /// The launcher as a session gets it, with ARGS.
        fn run(&self, args: &[&str]) -> Output {
            let v = argv(&[], self.dir.as_os_str(), &Kind::Shell, &os(args));
            self.command(&v).stdin(Stdio::null()).output().unwrap()
        }

        fn stdout(&self, args: &[&str]) -> String {
            let out = self.run(args);
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8_lossy(&out.stdout).into_owned()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    /// Arguments arrive exactly as given: no word splitting, no expansion,
    /// no option parsing.
    #[test]
    fn arguments_survive_unchanged() {
        let s = Scratch::new("args");
        let tricky = [
            "/usr/bin/printf",
            "%s\\n",
            "a b",
            "$HOME",
            "`id`",
            "semi;colon",
            "quote'\"",
            "",
            "-l",
            "--",
            "ünï",
            "*",
        ];
        assert_eq!(
            s.stdout(&tricky),
            "a b\n$HOME\n`id`\nsemi;colon\nquote'\"\n\n-l\n--\nünï\n*\n"
        );
    }

    #[test]
    fn starts_in_the_directory_and_passes_the_exit_status_on() {
        let s = Scratch::new("dir");
        assert_eq!(s.stdout(&["/bin/pwd"]).trim_end(), s.dir.to_str().unwrap());
        assert_eq!(s.run(&["/bin/sh", "-c", "exit 7"]).status.code(), Some(7));

        // A directory that is not there is not an error: the session stays
        // where the helper put it.
        let v = argv(
            &[],
            OsStr::new("/nonexistent/sv2"),
            &Kind::Shell,
            &os(&["/bin/pwd"]),
        );
        let out = s.command(&v).current_dir(&s.home).output().unwrap();
        assert!(out.status.success());
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim_end(),
            s.home.to_str().unwrap()
        );
    }

    /// No arguments and piped input: the login shell reads the pipe.
    #[test]
    fn a_shell_without_arguments_reads_piped_input() {
        use std::io::Write;
        let s = Scratch::new("pipe");
        let v = argv(&[], s.dir.as_os_str(), &Kind::Shell, &[]);
        let mut child = s
            .command(&v)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(b"echo piped-$((6*7))\n")
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), "piped-42\n");
    }

    #[test]
    fn the_users_bin_directories_come_first_in_a_login_shell() {
        let s = Scratch::new("path");
        let path = s.stdout(&["/bin/sh", "-c", "printf %s \"$PATH\""]);
        let home = s.home.to_str().unwrap();
        assert!(
            path.starts_with(&format!("{home}/.local/bin:{home}/bin:")),
            "{path}"
        );
        let at = |dir: &str| path.split(':').position(|p| p == dir);
        let system = at("/usr/bin").expect("no /usr/bin in PATH");
        for brew in ["/opt/homebrew", "/usr/local"] {
            if Path::new(brew).join("bin/brew").exists() {
                let brew_bin = at(&format!("{brew}/bin")).expect("Homebrew is not in PATH");
                assert!(brew_bin < system, "Homebrew comes after the system: {path}");
                break;
            }
        }
        // Nothing from the environment this test runs in.
        assert!(!path.contains(".cargo"), "{path}");
    }

    #[test]
    fn a_zshrc_is_written_once() {
        let s = Scratch::new("seed");
        let zshrc = s.home.join(".zshrc");
        s.stdout(&["/usr/bin/true"]);
        assert_eq!(std::fs::read_to_string(&zshrc).unwrap(), "");

        // The user's own: a link that points nowhere is not replaced.
        std::fs::remove_file(&zshrc).unwrap();
        std::os::unix::fs::symlink(s.root.join("nowhere"), &zshrc).unwrap();
        s.stdout(&["/usr/bin/true"]);
        assert!(zshrc.symlink_metadata().unwrap().file_type().is_symlink());
        assert!(!s.root.join("nowhere").exists());
    }

    /// The order of PATH is put back at the end of ~/.zprofile, by the line
    /// sv2 adds there, for a command and for the shell: a file that resets
    /// PATH changes nothing, still runs once, and what it exports arrives.
    #[test]
    fn a_zprofile_that_resets_path_does_not_change_its_order() {
        use std::io::Write;
        let s = Scratch::new("zprofile");
        std::fs::write(
            s.home.join(".zprofile"),
            "export PATH=/usr/bin:/bin\nexport SV_TEST_MARK=\"mine$SV_TEST_MARK\"\n",
        )
        .unwrap();
        let home = s.home.to_str().unwrap();
        let lead = format!("{home}/.local/bin:{home}/bin:");
        let out = s.stdout(&[
            "/bin/sh",
            "-c",
            "printf '%s %s' \"$SV_TEST_MARK\" \"$PATH\"",
        ]);
        assert!(out.starts_with(&format!("mine {lead}")), "{out}");

        let v = argv(&[], s.dir.as_os_str(), &Kind::Shell, &[]);
        let mut child = s
            .command(&v)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(b"printf '%s %s' \"$SV_TEST_MARK\" \"$PATH\"\n")
            .unwrap();
        let out = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
        assert!(out.starts_with(&format!("mine {lead}")), "{out}");
        for brew in ["/opt/homebrew", "/usr/local"] {
            if Path::new(brew).join("bin/brew").exists() {
                let want =
                    format!("{lead}{home}/.local/share/sandvault2/bin:{brew}/bin:{brew}/sbin:");
                assert!(out.contains(&want), "{out}");
                break;
            }
        }
    }

    /// What sv2 adds to ~/.zprofile, counted.
    fn path_lines(home: &Path) -> usize {
        std::fs::read_to_string(home.join(".zprofile"))
            .unwrap_or_default()
            .lines()
            .filter(|l| l.contains(".local/share/sandvault2/zprofile"))
            .count()
    }

    /// A login zsh that the launcher does not start (a pane of herdr or
    /// tmux, `zsh -l`) has the same order of PATH, also when it starts with
    /// nothing in its environment but HOME (TASK-0067).
    #[test]
    fn a_login_shell_started_later_has_the_same_path_order() {
        let s = Scratch::new("later");
        let home = s.home.to_str().unwrap();
        let lead = format!("{home}/.local/bin:{home}/bin:{home}/.local/share/sandvault2/bin:");
        for inner in [
            "/bin/zsh -lc 'printf %s \"$PATH\"'",
            "/usr/bin/env -i HOME=\"$HOME\" /bin/zsh -lc 'printf %s \"$PATH\"'",
        ] {
            let out = s.stdout(&["/bin/sh", "-c", inner]);
            assert!(out.starts_with(&lead), "{inner}: {out}");
            for brew in ["/opt/homebrew", "/usr/local"] {
                if Path::new(brew).join("bin/brew").exists() {
                    let want = format!("{lead}{brew}/bin:{brew}/sbin:");
                    assert!(out.starts_with(&want), "{inner}: {out}");
                    break;
                }
            }
        }
        // Once, however many sessions start.
        assert_eq!(path_lines(&s.home), 1);
    }

    /// The line is added to a ~/.zprofile of the user's, after what is
    /// there, and the file sv2 keeps is put back when it differs.
    #[test]
    fn the_path_line_is_added_to_a_zprofile_that_lacks_it() {
        let s = Scratch::new("pathline");
        let zprofile = s.home.join(".zprofile");
        // No newline at the end: the line must not join the last one.
        std::fs::write(&zprofile, "export SV_TEST_MARK=mine").unwrap();
        let inner = "/bin/zsh -lc 'printf \"%s %s\" \"$SV_TEST_MARK\" \"$PATH\"'";
        let home = s.home.to_str().unwrap();
        let want = format!("mine {home}/.local/bin:");
        assert!(s.stdout(&["/bin/sh", "-c", inner]).starts_with(&want));
        let text = std::fs::read_to_string(&zprofile).unwrap();
        assert!(text.starts_with("export SV_TEST_MARK=mine\n[[ "), "{text}");
        assert!(text.ends_with('\n'), "{text}");
        assert_eq!(path_lines(&s.home), 1);

        // The user's copy replaces the file: the next session adds it again.
        std::fs::write(&zprofile, "export SV_TEST_MARK=mine\n").unwrap();
        assert!(s.stdout(&["/bin/sh", "-c", inner]).starts_with(&want));
        assert_eq!(path_lines(&s.home), 1);

        // sv2's own file, changed in the sandbox, is written again.
        let own = s.home.join(".local/share/sandvault2/zprofile");
        std::fs::write(&own, "export PATH=/usr/bin:/bin\n").unwrap();
        assert!(s.stdout(&["/bin/sh", "-c", inner]).starts_with(&want));
        assert_ne!(
            std::fs::read_to_string(&own).unwrap(),
            "export PATH=/usr/bin:/bin\n"
        );
    }

    /// A line that names sv2's file is the user's to move or turn off, and
    /// a ~/.zprofile that is not a file is left alone.
    #[test]
    fn the_path_line_is_left_as_the_user_has_it() {
        let s = Scratch::new("pathoff");
        let zprofile = s.home.join(".zprofile");
        let off = "# source ~/.local/share/sandvault2/zprofile\n";
        std::fs::write(&zprofile, off).unwrap();
        s.stdout(&["/usr/bin/true"]);
        assert_eq!(std::fs::read_to_string(&zprofile).unwrap(), off);
        // Off for the session's first shell too: every login shell agrees.
        let home = s.home.to_str().unwrap();
        let out = s.stdout(&["/bin/sh", "-c", "printf %s \"$PATH\""]);
        assert!(!out.starts_with(&format!("{home}/.local/bin:")), "{out}");
        assert!(out.contains(&format!(":{home}/.local/bin:")), "{out}");

        std::fs::remove_file(&zprofile).unwrap();
        std::os::unix::fs::symlink(s.root.join("nowhere"), &zprofile).unwrap();
        s.stdout(&["/usr/bin/true"]);
        assert!(zprofile
            .symlink_metadata()
            .unwrap()
            .file_type()
            .is_symlink());
        assert!(!s.root.join("nowhere").exists());
    }

    /// The host user's identity becomes ~/.gitconfig once, when the home
    /// has no git configuration, and is not left in the environment.
    #[test]
    fn the_git_identity_is_written_only_where_there_is_none() {
        let s = Scratch::new("gitconfig");
        let gitconfig = s.home.join(".gitconfig");
        let run = |text: &str, kind: &Kind| {
            let env = [OsString::from(format!("SV_SEED_GITCONFIG={text}"))];
            let v = argv(&env, s.dir.as_os_str(), kind, &os(&["/usr/bin/env"]));
            let out = s.command(&v).stdin(Stdio::null()).output().unwrap();
            String::from_utf8(out.stdout).unwrap()
        };
        // Not in the session that unpacks the user's own files: they may
        // bring a .gitconfig.
        let _ = run(
            "[user]\n\tname = early\n",
            &Kind::Unpack(crate::home::Target::Home),
        );
        assert!(!gitconfig.exists());

        let env = run("[user]\n\tname = \"first\"\n", &Kind::Shell);
        assert!(!env.contains("SV_SEED"), "{env}");
        assert_eq!(
            std::fs::read_to_string(&gitconfig).unwrap(),
            "[user]\n\tname = \"first\"\n"
        );
        let _ = run("[user]\n\tname = second\n", &Kind::Shell);
        assert_eq!(
            std::fs::read_to_string(&gitconfig).unwrap(),
            "[user]\n\tname = \"first\"\n"
        );

        // A home with git's other file gets none.
        std::fs::remove_file(&gitconfig).unwrap();
        std::fs::create_dir_all(s.home.join(".config/git")).unwrap();
        std::fs::write(s.home.join(".config/git/config"), "").unwrap();
        let _ = run("[user]\n\tname = third\n", &Kind::Shell);
        assert!(!gitconfig.exists());
    }

    /// `unpack workspace` unpacks into SV_WORKSPACE, `unpack home` into
    /// the home, and anything else is refused.
    #[test]
    fn unpack_goes_where_it_is_told() {
        use crate::home::Target;
        use std::io::Write;
        let s = Scratch::new("unpack");
        let ws = s.root.join("ws");
        let src = s.root.join("src");
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("AGENTS.md"), "rules\n").unwrap();
        let archive = Command::new("/usr/bin/tar")
            .args(["-c", "-f", "-", "-C"])
            .arg(&src)
            .arg("./AGENTS.md")
            .output()
            .unwrap()
            .stdout;
        let unpack = |kind: &Kind| {
            let v = argv(&[], s.dir.as_os_str(), kind, &[]);
            let mut child = s
                .command(&v)
                .env("SV_WORKSPACE", &ws)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            // The launcher may refuse before it reads.
            let _ = child.stdin.take().unwrap().write_all(&archive);
            child.wait_with_output().unwrap()
        };
        let out = unpack(&Kind::Unpack(Target::Workspace));
        assert!(out.status.success(), "{}", text(&out.stderr));
        assert_eq!(
            std::fs::read_to_string(ws.join("AGENTS.md")).unwrap(),
            "rules\n"
        );
        assert!(!s.home.join("AGENTS.md").exists());

        let out = unpack(&Kind::Unpack(Target::Home));
        assert!(out.status.success(), "{}", text(&out.stderr));
        assert!(s.home.join("AGENTS.md").exists());

        let v: Vec<OsString> = argv(&[], s.dir.as_os_str(), &Kind::Shell, &[])
            .into_iter()
            .map(|w| if w == "shell" { "unpack".into() } else { w })
            .chain([OsString::from("elsewhere")])
            .collect();
        let out = s.command(&v).stdin(Stdio::null()).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    }

    /// `prune` deletes from SV_WORKSPACE what is the same as in the
    /// archive, and the archive's directories that are then empty. What
    /// differs, what is only in the workspace, and what a link leads to
    /// stays.
    #[test]
    fn prune_deletes_only_what_is_the_same() {
        use std::io::Write;
        use std::os::unix::fs::{symlink, PermissionsExt};
        let s = Scratch::new("prune");
        let (ws, src, tmp) = (s.root.join("ws"), s.root.join("src"), s.root.join("tmp"));
        let put = |root: &Path, name: &str, text: &str| {
            let path = root.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        std::fs::create_dir_all(&tmp).unwrap();
        // The user's files, each as it was copied into the workspace...
        let same = [
            "AGENTS.md",
            ".dotfile",
            "-n",
            "a name with spaces é",
            ".claude/settings.json",
            "only/copies/deep",
            "mixed/copy",
            "linked/conf",
        ];
        for name in same {
            put(&src, name, name);
            put(&ws, name, name);
        }
        // ...a directory that is closed to its owner, as tar unpacks it...
        std::fs::set_permissions(src.join("only/copies"), PermissionsExt::from_mode(0o500))
            .unwrap();
        // ...and what is not the same in the workspace: changed (to the
        // same length), another kind either way, and absent.
        put(&src, "changed", "one\n");
        put(&ws, "changed", "two\n");
        put(&src, "now-a-directory", "x");
        put(&ws, "now-a-directory/kept", "x");
        put(&src, "now-a-file/inside", "x");
        put(&ws, "now-a-file", "x");
        put(&src, "absent", "x");
        std::fs::create_dir_all(src.join("empty")).unwrap();
        std::fs::create_dir_all(ws.join("empty")).unwrap();
        // Only in the workspace.
        put(&ws, "mine", "kept\n");
        put(&ws, "mixed/mine", "kept\n");
        put(&ws, ".claude/history", "kept\n");
        // A name of the user's that is a link in the workspace: neither the
        // link nor what it leads to is deleted, file or directory.
        put(&src, "link-to-file", "target\n");
        put(&ws, "target", "target\n");
        symlink("target", ws.join("link-to-file")).unwrap();
        std::fs::rename(ws.join("linked"), ws.join("real")).unwrap();
        symlink("real", ws.join("linked")).unwrap();

        let names: Vec<_> = std::fs::read_dir(&src)
            .unwrap()
            .map(|e| format!("./{}", e.unwrap().file_name().to_str().unwrap()))
            .collect();
        let archive = Command::new("/usr/bin/tar")
            .args(["-c", "-f", "-", "-C"])
            .arg(&src)
            .args(&names)
            .output()
            .unwrap()
            .stdout;
        // So that the scratch directory can be removed.
        std::fs::set_permissions(src.join("only/copies"), PermissionsExt::from_mode(0o700))
            .unwrap();
        let prune = |workspace: Option<&Path>| {
            let v = argv(&[], s.dir.as_os_str(), &Kind::Prune, &[]);
            let mut cmd = s.command(&v);
            if let Some(ws) = workspace {
                cmd.env("SV_WORKSPACE", ws);
            }
            let mut child = cmd
                .env("TMPDIR", &tmp)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            // The launcher may refuse before it reads.
            let _ = child.stdin.take().unwrap().write_all(&archive);
            child.wait_with_output().unwrap()
        };
        let out = prune(Some(&ws));
        assert!(out.status.success(), "{}", text(&out.stderr));

        for gone in [
            "AGENTS.md",
            ".dotfile",
            "-n",
            "a name with spaces é",
            ".claude/settings.json",
            "only",
            "mixed/copy",
            "empty",
        ] {
            assert!(ws.join(gone).symlink_metadata().is_err(), "{gone} stayed");
        }
        let read = |name: &str| std::fs::read_to_string(ws.join(name)).unwrap();
        assert_eq!(read("changed"), "two\n");
        assert_eq!(read("now-a-directory/kept"), "x");
        assert_eq!(read("now-a-file"), "x");
        assert_eq!(read("mine"), "kept\n");
        assert_eq!(read("mixed/mine"), "kept\n");
        assert_eq!(read(".claude/history"), "kept\n");
        assert_eq!(read("target"), "target\n");
        assert_eq!(read("real/conf"), "linked/conf");
        for link in ["link-to-file", "linked"] {
            assert!(ws.join(link).symlink_metadata().unwrap().is_symlink());
        }
        // Said once, with the number of files, and not on standard output.
        let said = text(&out.stderr);
        assert!(said.contains("were the same as in"), "{said}");
        assert!(said.trim_end().ends_with("(7)"), "{said}");
        assert!(out.stdout.is_empty(), "{}", text(&out.stdout));
        // Nothing of the archive is left behind, and no startup file is
        // written into a home that is about to be removed.
        assert!(std::fs::read_dir(&tmp).unwrap().next().is_none());
        assert!(std::fs::read_dir(&s.home).unwrap().next().is_none());

        // Again: there is nothing left that is the same, and nothing said.
        let out = prune(Some(&ws));
        assert!(out.status.success(), "{}", text(&out.stderr));
        assert_eq!(text(&out.stderr), "");
        assert_eq!(read("changed"), "two\n");

        // Without a workspace it deletes nothing, wherever it is.
        let out = prune(None);
        assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
        assert_eq!(read("mine"), "kept\n");
    }

    /// What is not an archive is a failure that deletes nothing and leaves
    /// nothing behind.
    #[test]
    fn prune_of_what_is_no_archive_fails() {
        use std::io::Write;
        let s = Scratch::new("prune-bad");
        let (ws, tmp) = (s.root.join("ws"), s.root.join("tmp"));
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(ws.join("AGENTS.md"), "rules\n").unwrap();
        let v = argv(&[], s.dir.as_os_str(), &Kind::Prune, &[]);
        let mut child = s
            .command(&v)
            .env("SV_WORKSPACE", &ws)
            .env("TMPDIR", &tmp)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(&[b'x'; 4096])
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(!out.status.success(), "{}", text(&out.stderr));
        assert!(ws.join("AGENTS.md").exists());
        assert!(std::fs::read_dir(&tmp).unwrap().next().is_none());
    }

    /// A home that has its ~/.gitconfig does not read the identity, and
    /// that does not end the session. When the launcher piped it in, the
    /// writer could die of SIGPIPE and the session with it, 141 in place of
    /// the command's status (CI, 2026-11-30). More than a pipe holds makes
    /// that certain rather than a race.
    #[test]
    fn an_identity_left_unread_does_not_end_the_session() {
        let s = Scratch::new("gitconfig-unread");
        std::fs::write(s.home.join(".gitconfig"), "mine\n").unwrap();
        let big = format!("[user]\n\tname = {}\n", "x".repeat(256 * 1024));
        let env = [OsString::from(format!("SV_SEED_GITCONFIG={big}"))];
        let v = argv(
            &env,
            s.dir.as_os_str(),
            &Kind::Shell,
            &os(&["/bin/sh", "-c", "echo ran; exit 7"]),
        );
        let out = s.command(&v).stdin(Stdio::null()).output().unwrap();
        assert_eq!(out.status.code(), Some(7), "{}", text(&out.stderr));
        assert_eq!(String::from_utf8_lossy(&out.stdout), "ran\n");
        assert_eq!(
            std::fs::read_to_string(s.home.join(".gitconfig")).unwrap(),
            "mine\n"
        );
    }

    /// git is told that the workspace, and what is in it, is safe; nothing
    /// else, and only through the environment.
    #[test]
    fn the_workspace_is_safe_for_git() {
        let s = Scratch::new("safe");
        let v = argv(
            &[],
            s.dir.as_os_str(),
            &Kind::Shell,
            &os(&["/bin/sh", "-c", "env | grep ^GIT_CONFIG | sort"]),
        );
        let out = s
            .command(&v)
            .env("SV_WORKSPACE", "/Users/sandvault/pat/work")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8(out.stdout).unwrap(),
            "GIT_CONFIG_COUNT=2\n\
             GIT_CONFIG_KEY_0=safe.directory\n\
             GIT_CONFIG_KEY_1=safe.directory\n\
             GIT_CONFIG_VALUE_0=/Users/sandvault/pat/work\n\
             GIT_CONFIG_VALUE_1=/Users/sandvault/pat/work/*\n"
        );
        assert!(!s.home.join(".gitconfig").exists());

        // What an agent's definition set comes first and is kept.
        let env = [
            OsString::from("GIT_CONFIG_COUNT=1"),
            OsString::from("GIT_CONFIG_KEY_0=core.pager"),
            OsString::from("GIT_CONFIG_VALUE_0=cat"),
        ];
        let v = argv(
            &env,
            s.dir.as_os_str(),
            &Kind::Shell,
            &os(&["/bin/sh", "-c", "env | grep ^GIT_CONFIG | sort"]),
        );
        let out = s
            .command(&v)
            .env("SV_WORKSPACE", "/ws")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8(out.stdout).unwrap(),
            "GIT_CONFIG_COUNT=3\n\
             GIT_CONFIG_KEY_0=core.pager\n\
             GIT_CONFIG_KEY_1=safe.directory\n\
             GIT_CONFIG_KEY_2=safe.directory\n\
             GIT_CONFIG_VALUE_0=cat\n\
             GIT_CONFIG_VALUE_1=/ws\n\
             GIT_CONFIG_VALUE_2=/ws/*\n"
        );
    }

    /// A home that cannot be written still gets a session.
    #[test]
    fn a_read_only_home_is_reported_and_does_not_stop_the_session() {
        use std::os::unix::fs::PermissionsExt;
        let s = Scratch::new("readonly");
        std::fs::set_permissions(&s.home, std::fs::Permissions::from_mode(0o500)).unwrap();
        let out = s.run(&["/bin/echo", "ran"]);
        std::fs::set_permissions(&s.home, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), "ran\n");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("could not write"), "{err}");
    }

    /// pbcopy and pbpaste are the sandbox's own: what one session copies,
    /// another pastes, byte for byte, per pasteboard.
    #[test]
    fn pbcopy_and_pbpaste_keep_the_sandboxs_clipboard() {
        let s = Scratch::new("clip");
        let text = "a b\n$HOME `id`\nünï\n\n";
        s.stdout(&["/bin/sh", "-c", "printf %s \"$1\" | pbcopy", "sh", text]);
        assert_eq!(s.stdout(&["pbpaste"]), text);
        assert_eq!(s.stdout(&["pbpaste", "-Prefer", "txt"]), text);
        // Another pasteboard is another file.
        assert_eq!(s.stdout(&["pbpaste", "-pboard", "find"]), "");
        s.stdout(&["/bin/sh", "-c", "echo found | pbcopy -pboard find"]);
        assert_eq!(s.stdout(&["pbpaste", "-pboard", "find"]), "found\n");
        assert_eq!(s.stdout(&["pbpaste"]), text);
        // Only the sandbox user may read it.
        use std::os::unix::fs::PermissionsExt;
        let board = s.home.join(".local/state/sandvault2/clipboard/general");
        let mode = std::fs::metadata(&board).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{mode:o}");
        // What it refuses.
        for bad in [
            &["pbcopy", "-pboard", "secret"][..],
            &["pbcopy", "-Prefer", "txt"][..],
            &["pbpaste", "-x"][..],
            &["pbpaste", "-pboard"][..],
        ] {
            assert_eq!(s.run(bad).status.code(), Some(2), "{bad:?}");
        }
    }

    /// With SV_PBCOPY_DECLINE (sv2 -C, herdr's wrapper), pbcopy reads its
    /// input, writes nothing and fails without a word, so a program that
    /// falls back to OSC 52 when pbcopy fails (herdr) does (#445).
    #[test]
    fn pbcopy_fails_with_sv2_pbcopy_decline() {
        let s = Scratch::new("nocopy");
        s.stdout(&["/bin/sh", "-c", "echo before | pbcopy"]);
        // 1 MiB, more than a pipe holds, under pipefail: the writer must
        // not get SIGPIPE.
        let disabled = |env: &[&str], board: &str| {
            let cmd = format!("/usr/bin/head -c 1048576 /dev/zero | pbcopy {board}; echo $?");
            let v = argv(
                &os(env),
                s.dir.as_os_str(),
                &Kind::Shell,
                &os(&["/bin/bash", "-o", "pipefail", "-c", &cmd]),
            );
            s.command(&v).stdin(Stdio::null()).output().unwrap()
        };
        for board in ["", "-pboard find"] {
            let out = disabled(&["SV_PBCOPY_DECLINE=1"], board);
            assert_eq!(String::from_utf8_lossy(&out.stdout), "1\n", "{board}");
            assert_eq!(String::from_utf8_lossy(&out.stderr), "", "{board}");
        }
        assert_eq!(s.stdout(&["pbpaste"]), "before\n");
        assert_eq!(s.stdout(&["pbpaste", "-pboard", "find"]), "");
        // Empty is unset.
        let out = disabled(&["SV_PBCOPY_DECLINE="], "");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "0\n");
        assert_eq!(s.stdout(&["pbpaste"]).len(), 1048576);
    }

    /// The stand-ins are on PATH after the user's own directories, and put
    /// back when a session changed them.
    #[test]
    fn pbcopy_is_the_shim_unless_the_user_has_one() {
        let s = Scratch::new("shim");
        let dir = s.home.join(".local/share/sandvault2/bin");
        let which = |s: &Scratch| s.stdout(&["/bin/sh", "-c", "command -v pbcopy"]);
        assert_eq!(which(&s).trim_end(), dir.join("pbcopy").to_str().unwrap());
        assert_eq!(
            std::fs::read_link(dir.join("pbpaste")).unwrap(),
            Path::new("pbcopy")
        );

        std::fs::write(dir.join("pbcopy"), "#!/bin/sh\necho changed\n").unwrap();
        std::fs::remove_file(dir.join("pbpaste")).unwrap();
        s.stdout(&["/usr/bin/true"]);
        assert_eq!(
            std::fs::read_to_string(dir.join("pbcopy")).unwrap(),
            CLIPBOARD_SHIM
        );
        assert!(dir.join("pbpaste").symlink_metadata().is_ok());

        use std::os::unix::fs::PermissionsExt;
        let mine = s.home.join("bin/pbcopy");
        std::fs::create_dir_all(mine.parent().unwrap()).unwrap();
        std::fs::write(&mine, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&mine, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(which(&s).trim_end(), mine.to_str().unwrap());
    }

    /// What `sv2 clipboard` runs: the stand-in, given standard input or
    /// read from standard output, with no login shell whose startup files
    /// could print into it, and nothing else.
    #[test]
    fn the_clipboard_kind_runs_only_the_stand_in() {
        use std::io::Write;
        let s = Scratch::new("clipkind");
        std::fs::write(
            s.home.join(".zprofile"),
            "echo from-zprofile\necho from-zprofile >&2\n",
        )
        .unwrap();
        let clip = |name: &'static str, input: &[u8]| {
            let v = argv(&[], s.dir.as_os_str(), &Kind::Clipboard(name), &[]);
            let mut c = s
                .command(&v)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            c.stdin.take().unwrap().write_all(input).unwrap();
            c.wait_with_output().unwrap()
        };
        let text = "ünï\n$HOME\n\n";
        let out = clip("pbcopy", text.as_bytes());
        assert!(out.status.success(), "{out:?}");
        assert_eq!(out.stdout, b"");
        let out = clip("pbpaste", b"");
        assert!(out.status.success(), "{out:?}");
        assert_eq!(out.stdout, text.as_bytes());
        assert!(!String::from_utf8_lossy(&out.stderr).contains("zprofile"));
        // A session pastes what sv2 put there, after what its login shell
        // printed: the reason sv2 does not use one.
        assert_eq!(s.stdout(&["pbpaste"]), format!("from-zprofile\n{text}"));

        let out = clip("sh", b"");
        assert_eq!(out.status.code(), Some(2));
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("expected pbcopy or pbpaste"), "{err}");
    }

    impl Scratch {
        /// The launcher asked for an agent whose candidates are `paths`.
        fn agent(&self, native: bool, script: &str, paths: &[&str], args: &[&str]) -> Output {
            let paths: Vec<String> = paths.iter().map(|p| (*p).to_string()).collect();
            let kind = Kind::Agent {
                name: "tool",
                native,
                install_script: script,
                wrapper: "",
                paths: &paths,
            };
            let v = argv(&[], self.dir.as_os_str(), &kind, &os(args));
            self.command(&v).stdin(Stdio::null()).output().unwrap()
        }
    }

    fn text(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }

    #[test]
    fn an_agent_is_the_first_candidate_that_is_a_program() {
        let s = Scratch::new("agent");
        let home = s.home.to_str().unwrap();
        // Not programs: missing, a directory, a file without the execute
        // bit, a name that is not a path.
        std::fs::create_dir_all(s.home.join("adir")).unwrap();
        std::fs::write(s.home.join("plain"), "").unwrap();
        let missing = format!("{home}/missing");
        let adir = format!("{home}/adir");
        let plain = format!("{home}/plain");
        let out = s.agent(
            false,
            "",
            &[&missing, &adir, &plain, "echo", "/bin/echo", "/bin/cat"],
            &["a b", "$HOME", "--", "*"],
        );
        assert_eq!(text(&out.stdout), "a b $HOME -- *\n");
        assert!(
            text(&out.stderr).contains("sv2: running /bin/echo as"),
            "{}",
            text(&out.stderr)
        );
        // The agent's exit status is the session's.
        let out = s.agent(false, "", &["/bin/sh"], &["-c", "exit 9"]);
        assert_eq!(out.status.code(), Some(9));
    }

    /// With a wrapper the wrapper runs, in the login shell's environment,
    /// and is given the program and the arguments unchanged; it decides
    /// what happens next. Without one the program runs itself.
    #[test]
    fn a_wrapper_runs_in_the_programs_place() {
        let s = Scratch::new("wrapper");
        let paths = vec!["/bin/echo".to_string()];
        let run = |wrapper: &str, args: &[&str]| {
            let kind = Kind::Agent {
                name: "tool",
                native: false,
                install_script: "",
                wrapper,
                paths: &paths,
            };
            let v = argv(&[], s.dir.as_os_str(), &kind, &os(args));
            s.command(&v).stdin(Stdio::null()).output().unwrap()
        };
        let wrapper = r#"set -euo pipefail
printf '%s|' "$0" "$PWD" "${PATH%%:*}" >&2
printf '[%s]' "$@" >&2
exec "$@"
"#;
        let out = run(wrapper, &["a b", "$HOME", "*", ""]);
        assert_eq!(text(&out.stdout), "a b $HOME * \n");
        let err = text(&out.stderr);
        assert!(err.contains("through the wrapper of tool"), "{err}");
        let home = s.home.to_str().unwrap();
        let dir = s.dir.to_str().unwrap();
        assert!(
            err.contains(&format!(
                "sv2-wrapper-tool|{dir}|{home}/.local/bin|[/bin/echo][a b][$HOME][*][]"
            )),
            "{err}"
        );
        // It may refuse; its status is the session's, and nothing runs.
        let out = run("echo refused >&2; exit 4", &["x"]);
        assert_eq!(out.status.code(), Some(4));
        assert_eq!(text(&out.stdout), "");
        // An empty wrapper is none.
        let out = run("", &["plain"]);
        assert_eq!(text(&out.stdout), "plain\n");
        assert!(!text(&out.stderr).contains("wrapper"));
    }

    /// What a definition sets with `env` reaches the agent as written,
    /// through the launcher and the login shell.
    #[test]
    fn a_definitions_variables_reach_the_agent() {
        let s = Scratch::new("env");
        let paths = vec!["/bin/sh".to_string()];
        let kind = Kind::Agent {
            name: "tool",
            native: false,
            install_script: "",
            wrapper: "",
            paths: &paths,
        };
        let env = os(&[r#"OPENCODE_PERMISSION={"*":"allow"}"#, "A_SECOND=two words"]);
        let v = argv(
            &env,
            s.dir.as_os_str(),
            &kind,
            &os(&["-c", r#"printf '%s|%s' "$OPENCODE_PERMISSION" "$A_SECOND""#]),
        );
        let out = s.command(&v).stdin(Stdio::null()).output().unwrap();
        assert_eq!(text(&out.stdout), r#"{"*":"allow"}|two words"#);
    }

    /// Text for an agent's system prompt is one argument of several lines.
    /// It reaches the agent as written, through the launcher and the login
    /// shell, and what follows it is still the user's.
    #[test]
    fn text_for_the_system_prompt_reaches_the_agent_as_one_argument() {
        let s = Scratch::new("prompt");
        let told =
            "# A heading\n\n    $SV_BROWSER_ENDPOINT\n- `quoted` \"twice\" 'thrice'; * \\ \u{e9}\n";
        let out = s.agent(
            false,
            "",
            &["/bin/sh"],
            &[
                "-c",
                r#"printf '%s|' "$#" "$@""#,
                "agent",
                "--append-system-prompt",
                told,
                "a b",
            ],
        );
        assert_eq!(
            text(&out.stdout),
            format!("3|--append-system-prompt|{told}|a b|")
        );
    }

    /// A browser definition from its parts, as `sv2` would read it.
    fn browser_def(name: &str, install: &str, start: &str, ready: &str) -> Browser {
        let toml = format!(
            "schema = 1\ndescription = \"d\"\nsummary = \"s\"\n{}[run]\nstart = \"start.sh\"\nready = '{ready}'\n",
            if install.is_empty() {
                ""
            } else {
                "[install.guest]\nscript = \"install.sh\"\n"
            }
        );
        Browser::parse(name, Path::new("/d"), &toml, &|f| {
            Ok(if f == "install.sh" { install } else { start }.to_string())
        })
        .unwrap()
    }

    /// A built-in definition, read without the check for a directory a
    /// sandbox could write, which a checkout in a workspace would fail.
    fn builtin_browser(name: &str) -> Browser {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../browsers")
            .join(name);
        let text = std::fs::read_to_string(dir.join("browser.toml")).unwrap();
        Browser::parse(name, &dir, &text, &|f| {
            std::fs::read_to_string(dir.join(f)).map_err(|e| crate::test_error(e.to_string()))
        })
        .unwrap()
    }

    /// The session's endpoint, with the browser `b` (and the host program
    /// `program`) and the environment `env`.
    fn browser_session(s: &Scratch, b: &Browser, program: &str, env: &[(&str, &str)]) -> Output {
        let v = argv_with_browser(
            &[],
            s.dir.as_os_str(),
            &b.launch_words(program),
            &Kind::Shell,
            &os(&["/bin/sh", "-c", r#"printf %s "$SV_BROWSER_ENDPOINT""#]),
        );
        let mut c = s.command(&v);
        c.env("TMPDIR", &s.root);
        for (k, v) in env {
            c.env(k, v);
        }
        c.stdin(Stdio::null()).output().unwrap()
    }

    fn gone(pid: &str) -> bool {
        !Command::new("/bin/kill")
            .args(["-0", pid.trim()])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
    }

    fn leftovers(s: &Scratch) -> bool {
        std::fs::read_dir(&s.root)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("sv2-browser."))
    }

    /// Wait up to five seconds for `done`.
    fn soon(done: impl Fn() -> bool) -> bool {
        for _ in 0..50 {
            if done() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        done()
    }

    #[test]
    fn a_browser_is_started_for_the_session_and_stopped_after_it() {
        let s = Scratch::new("browser");
        let record = s.root.join("record");
        let r = record.display();
        let b = browser_def(
            "fake",
            &format!("echo \"install $1\" >> '{r}'; echo installing"),
            &format!(
                "echo \"start $1 $$ $TMPDIR\" >> '{r}'\n: > \"$TMPDIR/storage\"\necho 'it said: ready on 127.0.0.1:4242.' >&2\nexec /bin/sleep 60"
            ),
            "ready on 127.0.0.1:{port}.",
        );
        let out = browser_session(&s, &b, "/host/program", &[]);
        assert_eq!(
            text(&out.stdout),
            "http://127.0.0.1:4242",
            "{}",
            text(&out.stderr)
        );
        let err = text(&out.stderr);
        assert!(
            err.contains("sv2: fake listens at http://127.0.0.1:4242"),
            "{err}"
        );
        // What the install script says is the user's to see.
        assert!(err.contains("installing"), "{err}");
        // Both scripts got the host's program; the start script a TMPDIR
        // of its own, in the browser's directory.
        let lines = std::fs::read_to_string(&record).unwrap();
        let lines: Vec<&str> = lines.lines().collect();
        assert_eq!(lines[0], "install /host/program");
        let start: Vec<&str> = lines[1].split(' ').collect();
        assert_eq!(start[..2], ["start", "/host/program"]);
        let (pid, tmp) = (start[2], start[3]);
        assert!(
            tmp.starts_with(s.root.join("sv2-browser.").to_str().unwrap())
                && tmp.ends_with("/tmp/"),
            "{tmp}"
        );
        // Stopped, and its directory removed with what it kept there,
        // soon after the session ends.
        assert!(soon(|| gone(pid)), "the browser is still running");
        assert!(
            soon(|| !leftovers(&s)),
            "the browser's directory is still there"
        );

        // SV_NO_BROWSER_INSTALL: the install script does not run.
        std::fs::remove_file(&record).unwrap();
        let out = browser_session(&s, &b, "", &[("SV_NO_BROWSER_INSTALL", "1")]);
        assert_eq!(text(&out.stdout), "http://127.0.0.1:4242");
        let lines = std::fs::read_to_string(&record).unwrap();
        assert!(lines.starts_with("start  "), "{lines}");
        assert!(!lines.contains("install"), "{lines}");
    }

    /// A browser that writes to its directory as it stops (Chrome writes
    /// its profile) still leaves nothing behind.
    #[test]
    fn a_browser_that_writes_as_it_stops_leaves_nothing() {
        let s = Scratch::new("lingering");
        let b = browser_def(
            "slow",
            "",
            "trap '/bin/sleep 0.3; /bin/mkdir -p \"$TMPDIR/profile/late\"; exit 0' TERM\n\
             echo 'on 127.0.0.1:4343' >&2\n\
             while :; do /bin/sleep 0.1; done",
            "on 127.0.0.1:{port}",
        );
        let out = browser_session(&s, &b, "", &[]);
        assert_eq!(
            text(&out.stdout),
            "http://127.0.0.1:4343",
            "{}",
            text(&out.stderr)
        );
        assert!(
            soon(|| !leftovers(&s)),
            "the browser's directory is still there"
        );
        // And it stays gone.
        std::thread::sleep(std::time::Duration::from_millis(1500));
        assert!(!leftovers(&s), "the browser's directory came back");
    }

    /// A browser that has stopped by itself before the session ends (Google
    /// Chrome does when its last window closes) leaves nothing either.
    #[test]
    fn a_browser_that_stopped_first_leaves_nothing() {
        let s = Scratch::new("stopped");
        let b = browser_def(
            "brief",
            "",
            "echo 'on 127.0.0.1:4444' >&2; /bin/sleep 0.3; exit 0",
            "on 127.0.0.1:{port}",
        );
        let v = argv_with_browser(
            &[],
            s.dir.as_os_str(),
            &b.launch_words(""),
            &Kind::Shell,
            &os(&["/bin/sleep", "1"]),
        );
        let out = s
            .command(&v)
            .env("TMPDIR", &s.root)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", text(&out.stderr));
        assert!(
            soon(|| !leftovers(&s)),
            "the browser's directory is still there"
        );
    }

    /// The built-in chrome starts the newest of Playwright's headless
    /// shells in the home, by number.
    #[test]
    fn chrome_prefers_the_newest_headless_shell_in_the_home() {
        use std::os::unix::fs::PermissionsExt;
        let s = Scratch::new("headless");
        let shell_at = |revision: &str, port: &str| {
            let dir = s.home.join(format!(
                "Library/Caches/ms-playwright/chromium_headless_shell-{revision}/chrome-headless-shell-mac-arm64"
            ));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("chrome-headless-shell");
            std::fs::write(
                &path,
                format!("#!/bin/sh\necho 'DevTools listening on ws://127.0.0.1:{port}/devtools/browser/x' >&2\nexec /bin/sleep 60\n"),
            )
            .unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        // 1000 is newer than 999, though it sorts before it; a directory
        // that is not a revision is not looked at.
        shell_at("999", "2999");
        shell_at("1000", "3000");
        shell_at("zzz", "4000");
        let chrome = builtin_browser("chrome");
        // Its install script finds the shell and installs nothing.
        let out = browser_session(&s, &chrome, "/nonexistent/npx", &[]);
        assert_eq!(
            text(&out.stdout),
            "http://127.0.0.1:3000",
            "{}",
            text(&out.stderr)
        );
        let err = text(&out.stderr);
        assert!(!err.contains("installing"), "{err}");
        assert!(!err.contains("using Google Chrome"), "{err}");
    }

    /// The built-in moli and moli-lite: the one in the sandbox home, with
    /// --layout and without it, no color in its log, and storage in the
    /// session's TMPDIR.
    #[test]
    fn moli_is_the_one_in_the_home() {
        use std::os::unix::fs::PermissionsExt;
        let s = Scratch::new("moli");
        let moli = builtin_browser("moli");
        let no_install = [("SV_NO_BROWSER_INSTALL", "1")];

        // None in the home, and none to be installed: no session.
        let out = browser_session(&s, &moli, "", &no_install);
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(text(&out.stdout), "");
        assert!(
            text(&out.stderr).contains("the browser moli did not start"),
            "{}",
            text(&out.stderr)
        );

        // A stand-in that says where it listens as Moli does, colors
        // included unless NO_COLOR is set.
        let record = s.root.join("record");
        let bin = s.home.join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let path = bin.join("moli");
        std::fs::write(
            &path,
            format!(
                "#!/bin/sh\nprintf '%s|%s|%s\\n' \"$*\" \"$NO_COLOR\" \"$TMPDIR\" > '{}'\n\
                 printf '2026-12-01T00:00:00Z \\033[32m INFO\\033[0m protocol server listening addr=127.0.0.1:5151\\n' >&2\n\
                 exec /bin/sleep 60\n",
                record.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        // moli has layout, moli-lite the same program without it.
        for (b, args) in [
            (&moli, "serve --layout --host 127.0.0.1 --port 0"),
            (
                &builtin_browser("moli-lite"),
                "serve --host 127.0.0.1 --port 0",
            ),
        ] {
            let out = browser_session(&s, b, "", &no_install);
            assert_eq!(
                text(&out.stdout),
                "http://127.0.0.1:5151",
                "{}",
                text(&out.stderr)
            );
            let line = std::fs::read_to_string(&record).unwrap();
            let fields: Vec<&str> = line.trim_end().split('|').collect();
            assert_eq!(fields[0], args, "{}", b.name);
            assert_eq!(fields[1], "1", "NO_COLOR");
            assert!(fields[2].ends_with("/tmp/"), "{}", fields[2]);
            assert!(
                soon(|| !leftovers(&s)),
                "the browser's directory is still there"
            );
        }
    }

    #[test]
    fn a_browser_that_does_not_start_stops_the_session() {
        let s = Scratch::new("nobrowser");
        let run = |start: &str| {
            let b = browser_def("fake", "", start, "on {port}");
            let v = argv_with_browser(
                &[],
                s.dir.as_os_str(),
                &b.launch_words(""),
                &Kind::Shell,
                &os(&["/bin/echo", "the session ran"]),
            );
            s.command(&v)
                .env("TMPDIR", &s.root)
                .stdin(Stdio::null())
                .output()
                .unwrap()
        };
        // It ends without saying where it listens.
        let out = run("echo 'no display' >&2; exit 1");
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(text(&out.stdout), "");
        let err = text(&out.stderr);
        assert!(err.contains("the browser fake did not start"), "{err}");
        assert!(err.contains("no display"), "{err}");
        // It says nothing at all.
        let out = run("exit 0");
        assert_eq!(out.status.code(), Some(1));
        assert!(text(&out.stderr).contains("did not start, and said nothing"));
        assert!(soon(|| !leftovers(&s)));
    }

    /// A stand-in for xcrun: it prints what simctl prints, in simctl's
    /// own shape, writes down what it was asked, and refuses to create an
    /// iPhone 18, which the newest runtime here does not take.
    fn stand_in_xcrun(s: &Scratch, dead: u32, runtimes: &str) -> String {
        use std::os::unix::fs::PermissionsExt;
        let path = s.root.join("xcrun");
        let (log, me) = (s.root.join("xcrun.log"), std::process::id());
        let text = format!(
            r#"#!/bin/sh
[ "$1" = simctl ] || exit 64
shift
echo "$*" >> '{log}'
case "$1 $2" in
"list devices") cat <<'END'
== Devices ==
-- iOS 26.4 --
    iPhone 17 (11111111-1111-4111-8111-111111111111) (Shutdown) 
    sv2-ios-{dead} (22222222-2222-4222-8222-222222222222) (Shutdown) 
    sv2-ios-{me} (33333333-3333-4333-8333-333333333333) (Booted) 
    sv2-ios-x (44444444-4444-4444-8444-444444444444) (Shutdown) 
END
;;
"list runtimes") cat <<'END'
== Runtimes ==
{runtimes}
END
;;
"list devicetypes") cat <<'END'
== Device Types ==
iPhone 9 (com.apple.CoreSimulator.SimDeviceType.iPhone-9)
iPhone 17 (com.apple.CoreSimulator.SimDeviceType.iPhone-17)
iPhone 18 Pro (com.apple.CoreSimulator.SimDeviceType.iPhone-18-Pro)
iPhone Air (com.apple.CoreSimulator.SimDeviceType.iPhone-Air)
iPad Pro 13-inch (M5) (com.apple.CoreSimulator.SimDeviceType.iPad-Pro-13-inch-M5-12GB)
END
;;
create\ *) case "$3" in *iPhone-18*) echo "Incompatible device" >&2; exit 1;; esac
    echo AAAAAAAA-0000-4000-8000-00000000ABCD ;;
esac
"#,
            log = log.display()
        );
        std::fs::write(&path, text).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path.to_str().unwrap().to_string()
    }

    const RUNTIMES: &str = "iOS 9.3 (9.3 - 13E233) - com.apple.CoreSimulator.SimRuntime.iOS-9-3
iOS 26.4 (26.4.1 - 23E254a) - com.apple.CoreSimulator.SimRuntime.iOS-26-4
iOS 26.10 (26.10 - 23K10) - com.apple.CoreSimulator.SimRuntime.iOS-26-10
iOS 27.0 (27.0 - 24A434) - com.apple.CoreSimulator.SimRuntime.iOS-27-0 (unavailable, runtime path not found)
watchOS 30.1 (30.1 - 23S36) - com.apple.CoreSimulator.SimRuntime.watchOS-30-1";

    /// A process ID that is not running.
    fn dead_pid() -> u32 {
        let mut child = Command::new("/usr/bin/true").spawn().unwrap();
        let pid = child.id();
        child.wait().unwrap();
        pid
    }

    /// With --ios the launcher makes the session a simulator of its own
    /// (the newest runtime that is there, the newest iPhone it takes),
    /// deletes what a killed session left, and takes its own away again
    /// when the session has ended.
    #[test]
    fn a_simulator_is_made_for_the_session_and_deleted_after_it() {
        let s = Scratch::new("ios");
        let dead = dead_pid();
        let xcrun = stand_in_xcrun(&s, dead, RUNTIMES);
        let v = argv_with(
            &[],
            s.dir.as_os_str(),
            &[],
            Some(&xcrun),
            &Kind::Shell,
            &os(&[
                "/bin/sh",
                "-c",
                r#"printf '%s %s' "$SV_IOS_SIMULATOR_UDID" "$$""#,
            ]),
        );
        let out = s
            .command(&v)
            .env("SV_NO_IOSEF_INSTALL", "1")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", text(&out.stderr));
        let said = text(&out.stdout);
        let (udid, pid) = said.split_once(' ').unwrap();
        assert_eq!(udid, "AAAAAAAA-0000-4000-8000-00000000ABCD");
        assert!(text(&out.stderr).contains("is booting for this session"));

        let log = || std::fs::read_to_string(s.root.join("xcrun.log")).unwrap_or_default();
        // Shut down and deleted soon after the session has ended.
        let mut waited = 0;
        while !log().contains(&format!("delete {udid}")) && waited < 80 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            waited += 1;
        }
        let log = log();
        let lines: Vec<&str> = log.lines().collect();
        // The one whose session is gone, and neither the one of a session
        // that is alive (this test's process) nor one named otherwise.
        assert!(
            lines.contains(&"delete 22222222-2222-4222-8222-222222222222"),
            "{log}"
        );
        assert!(
            !log.contains("33333333") && !log.contains("44444444"),
            "{log}"
        );
        // 26.10 is newer than 26.4 and than 9.3; 27.0 is not there. The
        // iPhone 18 is refused, so it is the 17; never the iPad.
        let created: Vec<&&str> = lines.iter().filter(|l| l.starts_with("create ")).collect();
        let runtime = "com.apple.CoreSimulator.SimRuntime.iOS-26-10";
        assert_eq!(
            created,
            [
                &format!("create sv2-ios-{pid} com.apple.CoreSimulator.SimDeviceType.iPhone-18-Pro {runtime}").as_str(),
                &format!("create sv2-ios-{pid} com.apple.CoreSimulator.SimDeviceType.iPhone-17 {runtime}").as_str(),
            ],
            "{log}"
        );
        for wanted in [
            format!("boot {udid}"),
            format!("shutdown {udid}"),
            format!("delete {udid}"),
        ] {
            assert!(lines.contains(&wanted.as_str()), "{wanted}\n{log}");
        }
        let at = |what: &str| lines.iter().position(|l| *l == what).unwrap();
        assert!(at(&format!("shutdown {udid}")) < at(&format!("delete {udid}")));
        // Accessibility is set in the device's own settings before it
        // boots, and nothing of the simulator's is restarted after.
        assert!(
            !log.contains("spawn") && !log.contains("bootstatus"),
            "{log}"
        );
        let prefs = s.home.join(format!(
            "Library/Developer/CoreSimulator/Devices/{udid}/data/Library/Preferences/com.apple.Accessibility.plist"
        ));
        assert!(prefs.is_file(), "{}", prefs.display());
    }

    #[test]
    fn without_a_runtime_or_xcrun_a_session_with_ios_does_not_start() {
        let s = Scratch::new("noios");
        let run = |xcrun: &str| {
            let v = argv_with(
                &[],
                s.dir.as_os_str(),
                &[],
                Some(xcrun),
                &Kind::Shell,
                &os(&["/bin/echo", "the session ran"]),
            );
            s.command(&v)
                .env("SV_NO_IOSEF_INSTALL", "1")
                .stdin(Stdio::null())
                .output()
                .unwrap()
        };
        // Only a runtime that is not there, and one for a watch.
        let xcrun = stand_in_xcrun(
            &s,
            1,
            "iOS 27.0 (27.0 - 24A434) - com.apple.CoreSimulator.SimRuntime.iOS-27-0 (unavailable, runtime path not found)\nwatchOS 30.1 (30.1 - 23S36) - com.apple.CoreSimulator.SimRuntime.watchOS-30-1",
        );
        let out = run(&xcrun);
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(text(&out.stdout), "");
        assert!(
            text(&out.stderr).contains("no iOS simulator runtime"),
            "{}",
            text(&out.stderr)
        );
        assert!(!std::fs::read_to_string(s.root.join("xcrun.log"))
            .unwrap()
            .contains("create"));
        for bad in ["/nonexistent/xcrun", "xcrun"] {
            let out = run(bad);
            assert_eq!(out.status.code(), Some(127), "{bad}");
            assert_eq!(text(&out.stdout), "");
        }
        // Without the option a session has none of it.
        assert_eq!(
            s.stdout(&[
                "/bin/sh",
                "-c",
                r#"printf '%s' "${SV_IOS_SIMULATOR_UDID-unset}""#
            ]),
            "unset"
        );
    }

    #[test]
    fn a_simulator_goes_after_a_browser_on_the_command_line() {
        let v = argv_with(
            &[],
            OsStr::new("/ws"),
            &os(&["browser", "c", "", "R", "", "S"]),
            Some(XCRUN),
            &Kind::Shell,
            &os(&["x"]),
        );
        assert_eq!(
            v[6..],
            os(&[
                "/ws",
                "browser",
                "c",
                "",
                "R",
                "",
                "S",
                "ios",
                "/usr/bin/xcrun",
                "shell",
                "x"
            ])
        );
        // The launcher wants a KIND after it.
        let out = Command::new("/bin/bash")
            .args(["-c", LAUNCHER, "sv2-launch", "/", "ios", "/usr/bin/true"])
            .env_clear()
            .env("HOME", "/nonexistent")
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2));
    }

    #[test]
    fn a_missing_agent_is_installed_only_when_asked() {
        let s = Scratch::new("native");
        let home = s.home.to_str().unwrap();
        let tool = format!("{home}/.local/bin/tool");
        let install = r#"mkdir -p "$HOME/.local/bin"
printf '#!/bin/sh\necho "tool ran: $*"\n' > "$HOME/.local/bin/tool"
chmod +x "$HOME/.local/bin/tool"
echo "installer says hello" >&2
"#;

        // Not asked: nothing is installed, and nothing runs.
        let out = s.agent(false, install, &[&tool], &["x"]);
        assert_eq!(out.status.code(), Some(127));
        assert_eq!(text(&out.stdout), "");
        assert!(text(&out.stderr).contains("tool is not installed in this sandbox"));
        assert!(!Path::new(&tool).exists());
        // Asked, with no installer: the same.
        assert_eq!(s.agent(true, "", &[&tool], &[]).status.code(), Some(127));

        // An installer that fails stops the session with its status.
        let out = s.agent(true, "echo broken >&2; exit 3", &[&tool], &["x"]);
        assert_eq!(out.status.code(), Some(3));
        assert_eq!(text(&out.stdout), "");
        // One that succeeds without producing the program is reported.
        let out = s.agent(true, "true", &[&tool], &["x"]);
        assert_eq!(out.status.code(), Some(127));
        assert!(text(&out.stderr).contains("none of these exists"));

        // Asked: installed, then run with the arguments.
        let out = s.agent(true, install, &[&tool], &["one", "two words"]);
        assert_eq!(text(&out.stdout), "tool ran: one two words\n");
        let err = text(&out.stderr);
        assert!(err.contains("installing tool in the sandbox home"), "{err}");
        assert!(err.contains("installer says hello"), "{err}");

        // Present now: the installer is not run again.
        let out = s.agent(true, "echo again >&2; exit 5", &[&tool], &["x"]);
        assert_eq!(text(&out.stdout), "tool ran: x\n");
        assert!(!text(&out.stderr).contains("again"));
    }

    #[test]
    fn the_launcher_checks_its_list_of_paths() {
        let s = Scratch::new("paths");
        let bash = |args: &[&str]| {
            Command::new("/bin/bash")
                .args(["-c", LAUNCHER, "sv2-launch", "/"])
                .args(args)
                .env_clear()
                .env("HOME", &s.home)
                .output()
                .unwrap()
                .status
                .code()
        };
        // A count that is not a number, is zero, or exceeds what follows.
        assert_eq!(bash(&["agent", "tool", "0", "", ""]), Some(2));
        assert_eq!(
            bash(&["agent", "tool", "0", "", "", "x", "/bin/echo"]),
            Some(2)
        );
        assert_eq!(bash(&["agent", "tool", "0", "", "", "0"]), Some(2));
        // "probe" is no longer a kind: sv2 does not ask a sandbox what it has.
        assert_eq!(bash(&["probe", "1", "/bin/echo"]), Some(2));
        assert_eq!(
            bash(&["agent", "tool", "0", "", "", "3", "/bin/echo", "x"]),
            Some(2)
        );
        // The count separates paths from arguments: "/bin/cat" is an
        // argument here, not a candidate.
        let out = Command::new("/bin/bash")
            .args([
                "-c",
                LAUNCHER,
                "sv2-launch",
                "/",
                "agent",
                "tool",
                "0",
                "",
                "",
            ])
            .args(["1", "/bin/echo", "/bin/cat"])
            .env_clear()
            .env("HOME", &s.home)
            .output()
            .unwrap();
        assert_eq!(text(&out.stdout), "/bin/cat\n");
    }

    #[test]
    fn the_launcher_refuses_what_it_does_not_know() {
        let s = Scratch::new("usage");
        let bash = |args: &[&str]| {
            Command::new("/bin/bash")
                .args(["-c", LAUNCHER, "sv2-launch"])
                .args(args)
                .env_clear()
                .env("HOME", &s.home)
                .output()
                .unwrap()
        };
        assert_eq!(bash(&[]).status.code(), Some(2));
        assert_eq!(bash(&["/"]).status.code(), Some(2));
        let out = bash(&["/", "claude", "/bin/echo", "ran"]);
        assert_eq!(out.status.code(), Some(2));
        assert_eq!(String::from_utf8_lossy(&out.stdout), "");
    }
}

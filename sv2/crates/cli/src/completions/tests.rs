use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::*;

/// Names that say which list they came from, so that a test sees which
/// one was asked for.
struct Fake;

impl Names for Fake {
    fn agents(&self) -> Vec<String> {
        strings(&["shell", "claude", "codex"])
    }
    fn definitions(&self, kind: DefKind) -> Vec<String> {
        match kind {
            DefKind::Agent => strings(&["claude", "codex"]),
            DefKind::Browser => strings(&["chrome", "moli"]),
        }
    }
    fn profiles(&self) -> Vec<String> {
        strings(&["default", "work"])
    }
    fn policies(&self, which: Which) -> Vec<String> {
        match which {
            Which::All => strings(&["sv2/default", "sv2/component/core", "mine"]),
            Which::Settable => strings(&["sv2/default", "mine"]),
            Which::Yours => strings(&["mine"]),
        }
    }
    fn sessions(&self) -> Vec<String> {
        strings(&["0A1B2C3D", "9F8E7D6C"])
    }
}

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_string()).collect()
}

/// The words offered after `line`; its last word is the one being typed,
/// and a line ending in a space types a new, empty one.
fn at(line: &str) -> Reply {
    let mut words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
    let current = if line.ends_with(' ') || line.is_empty() {
        String::new()
    } else {
        words.pop().unwrap_or_default()
    };
    complete(&words, &current, &Fake)
}

fn offers(line: &str, want: &[&str]) {
    assert_eq!(at(line), Reply::Words(strings(want)), "after '{line}'");
}

fn offers_nothing(line: &str) {
    offers(line, &[]);
}

#[test]
fn the_first_word_is_a_command_or_an_agent() {
    let Reply::Words(first) = at("") else {
        panic!("not words")
    };
    for name in SUBCOMMANDS.iter().chain(&["shell", "claude", "codex"]) {
        assert!(first.iter().any(|w| w == name), "{name}");
    }
    assert!(!first.iter().any(|w| w.starts_with('-')));
}

#[test]
fn options_before_the_agent() {
    let Reply::Words(options) = at("-") else {
        panic!("not words")
    };
    for o in [
        "--profile=",
        "--write-scope=workspace",
        "--write-scope=project",
        "--write-dir",
        "--write-repo",
        "--native",
        "--version",
    ] {
        assert!(options.iter().any(|w| w == o), "{o}");
    }
    // --write-workspace is gone: --write-scope=workspace says it.
    assert!(!options.iter().any(|w| w.contains("write-workspace")));
    // --ios and -b are gone: a profile's policy gives the simulator, and
    // its settings the browser.
    for gone in ["--ios", "--browser=", "-b="] {
        assert!(!options.iter().any(|w| w == gone), "{gone}");
    }
    // --write-dir and --write-repo take a path, and then comes the agent.
    assert_eq!(at("--write-dir "), Reply::Files);
    assert_eq!(at("run --write-dir ../x"), Reply::Files);
    assert_eq!(at("--write-repo "), Reply::Files);
    offers("--write-dir ../x ", &["run", "shell", "claude", "codex"]);
    offers("--write-repo ../x ", &["run", "shell", "claude", "codex"]);
    // --allow-write is gone.
    assert!(!options.iter().any(|w| w == "--allow-write"));
    offers(
        "--write-scope=project ",
        &["run", "shell", "claude", "codex"],
    );
    offers("--write-dir -x ", &["run", "shell", "claude", "codex"]);
    // After options, the commands that take them, as in args::parse.
    offers("--native ", &["run", "shell", "claude", "codex"]);
    offers("-p work --native ", &["run", "shell", "claude", "codex"]);
    offers("-p ", &["default", "work"]);
    offers("--profile ", &["default", "work"]);
    let with_profile = &[
        "run",
        "clipboard",
        "github",
        "repo",
        "audit",
        "shell",
        "claude",
        "codex",
    ];
    offers("-p work ", with_profile);
    offers("--profile=work ", with_profile);
    offers("-p=work --profile work ", with_profile);
    offers("--profile=", &["--profile=default", "--profile=work"]);
    offers("-p=w", &["-p=default", "-p=work"]);
    offers(
        "--color=",
        &["--color=auto", "--color=always", "--color=never"],
    );
    let Reply::Words(after_run) = at("run -") else {
        panic!("not words")
    };
    assert!(!after_run.iter().any(|w| w == "--version"));
}

#[test]
fn a_command_after_options_completes_as_without_them() {
    offers("-p work github ", GITHUB_VERBS);
    offers("-p work gi ", GITHUB_VERBS);
    assert_eq!(at("-p work github key "), at("github key "));
    assert_eq!(at("-p work github token --"), at("github token --"));
    assert_eq!(at("--profile=work clipboard "), at("clipboard "));
    offers("-p work run ", &["shell", "claude", "codex"]);
    offers("-p work run -p ", &["default", "work"]);
}

#[test]
fn the_words_after_the_agent_are_its_own() {
    offers_nothing("claude ");
    offers_nothing("claude --mo");
    offers_nothing("run claude ");
    offers_nothing("-p work claude -");
    offers_nothing("cl ");
}

#[test]
fn color_is_not_a_command_word() {
    // take_color takes it out before the parser sees the command.
    let Reply::Words(first) = at("--color=never ") else {
        panic!("not words")
    };
    assert!(first.iter().any(|w| w == "policy"));
    offers("--color=never run ", &["shell", "claude", "codex"]);
    offers("run --color=never ", &["shell", "claude", "codex"]);
}

#[test]
fn verbs_and_names_of_profile_and_policy() {
    offers("profile ", PROFILE_VERBS);
    offers("profile set ", &["default", "work"]);
    offers("profile remove ", &["default", "work"]);
    offers_nothing("profile add ");
    // After the name: the options that take a value and are not given
    // yet, each toggle not given yet (both ways), the write scope when not
    // given (both), and those that take a path, always.
    let toggles = [
        "--native",
        "--no-native",
        "--pbcopy=decline",
        "--pbcopy=default",
        "--audit-recorder=off",
        "--audit-recorder=on",
        "--git=separate",
        "--git=shared",
        "--write-scope=workspace",
        "--write-scope=project",
    ];
    let paths = [
        "--write-dir=",
        "--no-write-dir=",
        "--write-repo=",
        "--no-write-repo=",
    ];
    // And --no-policy-warnings, until it is given.
    let with = |valued: &[&'static str], toggles: &[&'static str]| -> Vec<&'static str> {
        [valued, toggles, &paths[..], &["--no-policy-warnings"]].concat()
    };
    offers(
        "profile add new ",
        &with(
            &[
                "--policy=",
                "--simulators=",
                "--test-simulators=",
                "--browser=",
            ],
            &toggles,
        ),
    );
    offers(
        "profile set work --policy=mine ",
        &with(
            &["--simulators=", "--test-simulators=", "--browser="],
            &toggles,
        ),
    );
    offers(
        "profile set work --simulators 2 ",
        &with(&["--policy=", "--test-simulators=", "--browser="], &toggles),
    );
    offers(
        "profile set work --test-simulators=default --simulators=2 ",
        &with(&["--policy=", "--browser="], &toggles),
    );
    offers(
        "profile set work --browser=moli ",
        &with(
            &["--policy=", "--simulators=", "--test-simulators="],
            &toggles,
        ),
    );
    // A toggle given either way, or as -D, is not offered again, nor the
    // write scope; a path option is, and its value is a file.
    let all = [
        "--policy=",
        "--simulators=",
        "--test-simulators=",
        "--browser=",
    ];
    offers(
        "profile set work --no-native -D --audit-recorder=on --write-dir lib ",
        &with(&all, &toggles[6..]),
    );
    offers(
        "profile set work --write-scope=project --write-dir=a --write-dir=b ",
        &with(&all, &toggles[..8]),
    );
    assert_eq!(at("profile set work --write-dir "), Reply::Files);
    assert_eq!(
        at("profile add new --native --no-write-repo "),
        Reply::Files
    );
    offers("profile set work --browser ", &["chrome", "moli", "none"]);
    offers(
        "profile add new --browser=",
        &["--browser=chrome", "--browser=moli", "--browser=none"],
    );
    // Given anywhere in `sv2 profile`, it is not offered again, and the rest
    // is completed as if it were not there.
    offers(
        "profile set work --no-policy-warnings --policy=mine ",
        &[
            &["--simulators=", "--test-simulators=", "--browser="][..],
            &toggles,
            &paths,
        ]
        .concat(),
    );
    offers("profile --no-policy-warnings set ", &["default", "work"]);
    offers("--no-policy-warnings profile ", PROFILE_VERBS);
    offers_nothing("profile set work --test-simulators ");
    offers_nothing("profile set work --simulators ");
    offers("profile add new --policy ", &["sv2/default", "mine"]);
    offers(
        "profile set work --policy=",
        &["--policy=sv2/default", "--policy=mine"],
    );
    offers_nothing("profile list ");

    offers("policy ", POLICY_VERBS);
    offers("policy list ", Listed::WORDS);
    offers(
        "policy show ",
        &["sv2/default", "sv2/component/core", "mine"],
    );
    offers("policy show mine ", &["--expanded"]);
    offers(
        "policy check ",
        &["sv2/default", "sv2/component/core", "mine"],
    );
    offers("policy check mine ", &["--replay"]);
    assert_eq!(at("policy check mine --replay "), Reply::Files);
    offers("policy edit ", &["mine"]);
    offers("policy remove ", &["mine"]);
    offers("policy rename ", &["mine"]);
    offers_nothing("policy rename mine ");
    offers_nothing("policy new ");
    offers("policy new x ", &["--from=", "--again"]);
    offers(
        "policy new x --from ",
        &["sv2/default", "sv2/component/core", "mine"],
    );
    offers(
        "policy new x --from=",
        &[
            "--from=sv2/default",
            "--from=sv2/component/core",
            "--from=mine",
        ],
    );
}

#[test]
fn shortened_words_count_as_the_parser_counts_them() {
    offers("pol sh ", &["sv2/default", "sv2/component/core", "mine"]);
    offers("prof se ", &["default", "work"]);
    offers("prof sh ", &["default", "work"]);
    // Ambiguous: profile or policy.
    offers_nothing("p ");
    // `remove` is never shortened.
    offers_nothing("policy rem ");
    offers_nothing("unknown ");
}

#[test]
fn definitions() {
    offers("agent ", DEF_VERBS);
    offers("agent describe ", &["claude", "codex"]);
    offers("browser describe ", &["chrome", "moli"]);
    offers("browser new mine ", &["--from="]);
    offers("browser new mine --from ", &["chrome", "moli"]);
    offers("agent new mine --from=", &["--from=claude", "--from=codex"]);
    offers_nothing("agent list ");
}

#[test]
fn the_other_commands() {
    let Reply::Words(help) = at("help ") else {
        panic!("not words")
    };
    for name in TOPICS.iter().chain(SUBCOMMANDS).chain(&["claude"]) {
        assert!(help.iter().any(|w| w == name), "{name}");
    }
    offers_nothing("help all ");
    offers("help host ", HOST_VERBS);
    offers("help gi ", GITHUB_VERBS);
    offers("help profile ", PROFILE_VERBS);
    offers_nothing("help policy ");
    offers_nothing("help host user ");
    offers("host ", HOST_VERBS);
    offers("ho c ", Shell::WORDS);
    offers("github ", GITHUB_VERBS);
    offers_nothing("github x ");
    offers("github t ", &["login", "status", "logout", "url"]);
    offers("profile ", PROFILE_VERBS);
    // The old names are not offered, and complete nothing.
    for (old, _) in args::MOVED {
        assert!(!help.iter().any(|w| w == old), "{old}");
        offers_nothing(&format!("{old} "));
    }
    offers("host completions ", Shell::WORDS);
    offers_nothing("host completions zsh ");
    for name in ["uninstall", "host uninstall"] {
        offers(&format!("{name} "), &["--all-profiles"]);
        offers(
            &format!("{name} --all-profiles "),
            &["--discard-ignored", "--force"],
        );
    }
    // The other names of `install` and `uninstall` are never offered.
    assert!(!HOST_VERBS.iter().any(|v| v.contains("install")));
    offers_nothing("install ");
    offers("host user ", USER_VERBS);
    offers_nothing("host install ");
    offers_nothing("doctor ");
    let audit_options = [
        "--profile=",
        "--session=",
        "--last=",
        "--all",
        "--json",
        "--save",
    ];
    let mut first = vec!["watch", "suggest"];
    first.extend(audit_options);
    offers("audit ", &first);
    offers("audit --", &audit_options);
    // watch takes no --last and no --save (TASK-0127).
    offers(
        "audit watch ",
        &[
            "--profile=",
            "--session=",
            "--every-session",
            "--all",
            "--json",
        ],
    );
    offers("audit watch -p work ", &["--all", "--json"]);
    offers("audit watch --every-session --json ", &["--all"]);
    offers("audit watch --session=0A1B ", &["--all", "--json"]);
    assert_eq!(at("audit --session 0A1B --save "), Reply::Files);
    offers("audit --session 0A1B --save x ", &["--all", "--force"]);
    offers("audit --save=x --force ", &["--session=", "--all"]);
    offers("audit --session=0A1B ", &["--all", "--json", "--save"]);
    offers("audit -p ", &["default", "work"]);
    offers("audit --profile=", &["--profile=default", "--profile=work"]);
    // --session: the caller's recent sessions, as Names gives them.
    offers("audit --session ", &["0A1B2C3D", "9F8E7D6C"]);
    offers(
        "audit --session=",
        &["--session=0A1B2C3D", "--session=9F8E7D6C"],
    );
    offers("audit watch --session ", &["0A1B2C3D", "9F8E7D6C"]);
    offers(
        "audit suggest --session=0",
        &["--session=0A1B2C3D", "--session=9F8E7D6C"],
    );
    offers_nothing("audit --last ");
    offers_nothing("audit --last=");
    offers("audit -p work ", &["--last=", "--all", "--json"]);
    offers("audit -p=work --last=2h ", &["--all", "--json"]);
    offers("audit suggest ", &["--profile=", "--session=", "--last="]);
    offers("audit suggest --session 0A1B ", &[]);
    offers("audit suggest -p work ", &["--last="]);
    assert_eq!(at("repair "), Reply::Files);
    offers_nothing("repair x ");
    // `profile repair` is `repair`: completed in full, never offered, and
    // not a prefix's match.
    assert_eq!(at("profile repair "), Reply::Files);
    offers_nothing("profile repair x ");
    assert!(!PROFILE_VERBS.contains(&"repair"));
    offers_nothing("profile rep ");
    offers("profile migrate ", &["default", "work"]);
    offers_nothing("profile migrate work ");
    offers("profile migrate -", &["--from", "--dry-run"]);
    assert_eq!(at("profile migrate --from "), Reply::Files);
    offers("profile migrate --from x ", &["default", "work"]);

    offers("clipboard ", &["copy", "paste"]);
    offers("clipboard -p work ", &["copy", "paste"]);
    offers("clipboard --profile ", &["default", "work"]);
    offers("clipboard paste ", &["--force"]);
    offers_nothing("clipboard copy ");
    offers("github token ", &["login", "status", "logout", "url"]);
    offers_nothing("github token status ");
    offers_nothing("github token --owner ");
    offers(
        "github token -",
        &[
            "--profile=",
            "--owner=",
            "--days=",
            "--no-browser",
            "--classic",
        ],
    );
    offers(
        "github token --profile=",
        &["--profile=default", "--profile=work"],
    );
    offers("github key -", &["--profile=", "--write"]);
    offers_nothing("github key ");
}

#[test]
fn the_reply_as_the_scripts_read_it() {
    assert_eq!(Reply::Files.text(), "files\n");
    assert_eq!(Reply::Words(Vec::new()).text(), "words\n");
    assert_eq!(
        Reply::Words(strings(&["a", "--b="])).text(),
        "words\na\n--b=\n"
    );
}

// ---------------------------------------------------------------------------
// The scripts, run by the shells of this Mac
// ---------------------------------------------------------------------------

/// A directory of the test's own, removed when it ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir =
            std::env::temp_dir().join(format!("sv2-completions-{name}.{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        Scratch(dir)
    }

    /// An `sv2` that prints `reply` and writes its arguments, one a line,
    /// to `args` beside it: the script's half of the exchange.
    fn stub(&self, reply: &str) {
        let args = self.0.join("args");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\nprintf '%s' '{reply}'\n",
            args.display()
        );
        let path = self.0.join("sv2");
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// The arguments the stub was given.
    fn args(&self) -> Vec<String> {
        std::fs::read_to_string(self.0.join("args"))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `shell -c program`, with the stub first on PATH; its stdout.
fn run_shell(shell: &str, dir: &Path, program: &str) -> String {
    let path = format!("{}:/usr/bin:/bin", dir.display());
    // No startup files: the developer's own must not change the result.
    let quiet: &[&str] = if shell.ends_with("zsh") {
        &["-f"]
    } else {
        &["--noprofile", "--norc"]
    };
    let out = Command::new(shell)
        .args(quiet)
        .args(["-c", program])
        .env("PATH", path)
        .env_remove("BASH_ENV")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{shell}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn every_script_is_valid_for_its_shell() {
    for (shell, script) in [
        ("/bin/zsh", Shell::Zsh.script()),
        ("/bin/bash", Shell::Bash.script()),
    ] {
        let mut child = Command::new(shell)
            .arg("-n")
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        std::io::Write::write_all(&mut child.stdin.take().unwrap(), script.as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "{shell}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    // fish is not on every Mac; check it where it is.
    if let Ok(status) = Command::new("fish")
        .args(["-n", "-c", Shell::Fish.script()])
        .stderr(Stdio::null())
        .status()
    {
        assert!(status.success(), "fish -n");
    }
}

/// The bash script under the /bin/bash 3.2 of macOS: what it sends sv2,
/// and what it makes of the reply.
#[test]
fn bash_script_asks_sv2_and_offers_its_words() {
    let scratch = Scratch::new("bash");
    scratch.stub("words\npolicy\nprofile\n--profile=\nrun\n");
    let script = Shell::Bash.script();
    let complete = |line: &str| {
        let program = format!(
            "{script}\nCOMP_LINE='{line}'; COMP_POINT=${{#COMP_LINE}}\n\
             _sv2\nprintf '[%s]\\n' \"${{COMPREPLY[@]}}\""
        );
        run_shell("/bin/bash", &scratch.0, &program)
    };
    // The words before the cursor, then the one typed; offered with a
    // space after them, except after '='.
    assert_eq!(complete("sv2 p"), "[policy ]\n[profile ]\n");
    assert_eq!(scratch.args(), ["host", "completions", "complete", "p"]);
    assert_eq!(
        complete("sv2 -p work "),
        "[policy ]\n[profile ]\n[--profile=]\n[run ]\n"
    );
    assert_eq!(
        scratch.args(),
        ["host", "completions", "complete", "-p", "work", ""]
    );
    // bash replaces only what follows '=': the candidates lose the rest.
    scratch.stub("words\n--profile=default\n--profile=work\n");
    assert_eq!(complete("sv2 --profile=w"), "[work ]\n");
    // A path: bash's own completion (-o default), so nothing here.
    scratch.stub("files\n");
    assert_eq!(complete("sv2 repair "), "[]\n");
}

/// The zsh script, with compadd and _files stood in for: zsh has them
/// only inside its completion system.
#[test]
fn zsh_script_asks_sv2_and_offers_its_words() {
    let scratch = Scratch::new("zsh");
    scratch.stub("words\npolicy\n--profile=\n");
    let script = Shell::Zsh.script();
    let complete = |words: &str, current: usize| {
        let program = format!(
            "compdef() {{ }}\n{script}\n\
             compadd() {{ print -r -- \"compadd $*: ${{(P)${{@[-1]}}}}\" }}\n\
             _files() {{ print -r -- _files }}\n\
             words=({words}); CURRENT={current}\n_sv2"
        );
        run_shell("/bin/zsh", &scratch.0, &program)
    };
    assert_eq!(
        complete("sv2 -p \"'work'\" pol", 4),
        "compadd -a spaced: policy\ncompadd -S  -a unspaced: --profile=\n"
    );
    // Unquoted as the command line means them.
    assert_eq!(
        scratch.args(),
        ["host", "completions", "complete", "-p", "work", "pol"]
    );
    scratch.stub("files\n");
    assert_eq!(complete("sv2 repair ''", 3), "_files\n");
}

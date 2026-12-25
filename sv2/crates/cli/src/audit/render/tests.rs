use super::*;

const SID: &str = "F24AA680-A96B-49F7-9C34-13BEB1A570E0";
/// 2026-12-24 07:51:58 UTC, and a minute after.
const STARTED: i64 = 1_798_098_718;
const NOW: i64 = STARTED + 60;

fn rule(kind: Kind, short: &str, text: Option<&str>) -> Rule {
    Rule {
        kind,
        short: short.to_string(),
        part: (kind == Kind::Required).then_some("last"),
        component: (kind == Kind::Builtin).then(|| "sv2/component/basic-read".to_string()),
        line: short.split_once(':').and_then(|(_, l)| l.parse().ok()),
        text: text.map(str::to_string),
        note: None,
        ssh: false,
    }
}

fn denial(op: &str, target: &str, source: &str, count: u64, process: &str, ms: u32) -> Denial {
    let source = Source::parse(source).unwrap();
    let kind = Kind::of(&source);
    let t = format!("2026-12-24 07:51:59.{ms:03}000+0000");
    Denial {
        operation: op.to_string(),
        target: target.to_string(),
        source,
        count,
        processes: vec![process.to_string()],
        more_processes: false,
        first_seen: t.clone(),
        last_seen: t,
        rule: rule(kind, "unlisted", None),
        remedy: None,
        noise: None,
    }
}

/// The session of the mock-up: a keychain, /Users/Shared, ssh, Homebrew,
/// a raw disk and bpf.
fn session() -> Session {
    let dev = "(deny file-read-data file-read-xattr file-write* (regex #\"^/dev/r?disk\") (regex #\"^/private/dev/r?disk\") (regex #\"^/dev/bpf\"))";
    let mut keychain = denial(
        "file-read-data",
        "/Library/Keychains/apsd.keychain",
        "required:50",
        1,
        "cat",
        204,
    );
    keychain.rule = rule(
        Kind::Required,
        "last:50",
        Some("(deny file-read* (subpath \"/Library/Keychains\"))"),
    );
    let mut shared = denial(
        "file-read-metadata",
        "/Users/Shared",
        "builtin:basic-read:20",
        2,
        "ls",
        311,
    );
    shared.rule = rule(
        Kind::Builtin,
        "basic-read:20",
        Some("(deny file-read* (subpath \"/Users\"))"),
    );
    let mut ssh = denial(
        "network-outbound",
        "remote:*:22",
        "required:76",
        2,
        "ssh",
        540,
    );
    ssh.rule = Rule {
        ssh: true,
        note: Some("closes this Mac's SSH ports".to_string()),
        ..rule(
            Kind::Required,
            "last:76",
            Some("(deny network-outbound (remote tcp \"localhost:22\"))"),
        )
    };
    let mut brew = denial(
        "file-write-create",
        "/opt/homebrew/x",
        "unlisted",
        1,
        "touch",
        702,
    );
    brew.rule = Rule::unlisted();
    brew.remedy = Some("Homebrew's folder is yours, and no session may write it, by design: run brew on your Mac, outside the sandbox".to_string());
    let mut rdisk = denial(
        "file-read-data",
        "/dev/rdisk0",
        "required:36",
        1,
        "head",
        880,
    );
    rdisk.rule = rule(Kind::Required, "last:36", Some(dev));
    let mut bpf = denial("file-read-data", "/dev/bpf0", "required:36", 1, "head", 881);
    bpf.rule = rule(Kind::Required, "last:36", Some(dev));
    Session {
        session: SID.to_string(),
        host_user: "admin".to_string(),
        profile: "default".to_string(),
        policy: Some("sv2/default".to_string()),
        changed: None,
        started: Some(STARTED),
        running: Some(false),
        ended: Some(STARTED + 4),
        terminal: Some("ttys004".to_string()),
        command: Some(command_words(
            "/x/sv2 sh /bin/zsh -c 'cat /Library/Keychains/apsd.keychain; ls /Users/Shared'",
        )),
        own: None,
        untagged: false,
        no_recorder: None,
        stopped: None,
        unreadable: 0,
        writes: None,
        reports: 11,
        hidden_noise: 4,
        not_understood: 0,
        over: 0,
        denials: vec![keychain, shared, ssh, brew, rdisk, bpf],
    }
}

fn plain(lines: &[Text]) -> String {
    lines
        .iter()
        .map(Text::to_plain)
        .collect::<Vec<_>>()
        .join("\n")
}

fn colored(lines: &[Text]) -> String {
    lines
        .iter()
        .map(|l| l.render(true))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `HH:MM:SS` of a time, as this machine's time zone shows it.
fn hms(t: i64) -> String {
    super::super::show::local(t)[11..].to_string()
}

#[test]
fn a_session_is_grouped_by_what_can_be_done() {
    let s = session();
    let got = plain(&session_text(&s, NOW, 100));
    let want = format!(
        "F24AA680 · default · {} (ended) · ttys004 · sv2/default
sh /bin/zsh -c 'cat /Library/Keychains/apsd.keychain; ls /Users/Shared'

Could be allowed by a rule in your policy (1)   sv2 audit suggest
       1  file-write-create  /opt/homebrew/x                              touch
          └ Homebrew's folder is yours, and no session may write it, by design: run brew on your Mac, outside the sandbox

Refused on purpose by a built-in (1)
       2  file-read-metadata /Users/Shared                                ls
          └ basic-read:20  (deny file-read* (subpath \"/Users\"))

Can't be undone by any policy, by design (3)
       2  file-read-data     /dev/rdisk0, /dev/bpf0                       head
          └ last:36  (deny file-read-data file-read-xattr file-write* (regex #\"^/dev/r?disk\") …)
       1  file-read-data     /Library/Keychains/apsd.keychain             cat
          └ last:50  (deny file-read* (subpath \"/Library/Keychains\"))
       2  network-outbound   remote:*:22                                  ssh
          └ the rule that closes this Mac's SSH ports

11 reports · 4 known-noise denials hidden (--all shows them)",
        hms(STARTED)
    );
    assert_eq!(got, want, "\n{got}");
    // The same lines in color: the titles green, yellow and red, targets
    // cyan, processes and rule text dim, the remedy yellow.
    let c = colored(&session_text(&s, NOW, 100));
    for piece in [
        "\x1b[1mF24AA680\x1b[0m · default",
        "\x1b[2m(ended)\x1b[0m",
        "\x1b[1;32mCould be allowed by a rule in your policy (1)\x1b[0m   \x1b[2msv2 audit suggest\x1b[0m",
        "\x1b[1;33mRefused on purpose by a built-in (1)\x1b[0m",
        "\x1b[1;31mCan't be undone by any policy, by design (3)\x1b[0m",
        "\x1b[36m/opt/homebrew/x                             \x1b[0m \x1b[2mtouch\x1b[0m",
        "\x1b[2m└ \x1b[0m\x1b[33mHomebrew's folder",
        "\x1b[2m└ \x1b[0m\x1b[2mbasic-read:20  (deny",
        "\x1b[2m11 reports · 4 known-noise denials hidden (--all shows them)\x1b[0m",
    ] {
        assert!(c.contains(piece), "{piece:?} in\n{c}");
    }
    assert_eq!(strip(&c), got);
}

/// `s` without its color escapes.
fn strip(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\x1b' {
            for d in it.by_ref() {
                if d == 'm' {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[test]
fn a_changed_policy_names_rules_and_a_count_of_ten_is_bold() {
    let mut s = session();
    s.changed = Some(Changed::Policy);
    for d in &mut s.denials {
        d.rule.text = None;
        d.rule.ssh = false;
        d.rule.note = None;
        if let Some((name, _)) = d.rule.short.split_once(':') {
            d.rule.short = name.to_string();
        }
    }
    s.denials[1].count = 1234;
    s.hidden_noise = 0;
    let got = plain(&session_text(&s, NOW + 86400 * 2, 100));
    assert!(got.starts_with(&format!(
        "F24AA680 · default · {} (ended)",
        super::super::show::local(STARTED)
    )));
    assert!(
        got.contains(
            "\n! the policy has changed since this session: rules are named, not quoted by line\n"
        ),
        "{got}"
    );
    assert!(
        got.contains("\n   1,234  file-read-metadata /Users/Shared"),
        "{got}"
    );
    assert!(got.contains("\n          └ basic-read\n"), "{got}");
    assert!(got.contains("\n          └ last\n"), "{got}");
    assert!(got.ends_with("\n11 reports"), "{got}");
    let c = colored(&session_text(&s, NOW, 100));
    assert!(c.contains("\x1b[33m! the policy has changed"), "{c}");
    assert!(
        c.contains("  \x1b[1m 1,234\x1b[0m  file-read-metadata"),
        "{c}"
    );
    // No record, and nothing refused.
    let none = Session {
        changed: Some(Changed::NoRecord),
        started: None,
        running: None,
        terminal: None,
        policy: None,
        command: None,
        denials: Vec::new(),
        reports: 0,
        hidden_noise: 0,
        ..session()
    };
    assert_eq!(
        plain(&session_text(&none, NOW, 100)),
        "F24AA680 · default\n! sv2 has no record of this session: rules are named, not quoted by line\n\nnothing refused\n\n0 reports"
    );
    let old = Session {
        untagged: true,
        ..none
    };
    assert!(plain(&session_text(&old, NOW, 100))
        .ends_with("so sv2 audit cannot find them: start it again"));
}

#[test]
fn rows_fold_bursts_but_not_what_a_rule_could_allow() {
    let s = session();
    let rows = rows(&s.denials, super::super::json::log_millis);
    let shown: Vec<(Kind, Vec<&str>, u64)> = rows
        .iter()
        .map(|r| (r.first.rule.kind, r.targets.clone(), r.count))
        .collect();
    assert_eq!(
        shown,
        vec![
            (Kind::Unlisted, vec!["/opt/homebrew/x"], 1),
            (Kind::Builtin, vec!["/Users/Shared"], 2),
            (Kind::Required, vec!["/dev/rdisk0", "/dev/bpf0"], 2),
            (Kind::Required, vec!["/Library/Keychains/apsd.keychain"], 1),
            (Kind::Required, vec!["remote:*:22"], 2),
        ]
    );
    // Two Mach services no rule allowed, of one process, a moment apart:
    // two rows, the most frequent first; the same rule's denials more than
    // a second apart: two rows too.
    let mut a = denial("mach-lookup", "com.apple.a", "unlisted", 2, "x", 100);
    a.rule = Rule::unlisted();
    let mut b = denial("mach-lookup", "com.apple.b", "unlisted", 30, "x", 101);
    b.rule = Rule::unlisted();
    let c = denial("system-fsctl", "(_IO \"h\" 47)", "unlisted", 2, "x", 102);
    let mut d1 = denial("file-read-data", "/dev/disk1", "required:36", 1, "x", 0);
    d1.rule = rule(Kind::Required, "last:36", None);
    let mut d2 = d1.clone();
    d2.target = "/dev/disk2".to_string();
    d2.first_seen = "2026-12-24 07:52:05.000000+0000".to_string();
    let all = [a, b, c, d1, d2];
    let rows = super::rows(&all, super::super::json::log_millis);
    let targets: Vec<Vec<&str>> = rows.iter().map(|r| r.targets.clone()).collect();
    assert_eq!(
        targets,
        vec![
            vec!["com.apple.b"],
            vec!["com.apple.a"],
            vec!["(_IO \"h\" 47)"],
            vec!["/dev/disk1"],
            vec!["/dev/disk2"],
        ]
    );
}

#[test]
fn a_folded_line_says_what_the_rest_of_its_targets_are() {
    let f = |t: &[&str]| folded(t);
    assert_eq!(f(&["/dev/bpf0"]), "/dev/bpf0");
    assert_eq!(f(&[]), "");
    assert_eq!(
        f(&["/dev/rdisk0", "/dev/bpf0"]),
        "/dev/rdisk0 +1 (bpf*, rdisk*)"
    );
    assert_eq!(
        f(&["/a/b/x1", "/a/c/y", "/a/c/d/z"]),
        "/a/b/x1 +2 in /a (b/*, c/*)"
    );
    assert_eq!(f(&["/x", "/y2"]), "/x +1 (x, y*)");
    assert_eq!(
        f(&["com.apple.a", "com.apple.b", "*:22"]),
        "com.apple.a +2 (com.apple.b, *:22)"
    );
    let many: Vec<String> = (0..9)
        .map(|n| format!("/t/{}{n}", char::from(b'a' + n)))
        .collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    assert_eq!(f(&many), "/t/a0 +8 (a*, b*, c*, d*, e*, f*, …)");
    // What a session chose is shown cleaned.
    assert_eq!(f(&["/t/a\u{1b}[2J", "/t/b\n"]), "/t/a[2J +1 (a[*, b)");
}

#[test]
fn a_rule_is_cut_after_a_whole_form() {
    let dev = "(deny file-read-data file-read-xattr file-write* (regex #\"^/dev/r?disk\") (regex #\"^/private/dev/r?disk\") (regex #\"^/dev/bpf\"))";
    assert_eq!(fit_rule(dev, 500), dev);
    assert_eq!(
        fit_rule(dev, 80),
        "(deny file-read-data file-read-xattr file-write* (regex #\"^/dev/r?disk\") …)"
    );
    assert_eq!(
        fit_rule("(deny x (a \"b c\") (d))", 20),
        "(deny x (a \"b c\") …)"
    );
    assert_eq!(fit_rule("not a rule at all", 8), "not a r…");
}

#[test]
fn commands_are_the_words_after_sv2() {
    let line = super::super::command_line(
        ["/a b/sv2", "sh", "/bin/zsh", "-c", "it's \"x\"; ls", ""]
            .iter()
            .map(std::ffi::OsString::from),
    );
    assert_eq!(
        command_words(&line),
        vec!["sh", "/bin/zsh", "-c", "it's \"x\"; ls", ""]
    );
    assert_eq!(
        shell_words(&command_words(&line)),
        "sh /bin/zsh -c 'it'\\''s \"x\"; ls' ''"
    );
    assert_eq!(command_words("sv2"), Vec::<String>::new());
    assert_eq!(command_words(""), Vec::<String>::new());
    // A record keeps control characters escaped.
    assert_eq!(command_words("sv2 'a\\nb'"), vec!["a\\nb"]);
}

fn listed(session: &str, profile: &str, this: bool, denials: Option<usize>) -> Listed {
    Listed {
        session: session.to_string(),
        profile: profile.to_string(),
        started: Some(STARTED),
        running: Some(false),
        terminal: this.then(|| "ttys004".to_string()),
        this_terminal: this,
        command: Some(command_words("/x/sv2 sh /bin/zsh -c 'cat /Library/Keychains/apsd.keychain; ls /Users/Shared; ssh localhost'")),
        own: None,
        denials,
        reports: 11,
        stopped: None,
    }
}

fn list() -> List {
    let mut other = listed(
        "AB437A99-0000-4000-8000-000000000000",
        "svt37038",
        false,
        Some(5),
    );
    other.command = Some(vec!["sh".to_string(), "/usr/bin/true".to_string()]);
    other.started = Some(STARTED - 86400);
    List {
        host_user: "admin".to_string(),
        sessions: vec![
            listed(SID, "default", true, Some(6)),
            listed(
                "836F9E68-CD55-4694-AFD5-1FC11519CB3D",
                "default",
                true,
                Some(11),
            ),
            other,
            Listed {
                started: None,
                running: None,
                command: None,
                ..listed(
                    "99999999-0000-4000-8000-000000000000",
                    "work",
                    false,
                    Some(1),
                )
            },
        ],
        more: 1014,
        without: 1003,
        not_understood: 0,
        cut: false,
        unreadable_records: 0,
        unreadable_lines: 0,
    }
}

#[test]
fn the_list_folds_what_had_no_denials() {
    let l = list();
    let got = plain(&list_text(&l, NOW, 100));
    let today = format!("today {}", &hms(STARTED)[..5]);
    let yesterday = &super::super::show::local(STARTED - 86400)[..10];
    let want = format!(
        "SESSION   STARTED      PROFILE   TTY       DENIALS  COMMAND
F24AA680  {today:<11}  default   ttys004         6  sh /bin/zsh -c 'cat /Library/Keychains/apsd.key…
836F9E68  {today:<11}  default   ttys004        11  sh /bin/zsh -c 'cat /Library/Keychains/apsd.key…
AB437A99  {yesterday}   svt37038  -               5  sh /usr/bin/true
99999999  -            work      -               1  (no record of this session)
          … 1,014 older sessions; 1,003 with no denials are not listed (--all lists them)
          ▸ this terminal's sessions come first; sv2 audit --session ID for one"
    );
    assert_eq!(got, want, "\n{got}");
    let c = colored(&list_text(&l, NOW, 100));
    assert!(c.starts_with("\x1b[1mSESSION "), "{c}");
    assert!(c.contains("\n\x1b[1mF24AA680\x1b[0m  "), "{c}");
    assert!(c.contains("\x1b[1m      6\x1b[0m  sh /bin/zsh"), "{c}");
    assert!(c.contains("\nAB437A99  "), "{c}");
    assert!(
        c.contains("\x1b[2m(no record of this session)\x1b[0m"),
        "{c}"
    );
    // Only older ones, and none.
    let only_older = List {
        without: 0,
        more: 1,
        ..list()
    };
    assert!(plain(&list_text(&only_older, NOW, 100))
        .contains("\n          … 1 older session is not listed (--all lists them)\n"));
    let all = List {
        more: 0,
        without: 0,
        ..list()
    };
    assert!(!plain(&list_text(&all, NOW, 100)).contains("not listed"));
    // A narrower terminal cuts the command, and then leaves out the
    // terminal, the command and the start, in that order (TASK-0127).
    let width = |w: usize| {
        let lines = list_text(&l, NOW, w);
        let text = plain(&lines);
        for line in text.lines().take(l.sessions.len() + 1) {
            assert!(line.chars().count() <= w.max(40), "{w}: {line}\n{text}");
        }
        text
    };
    let at = |w: usize, line: usize| width(w).lines().nth(line).unwrap().to_string();
    assert_eq!(
        at(80, 1),
        format!("F24AA680  {today:<11}  default   ttys004         6  sh /bin/zsh -c 'cat /Librar…")
    );
    assert_eq!(
        at(64, 0),
        "SESSION   STARTED      PROFILE   DENIALS  COMMAND"
    );
    assert_eq!(
        at(64, 1),
        format!("F24AA680  {today:<11}  default         6  sh /bin/zsh -c 'cat /…")
    );
    assert_eq!(at(60, 0), "SESSION   STARTED      PROFILE   DENIALS");
    assert_eq!(at(40, 0), "SESSION   STARTED      PROFILE   DENIALS");
    assert_eq!(
        at(40, 3),
        format!("AB437A99  {yesterday}   svt37038        5")
    );
    assert_eq!(at(39, 0), "SESSION   PROFILE   DENIALS");
    assert_eq!(at(30, 2), "836F9E68  default        11");
    // The lines under the table start at the left when it is narrow.
    assert!(
        width(40)
            .ends_with("\n▸ this terminal's sessions come first; sv2 audit --session ID for one"),
        "{}",
        width(40)
    );
}

#[test]
fn the_list_says_this_terminals_come_first_only_when_one_is_listed() {
    let mut l = list();
    let hint = "this terminal's sessions come first";
    assert!(plain(&list_text(&l, NOW, 100)).contains(hint));
    for s in &mut l.sessions {
        s.this_terminal = false;
    }
    let text = plain(&list_text(&l, NOW, 100));
    assert!(!text.contains(hint), "{text}");
    assert!(
        text.ends_with("\n          ▸ sv2 audit --session ID for one session's denials"),
        "{text}"
    );
}

#[test]
fn sv2s_own_sessions_are_labelled_as_its_own() {
    let mut l = list();
    l.sessions.truncate(1);
    l.sessions.push(Listed {
        own: Some("unpack home".to_string()),
        ..listed(
            "7C1D0000-0000-4000-8000-000000000000",
            "default",
            false,
            Some(2),
        )
    });
    let got = plain(&list_text(&l, NOW, 100));
    assert!(
        got.contains(&format!(
            "\n7C1D0000  {:<11}  default   -               2  sv2 itself: unpack home\n",
            format!("today {}", &hms(STARTED)[..5])
        )),
        "\n{got}"
    );
    let c = colored(&list_text(&l, NOW, 100));
    assert!(c.contains("\x1b[2msv2 itself: unpack home\x1b[0m"), "{c}");
    let json = list_json(&l).compact();
    assert!(json.contains("\"sv2-itself\":null,"), "{json}");
    assert!(json.contains("\"sv2-itself\":\"unpack home\","), "{json}");
    // One session: a line that says so, above the command; and in JSON.
    let s = Session {
        own: Some("prune".to_string()),
        ..session()
    };
    let text = plain(&session_text(&s, NOW, 100));
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[1], "sv2 itself: prune", "{text}");
    assert!(lines[2].starts_with("sh /bin/zsh"), "{text}");
    let doc = s.json().compact();
    assert!(
        doc.contains("\"not-understood\":0,\"sv2-itself\":\"prune\",\"denials\":["),
        "{doc}"
    );
    assert!(!session().json().compact().contains("sv2-itself"));
    // What --save writes of it reads back.
    assert!(super::super::denials::Denials::parse(&s.json().pretty()).is_ok());
    // A line of watch.
    let w = Watched {
        own: Some("unpack workspace".to_string()),
        ..watched("brew")
    };
    let line = plain(&watch_text(&w, false, 100));
    assert!(
        line.lines()
            .next()
            .unwrap()
            .ends_with(" (sv2 itself: unpack workspace)"),
        "{line}"
    );
    assert!(watch_json(&w)
        .compact()
        .ends_with(",\"sv2-itself\":\"unpack workspace\"}"));
    assert!(!watch_json(&watched("brew"))
        .compact()
        .contains("sv2-itself"));
}

#[test]
fn a_session_without_a_recorder_says_it_shows_what_macos_kept() {
    let s = Session {
        no_recorder: Some(NoRecorder::Off),
        ..session()
    };
    let text = plain(&session_text(&s, NOW, 100));
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[2],
        "! not recorded (audit-recorder=off): this is only what macOS kept of the session",
        "{text}"
    );
    let c = colored(&session_text(&s, NOW, 100));
    assert!(
        c.contains("\x1b[33m! not recorded (audit-recorder=off)"),
        "{c}"
    );
    assert!(!plain(&session_text(&session(), NOW, 100)).contains("not recorded"));
    // In JSON, a key of its own before the denials, only then.
    let doc = s.json().compact();
    assert!(
        doc.contains("\"not-understood\":0,\"recorder\":\"off\",\"denials\":["),
        "{doc}"
    );
    assert!(!session().json().compact().contains("\"recorder\""));
    // What --save writes of it reads back.
    assert!(super::super::denials::Denials::parse(&s.json().pretty()).is_ok());
}

#[test]
fn the_list_as_json() {
    let mut l = list();
    l.sessions.truncate(1);
    l.sessions.push(Listed {
        denials: None,
        terminal: None,
        running: Some(true),
        ..listed(
            "836F9E68-CD55-4694-AFD5-1FC11519CB3D",
            "default",
            false,
            None,
        )
    });
    let t = super::super::json::local_time(STARTED, None).unwrap();
    let want = format!(
        r#"{{
  "sv2-sessions": 1,
  "host-user": "admin",
  "sessions": [
    {{
      "session": "{SID}",
      "profile": "default",
      "started": "{t}",
      "state": "ended",
      "terminal": "ttys004",
      "this-terminal": true,
      "command": [
        "sh",
        "/bin/zsh",
        "-c",
        "cat /Library/Keychains/apsd.keychain; ls /Users/Shared; ssh localhost"
      ],
      "sv2-itself": null,
      "denials": 6,
      "reports": 11
    }},
    {{
      "session": "836F9E68-CD55-4694-AFD5-1FC11519CB3D",
      "profile": "default",
      "started": "{t}",
      "state": "running",
      "terminal": null,
      "this-terminal": false,
      "command": [
        "sh",
        "/bin/zsh",
        "-c",
        "cat /Library/Keychains/apsd.keychain; ls /Users/Shared; ssh localhost"
      ],
      "sv2-itself": null,
      "denials": null,
      "reports": 11
    }}
  ],
  "more": 1014
}}
"#
    );
    assert_eq!(list_json(&l).pretty(), want);
}

#[test]
fn a_session_as_json_is_version_2_of_the_saved_file() {
    let mut s = session();
    s.denials.truncate(4);
    s.denials[3].noise = Some("why".to_string());
    let t = |ms: u32| super::super::json::local_time(STARTED + 1, Some(ms)).unwrap();
    let at = |s: i64| super::super::json::local_time(s, None).unwrap();
    let want = format!(
        r#"{{
  "sv2-denials": 2,
  "session": "{SID}",
  "host-user": "admin",
  "profile": "default",
  "policy": "sv2/default",
  "policy-changed": false,
  "started": "{}",
  "state": "ended",
  "ended": "{}",
  "terminal": "ttys004",
  "command": [
    "sh",
    "/bin/zsh",
    "-c",
    "cat /Library/Keychains/apsd.keychain; ls /Users/Shared"
  ],
  "reports": 11,
  "hidden-noise": 4,
  "not-understood": 0,
  "denials": [
    {{
      "operation": "file-read-data",
      "target": "/Library/Keychains/apsd.keychain",
      "source": "required:50",
      "count": 1,
      "processes": [
        "cat"
      ],
      "first-seen": "{}",
      "last-seen": "{}",
      "allowable": false,
      "rule": {{
        "kind": "required",
        "part": "last",
        "line": 50,
        "text": "(deny file-read* (subpath \"/Library/Keychains\"))"
      }}
    }},
    {{
      "operation": "file-read-metadata",
      "target": "/Users/Shared",
      "source": "builtin:basic-read:20",
      "count": 2,
      "processes": [
        "ls"
      ],
      "first-seen": "{}",
      "last-seen": "{}",
      "allowable": false,
      "rule": {{
        "kind": "builtin",
        "component": "sv2/component/basic-read",
        "line": 20,
        "text": "(deny file-read* (subpath \"/Users\"))"
      }}
    }},
    {{
      "operation": "network-outbound",
      "target": "remote:*:22",
      "source": "required:76",
      "count": 2,
      "processes": [
        "ssh"
      ],
      "first-seen": "{}",
      "last-seen": "{}",
      "allowable": false,
      "rule": {{
        "kind": "required",
        "part": "last",
        "line": 76,
        "text": "(deny network-outbound (remote tcp \"localhost:22\"))",
        "note": "closes this Mac's SSH ports"
      }}
    }},
    {{
      "operation": "file-write-create",
      "target": "/opt/homebrew/x",
      "source": "unlisted",
      "count": 1,
      "processes": [
        "touch"
      ],
      "first-seen": "{}",
      "last-seen": "{}",
      "allowable": true,
      "rule": {{
        "kind": "unlisted"
      }},
      "remedy": "Homebrew's folder is yours, and no session may write it, by design: run brew on your Mac, outside the sandbox",
      "noise": true
    }}
  ]
}}
"#,
        at(STARTED),
        at(STARTED + 4),
        t(204),
        t(204),
        t(311),
        t(311),
        t(540),
        t(540),
        t(702),
        t(702),
    );
    let got = s.json().pretty();
    assert_eq!(got, want, "\n{got}");
    // What sv2 policy check --replay reads of it: version 1's keys.
    let back = super::super::denials::Denials::parse(&got).unwrap();
    assert_eq!(back.session, SID);
    assert_eq!(back.policy.as_deref(), Some("sv2/default"));
    let read: Vec<(&str, &str, String, u64)> = back
        .denials
        .iter()
        .map(|d| {
            (
                d.operation.as_str(),
                d.target.as_str(),
                d.source.text(),
                d.count,
            )
        })
        .collect();
    assert_eq!(
        read,
        vec![
            (
                "file-read-data",
                "/Library/Keychains/apsd.keychain",
                "required:50".to_string(),
                1
            ),
            (
                "file-read-metadata",
                "/Users/Shared",
                "builtin:basic-read:20".to_string(),
                2
            ),
            (
                "network-outbound",
                "remote:*:22",
                "required:76".to_string(),
                2
            ),
            (
                "file-write-create",
                "/opt/homebrew/x",
                "unlisted".to_string(),
                1
            ),
        ]
    );
    // --json never folds: both /dev targets are entries of their own.
    let all = session().json().compact();
    assert!(all.contains("\"target\":\"/dev/rdisk0\""));
    assert!(all.contains("\"target\":\"/dev/bpf0\""));
}

#[test]
fn hostile_targets_are_escaped_in_json_and_cleaned_in_text() {
    let hostile = "/tmp/a\"b\\c\n\u{1b}[31mred\u{7}\u{9b}\u{2028}\u{202e}x";
    let lossy = String::from_utf8_lossy(b"/tmp/\xff").into_owned();
    let mut s = session();
    s.denials.truncate(1);
    s.denials[0].target = hostile.to_string();
    s.denials[0].processes = vec!["p\u{1b}]8;;x\u{7}".to_string(), lossy.clone()];
    s.command = Some(vec![
        "sh".to_string(),
        "-c".to_string(),
        "\u{1b}[2J".to_string(),
    ]);
    let json = s.json().compact();
    assert!(
        json.contains(r#""target":"/tmp/a\"b\\c\n\u001b[31mred\u0007\u009b\u2028\u202ex""#),
        "{json}"
    );
    assert!(
        json.contains("\"processes\":[\"p\\u001b]8;;x\\u0007\",\"/tmp/\u{fffd}\"]"),
        "{json}"
    );
    assert!(!json.contains('\u{1b}') && !json.contains('\n'));
    // It reads back as it was, and as version 1's keys.
    let back = super::super::denials::Denials::parse(&s.json().pretty()).unwrap();
    assert_eq!(back.denials[0].target, hostile);
    // As text, nothing a terminal acts on is left.
    let text = colored(&session_text(&s, NOW, 100));
    let text = strip(&text);
    assert!(!text.contains('\u{7}') && !text.contains('\u{202e}') && !text.contains('\u{9b}'));
    assert!(text.contains("/tmp/a\"b\\c[31mred\u{2028}x"), "{text}");
    assert!(text.contains("\nsh -c '[2J'\n"), "{text}");
    let w = Watched {
        time: "2026-12-24 07:51:59.204000+0000".to_string(),
        session: SID.to_string(),
        profile: "default".to_string(),
        operation: "file-read-data".to_string(),
        targets: vec![hostile.to_string(), lossy],
        process: "p\u{1b}x".to_string(),
        source: Source::Unlisted,
        rule: Rule::unlisted(),
        remedies: Vec::new(),
        noise: false,
        own: None,
    };
    let line = watch_json(&w).compact();
    assert!(!line.contains('\u{1b}') && !line.contains('\n'), "{line}");
    assert!(line.contains("\"also\":[\"/tmp/\u{fffd}\"]"), "{line}");
    assert!(!plain(&watch_text(&w, true, 100)).contains('\u{1b}'));
}

fn watched(kind: &str) -> Watched {
    let s = session();
    let d = match kind {
        "keychain" => &s.denials[0],
        "shared" => &s.denials[1],
        "ssh" => &s.denials[2],
        "brew" => &s.denials[3],
        _ => &s.denials[4],
    };
    Watched {
        time: d.first_seen.clone(),
        session: SID.to_string(),
        profile: "default".to_string(),
        operation: d.operation.clone(),
        targets: if kind == "dev" {
            vec!["/dev/rdisk0".to_string(), "/dev/bpf0".to_string()]
        } else {
            vec![d.target.clone()]
        },
        process: d.processes[0].clone(),
        source: d.source.clone(),
        rule: d.rule.clone(),
        remedies: d.remedy.iter().cloned().collect(),
        noise: false,
        own: None,
    }
}

#[test]
fn watch_lines_mark_what_can_be_done() {
    let t = hms(STARTED + 1);
    let lines: Vec<Text> = [
        (watched("keychain"), true),
        (watched("shared"), true),
        (watched("ssh"), true),
        (watched("brew"), true),
        (watched("dev"), true),
        (watched("keychain"), false),
    ]
    .iter()
    .flat_map(|(w, quote)| watch_text(w, *quote, 100))
    .collect();
    let got = plain(&lines);
    let want = format!(
        "{t} F24AA680 × file-read-data     /Library/Keychains/apsd.keychain         cat    last:50
                     └ (deny file-read* (subpath \"/Library/Keychains\"))
{t} F24AA680 ~ file-read-metadata /Users/Shared                            ls     basic-read:20
                     └ (deny file-read* (subpath \"/Users\"))
{t} F24AA680 × network-outbound   remote:*:22                              ssh    closes this Mac's SSH ports
{t} F24AA680 + file-write-create  /opt/homebrew/x                          touch  unlisted
                     └ Homebrew's folder is yours, and no session may write it, by design: run brew on your Mac, outside the sandbox
{t} F24AA680 × file-read-data     /dev/rdisk0 +1 (bpf*, rdisk*)            head   last:36
                     └ (deny file-read-data file-read-xattr file-write* (regex #\"^/dev/r?disk\") …)
{t} F24AA680 × file-read-data     /Library/Keychains/apsd.keychain         cat    last:50"
    );
    assert_eq!(got, want, "\n{got}");
    let c = colored(&lines);
    for piece in [
        format!("\x1b[2m{t}\x1b[0m \x1b[2mF24AA680\x1b[0m \x1b[1;31m×\x1b[0m file-read-data "),
        "\x1b[1;33m~\x1b[0m file-read-metadata".to_string(),
        "\x1b[1;32m+\x1b[0m file-write-create".to_string(),
        "\x1b[2mtouch \x1b[0m \x1b[1;32munlisted\x1b[0m".to_string(),
        "\x1b[1;33mbasic-read:20\x1b[0m".to_string(),
        "\x1b[2m└ \x1b[0m\x1b[33mHomebrew".to_string(),
    ] {
        assert!(c.contains(&piece), "{piece:?} in\n{c}");
    }
    assert_eq!(strip(&c), got);
}

#[test]
fn watch_json_lines() {
    let t = |ms: u32| super::super::json::local_time(STARTED + 1, Some(ms)).unwrap();
    assert_eq!(
        watch_header_json("this-terminal-and-new", STARTED).compact(),
        format!(
            "{{\"sv2-watch\":1,\"watching\":\"this-terminal-and-new\",\"started\":\"{}\"}}",
            local_time(STARTED, None).unwrap()
        )
    );
    assert_eq!(
        watch_json(&watched("brew")).compact(),
        format!("{{\"time\":\"{}\",\"session\":\"{SID}\",\"profile\":\"default\",\"operation\":\"file-write-create\",\"target\":\"/opt/homebrew/x\",\"process\":\"touch\",\"source\":\"unlisted\",\"allowable\":true,\"remedy\":\"Homebrew's folder is yours, and no session may write it, by design: run brew on your Mac, outside the sandbox\"}}", t(702))
    );
    assert_eq!(
        watch_json(&watched("dev")).compact(),
        format!("{{\"time\":\"{}\",\"session\":\"{SID}\",\"profile\":\"default\",\"operation\":\"file-read-data\",\"target\":\"/dev/rdisk0\",\"also\":[\"/dev/bpf0\"],\"process\":\"head\",\"source\":\"required:36\",\"allowable\":false}}", t(880))
    );
    // Every line is one JSON object the parser of sv2 reads.
    for w in ["keychain", "shared", "ssh", "brew", "dev"] {
        let line = watch_json(&watched(w)).compact();
        assert!(!line.contains('\n'));
        assert!(matches!(
            super::super::parse::json(&line),
            Some(super::super::parse::Json::Object(_))
        ));
    }
}

#[test]
fn watch_says_what_it_showed_as_it_stops() {
    assert_eq!(
        watch_summary(5, &[SID.to_string()]),
        "5 new denials from 1 session; sv2 audit --session F24AA680 for the summary"
    );
    assert_eq!(
        watch_summary(1, &[SID.to_string(), "x".to_string()]),
        "1 new denial from 2 sessions; sv2 audit --session ID for the summary"
    );
    assert_eq!(watch_summary(0, &[]), "no new denials");
}

#[test]
fn numbers_and_cuts() {
    assert_eq!(thousands(0), "0");
    assert_eq!(thousands(999), "999");
    assert_eq!(thousands(1000), "1,000");
    assert_eq!(thousands(6020), "6,020");
    assert_eq!(thousands(1_234_567), "1,234,567");
    assert_eq!(cut("abcdef", 4), "abc…");
    assert_eq!(cut("abc", 4), "abc");
    assert_eq!(when(STARTED, NOW), hms(STARTED));
    assert_eq!(
        when(STARTED, NOW + 86400 * 3),
        super::super::show::local(STARTED)
    );
}

/// A target on the danger list, which no rule allowed, is in a group of
/// its own, not among those a rule could allow, nor in their count.
#[test]
fn a_dangerous_target_is_not_one_a_rule_could_allow() {
    let mut s = session();
    let mut ssh_key = denial(
        "file-read-data",
        "/Users/pat/.ssh/id_ed25519",
        "unlisted",
        3,
        "cat",
        800,
    );
    ssh_key.rule = Rule {
        kind: Kind::Dangerous,
        note: Some("SSH keys and configuration".to_string()),
        ..Rule::unlisted()
    };
    s.denials.push(ssh_key);
    let text = plain(&session_text(&s, NOW, 100));
    assert!(
        text.contains("\nCould be allowed by a rule in your policy (1)   sv2 audit suggest\n"),
        "{text}"
    );
    assert!(
        text.contains("\nBest left denied: on sv2's danger list (1)\n"),
        "{text}"
    );
    let danger = text.split("Best left denied").nth(1).unwrap();
    assert!(danger.contains(".ssh/id_ed25519"), "{text}");
    assert!(danger.contains("└ SSH keys and configuration"), "{text}");
    let allowable = text
        .split("Could be allowed by a rule in your policy")
        .nth(1)
        .unwrap()
        .split("\n\n")
        .next()
        .unwrap();
    assert!(!allowable.contains(".ssh"), "{text}");
    // In JSON: not allowable, with why, and the rule's kind as the tag has it.
    let doc = s.json().compact();
    assert!(
        doc.contains("\"allowable\":false,\"rule\":{\"kind\":\"unlisted\",\"note\":\"SSH keys and configuration\"},\"danger\":\"SSH keys and configuration\""),
        "{doc}"
    );
    let w = Watched {
        time: "2026-12-24 07:51:59.000000+0000".to_string(),
        session: SID.to_string(),
        profile: "default".to_string(),
        operation: "file-read-data".to_string(),
        targets: vec!["/Users/pat/.ssh/id_ed25519".to_string()],
        process: "cat".to_string(),
        source: Source::Unlisted,
        rule: s.denials.last().unwrap().rule.clone(),
        remedies: Vec::new(),
        noise: false,
        own: None,
    };
    let line = plain(&watch_text(&w, true, 100));
    assert!(line.contains(" ! file-read-data "), "{line}");
    assert!(!watch_json(&w).compact().contains("\"allowable\":true"));
}

/// A session whose recording stopped early says when and why, in text
/// and JSON; the list marks it and is never silent about it.
#[test]
fn a_recording_that_stopped_is_said() {
    let s = Session {
        stopped: Some((STARTED + 30, Stop::Full)),
        unreadable: 2,
        ..session()
    };
    let text = plain(&session_text(&s, NOW, 100));
    assert!(
        text.contains("! recording stopped at 07:52:28 (its saved log reached its size limit (32 MiB)): later denials are missing")
            || text.contains("! recording stopped at "),
        "{text}"
    );
    assert!(
        text.contains("2 lines of its saved log not understood (written by a newer sv2?)"),
        "{text}"
    );
    let doc = s.json().compact();
    assert!(doc.contains(",\"recording-stopped\":{\"at\":\""), "{doc}");
    assert!(
        doc.contains("\",\"why\":\"full\"},\"unreadable-lines\":2,"),
        "{doc}"
    );
    // Read back by replay's reader.
    assert!(super::super::denials::Denials::parse(&s.json().pretty()).is_ok());
    let mut l = list();
    l.sessions[2].stopped = Some((STARTED, Stop::Lost));
    l.sessions[2].denials = Some(0);
    l.unreadable_records = 1;
    let text = plain(&list_text(&l, NOW, 100));
    assert!(text.contains("      0!  "), "{text}");
    assert!(text.contains("! the recording of 1 session stopped early (marked !): sv2 audit --session ID says when"), "{text}");
    assert!(
        text.contains("! 1 session record not understood (written by a newer sv2?)"),
        "{text}"
    );
    let doc = list_json(&l).compact();
    assert!(doc.contains("\"recording-stopped\":{\"at\":"), "{doc}");
    assert!(doc.ends_with(",\"unreadable-records\":1}"), "{doc}");
}

#[test]
fn a_session_of_someone_not_an_administrator_says_why_it_was_not_recorded() {
    let s = Session {
        no_recorder: Some(NoRecorder::NotAdmin),
        writes: Some(vec!["/Users/sandvault/admin/default/a".to_string()]),
        ..session()
    };
    let text = plain(&session_text(&s, NOW, 100));
    assert!(
        text.contains("! not recorded (you were not an administrator then)"),
        "{text}"
    );
    let doc = s.json().compact();
    assert!(doc.contains(",\"recorder\":\"not-admin\","), "{doc}");
    assert!(
        doc.contains(",\"write-dirs\":[\"/Users/sandvault/admin/default/a\"],\"denials\":["),
        "{doc}"
    );
    let back = super::super::denials::Denials::parse(&s.json().pretty()).unwrap();
    assert_eq!(
        back.write_dirs,
        Some(vec!["/Users/sandvault/admin/default/a".to_string()])
    );
}

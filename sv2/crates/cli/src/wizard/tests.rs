use super::*;
use sv2_common::policy::{parse, Item};

fn default_text() -> &'static str {
    builtin(DEFAULT_POLICY).unwrap().text
}

/// The includes of a policy's text, in order.
fn includes(text: &str) -> Vec<String> {
    parse(text)
        .unwrap_or_else(|e| panic!("{}\n{text}", e.to_error().shown()))
        .into_iter()
        .filter_map(|i| match i {
            Item::Include { name, .. } => Some(name),
            Item::Rule(_) => None,
        })
        .collect()
}

fn rules(text: &str) -> Vec<String> {
    parse(text)
        .unwrap()
        .into_iter()
        .filter(|i| matches!(i, Item::Rule(_)))
        .map(|i| policy::to_text(&[i]).trim_end().to_string())
        .collect()
}

/// sv2/default marks exactly the questions the wizard asks, and has one
/// place for folders.
#[test]
fn the_markers_of_sv2_default_are_the_questions() {
    let marked: Vec<&str> = default_text()
        .lines()
        .filter_map(|l| l.split_once(ASK).map(|(_, k)| k.trim()))
        .collect();
    let asked: Vec<&str> = ASKED.iter().map(|(k, _, _)| *k).collect();
    assert_eq!(marked, asked);
    assert_eq!(
        default_text().lines().filter(|l| l.trim() == SLOT).count(),
        1
    );
}

/// With every answer as sv2/default has it, the file includes what
/// sv2/default does, in its order, and nothing more.
#[test]
fn the_default_answers_make_sv2_default() {
    let text = render("mine", &Answers::default(), default_text()).unwrap();
    assert_eq!(includes(&text), includes(default_text()));
    assert!(rules(&text).is_empty(), "{text}");
    assert!(
        text.starts_with(";; mine: made by sv2 policy new"),
        "{text}"
    );
}

#[test]
fn a_no_leaves_out_its_component() {
    let mut a = Answers::default();
    a.set("network", false);
    a.set("chromium", false);
    let text = render("mine", &a, default_text()).unwrap();
    let inc = includes(&text);
    assert!(
        !inc.contains(&"sv2/component/network".to_string()),
        "{text}"
    );
    assert!(
        !inc.contains(&"sv2/component/chromium".to_string()),
        "{text}"
    );
    assert!(inc.contains(&"sv2/component/chrome".to_string()));
    assert_eq!(inc.len(), includes(default_text()).len() - 2);
    // Left out in a comment, where it was, to be put back by hand.
    assert!(
        text.contains(";; (include \"sv2/component/network\")"),
        "{text}"
    );
}

/// The two network questions and their three outcomes: the internet (and
/// this Mac, which it covers); this Mac only, as sv2/no-internet has it;
/// neither.
#[test]
fn the_network_answers_make_three_policies() {
    let made = |network: bool, localhost: bool| {
        let mut a = Answers::default();
        a.set(NETWORK, network);
        a.set(LOCALHOST, localhost);
        includes(&render("mine", &a, default_text()).unwrap())
    };
    let network = "sv2/component/network".to_string();
    let localhost = "sv2/component/localhost".to_string();
    let yes = made(true, true);
    assert!(
        yes.contains(&network) && yes.contains(&localhost),
        "{yes:?}"
    );
    assert_eq!(yes, includes(default_text()));
    let no_internet = includes(builtin(policy::NO_INTERNET_POLICY).unwrap().text);
    assert_eq!(made(false, true), no_internet);
    let neither = made(false, false);
    assert!(
        !neither.contains(&network) && !neither.contains(&localhost),
        "{neither:?}"
    );
    assert_eq!(neither.len(), yes.len() - 2);
    // localhost is asked on its own, after the first screen.
    assert!(first_screen().any(|(k, _, _)| *k == NETWORK));
    assert!(!first_screen().any(|(k, _, _)| *k == LOCALHOST));
    assert_eq!(first_screen().count(), ASKED.len() - 1);
}

/// A file made before localhost was asked records the network and no
/// localhost. --again must not widen it: without the network it gets no
/// localhost (as it had none of this Mac's addresses), with the network
/// it gets localhost, which the network covered.
#[test]
fn a_file_from_before_localhost_was_asked_is_not_widened() {
    for network in [false, true] {
        let mut a = Answers::default();
        a.set(NETWORK, network);
        a.set(LOCALHOST, network);
        let now = render("mine", &a, default_text()).unwrap();
        let answer = format!(
            ";; sv2-answer: localhost {}\n",
            if network { "yes" } else { "no" }
        );
        assert!(now.contains(&answer), "{now}");
        // As the file was written then: no localhost answer, and a body
        // made from the sv2/default of then, without localhost.
        let mut a_then = a.clone();
        a_then.yes.retain(|(k, _)| k != LOCALHOST);
        let default_then = default_text().replace(
            "(include \"sv2/component/localhost\") ; sv2-ask: localhost\n",
            "",
        );
        assert_ne!(default_then, default_text());
        let then = render("mine", &a_then, &default_then).unwrap();
        assert!(!then.contains("sv2-answer: localhost"), "{then}");
        let Made::Answers { answers, untouched } = read_back(&then).unwrap() else {
            panic!("{then}")
        };
        assert!(untouched);
        assert_eq!(answers.get(NETWORK), network);
        assert_eq!(answers.get(LOCALHOST), network, "network {network}");
        // And --again from today's sv2/default.
        let again = includes(&render("mine", &answers, default_text()).unwrap());
        assert_eq!(
            again.contains(&"sv2/component/localhost".to_string()),
            network
        );
    }
    // A recorded answer is kept, whatever the network's.
    let mut a = Answers::default();
    a.set(NETWORK, false);
    a.set(LOCALHOST, true);
    let text = render("mine", &a, default_text()).unwrap();
    let Made::Answers { answers, .. } = read_back(&text).unwrap() else {
        panic!()
    };
    assert_eq!(answers, a);
}

#[test]
fn folders_become_rules_after_everything_else() {
    let a = Answers {
        read: vec!["/Users/pat/reference".into()],
        write: vec!["/Users/pat/my data".into()],
        ..Answers::default()
    };
    let text = render("mine", &a, default_text()).unwrap();
    assert_eq!(
        rules(&text),
        [
            "(allow file-read* (subpath \"/Users/pat/reference\"))",
            "(allow file-read* file-write* (subpath \"/Users/pat/my data\"))",
        ]
    );
    // After basic-read, whose deny on /Users they cut a piece out of.
    let read_at = text.find("/Users/pat/reference\"))").unwrap();
    assert!(text.find("sv2/component/basic-read").unwrap() < read_at);
}

/// What the questions make has no rule that another keeps from applying,
/// and overrides no built-in one: `policy new` writes only what
/// `policy::validate` lets through.
#[test]
fn what_the_questions_make_has_no_rule_that_does_nothing() {
    let vars = policy::Vars {
        workspace_root: "/Users/sandvault".into(),
        workspace_user_dir: "/Users/sandvault/pat".into(),
        workspace: "/Users/sandvault/pat/work".into(),
        home: "/Users/sv2-pat-work".into(),
        uid: Some(612),
    };
    let folders = Answers {
        read: vec!["/Users/pat/reference".into()],
        write: vec!["/Users/pat/my data".into()],
        ..Answers::default()
    };
    for answers in [Answers::default(), folders] {
        let text = render("mine", &answers, default_text()).unwrap();
        let read = |name: &str| Ok((name == "mine").then(|| text.clone()));
        let placed = policy::expand_placed("mine", &read).unwrap();
        assert_eq!(
            policy::validate("mine", &placed, &vars).unwrap(),
            policy::Verdict::default(),
            "{text}"
        );
    }
}

/// AC2: every form has a comment above it.
#[test]
fn every_line_is_explained() {
    let mut a = Answers::default();
    a.set("chromium", false);
    a.read = vec!["/r".into()];
    a.write = vec!["/w".into()];
    let text = render("mine", &a, default_text()).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    for (i, l) in lines.iter().enumerate() {
        if l.starts_with('(') {
            assert!(
                i > 0 && lines[i - 1].starts_with(";;") && lines[i - 1].len() > 3,
                "line {} has no comment above it:\n{text}",
                i + 1
            );
        }
    }
}

#[test]
fn the_answers_read_back() {
    let mut a = Answers::default();
    a.set("chrome", false);
    a.read = vec!["/Users/pat/a b".into()];
    a.write = vec!["/w".into()];
    // Clipboard, for later: a.clipboard = Clipboard::ToHost;
    let text = render("mine", &a, default_text()).unwrap();
    assert_eq!(
        read_back(&text).unwrap(),
        Made::Answers {
            answers: a.clone(),
            untouched: true
        }
    );
    // A rule edited by hand: --again would undo it.
    let edited = format!("{text}(allow signal)\n");
    assert!(matches!(
        read_back(&edited).unwrap(),
        Made::Answers {
            untouched: false,
            ..
        }
    ));
    // An answer changed by hand is a new answer, not an edit of the rules.
    let changed = text.replace(";; sv2-answer: network yes", ";; sv2-answer: network no");
    let Made::Answers { answers, untouched } = read_back(&changed).unwrap() else {
        panic!()
    };
    assert!(untouched);
    assert!(!answers.get("network"));
    // Not the wizard's, and answers it does not know.
    assert_eq!(
        read_back("(include \"sv2/default\")\n").unwrap(),
        Made::NotMade
    );
    let bad = text.replace(";; sv2-answer: chrome no", ";; sv2-answer: printer yes");
    assert!(read_back(&bad)
        .unwrap_err()
        .message()
        .contains("printer yes"));
    // A file made when the wizard asked about the simulator of sv2 run
    // --ios still reads back, and the answer is dropped: --again makes it
    // without the stub, which grants nothing.
    for old in ["yes", "no"] {
        let made_then = text.replace(
            ";; sv2-answer: chrome no\n",
            &format!(";; sv2-answer: chrome no\n;; sv2-answer: ios {old}\n"),
        );
        assert_ne!(made_then, text);
        assert_eq!(
            read_back(&made_then).unwrap(),
            Made::Answers {
                answers: a.clone(),
                untouched: true
            }
        );
    }
    // Clipboard, for later:
    // let bad = text.replace("clipboard to-host", "clipboard always");
    // assert!(read_back(&bad).is_err());
}

#[test]
fn again_follows_a_changed_sv2_default() {
    let a = Answers::default();
    let before = render("mine", &a, default_text()).unwrap();
    // sv2 adds a component to sv2/default in a later version.
    let later = default_text().replace(
        "(include \"sv2/component/fsevents\")\n",
        "(include \"sv2/component/fsevents\")\n(include \"sv2/component/keychain\")\n",
    );
    let after = render("mine", &a, &later).unwrap();
    assert_ne!(before, after);
    assert_eq!(includes(&after), includes(&later));
}

#[test]
fn a_default_without_its_markers_is_an_error() {
    let no_slot = default_text().replace(SLOT, ";; nothing");
    assert!(render("mine", &Answers::default(), &no_slot)
        .unwrap_err()
        .message()
        .contains("places for folders"));
    let odd = default_text().replace("; sv2-ask: chrome", "; sv2-ask: printer");
    assert!(render("mine", &Answers::default(), &odd)
        .unwrap_err()
        .message()
        .contains("printer"));
}

#[test]
fn folders_as_typed() {
    let home = Path::new("/Users/pat");
    assert_eq!(folder("~/ref", Some(home)).unwrap(), "/Users/pat/ref");
    assert_eq!(folder("~", Some(home)).unwrap(), "/Users/pat");
    assert_eq!(folder(" /a/b/ ", None).unwrap(), "/a/b");
    assert_eq!(folder("/", None).unwrap(), "/");
    for bad in [
        "ref", "~other/x", "/a/\"b", "/a\\b", "/a/../b", "$HOME/x", "/a/$x",
    ] {
        assert!(folder(bad, Some(home)).is_err(), "{bad:?}");
    }
}

/// The review: what is used and left out, and the folders. (The clipboard,
/// with the label it was chosen by, is commented out for later.)
#[test]
fn the_review_says_every_answer() {
    let mut a = Answers::default();
    a.set("chrome", false);
    a.set("chromium", false);
    a.read = vec!["/r".into(), "/s".into()];
    // Clipboard, for later: a.clipboard = Clipboard::BothWays;
    assert_eq!(
        summary(&a),
        "Uses:        network, localhost\n\
         Leaves out:  chromium, chrome\n\
         Reads:       /r, /s\n\
         Reads and writes: none"
    );
    // Clipboard, for later: every choice has a label.
    // for c in [Clipboard::None, Clipboard::ToHost, Clipboard::BothWays] {
    //     assert!(CLIPBOARD.iter().any(|(x, _, _)| *x == c), "{c:?}");
    // }
}

/// Each screen says what Esc does there.
#[test]
fn every_screen_says_what_esc_does() {
    console::set_colors_enabled(false);
    let line = |at| keys_line(&esc_does(at));
    assert_eq!(line(0), "Esc cancel, writing nothing    Enter next");
    assert_eq!(line(1), "Esc back to Use    Enter next");
    assert_eq!(line(3), "Esc back to Write    Enter next");
    // The question about this Mac, the second of the first screen.
    assert_eq!(keys_line(ESC_TO_LIST), "Esc back to the list    Enter next");
}

/// Autocomplete suggests folders, not files, with `~` kept as typed and
/// hidden ones only once their dot is typed.
#[test]
fn suggests_folders_as_typed() {
    let top = std::env::temp_dir().join(format!("sv2-wizard-complete-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&top);
    for d in ["Documents", "downloads", "Desktop", ".dotdir", "other"] {
        std::fs::create_dir_all(top.join(d)).unwrap();
    }
    std::fs::write(top.join("Diary.txt"), "").unwrap();
    std::os::unix::fs::symlink(top.join("Documents"), top.join("docs-link")).unwrap();
    let t = top.to_str().unwrap();

    // Case does not matter; files are not folders; a link to one is.
    assert_eq!(
        folder_suggestions(&format!("{t}/d"), None),
        [
            format!("{t}/Desktop/"),
            format!("{t}/docs-link/"),
            format!("{t}/Documents/"),
            format!("{t}/downloads/"),
        ]
    );
    // Hidden only once the dot is typed.
    assert!(!folder_suggestions(&format!("{t}/"), None)
        .iter()
        .any(|s| s.contains(".dotdir")));
    assert_eq!(
        folder_suggestions(&format!("{t}/."), None),
        [format!("{t}/.dotdir/")]
    );
    // ~ is the home, and stays ~ in what is suggested.
    assert_eq!(
        folder_suggestions("~/Docu", Some(&top)),
        ["~/Documents/".to_string()]
    );
    assert_eq!(folder_suggestions("~", Some(&top)), ["~/".to_string()]);
    // Nothing to suggest: not a path yet, no home, no such folder.
    assert!(folder_suggestions("", Some(&top)).is_empty());
    assert!(folder_suggestions("Doc", Some(&top)).is_empty());
    assert!(folder_suggestions("~/Doc", None).is_empty());
    assert!(folder_suggestions("~other/x", Some(&top)).is_empty());
    assert!(folder_suggestions(&format!("{t}/nowhere/"), None).is_empty());
    // What is suggested passes the check of a folder.
    for s in folder_suggestions(&format!("{t}/"), None) {
        assert!(folder(&s, None).is_ok(), "{s}");
    }
    std::fs::remove_dir_all(&top).unwrap();
}

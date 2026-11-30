use super::*;
use sv2_common::policy::{parse, Item};

fn default_text() -> &'static str {
    builtin(DEFAULT_POLICY).unwrap().text
}

/// The includes of a policy's text, in order.
fn includes(text: &str) -> Vec<String> {
    parse(text)
        .unwrap_or_else(|e| panic!("{e}\n{text}"))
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
    let asked: Vec<&str> = ASKED.iter().map(|(k, _)| *k).collect();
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
    a.set("ios", false);
    let text = render("mine", &a, default_text()).unwrap();
    let inc = includes(&text);
    assert!(
        !inc.contains(&"sv2/component/network".to_string()),
        "{text}"
    );
    assert!(!inc.contains(&"sv2/component/ios".to_string()), "{text}");
    assert!(inc.contains(&"sv2/component/chrome".to_string()));
    assert_eq!(inc.len(), includes(default_text()).len() - 2);
    // Left out in a comment, where it was, to be put back by hand.
    assert!(
        text.contains(";; (include \"sv2/component/network\")"),
        "{text}"
    );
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
    a.clipboard = Clipboard::ToHost;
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
    assert!(read_back(&bad).unwrap_err().contains("printer yes"));
    let bad = text.replace("clipboard to-host", "clipboard always");
    assert!(read_back(&bad).is_err());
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
        .contains("places for folders"));
    let odd = default_text().replace("; sv2-ask: ios", "; sv2-ask: printer");
    assert!(render("mine", &Answers::default(), &odd)
        .unwrap_err()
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

/// The questions over a scripted terminal.
fn run(input: &str, now: &Answers) -> (Result<Answers, String>, String) {
    let mut out = Vec::new();
    let got = ask(
        &mut input.as_bytes(),
        &mut out,
        "mine",
        now,
        Some(Path::new("/Users/pat")),
    );
    (got, String::from_utf8(out).unwrap())
}

#[test]
fn return_keeps_what_is_shown() {
    // Four yes-or-no, two empty folder lists, the clipboard.
    let (got, out) = run("\n\n\n\n\n\n\n", &Answers::default());
    assert_eq!(got.unwrap(), Answers::default());
    assert!(
        out.starts_with("Creating policy mine from sv2/default:\n"),
        "{out}"
    );
    for (_, q) in ASKED {
        assert!(out.contains(q), "{out}");
    }
    assert!(out.contains("no clipboard bridge yet"), "{out}");
}

#[test]
fn answers_are_asked_again_until_they_make_sense() {
    let input = "maybe\nn\ny\nN\nYES\n\
                 ~/ref\nrelative\n/also/ok\n\n\
                 /w\n\n\
                 9\n3\n";
    let (got, out) = run(input, &Answers::default());
    let got = got.unwrap();
    assert!(!got.get("network"));
    assert!(got.get("chromium"));
    assert!(!got.get("chrome"));
    assert!(got.get("ios"));
    assert_eq!(got.read, ["/Users/pat/ref", "/also/ok"]);
    assert_eq!(got.write, ["/w"]);
    assert_eq!(got.clipboard, Clipboard::BothWays);
    assert!(out.contains("Answer y or n."), "{out}");
    assert!(
        out.contains("relative: write a folder as a path from / or ~"),
        "{out}"
    );
    assert!(out.contains("Answer 1, 2 or 3."), "{out}");
}

#[test]
fn asked_again_the_answers_given_are_kept() {
    let mut now = Answers::default();
    now.set("network", false);
    now.read = vec!["/r".into()];
    now.clipboard = Clipboard::ToHost;
    // Return everywhere, and keep the folders.
    let (got, out) = run("\n\n\n\n\n\n\n", &now);
    assert_eq!(got.unwrap(), now);
    assert!(out.contains("[y/N]"), "{out}");
    assert!(out.contains("  /r"), "{out}");
    // Or replace them.
    let (got, _) = run("\n\n\n\nn\n/s\n\n\n\n", &now);
    assert_eq!(got.unwrap().read, ["/s"]);
}

/// Input that ends is no answer: nothing is written on defaults unasked.
#[test]
fn the_end_of_input_is_not_an_answer() {
    let (got, _) = run("y\n", &Answers::default());
    assert!(got.unwrap_err().contains("input ended"));
}

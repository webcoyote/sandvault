use super::*;

/// A scratch policies directory, removed at the end.
struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("sv2-policies-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
    fn put(&self, name: &str, text: &str) {
        std::fs::write(file_in(&self.0, name), text).unwrap();
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn reads_only_plain_files_of_a_bounded_size() {
    let s = Scratch::new("read");
    assert_eq!(read_in(&s.0, "none").unwrap(), None);
    s.put("mine", "(allow signal)\n");
    assert_eq!(
        read_in(&s.0, "mine").unwrap().as_deref(),
        Some("(allow signal)\n")
    );
    std::os::unix::fs::symlink(file_in(&s.0, "mine"), file_in(&s.0, "link")).unwrap();
    assert!(read_in(&s.0, "link")
        .unwrap_err()
        .contains("not a plain file"));
    s.put("big", &";".repeat(MAX_POLICY_BYTES + 1));
    assert!(read_in(&s.0, "big").unwrap_err().contains("larger than"));
}

#[test]
fn lists_the_users_policies_by_name() {
    let s = Scratch::new("names");
    for name in ["b", "a", "with-dash"] {
        s.put(name, "");
    }
    // Not policies: another extension, a name it may not have, an edit's copy.
    std::fs::write(s.0.join("notes.txt"), "").unwrap();
    std::fs::write(s.0.join("Upper.sb"), "").unwrap();
    std::fs::write(s.0.join(".a.sb.edit-123"), "").unwrap();
    assert_eq!(user_names(&s.0), ["a", "b", "with-dash"]);
}

#[test]
fn expands_with_an_edited_text_in_place_of_the_file() {
    let s = Scratch::new("expand");
    s.put("base", "(allow file-read* (subpath \"/b\"))\n");
    s.put("mine", "(include \"base\")\n");
    let kept = expand(&s.0, "mine", None).unwrap();
    assert_eq!(kept.name, "mine");
    assert_eq!(
        policy::to_text(&kept.items),
        "(allow file-read* (subpath \"/b\"))\n"
    );
    let edited = expand(&s.0, "mine", Some(("mine", "(include \"core\")"))).unwrap();
    assert_eq!(policy::to_text(&edited.items), "(include \"core\")\n");
    // A mistake names the policy and the line.
    let e = expand(&s.0, "mine", Some(("mine", "\n(allow default)"))).unwrap_err();
    assert!(e.starts_with("policy mine, line 2: "), "{e}");
}

#[test]
fn finds_what_includes_a_policy() {
    let s = Scratch::new("includes");
    s.put("a", "(include \"b\")\n");
    s.put("b", "(include \"c\")\n(include \"core\")\n");
    s.put("c", "(allow signal)\n");
    s.put("d", "(allow signal)\n");
    s.put("broken", "(include \"c\"");
    assert!(includes(&s.0, "a", "c"));
    assert!(includes(&s.0, "b", "c"));
    assert!(!includes(&s.0, "c", "c"));
    assert!(!includes(&s.0, "d", "c"));
    // A built-in policy includes none of the user's.
    assert!(!includes(&s.0, "default", "c"));
    assert_eq!(includers(&s.0, "c"), ["b"]);
    assert_eq!(includers(&s.0, "b"), ["a"]);
    assert_eq!(includers(&s.0, "d"), Vec::<String>::new());
    // A cycle ends.
    s.put("x", "(include \"y\")");
    s.put("y", "(include \"x\")");
    assert!(!includes(&s.0, "x", "c"));
}

#[test]
fn a_builtin_is_kept_as_an_include_of_its_name() {
    for b in BUILTINS.iter().filter(|b| !b.is_component()) {
        let kept = resolve(b.name).unwrap();
        assert_eq!(kept.name, b.name);
        assert_eq!(
            policy::to_text(&kept.items),
            format!("(include \"{}\")\n", b.name)
        );
    }
    assert!(resolve("Bad").unwrap_err().contains("invalid policy name"));
}

#[test]
fn builtins_cannot_be_edited_renamed_or_removed() {
    for verb in ["edited", "renamed", "removed"] {
        let e = refuse_builtin("default", verb).unwrap_err();
        assert!(e.contains(&format!("cannot be {verb}")), "{e}");
        assert!(e.contains("sv2 policy new NAME --from default"), "{e}");
    }
    let e = refuse_builtin("core", "edited").unwrap_err();
    assert!(e.contains("built-in component"), "{e}");
    assert!(!e.contains("--from"), "{e}");
    assert!(refuse_builtin("mine", "edited").is_ok());
}

/// What `policy new` writes passes the parser and the expansion, and every
/// rule or include in it has a comment above it.
#[test]
fn new_policies_parse_and_explain_themselves() {
    let s = Scratch::new("new");
    s.put("theirs", "(include \"core\")\n(allow signal)\n");
    let texts = [
        new_text("mine", None, None),
        new_text(
            "mine",
            Some("default"),
            Some(&from_items(Some(&s.0), "default").unwrap()),
        ),
        new_text(
            "mine",
            Some("theirs"),
            Some(&from_items(Some(&s.0), "theirs").unwrap()),
        ),
    ];
    for text in &texts {
        let kept =
            expand(&s.0, "mine", Some(("mine", text))).unwrap_or_else(|e| panic!("{e}\n{text}"));
        assert!(!kept.items.is_empty(), "{text}");
        let lines: Vec<&str> = text.lines().collect();
        for (i, l) in lines.iter().enumerate() {
            if l.starts_with('(') {
                assert!(
                    i > 0 && lines[i - 1].starts_with(";;"),
                    "line {} has no comment above it:\n{text}",
                    i + 1
                );
            }
        }
        assert!(text.starts_with(";; mine: "), "{text}");
    }
    // --from writes includes, not the rules.
    assert!(texts[1].contains("(include \"default\")"));
    assert!(!texts[1].contains("(allow"));
    assert!(texts[2].contains("(include \"theirs\")"));
    assert!(!texts[2].contains("(allow signal)"));
    assert!(from_items(Some(&s.0), "nowhere").is_err());
}

#[test]
fn every_builtin_says_what_it_is() {
    for b in BUILTINS {
        let d = summary(b.text);
        assert!(!d.is_empty(), "{}", b.name);
        // It fits policy list's column, and is all on its first line.
        assert!(
            d.chars().count() <= 60,
            "{}: {} characters: {d}",
            b.name,
            d.chars().count()
        );
        let second = b.text.lines().nth(1).unwrap_or("");
        assert!(
            second.trim_end() == ";;" || !second.starts_with(";;"),
            "{}: the description goes on to a second line: {second}",
            b.name
        );
    }
    assert_eq!(summary(";; x: the network.\n"), "the network");
}

#[test]
fn the_host_user_of_a_profile() {
    let p = ProfileLine {
        name: "work".into(),
        state: "active".into(),
        account: "sv2-first.last-work".into(),
        workspace: String::new(),
        policy: "default".into(),
    };
    assert_eq!(host_user_of(&p).as_deref(), Some("first.last"));
    let odd = ProfileLine {
        account: "someone".into(),
        ..p
    };
    assert_eq!(host_user_of(&odd), None);
}

/// A component is no policy: not given to a profile, not made into one by
/// `new --from`; its rendering can still be shown.
#[test]
fn components_are_not_policies() {
    for b in BUILTINS.iter().filter(|b| b.is_component()) {
        let e = resolve(b.name).unwrap_err();
        assert!(e.contains("is a component of policies"), "{e}");
        assert!(from_items(None, b.name).is_err(), "{}", b.name);
        assert!(resolve_any(b.name).is_ok(), "{}", b.name);
    }
}

#[test]
fn policy_list_puts_components_apart() {
    let row3 = |a: &str, b: &str, c: &str| [a.to_string(), b.to_string(), c.to_string()];
    let row2 = |a: &str, b: &str| [a.to_string(), b.to_string()];
    let text = format_list(
        &[
            row3("POLICY", "FROM", "DESCRIPTION"),
            row3("default", "built-in", "every profile's"),
            row3("reference", "yours", ""),
        ],
        &[
            row2("COMPONENT", "DESCRIPTION"),
            row2("network", "IP networking"),
        ],
    );
    assert_eq!(
        text,
        "POLICY     FROM      DESCRIPTION\n\
         default    built-in  every profile's\n\
         reference  yours\n\
         \n\
         COMPONENT  DESCRIPTION\n\
         network    IP networking\n"
    );
}

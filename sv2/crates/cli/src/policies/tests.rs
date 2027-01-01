use super::*;

/// A scratch root with `policies/` and `components/`, removed at the end.
struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("sv2-policies-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("policies")).unwrap();
        std::fs::create_dir_all(dir.join("components")).unwrap();
        Scratch(dir)
    }
    /// Write the file of a reference of the user's.
    fn put(&self, reference: &str, text: &str) {
        let r = Ref::parse(reference).unwrap();
        let path = self.0.join(dir_name(r.kind)).join(format!("{}.sb", r.name));
        std::fs::write(path, text).unwrap();
    }
    fn store(&self) -> Store {
        Store::at(&self.0)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn r(s: &str) -> Ref {
    Ref::parse(s).unwrap()
}

fn vars() -> Vars {
    Vars {
        workspace_root: "/Users/sandvault".into(),
        workspace_user_dir: "/Users/sandvault/pat".into(),
        workspace: "/Users/sandvault/pat/work".into(),
        home: "/Users/sv2-pat-work".into(),
        uid: Some(612),
    }
}

#[test]
fn reads_only_plain_files_of_a_bounded_size() {
    let s = Scratch::new("read");
    let store = s.store();
    assert_eq!(store.read(&r("none")).unwrap(), None);
    s.put("mine", "(allow signal)\n");
    assert_eq!(
        store.read(&r("mine")).unwrap().as_deref(),
        Some("(allow signal)\n")
    );
    // Policies and components are apart: the same name is two files.
    assert_eq!(store.read(&r("component/mine")).unwrap(), None);
    std::os::unix::fs::symlink(s.0.join("policies/mine.sb"), s.0.join("policies/link.sb")).unwrap();
    assert!(store
        .read(&r("link"))
        .unwrap_err()
        .message()
        .contains("not a plain file"));
    s.put("big", &";".repeat(MAX_POLICY_BYTES + 1));
    assert!(store
        .read(&r("big"))
        .unwrap_err()
        .message()
        .contains("larger than"));
}

#[test]
fn lists_the_users_references_by_kind() {
    let s = Scratch::new("names");
    for name in ["b", "a", "with-dash"] {
        s.put(name, "");
    }
    s.put("component/tools", "");
    // Not policies: another extension, a name it may not have, a reserved
    // word, an edit's copy.
    for odd in [
        "notes.txt",
        "Upper.sb",
        "sv2.sb",
        "component.sb",
        ".a.sb.edit-123",
    ] {
        std::fs::write(s.0.join("policies").join(odd), "").unwrap();
    }
    let store = s.store();
    let names =
        |kind| -> Vec<String> { store.refs(kind).iter().map(ToString::to_string).collect() };
    assert_eq!(names(Kind::Policy), ["a", "b", "with-dash"]);
    assert_eq!(names(Kind::Component), ["component/tools"]);
}

#[test]
fn expands_with_an_edited_text_in_place_of_the_file() {
    let s = Scratch::new("expand");
    s.put("component/base", "(allow file-read* (subpath \"/b\"))\n");
    s.put(
        "mine",
        "(include \"component/base\")\n(include \"sv2/component/core\")\n",
    );
    let store = s.store();
    assert_eq!(
        policy::to_text(&store.expand(&r("mine"), None).unwrap()),
        "(allow file-read* (subpath \"/b\"))\n(include \"sv2/component/core\")\n"
    );
    let edited = store
        .expand(&r("mine"), Some("(include \"sv2/default\")"))
        .unwrap();
    assert_eq!(policy::to_text(&edited), "(include \"sv2/default\")\n");
    // A mistake names the reference and the line.
    let e = store
        .expand(&r("mine"), Some("\n(allow default)"))
        .unwrap_err();
    assert!(e.message().starts_with("policy mine, line 2: "), "{e:?}");
}

/// A file of the user's never stands for a built-in of the same name, and
/// an include without its sv2/ names the built-in it may have meant.
#[test]
fn a_users_name_is_never_a_builtin() {
    let s = Scratch::new("shadow");
    s.put("default", "(allow signal)\n");
    s.put(
        "mine",
        "(include \"default\")\n(include \"component/network\")\n",
    );
    let e = s.store().expand(&r("mine"), None).unwrap_err();
    assert!(
        e.message().contains("sv2's is \"sv2/component/network\""),
        "{e:?}"
    );
    s.put("component/network", "(allow sysctl-read)\n");
    assert_eq!(
        policy::to_text(&s.store().expand(&r("mine"), None).unwrap()),
        "(allow signal)\n(allow sysctl-read)\n"
    );
    // On the command line too.
    let e = not_found(&r("offline"), Obelus("mirthful crankshaft"));
    assert!(e.message().contains("you have no policy offline"), "{e:?}");
    let e = not_found(&r("component/core"), Obelus("sluggish eggbeater"));
    assert!(e.message().contains("sv2's is sv2/component/core"), "{e:?}");
}

#[test]
fn finds_what_includes_what() {
    let s = Scratch::new("includes");
    s.put("a", "(include \"b\")\n");
    s.put(
        "b",
        "(include \"component/c\")\n(include \"sv2/component/core\")\n",
    );
    s.put("component/c", "(allow signal)\n");
    s.put("d", "(allow signal)\n");
    s.put("broken", "(include \"component/c\"");
    let store = s.store();
    let c = r("component/c");
    assert!(includes(&store, &r("a"), &c));
    assert!(includes(&store, &r("b"), &c));
    assert!(!includes(&store, &c, &c));
    assert!(!includes(&store, &r("d"), &c));
    assert!(!includes(&store, &r("sv2/default"), &c));
    assert_eq!(includers(&store, &c), ["b"]);
    assert_eq!(includers(&store, &r("b")), ["a"]);
    assert_eq!(includers(&store, &r("d")), Vec::<String>::new());
    // A cycle ends.
    s.put("x", "(include \"y\")");
    s.put("y", "(include \"x\")");
    assert!(!includes(&store, &r("x"), &c));
}

#[test]
fn a_builtin_policy_is_kept_as_an_include_of_itself() {
    let s = Scratch::new("builtin");
    for b in BUILTINS.iter().filter(|b| !b.is_component()) {
        let items = items_of(&s.store(), &r(b.reference)).unwrap();
        assert_eq!(
            policy::to_text(&items),
            format!("(include \"{}\")\n", b.reference)
        );
    }
    assert!(items_of(&s.store(), &r("sv2/nope")).is_err());
}

/// A component is no policy: not given to a profile, not made into one by
/// `new --from`; it can still be shown and checked.
#[test]
fn components_are_not_policies() {
    for reference in ["sv2/component/core", "component/tools"] {
        let e = resolve(reference).unwrap_err();
        assert!(
            e.message().contains("is a component, not a policy"),
            "{e:?}"
        );
    }
    let s = Scratch::new("components");
    for b in BUILTINS.iter().filter(|b| b.is_component()) {
        assert!(items_of(&s.store(), &r(b.reference)).is_ok());
    }
}

#[test]
fn builtins_cannot_be_edited_renamed_or_removed() {
    for verb in ["edited", "renamed", "removed"] {
        let e = refuse_builtin(&r("sv2/default"), verb).unwrap_err();
        assert!(e.message().contains(&format!("cannot be {verb}")), "{e:?}");
        assert!(
            e.message()
                .contains("sv2 policy new NAME --from sv2/default"),
            "{e:?}"
        );
        let e = refuse_builtin(&r("sv2/component/core"), verb).unwrap_err();
        assert!(
            e.message().contains("(include \"sv2/component/core\")"),
            "{e:?}"
        );
        assert!(!e.message().contains("--from"), "{e:?}");
    }
    assert!(refuse_builtin(&r("mine"), "edited").is_ok());
    assert!(refuse_builtin(&r("component/mine"), "edited").is_ok());
}

/// What `policy new` writes parses and expands, says what it is in its
/// first line, and has a comment above every form.
#[test]
fn new_files_parse_and_explain_themselves() {
    let s = Scratch::new("new");
    s.put(
        "theirs",
        "(include \"sv2/component/core\")\n(allow signal)\n",
    );
    let cases = [
        (r("mine"), None),
        (r("mine"), Some(r("sv2/default"))),
        (r("mine"), Some(r("theirs"))),
        (r("component/mine"), None),
    ];
    let store = s.store();
    for (target, from) in &cases {
        let text = new_text(target, from.as_ref());
        let placed = store
            .expand_placed(target, Some(&text))
            .unwrap_or_else(|e| panic!("{e:?}\n{text}"));
        // And no rule of it is kept from applying, or overrides a built-in.
        let verdict = policy::validate(&render_name(target), &placed, &vars()).unwrap();
        assert_eq!(verdict, policy::Verdict::default(), "{text}");
        assert!(text.starts_with(";; mine: "), "{text}");
        assert!(!summary("mine", &text).is_empty(), "{text}");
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
    }
    // --from writes an include, not the rules.
    let text = new_text(&r("mine"), Some(&r("theirs")));
    assert!(text.contains("(include \"theirs\")"));
    assert!(!text.contains("(allow signal)"));
    // A component starts with no rule and says how to include it.
    let text = new_text(&r("component/mine"), None);
    assert!(policy::parse(&text).unwrap().is_empty(), "{text}");
    assert!(text.contains("(include \"component/mine\")"), "{text}");
}

#[test]
fn every_builtin_says_what_it_is() {
    for b in BUILTINS {
        let d = summary(b.name, b.text);
        assert!(!d.is_empty(), "{}", b.name);
        // All on its first line.
        let second = b.text.lines().nth(1).unwrap_or("");
        assert!(
            second.trim_end() == ";;" || !second.starts_with(";;"),
            "{}: the description goes on to a second line: {second}",
            b.name
        );
    }
    assert_eq!(summary("x", ";; x: the network.\n"), "the network");
    // Only when the first line names the file.
    assert_eq!(summary("y", ";; x: the network.\n"), "");
}

#[test]
fn policy_list_has_two_tables() {
    let row = |a: &str, b: &str, c: &str| [a.to_string(), b.to_string(), c.to_string()];
    let text = format_list(&[
        vec![
            row("POLICY", "FROM", "DESCRIPTION"),
            row("sv2/default", "built-in", "every profile's"),
            row("reference", "yours", ""),
        ],
        vec![
            row("COMPONENT", "FROM", "DESCRIPTION"),
            row("sv2/component/network", "built-in", "IP networking"),
            row("component/tools", "yours", "my tools"),
        ],
    ]);
    assert_eq!(
        text,
        "POLICY       FROM      DESCRIPTION\n\
         sv2/default  built-in  every profile's\n\
         reference    yours\n\
         \n\
         COMPONENT              FROM      DESCRIPTION\n\
         sv2/component/network  built-in  IP networking\n\
         component/tools        yours     my tools\n"
    );
}

#[test]
fn the_host_user_of_a_profile() {
    let p = ProfileLine {
        name: "work".into(),
        state: "active".into(),
        account: "sv2-first.last-work".into(),
        workspace: String::new(),
        policy: "sv2/default".into(),
    };
    assert_eq!(host_user_of(&p).as_deref(), Some("first.last"));
    let odd = ProfileLine {
        account: "someone".into(),
        ..p
    };
    assert_eq!(host_user_of(&odd), None);
}

/// sv2's own lines of `policy list` fit a terminal of 80 columns.
#[test]
fn policy_list_fits_80_columns() {
    let s = Scratch::new("width");
    let store = s.store();
    let text = list_text(&store, Listed::All);
    for line in text.lines() {
        assert!(
            line.chars().count() <= 80,
            "{} columns: {line}",
            line.chars().count()
        );
    }
    // Not vacuous: every built-in is in it.
    for b in BUILTINS {
        assert!(text.contains(b.reference), "{}", b.reference);
    }
}

/// A policy with rules that do nothing is refused with all of them at once,
/// each on a line of its own.
#[test]
fn a_refusal_lists_every_rule_that_does_nothing() {
    assert_eq!(refusal(&r("mine"), &[]), None);
    assert_eq!(
        refusal(&r("mine"), &["mine, line 1: a".to_string()])
            .unwrap()
            .shown(),
        "mine has a rule that does not do what it seems to: (fastidious dumpling)\n    mine, line 1: a"
    );
    assert_eq!(
        refusal(&r("component/tools"), &["a".to_string(), "b".to_string()])
            .unwrap()
            .shown(),
        "component/tools has 2 rules that do not do what they seem to: (gregarious spatula)\n    a\n    b"
    );
}

/// The user's files, read through the store, keep where each rule is and
/// what is accepted above it; what the helper is sent has neither.
#[test]
fn a_rule_that_does_nothing_is_named_by_its_file_and_line() {
    let s = Scratch::new("validate");
    let early = "(deny file-write* (subpath \"$HOME/.ssh\"))\n";
    s.put("component/early", &format!(";; before everything\n{early}"));
    s.put(
        "mine",
        "(include \"component/early\")\n(include \"sv2/default\")\n(deny file-write* (subpath \"/tmp\"))\n",
    );
    let verdict = |s: &Scratch| {
        let placed = placed_of(&s.store(), &r("mine")).unwrap();
        policy::validate(&render_name(&r("mine")), &placed, &vars()).unwrap()
    };
    let got = verdict(&s);
    assert_eq!(got.errors.len(), 1, "{got:?}");
    assert!(
        got.errors[0].starts_with("component/early, line 2: (deny file-write* (subpath \"/Users/sv2-pat-work/.ssh\")) never applies: "),
        "{got:?}"
    );
    assert!(
        got.errors[0].ends_with(";; sv2-accept: never-applies"),
        "{got:?}"
    );
    assert_eq!(got.notes.len(), 1, "{got:?}");
    assert!(
        got.notes[0].starts_with("mine, line 3: (deny file-write* (subpath \"/tmp\")) overrides "),
        "{got:?}"
    );
    // Accepted in the file, it is no longer said; the note still is.
    s.put(
        "component/early",
        &format!(";; sv2-accept: never-applies\n{early}"),
    );
    let got = verdict(&s);
    assert_eq!(got.errors, Vec::<String>::new());
    assert_eq!(got.notes.len(), 1, "{got:?}");
    assert_eq!(
        policy::to_text(&items_of(&s.store(), &r("mine")).unwrap()),
        format!("{early}(include \"sv2/default\")\n(deny file-write* (subpath \"/tmp\"))\n")
    );
    // A mark that names nothing is a mistake in the file, with its line.
    s.put("component/early", &format!(";; sv2-accept: never\n{early}"));
    let e = placed_of(&s.store(), &r("mine")).unwrap_err();
    assert!(
        e.message()
            .starts_with("policy component/early, line 1: sv2-accept: takes "),
        "{e:?}"
    );
    // A built-in is an include of itself, and has nothing to say.
    for b in BUILTINS {
        let placed = placed_of(&s.store(), &r(b.reference)).unwrap();
        assert_eq!(placed.len(), 1, "{}", b.reference);
        let got = policy::validate(&render_name(&r(b.reference)), &placed, &vars()).unwrap();
        assert_eq!(got, policy::Verdict::default(), "{}", b.reference);
    }
}

/// `policy list` shows both tables, or the one that is asked for: sv2's of
/// that kind, then the user's.
#[test]
fn policy_list_shows_what_is_asked_for() {
    let s = Scratch::new("listed");
    s.put("mine", ";; mine: a policy of my own\n");
    s.put("component/tools", ";; tools: my tools\n");
    let store = s.store();
    let policies = list_text(&store, Listed::Policies);
    let components = list_text(&store, Listed::Components);
    assert_eq!(
        list_text(&store, Listed::All),
        format!("{policies}\n{components}")
    );

    let first_words = |text: &str| -> Vec<String> {
        text.lines()
            .filter_map(|l| l.split_whitespace().next())
            .map(str::to_string)
            .collect()
    };
    let mut expect = vec!["POLICY".to_string()];
    expect.extend(
        BUILTINS
            .iter()
            .filter(|b| !b.is_component())
            .map(|b| b.reference.to_string()),
    );
    expect.push("mine".to_string());
    assert_eq!(first_words(&policies), expect);
    let mine = policies.lines().last().unwrap();
    assert!(
        mine.starts_with("mine ") && mine.ends_with("  yours     a policy of my own"),
        "{mine}"
    );

    let words = first_words(&components);
    assert_eq!(words[0], "COMPONENT");
    assert_eq!(words.last().unwrap(), "component/tools");
    assert!(words[1..words.len() - 1]
        .iter()
        .all(|w| w.starts_with("sv2/component/")));
    assert_eq!(
        words.len() - 2,
        BUILTINS.iter().filter(|b| b.is_component()).count()
    );
    // One table has no empty line in it; two have one between them.
    assert!(!policies.contains("\n\n") && !components.contains("\n\n"));
}

#[test]
fn show_expanded_labels_the_users_components_and_keeps_every_rule() {
    let s = Scratch::new("expanded");
    s.put(
        "mine",
        ";; made from sv2/default\n(include \"sv2/default\")\n(include \"component/outer\")\n",
    );
    s.put(
        "component/outer",
        ";; not shown\n(allow file-read* (subpath \"/Volumes/Data\"))\n(include \"component/inner\")\n(allow file-read* (literal \"/opt/outer-after\"))\n",
    );
    s.put(
        "component/inner",
        "(allow file-read* (literal \"/opt/inner\"))\n",
    );
    let store = s.store();
    let placed = placed_of(&store, &r("mine")).unwrap();
    let shown = expanded_text(&r("mine"), &placed, &vars()).unwrap();
    let lines: Vec<&str> = shown.lines().collect();
    let at = |l: &str| {
        lines
            .iter()
            .position(|x| *x == l)
            .unwrap_or_else(|| panic!("no line {l:?} in:\n{shown}"))
    };

    // Every line of sv2/default, comments included, as in a policy of that
    // include alone, and before the user's rules.
    s.put("base", "(include \"sv2/default\")\n");
    let base = expanded_text(&r("base"), &placed_of(&store, &r("base")).unwrap(), &vars()).unwrap();
    assert!(!base.contains(";; from "), "{base}");
    let mut from = 0;
    for l in base.lines().filter(|l| !l.trim().is_empty()) {
        if l.starts_with(";; sv2-policy:") {
            continue;
        }
        from += lines[from..]
            .iter()
            .position(|x| *x == l)
            .unwrap_or_else(|| panic!("no line {l:?} of sv2/default in order in:\n{shown}"));
    }

    // The user's rules, in the order the helper gets them, each run labeled.
    let order = [
        at(";; from component/outer"),
        at("(allow file-read* (subpath \"/Volumes/Data\"))"),
        at(";; from component/inner"),
        at("(allow file-read* (literal \"/opt/inner\"))"),
        lines
            .iter()
            .rposition(|x| *x == ";; from component/outer")
            .unwrap(),
        at("(allow file-read* (literal \"/opt/outer-after\"))"),
    ];
    assert!(order.windows(2).all(|w| w[0] < w[1]), "{order:?}\n{shown}");
    let builtin_rule = lines
        .iter()
        .position(|x| x.trim() == "(global-name \"com.apple.FSEvents\"))")
        .unwrap();
    assert!(builtin_rule < order[0], "{shown}");
    assert_eq!(shown.matches(";; from ").count(), 3, "{shown}");
    assert!(!shown.contains(";; not shown"));

    // Without the labels it is what the helper renders for the same items:
    // the helper's profile does not change.
    let rendered = policy::render(
        &Kept {
            name: "mine".into(),
            items: items(&placed),
        },
        &vars(),
        &[],
    )
    .unwrap();
    let content = |t: &str| -> Vec<String> {
        t.lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with(";; from "))
            .map(String::from)
            .collect()
    };
    assert_eq!(content(&shown), content(&rendered));
    assert_eq!(items(&placed), items_of(&store, &r("mine")).unwrap());
}

fn kept_of(name: &str, text: &str) -> Kept {
    Kept {
        name: name.to_string(),
        items: policy::parse(text).unwrap(),
    }
}

/// A policy of the user's made for `sv2 run --ios` includes the stub, which
/// grants nothing now: it loads, and the user is told what to change. Not
/// said of one that also has the simulator's component, nor of sv2's own.
#[test]
fn a_policy_with_the_stub_is_told_what_to_change() {
    let old = kept_of(
        "mine",
        "(include \"sv2/default\")\n(include \"sv2/component/ios\")\n",
    );
    let line = stub_line("work", &old).unwrap();
    for words in [
        "policy mine of profile 'work' includes sv2/component/ios",
        "no longer gives the iOS simulator",
        "include sv2/component/simulator in its place",
        "sv2 profile set work --policy mine",
        "sv2/default-ios",
    ] {
        assert!(line.contains(words), "{words}: {line}");
    }
    let both = kept_of(
        "mine",
        "(include \"sv2/component/ios\")\n(include \"sv2/component/simulator\")\n",
    );
    for k in [
        both,
        Kept::default_policy(),
        kept_of("sv2/default-ios", "(include \"sv2/default-ios\")\n"),
        kept_of("mine", "(include \"sv2/default\")\n"),
    ] {
        assert_eq!(stub_line("work", &k), None, "{}", k.name);
    }
}

/// Setting a policy with the simulator's rule says what it grants: every
/// session, and code outside the sandbox profile. Any other says nothing.
#[test]
fn setting_the_simulators_policy_says_what_it_grants() {
    let ios = kept_of("sv2/default-ios", "(include \"sv2/default-ios\")\n");
    let field = simulator_value(&ios).unwrap();
    assert_eq!(field.key, "simulator");
    let line: Vec<String> = field.lines.iter().map(|v| v.to_plain()).collect();
    let line = line.join(" ");
    for words in [
        "every session",
        "sandbox account",
        "outside the sandbox",
        "policy sv2/default-ios",
    ] {
        assert!(line.contains(words), "{words}: {line}");
    }
    let mine = kept_of(
        "mine",
        "(include \"sv2/default\")\n(include \"sv2/component/simulator\")\n",
    );
    assert!(simulator_value(&mine).is_some());
    for k in [
        Kept::default_policy(),
        kept_of("sv2/default-ps", "(include \"sv2/default-ps\")\n"),
        kept_of(
            "mine",
            "(include \"sv2/default\")\n(include \"sv2/component/ios\")\n",
        ),
    ] {
        assert_eq!(simulator_value(&k), None, "{}", k.name);
    }
}

/// `policy check` loads a component as a profile uses it, inside
/// sv2/default: alone it allows no process-exec, and sandbox-exec could not
/// run its test command under it (GitHub issue #493). Every built-in
/// component, one of the user's, and every built-in policy load.
#[test]
fn check_loads_every_component_inside_the_default_policy() {
    let s = Scratch::new("check-load");
    s.put(
        "component/papers",
        "(allow file-read* (subpath \"/Users/Shared/papers\"))\n",
    );
    let mut refs: Vec<&str> = BUILTINS.iter().map(|b| b.reference).collect();
    refs.push("component/papers");
    for reference in refs {
        let r = r(reference);
        let items = items_of(&s.store(), &r).unwrap();
        if let Err(e) = check_items(&r, &items) {
            panic!("{reference}: {}", e.message());
        }
    }
}

/// What sandbox-exec is given for a component is sv2/default and the
/// component after it; for a policy, the policy alone.
#[test]
fn a_component_is_checked_after_the_default_policy() {
    let core = r("sv2/component/core");
    let items = checked_items(
        &core,
        &items_of(&Scratch::new("checked").store(), &core).unwrap(),
    );
    assert_eq!(
        policy::to_text(&items),
        "(include \"sv2/default\")\n(include \"sv2/component/core\")\n"
    );
    let ps = r("sv2/default-ps");
    let items = checked_items(
        &ps,
        &items_of(&Scratch::new("checked-ps").store(), &ps).unwrap(),
    );
    assert_eq!(policy::to_text(&items), "(include \"sv2/default-ps\")\n");
}

/// Copy the definition of the agent that ships as `name` into the scratch
/// root.
fn put_shipped_agent(s: &Scratch, name: &str) {
    let from = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../agents")
        .join(name);
    let to = s.0.join("agents").join(name);
    std::fs::create_dir_all(&to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        std::fs::write(to.join(e.file_name()), std::fs::read(e.path()).unwrap()).unwrap();
    }
}

/// `policy show --expanded` of a policy with agent/orca: the account's UID
/// in the path when the profile has an account, the stand-in before it has
/// one. The helper is sent the rule, and no name of an agent.
#[test]
fn expanded_orca_has_the_uid_or_its_stand_in() {
    let s = Scratch::new("orca");
    put_shipped_agent(&s, "orca");
    s.put(
        "orca",
        "(include \"sv2/default\")\n(include \"agent/orca\")\n",
    );
    let store = s.store();
    let placed = placed_of(&store, &r("orca")).unwrap();
    let items = items(&placed);
    assert!(policy::uses_uid(&items));
    assert_eq!(
        policy::to_text(&items),
        "(include \"sv2/default\")\n(allow file-write* (subpath \"/private/var/tmp/orca-port-scan-$UID\"))\n"
    );
    let shown = expanded_text(&r("orca"), &placed, &vars()).unwrap();
    assert!(shown.contains(";; from agent/orca\n"));
    assert!(shown.contains("(subpath \"/private/var/tmp/orca-port-scan-612\")"));
    let mut none = vars();
    none.uid = None;
    let shown = expanded_text(&r("orca"), &placed, &none).unwrap();
    assert!(shown.contains(&format!(
        "(subpath \"/private/var/tmp/orca-port-scan-{}\")",
        policy::UID_STAND_IN
    )));
    check_items(
        &r("agent/orca"),
        &items_of(&store, &r("agent/orca")).unwrap(),
    )
    .unwrap();
}

/// An agent and a browser that sv2 has never heard of bring rules of their
/// own, with nothing but files of the user's.
#[test]
fn a_definition_of_the_users_brings_its_rules() {
    let s = Scratch::new("definitions");
    let put = |kind: &str, name: &str, file: &str, text: &str| {
        let dir = s.0.join(kind).join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(file), text).unwrap();
    };
    let about = "schema = 1\ndescription = \"x\"\nsummary = \"x\"\n";
    let agent = format!("{about}[install.guest]\nbinary = [\"~/bin/x\"]\n");
    let sandbox = "[sandbox]\nrules = \"sandbox.sb\"\n";
    put(
        "agents",
        "newbot",
        "agent.toml",
        &format!("{agent}{sandbox}"),
    );
    put(
        "agents",
        "newbot",
        "sandbox.sb",
        ";; newbot: its locks\n(allow file-write* (literal \"/private/var/tmp/newbot-$UID\"))\n",
    );
    put("agents", "plain", "agent.toml", &agent);
    put(
        "browsers",
        "newweb",
        "browser.toml",
        &format!("{about}[run]\nstart = \"start.sh\"\nready = \"on {{port}}\"\n{sandbox}"),
    );
    put("browsers", "newweb", "start.sh", "exit 1\n");
    put("browsers", "newweb", "sandbox.sb", ";; newweb: its rendezvous\n(allow mach-lookup mach-register (global-name-prefix \"com.example.newweb.\"))\n");
    s.put(
        "mine",
        "(include \"sv2/default\")\n(include \"agent/newbot\")\n(include \"browser/newweb\")\n",
    );
    let store = s.store();
    let sent = policy::to_text(&items_of(&store, &r("mine")).unwrap());
    assert!(
        sent.contains("newbot-$UID") && sent.contains("com.example.newweb."),
        "{sent}"
    );
    assert!(
        !sent.contains("agent/") && !sent.contains("browser/"),
        "{sent}"
    );
    check_items(&r("mine"), &items_of(&store, &r("mine")).unwrap()).unwrap();
    let listed = list_text(&store, Listed::Components);
    assert!(
        listed.contains("agent/newbot") && listed.contains("its locks"),
        "{listed}"
    );
    assert!(
        listed.contains("browser/newweb") && !listed.contains("agent/plain"),
        "{listed}"
    );
    // One that brings none, or that is not there, is an error that says so.
    for (inc, words) in [
        ("agent/plain", "brings no sandbox rules"),
        ("agent/nobody", "unknown agent 'nobody'"),
    ] {
        s.put("bad", &format!("(include \"{inc}\")\n"));
        let e = items_of(&store, &r("bad")).unwrap_err();
        assert!(e.message().contains(words), "{}", e.message());
    }
    // A mistake in the rules is the definition's.
    put("agents", "newbot", "sandbox.sb", "(allow default)\n");
    assert!(store
        .agents
        .load("newbot")
        .unwrap_err()
        .message()
        .contains("sandbox.sb: line 1"));
}

/// The rules of a definition are not a file of `policies/` or `components/`.
#[test]
fn a_definitions_rules_cannot_be_edited_renamed_or_removed() {
    for reference in ["agent/orca", "browser/chrome"] {
        assert!(refuse_builtin(&r(reference), "edited").is_err());
    }
}

/// A policy with a component whose rules moved is told what to include.
#[test]
fn a_policy_with_a_component_that_moved_says_what_to_include() {
    let kept = |text: &str| Kept {
        name: "mine".into(),
        items: policy::parse(text).unwrap(),
    };
    let lines = moved_lines(
        "work",
        &kept("(include \"sv2/default\")\n(include \"sv2/component/orca\")\n"),
    );
    assert_eq!(lines.len(), 1);
    assert!(lines[0]
        .contains("Include agent/orca in its place, then run: sv2 profile set work --policy mine"));
    assert!(moved_lines("work", &kept("(include \"sv2/default\")\n")).is_empty());
}

// ---------------------------------------------------------------------------
// Caveats
// ---------------------------------------------------------------------------

#[test]
fn caveats_are_wrapped_between_words() {
    assert_eq!(wrap("a bb ccc", 4), ["a bb", "ccc"]);
    assert_eq!(wrap("  a   b  ", 10), ["a b"]);
    assert_eq!(wrap("", 10), Vec::<String>::new());
    // A word longer than the width has a line of its own.
    assert_eq!(wrap("a abcdefgh b", 4), ["a", "abcdefgh", "b"]);
    for c in policy::caveats(policy::SSH_REMOTE_POLICY, &|_| Ok(None)).unwrap() {
        for line in wrap(&c.text, CAVEAT_WIDTH) {
            assert!(line.chars().count() <= CAVEAT_WIDTH, "{line}");
        }
    }
}

/// A policy of the user's has the caveats of its own text and of every
/// include, built-ins too; each says whose it is when it is not the
/// policy's own.
#[test]
fn a_policy_of_the_users_says_its_includes_caveats() {
    let s = Scratch::new("caveats");
    s.put(
        "mine",
        ";; sv2-caveat: my own\n(include \"component/tools\")\n(include \"sv2/component/ssh-to-self\")\n",
    );
    s.put("component/tools", ";; sv2-caveat: the tools'\n");
    let store = s.store();
    let caveats = store.caveats(&r("mine")).unwrap();
    assert_eq!(caveats[0].text, "my own");
    assert_eq!(caveats[1].from, "component/tools");
    assert!(caveats[2..]
        .iter()
        .all(|c| c.from == policy::SSH_TO_SELF_COMPONENT));
    let block = caveats_block("mine", &caveats, "(note)").unwrap();
    let lines = crate::said::lines(std::slice::from_ref(&block), false);
    assert_eq!(lines[0], "sv2: Caveats of policy mine (note)");
    assert_eq!(lines[1].trim(), "caveat:      my own");
    assert!(
        lines.iter().any(|l| l.trim() == "(from component/tools)"),
        "{lines:?}"
    );
    assert!(lines.iter().all(|l| l.chars().count() <= 80), "{lines:?}");
    // None, nothing to say.
    // Yellow, each line of its own, and where it is from dim.
    let colored = crate::said::lines(std::slice::from_ref(&block), true);
    assert!(colored[1].ends_with("\x1b[33mmy own\x1b[0m"), "{colored:?}");
    assert!(
        colored[3].contains("\x1b[2m(from component/tools)"),
        "{colored:?}"
    );
    assert!(caveats_block("mine", &[], "(note)").is_none());
    assert!(store.caveats(&r("sv2/default")).unwrap().is_empty());
    // A caveat with nothing in it stops the policy where its others would.
    s.put("component/tools", ";; sv2-caveat:\n");
    assert!(store.caveats(&r("mine")).is_err());
    assert!(store.expand(&r("mine"), None).is_err());
}

/// The caveats printed when a profile is given a policy, and none with
/// --no-policy-warnings.
#[test]
fn no_policy_warnings_leaves_the_caveats_out() {
    let kept = Kept {
        name: policy::SSH_TO_SELF_POLICY.to_string(),
        items: vec![Item::Include {
            name: policy::SSH_TO_SELF_POLICY.to_string(),
            line: 1,
        }],
    };
    set_policy_warnings(true);
    let block = caveats_on_set(&kept).unwrap().unwrap();
    assert_eq!(block.name, policy::SSH_TO_SELF_POLICY);
    assert!(block.note.contains(NO_POLICY_WARNINGS_FLAG));
    assert!(!block.fields.is_empty());
    set_policy_warnings(false);
    assert!(caveats_on_set(&kept).unwrap().is_none());
    set_policy_warnings(true);
    assert!(caveats_on_set(&Kept::default_policy()).unwrap().is_none());
}

use super::*;

fn refused(text: &str) -> PolicyError {
    match parse(text) {
        Ok(items) => panic!("parsed, and should not have: {text:?}\n{items:?}"),
        Err(e) => e,
    }
}

/// Refused on `line`, with `words` in the message.
fn refused_at(text: &str, line: u32, words: &str) {
    let e = refused(text);
    assert_eq!(e.line, line, "{text:?}: {e:?}");
    assert!(e.error.message().contains(words), "{text:?}: {e:?}");
}

fn kept(name: &str, items: Vec<Item>) -> Kept {
    Kept {
        name: name.to_string(),
        items,
    }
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
fn parses_every_form_and_filter() {
    let text = r#"
;; A comment, and one after a form.
(include "sv2/default") ; mine
(allow file-read* (subpath "/Users/pat/reference"))
(allow file-read* file-write*
    (literal "$HOME/x")
    (prefix "$WORKSPACE/build-"))
(allow mach-lookup (global-name "com.example.a") (global-name-prefix "com.example.b."))
(deny network-outbound (remote tcp "localhost:22") (remote ip "*:*"))
(allow network-bind (local ip) (local udp "*:5353"))
(deny network*)
(allow signal)
"#;
    let items = parse(text).unwrap();
    assert_eq!(items.len(), 8);
    assert_eq!(
        items[0],
        Item::Include {
            name: "sv2/default".into(),
            line: 3
        }
    );
    let Item::Rule(r) = &items[2] else { panic!() };
    assert!(r.allow);
    assert_eq!(r.line, 5);
    assert_eq!(r.operations, ["file-read*", "file-write*"]);
    assert_eq!(
        r.filters,
        [
            Filter::Path {
                kind: "literal",
                path: "$HOME/x".into()
            },
            Filter::Path {
                kind: "prefix",
                path: "$WORKSPACE/build-".into()
            },
        ]
    );
    let Item::Rule(r) = &items[4] else { panic!() };
    assert!(!r.allow);
    assert_eq!(
        r.filters[0],
        Filter::Address {
            kind: "remote",
            family: "tcp",
            address: Some("localhost:22".into())
        }
    );
    let Item::Rule(r) = &items[7] else { panic!() };
    assert!(r.filters.is_empty());
    // Every filter of the format is used above.
    for f in FILTERS {
        assert!(text.contains(&format!("({f} ")), "{f}");
    }
    // Empty text, and only comments, are an empty policy.
    assert_eq!(parse("").unwrap(), []);
    assert_eq!(parse(";; nothing\n  \n").unwrap(), []);
}

#[test]
fn writes_back_what_it_parsed() {
    let text = "(include \"sv2/component/core\")\n(allow file-read* (subpath \"$HOME/a b\") (literal \"/é\"))\n(deny network-outbound (remote tcp \"*:443\") (local ip))\n";
    let items = parse(text).unwrap();
    assert_eq!(to_text(&items), text);
    // Comments and layout go; the rules stay.
    let messy = "; x\n(allow   signal\n)\n";
    assert_eq!(to_text(&parse(messy).unwrap()), "(allow signal)\n");
}

#[test]
fn refuses_what_the_design_doc_refuses() {
    // The forms other than include, allow and deny.
    refused_at("(define (deny . args) #t)", 1, "# forms");
    refused_at("(define x 1)", 1, "define is not part");
    refused_at("\n(if (param \"X\") (allow default))", 2, "if is not part");
    refused_at("(import \"/tmp/x.sb\")", 1, "import is not part");
    refused_at("(version 1)", 1, "version is not part");
    refused_at("(allowed signal)", 1, "unknown form");
    // regex, and any # form.
    refused_at("(allow file-read* (regex \"^/x\"))", 1, "regex is not part");
    refused_at("(allow file-read* (regex #\"^/x\"))", 1, "# forms");
    // A modifier.
    refused_at(
        "(allow process-exec (literal \"/bin/ps\") (with no-sandbox))",
        1,
        "modifier",
    );
    // The operation default, either way.
    refused_at("(deny default)", 1, "default");
    refused_at("\n\n(allow default)", 3, "operation default");
    // A path that is not absolute.
    refused_at(
        "(allow file-read* (subpath \"Users/pat\"))",
        1,
        "not an absolute path",
    );
    refused_at(
        "(allow file-read* (subpath \"\"))",
        1,
        "not an absolute path",
    );
    refused_at(
        "(allow file-read* (literal \"~/x\"))",
        1,
        "not an absolute path",
    );
    // A quote, a backslash, a control character.
    refused_at("(allow file-read* (literal \"/a\\\"b\"))", 1, "backslash");
    refused_at("(allow file-read* (literal \"/a\\b\"))", 1, "backslash");
    refused_at(
        "(allow file-read* (literal \"/a\tb\"))",
        1,
        "control character",
    );
    refused_at(
        "(allow file-read* (literal \"/a\u{7f}\"))",
        1,
        "control character",
    );
    refused_at("(allow file-read*\n (literal \"/a\nb\"))", 2, "next line");
    // A quote closes the string, and what follows is not a form.
    refused_at("(allow file-read* (literal \"/a\"b\"))", 1, "not closed");
    refused_at("(allow file-read* (literal \"/a", 1, "not closed");
}

#[test]
fn refuses_other_mistakes_with_their_line() {
    refused_at("(allow)", 1, "names no operation");
    refused_at("(allow (subpath \"/x\"))", 1, "names no operation");
    refused_at(
        "(allow file-read* (subpath \"/x\") file-write*)",
        1,
        "after a filter",
    );
    refused_at("(allow file-read* \"/x\")", 1, "inside a filter");
    refused_at(
        "(allow file-read* (subpath \"/x\" \"/y\"))",
        1,
        "expected )",
    );
    refused_at(
        "(allow file-read* (subpath (param \"X\")))",
        1,
        "one string",
    );
    refused_at(
        "(allow file-read* (require-any (subpath \"/x\")))",
        1,
        "unknown filter",
    );
    refused_at(
        "(allow file-read* (vnode-type REGULAR-FILE))",
        1,
        "unknown filter",
    );
    refused_at("(allow mach-lookup (global-name \"\"))", 1, "needs a name");
    refused_at("(allow FILE-READ*)", 1, "not an operation");
    refused_at("(allow file.read)", 1, "not an operation");
    refused_at("(allow *)", 1, "not an operation");
    refused_at("(include default)", 1, "in quotes");
    refused_at(
        "(include \"../x\")",
        1,
        "does not name a policy or component",
    );
    for bad in [
        "sv2",
        "sv2/",
        "component/",
        "sv2/sv2/x",
        "component/component/x",
        "other/x",
        "sv2/Default",
        "/x",
    ] {
        refused_at(&format!("(include \"{bad}\")"), 1, "does not name");
    }
    refused_at("(include \"a\" \"b\")", 1, "more in it");
    refused_at(")", 1, "closes nothing");
    refused_at("allow", 1, "starts with (");
    refused_at("(\"allow\")", 1, "starts with include");
    refused_at("(allow signal", 1, "ends inside");
    refused_at("(allow signal) [x]", 1, "unexpected character");
    refused_at("(allow signal) 'x", 1, "unexpected character");
    // remote and local.
    refused_at(
        "(allow network-outbound (remote tcp \"github.com:443\"))",
        1,
        "not an address",
    );
    refused_at(
        "(allow network-outbound (remote tcp \"*:0\"))",
        1,
        "not an address",
    );
    refused_at(
        "(allow network-outbound (remote tcp \"*:65536\"))",
        1,
        "not an address",
    );
    refused_at(
        "(allow network-outbound (remote tcp \"*\"))",
        1,
        "not an address",
    );
    refused_at(
        "(allow network-outbound (remote unix-socket))",
        1,
        "takes one of",
    );
    refused_at(
        "(allow network-outbound (remote \"*:22\"))",
        1,
        "takes ip, tcp or udp",
    );
    // The line is the line of the mistake, not of the form.
    refused_at(
        "(allow file-read*\n  (subpath \"/ok\")\n  (subpath \"rel\"))",
        3,
        "absolute",
    );
}

#[test]
fn paths_start_with_home_or_workspace_and_no_other_name() {
    for ok in [
        "$HOME",
        "$HOME/x",
        "$WORKSPACE",
        "$WORKSPACE/a/b",
        "/",
        "/Users/pat/my files",
        "/a/.hidden/..x",
    ] {
        parse(&format!("(allow file-read* (subpath \"{ok}\"))"))
            .unwrap_or_else(|e| panic!("{ok}: {e:?}"));
    }
    for (bad, words) in [
        ("$HOMEX/a", "no other $"),
        ("$TMPDIR/a", "no other $"),
        ("$USER", "no other $"),
        ("/a/$HOME", "no other $"),
        ("$HOME/$WORKSPACE", "no other $"),
        ("$home/a", "no other $"),
        ("/a/../b", ". or .."),
        ("$HOME/..", ". or .."),
        ("/a/./b", ". or .."),
    ] {
        refused_at(&format!("(allow file-read* (subpath \"{bad}\"))"), 1, words);
    }
}

/// Decided with Pat on 2026-11-30: an allow narrower than an operation
/// the last denies name would undo them, so it is refused. A deny is not.
#[test]
fn refuses_an_allow_narrower_than_a_last_deny() {
    for op in [
        "file-read-data",
        "file-read-metadata",
        "file-read-xattr",
        "file-write-data",
        "file-write-create",
        "file-write-unlink",
        "mach-lookup*",
        "network-outbound*",
    ] {
        refused_at(&format!("(allow {op} (subpath \"/x\"))"), 1, "would undo");
        parse(&format!("(deny {op} (subpath \"/x\"))")).unwrap();
    }
    // The operations themselves, and wider ones, are fine.
    for op in [
        "file-read*",
        "file-write*",
        "file*",
        "mach-lookup",
        "mach*",
        "network-outbound",
        "network*",
        "file-ioctl",
        "mach-register",
    ] {
        parse(&format!("(allow {op})")).unwrap_or_else(|e| panic!("{op}: {e:?}"));
    }
}

/// The operations the last part denies are the ones the check guards, or
/// under one of them.
#[test]
fn the_guarded_operations_are_those_the_last_part_denies() {
    let mut denied: Vec<&str> = Vec::new();
    for line in LAST.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("(deny ") {
            for word in rest.split_whitespace() {
                if word.starts_with('(') {
                    break;
                }
                denied.push(word);
            }
        }
    }
    // The SSH port rules are filled in: local_port_rule.
    let port_rule = ssh_port_rule(22);
    denied.push(
        port_rule
            .strip_prefix("(deny ")
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap(),
    );
    // An operation under one of them is guarded by it: the deny on raw
    // disks names file-read-data and file-read-xattr, and a policy may
    // allow neither, being under file-read*. Nothing is under those two,
    // so no allow of a policy can outrank them.
    let under = |op: &str, wide: &str| {
        op == wide
            || wide
                .strip_suffix('*')
                .is_some_and(|stem| op.starts_with(stem))
    };
    for op in &denied {
        assert!(
            LAST_DENY_OPERATIONS.iter().any(|w| under(op, w)),
            "{op} is denied by the last part and not guarded"
        );
    }
    for op in ["file-read-data", "file-read-xattr"] {
        assert!(denied.contains(&op), "{op}");
        refused_at(
            &format!("(allow {op} (literal \"/dev/disk0\"))"),
            1,
            "would undo",
        );
    }
    denied.retain(|op| LAST_DENY_OPERATIONS.contains(op));
    denied.sort_unstable();
    denied.dedup();
    let mut guarded = LAST_DENY_OPERATIONS.to_vec();
    guarded.sort_unstable();
    assert_eq!(denied, guarded);
}

#[test]
fn refuses_large_text_before_parsing() {
    let rule = "(allow signal)\n";
    let fits = rule.repeat(MAX_POLICY_BYTES / rule.len());
    assert!(parse(&fits).is_ok());
    // Too large, even when what is in it would not parse.
    let e = refused(&format!("{fits}{}", "(".repeat(rule.len())));
    assert_eq!(e.line, 0);
    assert!(e.error.message().contains("at most 64 KiB"), "{e:?}");
}

#[test]
fn policy_names() {
    for ok in [
        "default",
        "a",
        "0",
        "my-policy",
        "ios-simulator",
        &"a".repeat(32),
    ] {
        assert!(valid_policy_name(ok), "{ok}");
    }
    for bad in [
        "",
        "-a",
        "A",
        "a_b",
        "a.b",
        "a/b",
        "..",
        "a b",
        "é",
        &"a".repeat(33),
    ] {
        assert!(!valid_policy_name(bad), "{bad:?}");
    }
}

// ---------------------------------------------------------------------------
// Includes of the user's own policies
// ---------------------------------------------------------------------------

fn files(list: &[(&str, &str)]) -> impl Fn(&str) -> Result<Option<String>, Error> {
    let list: Vec<(String, String)> = list
        .iter()
        .map(|(n, t)| ((*n).to_string(), (*t).to_string()))
        .collect();
    move |name: &str| Ok(list.iter().find(|(n, _)| n == name).map(|(_, t)| t.clone()))
}

#[test]
fn replaces_includes_of_the_users_policies_in_place() {
    let read = files(&[
        (
            "mine",
            "(allow signal)\n(include \"reference\")\n(include \"sv2/component/core\")\n(deny network*)\n",
        ),
        (
            "reference",
            "(include \"tools\")\n(allow file-read* (subpath \"/r\"))\n",
        ),
        ("tools", "(allow file-read* (subpath \"/t\"))\n"),
    ]);
    let items = expand_user_includes("mine", &read).unwrap();
    assert_eq!(
        to_text(&items),
        "(allow signal)\n(allow file-read* (subpath \"/t\"))\n(allow file-read* (subpath \"/r\"))\n(include \"sv2/component/core\")\n(deny network*)\n"
    );
    // A built-in name wins over a file of that name.
    let read = files(&[
        ("mine", "(include \"sv2/component/core\")"),
        ("sv2/component/core", "(allow signal)"),
    ]);
    assert_eq!(
        to_text(&expand_user_includes("mine", &read).unwrap()),
        "(include \"sv2/component/core\")\n"
    );
}

#[test]
fn include_errors_name_the_policy() {
    let read = files(&[
        ("a", "(allow signal)\n(include \"b\")"),
        ("b", "\n\n(include \"a\")"),
        ("c", "(include \"nowhere\")"),
        ("d", "(allow signal)\n(include \"bad\")"),
        ("bad", "(allow default)"),
    ]);
    let e = expand_user_includes("a", &read).unwrap_err();
    assert_eq!(e.policy, "b");
    assert_eq!(e.error.line, 3);
    assert!(e.error.error.message().contains("a -> b -> a"), "{e:?}");
    assert_eq!(
        Error::from(e).shown(),
        "policy b, line 3: includes \"a\", which includes it back: a -> b -> a (forlorn flagon)"
    );

    let e = expand_user_includes("c", &read).unwrap_err();
    assert_eq!((e.policy.as_str(), e.error.line), ("c", 1));
    assert_eq!(
        e.error.error.shown(),
        "includes \"nowhere\", and you have no policy of that name (gregarious cormorant)"
    );

    // A mistake in an included policy is reported in that policy.
    let e = expand_user_includes("d", &read).unwrap_err();
    assert_eq!((e.policy.as_str(), e.error.line), ("bad", 1));

    let e = expand_user_includes("nowhere", &read).unwrap_err();
    assert!(e.error.error.message().contains("no such policy"));

    // A read that fails says why.
    let failing = |_: &str| -> Result<Option<String>, Error> {
        Err(Error::new("cannot read", Obelus("lumbering bellows")))
    };
    assert_eq!(
        expand_user_includes("x", &failing)
            .unwrap_err()
            .error
            .error
            .message(),
        "cannot read"
    );
}

#[test]
fn includes_go_only_so_deep() {
    let chain: Vec<(String, String)> = (0..=MAX_INCLUDE_DEPTH)
        .map(|i| (format!("p{i}"), format!("(include \"p{}\")", i + 1)))
        .chain([(
            format!("p{}", MAX_INCLUDE_DEPTH + 1),
            "(allow signal)".to_string(),
        )])
        .collect();
    let read = |name: &str| -> Result<Option<String>, Error> {
        Ok(chain
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, t)| t.clone()))
    };
    let e = expand_user_includes("p0", &read).unwrap_err();
    assert!(e.error.error.message().contains("deeper than"), "{e:?}");
    // One fewer fits.
    let start = format!("p{}", 2);
    assert_eq!(
        to_text(&expand_user_includes(&start, &read).unwrap()),
        "(allow signal)\n"
    );
}

#[test]
fn expanded_text_is_held_to_the_size_limit() {
    let half = "(allow signal)\n".repeat(MAX_POLICY_BYTES / 2 / 15 + 10);
    let read = files(&[
        ("big", "(include \"h1\")\n(include \"h2\")"),
        ("h1", &half),
        ("h2", &half),
    ]);
    let e = expand_user_includes("big", &read).unwrap_err();
    assert!(
        e.error.error.message().contains("with its includes"),
        "{e:?}"
    );
}

// ---------------------------------------------------------------------------
// Built-in policies
// ---------------------------------------------------------------------------

/// The built-in policies are lists of includes in the user's format, of
/// components that exist.
#[test]
fn builtin_policies_are_includes_of_components() {
    for b in BUILTINS.iter().filter(|b| !b.is_component()) {
        let items = parse(b.text).unwrap_or_else(|e| panic!("{}: {e:?}", b.name));
        assert!(!items.is_empty(), "{}", b.name);
        for item in items {
            let Item::Include { name, .. } = item else {
                panic!("{} has a rule; it must be includes only", b.name)
            };
            assert!(
                builtin(&name).is_some_and(Builtin::is_component),
                "{} includes {name}, which is not a component",
                b.name
            );
        }
    }
    for b in BUILTINS {
        assert!(valid_policy_name(b.name), "{}", b.name);
        // Each says what it is for in its first line.
        assert!(
            b.text.starts_with(&format!(";; {}: ", b.name)),
            "{}",
            b.name
        );
    }
    let names: Vec<&str> = BUILTINS.iter().map(|b| b.name).collect();
    let mut unique = names.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), names.len());
    assert_eq!(BUILTINS[0].reference, DEFAULT_POLICY);
}

/// sv2/default-ps is sv2/default and one component more: the one with ps,
/// pgrep and pkill, which sv2/default does not have.
#[test]
fn default_ps_is_default_and_the_process_list() {
    let includes = |reference: &str| -> Vec<String> {
        parse(builtin(reference).unwrap().text)
            .unwrap()
            .into_iter()
            .map(|item| match item {
                Item::Include { name, .. } => name,
                _ => panic!("{reference} has a rule"),
            })
            .collect()
    };
    let mut expected = includes(DEFAULT_POLICY);
    assert!(!expected.iter().any(|n| n == PROCESS_LIST_COMPONENT));
    expected.push(PROCESS_LIST_COMPONENT.to_string());
    assert_eq!(includes("sv2/default-ps"), expected);
}

/// sv2/no-internet is sv2/default, in its order, without the network:
/// sv2/default has sv2/component/localhost after sv2/component/network
/// (a part of what the network allows, kept by a policy that leaves the
/// network out), so what remains is this Mac's own addresses.
#[test]
fn no_internet_is_default_without_the_network() {
    let includes = |reference: &str| -> Vec<String> {
        parse(builtin(reference).unwrap().text)
            .unwrap()
            .into_iter()
            .map(|item| match item {
                Item::Include { name, .. } => name,
                _ => panic!("{reference} has a rule"),
            })
            .collect()
    };
    let default = includes(DEFAULT_POLICY);
    let at = |name: &str| default.iter().position(|n| n == name);
    let network = at(NETWORK_COMPONENT).expect("sv2/default has the network");
    assert_eq!(at(LOCALHOST_COMPONENT), Some(network + 1));
    assert_eq!(
        default.iter().filter(|n| *n == LOCALHOST_COMPONENT).count(),
        1
    );
    let expected: Vec<String> = default
        .into_iter()
        .filter(|n| n != NETWORK_COMPONENT)
        .collect();
    assert_eq!(includes(NO_INTERNET_POLICY), expected);
    let only = |reference: &str| Kept {
        name: reference.to_string(),
        items: parse(&format!("(include \"{reference}\")")).unwrap(),
    };
    let k = only(NO_INTERNET_POLICY);
    assert!(!k.includes(NETWORK_COMPONENT));
    assert!(k.includes(LOCALHOST_COMPONENT));
    for policy in [DEFAULT_POLICY, "sv2/default-ps", DEFAULT_IOS_POLICY] {
        assert!(only(policy).includes(NETWORK_COMPONENT), "{policy}");
        assert!(only(policy).includes(LOCALHOST_COMPONENT), "{policy}");
    }
}

/// sv2/component/localhost holds two rules, both on this Mac's own
/// addresses, and nothing of the network's lookups: no mDNSResponder, no
/// kernel control.
#[test]
fn localhost_reaches_only_this_macs_addresses() {
    let rules: Vec<(Vec<String>, Vec<Filter>)> = parse(builtin(LOCALHOST_COMPONENT).unwrap().text)
        .unwrap()
        .into_iter()
        .map(|item| match item {
            Item::Rule(r) if r.allow => (r.operations, r.filters),
            other => panic!("{other:?}"),
        })
        .collect();
    let address = |kind: &'static str| Filter::Address {
        kind,
        family: "ip",
        address: Some("localhost:*".to_string()),
    };
    assert_eq!(
        rules,
        [
            (
                vec!["network-bind".to_string(), "network-inbound".to_string()],
                vec![address("local")]
            ),
            (
                vec!["network-outbound".to_string()],
                vec![address("remote")]
            ),
        ]
    );
}

/// sv2/default-ios is sv2/default, the iOS simulator's rule and what
/// xcodebuild test needs, which neither sv2/default nor sv2/default-ps
/// has, in any session.
#[test]
fn default_ios_is_default_and_the_simulator() {
    let includes = |reference: &str| -> Vec<String> {
        parse(builtin(reference).unwrap().text)
            .unwrap()
            .into_iter()
            .map(|item| match item {
                Item::Include { name, .. } => name,
                _ => panic!("{reference} has a rule"),
            })
            .collect()
    };
    let mut expected = includes(DEFAULT_POLICY);
    expected.push(IOS_SIMULATOR_COMPONENT.to_string());
    expected.push(XCODE_TESTS_COMPONENT.to_string());
    assert_eq!(includes(DEFAULT_IOS_POLICY), expected);
    let only = |reference: &str| Kept {
        name: reference.to_string(),
        items: parse(&format!("(include \"{reference}\")")).unwrap(),
    };
    for (policy, simulator) in [
        (DEFAULT_POLICY, false),
        ("sv2/default-ps", false),
        (DEFAULT_IOS_POLICY, true),
    ] {
        let k = only(policy);
        assert_eq!(k.includes(IOS_SIMULATOR_COMPONENT), simulator, "{policy}");
        assert_eq!(k.includes(XCODE_TESTS_COMPONENT), simulator, "{policy}");
        assert!(!k.includes(IOS_STUB_COMPONENT), "{policy}");
    }
}

/// The rule sv2/component/ios held for `sv2 run --ios` is in
/// sv2/component/simulator, with no condition; the stub, which a
/// policy of the user's may still include, has no rule at all.
#[test]
fn the_simulators_rule_is_ungated_and_the_stub_is_empty() {
    let rules = |reference: &str| -> Vec<Item> { parse(builtin(reference).unwrap().text).unwrap() };
    assert!(rules(IOS_STUB_COMPONENT).is_empty());
    let text = builtin(IOS_SIMULATOR_COMPONENT).unwrap().text;
    assert!(!text.contains("(param") && !text.contains("(if"), "{text}");
    let ios = rules(IOS_SIMULATOR_COMPONENT);
    assert_eq!(ios.len(), 1);
    let Item::Rule(rule) = &ios[0] else {
        panic!("{ios:?}")
    };
    assert!(rule.allow);
    assert_eq!(rule.operations, ["mach-lookup"]);
}

/// sv2/component/xcode-tests holds exactly the three rules TASK-0071
/// measured xcodebuild test to need, and nothing wider; and the
/// unfiltered post of distributed notifications, which only quiets
/// CoreFoundation: distnoted stays closed; and LaunchServices' database,
/// which only quiets Xcode's warnings about file types.
#[test]
fn xcode_tests_has_its_rules() {
    let rules: Vec<(Vec<String>, Vec<Filter>)> =
        parse(builtin(XCODE_TESTS_COMPONENT).unwrap().text)
            .unwrap()
            .into_iter()
            .map(|item| match item {
                Item::Rule(r) if r.allow => (r.operations, r.filters),
                other => panic!("{other:?}"),
            })
            .collect();
    let name = |n: &str| Filter::Name {
        kind: "global-name",
        name: n.to_string(),
    };
    assert_eq!(
        rules,
        [
            (
                vec!["mach-lookup".to_string()],
                vec![name("com.apple.PowerManagement.control")]
            ),
            (
                vec!["network-outbound".to_string()],
                vec![Filter::Path {
                    kind: "prefix",
                    path: "/private/var/tmp/com.apple.launchd.".to_string()
                }]
            ),
            (
                vec!["mach-lookup".to_string()],
                vec![
                    name("com.apple.dt.instruments.dtarbiter.xpc"),
                    name("com.apple.dt.instruments.dtsecurity.xpc")
                ]
            ),
            (vec!["distributed-notification-post".to_string()], vec![]),
            (
                vec!["mach-lookup".to_string()],
                vec![name("com.apple.lsd.mapdb")]
            ),
        ]
    );
}

/// The probe names in tests/profile-probes.sh: the first argument of each
/// `allowed` or `denied` call, wherever it is on its line.
fn probe_names() -> Vec<String> {
    let probes = include_str!("../../../../tests/profile-probes.sh");
    let mut names = Vec::new();
    for word in ["allowed \"", "denied \""] {
        for (at, _) in probes.match_indices(word) {
            if let Some((name, _)) = probes[at + word.len()..].split_once('"') {
                names.push(name.to_string());
            }
        }
    }
    names
}

/// The comments of a rule: the nearest block of comment lines before
/// `line` (an index), skipping the rules between, and those inside the
/// rule itself, joined into one line.
fn comment_of(lines: &[&str], line: usize) -> String {
    let mut text = comment_above(lines, line);
    let mut depth = 0i32;
    for l in &lines[line..] {
        let (code, comment) = l.split_once(';').unwrap_or((l, ""));
        text.push(' ');
        text.push_str(comment.trim_start_matches(';').trim());
        let count = |c| i32::try_from(code.matches(c).count()).unwrap();
        depth += count('(') - count(')');
        if depth <= 0 {
            break;
        }
    }
    text
}

fn comment_above(lines: &[&str], line: usize) -> String {
    let mut i = line;
    // Back over rule lines to the nearest comment.
    while i > 0 && !lines[i - 1].trim_start().starts_with(';') {
        i -= 1;
    }
    let end = i;
    while i > 0 && lines[i - 1].trim_start().starts_with(';') {
        i -= 1;
    }
    lines[i..end]
        .iter()
        .map(|l| l.trim_start().trim_start_matches(';').trim())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Every allow in a built-in policy, and in the fixed parts, names a probe
/// in tests/profile-probes.sh that exists (review-guidelines §3). In the
/// block of comments above it: a quoted probe name.
#[test]
fn every_builtin_allow_names_its_probe() {
    let names = probe_names();
    assert!(names.len() > 40, "found only {} probes", names.len());
    let mut texts: Vec<(&str, &str)> = BUILTINS.iter().map(|b| (b.name, b.text)).collect();
    // The rules of the definitions that ship with sv2 are held to it too.
    let mut definitions = Vec::new();
    for dir in ["agents", "browsers"] {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(dir);
        for entry in std::fs::read_dir(root).unwrap().flatten() {
            if let Ok(text) = std::fs::read_to_string(entry.path().join("sandbox.sb")) {
                definitions.push((
                    format!("{dir}/{}", entry.file_name().to_string_lossy()),
                    text,
                ));
            }
        }
    }
    assert!(!definitions.is_empty());
    texts.extend(definitions.iter().map(|(n, t)| (n.as_str(), t.as_str())));
    texts.push(("first", FIRST));
    texts.push(("last", LAST));
    let mut allows = 0;
    for (name, text) in texts {
        let lines: Vec<&str> = text.lines().collect();
        for (i, l) in lines.iter().enumerate() {
            if !l.trim_start().starts_with("(allow") {
                continue;
            }
            allows += 1;
            let comment = comment_of(&lines, i);
            let named = names.iter().any(|p| comment.contains(&format!("\"{p}\"")));
            assert!(
                named,
                "{name}, line {}: no probe of tests/profile-probes.sh is named above {l:?}; the comment is: {comment}",
                i + 1
            );
        }
    }
    assert!(allows >= 20, "found only {allows} allows");
}

#[test]
fn renders_first_policy_last() {
    let items = parse(
        "(include \"sv2/component/core\")\n(allow file-read* (subpath \"$HOME/r\") (literal \"$WORKSPACE\"))\n",
    )
    .unwrap();
    let text = render(&kept("mine", items), &vars(), &[2222]).unwrap();
    let rules: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with(";;"))
        .collect();
    assert_eq!(
        rules[..2],
        [
            "(version 1)",
            "(deny default (with message (string-append \"sv2:\" (param \"SV_TAG\") \"/unlisted\")))"
        ]
    );
    assert_eq!(
        crate::stamped_version(&text, crate::SANDBOX_PROFILE_STAMP),
        Some(SANDBOX_PROFILE_VERSION)
    );
    let (name, print) = rendered_policy(&text).unwrap();
    assert_eq!(name, "mine");
    assert_eq!(print, kept("mine", parse("(include \"sv2/component/core\")\n(allow file-read* (subpath \"$HOME/r\") (literal \"$WORKSPACE\"))\n").unwrap()).fingerprint());
    assert!(text.contains(
        "(allow file-read* (subpath \"/Users/sv2-pat-work/r\") (literal \"/Users/sandvault/pat/work\"))"
    ));
    // core is there, filled in.
    assert!(text.contains("(allow signal)"));
    assert!(!text.contains("__"));
    assert!(!text.contains('$'));
    // The last part is last, ending with the SSH ports.
    let user_rule = text.find("(subpath \"/Users/sv2-pat-work/r\")").unwrap();
    let keychains = text.find("(subpath \"/Library/Keychains\")").unwrap();
    assert!(keychains > user_rule);
    assert_eq!(
        rules[rules.len() - 2..],
        [ssh_port_rule(22), ssh_port_rule(2222)]
    );
}

/// Whatever the policy says, it is between the first part and the last.
#[test]
fn a_policy_cannot_get_past_the_last_part() {
    let items = parse(
        "(allow file-read* (subpath \"/Library\"))\n(allow mach-lookup)\n(allow network-outbound)",
    )
    .unwrap();
    let text = render(&kept("wide", items), &vars(), &[]).unwrap();
    let after = |needle: &str| text.find(needle).unwrap();
    let last_user_rule = after("(allow network-outbound)\n");
    for deny in [
        "(deny mach-lookup",
        "(deny file-read-data file-read-xattr file-write*",
        "(deny file-read* (with message (string-append \"sv2:\" (param \"SV_TAG\") \"/required:",
        "    (subpath \"/Library/Keychains\"))",
        &ssh_port_rule(22),
    ] {
        assert!(after(deny) > last_user_rule, "{deny}");
    }
}

#[test]
fn render_refuses_what_the_helper_does_not_have() {
    let items = parse("(include \"sv2/component/no-such\")").unwrap();
    let e = render(&kept("mine", items), &vars(), &[]).unwrap_err();
    assert!(e.message().contains("does not have"), "{e:?}");
    // One of the user's is replaced by sv2 before the helper sees it.
    let items = parse("(include \"component/tools\")").unwrap();
    let e = render(&kept("mine", items), &vars(), &[]).unwrap_err();
    assert!(e.message().contains("one of the user's"), "{e:?}");
    // A component is no profile's policy.
    assert!(render(&kept("sv2/component/core", vec![]), &vars(), &[]).is_err());
    assert!(render(&kept("Bad Name", vec![]), &vars(), &[]).is_err());
    let mut v = vars();
    v.home = "/Users/a\"b".into();
    assert!(render(&kept("mine", vec![]), &v, &[]).is_err());
}

#[test]
fn every_builtin_renders() {
    for b in BUILTINS {
        let items = parse(&format!("(include \"{}\")", b.reference)).unwrap();
        let text = render(&kept("sv2/default", items), &vars(), &[])
            .unwrap_or_else(|e| panic!("{}: {e:?}", b.name));
        assert!(!text.contains("__"), "{}", b.name);
    }
}

/// `$UID` in a path is the profile's account's UID, or the stand-in when
/// there is no account, and it survives being sent and kept.
#[test]
fn a_path_may_have_the_accounts_uid() {
    let text =
        "(allow file-write* (subpath \"/private/var/tmp/tool-$UID\") (prefix \"$HOME/$UID.\"))\n";
    let items = parse(text).unwrap();
    assert_eq!(to_text(&items), text);
    assert!(uses_uid(&items));
    assert!(!uses_uid(
        &parse("(include \"sv2/default\")\n(allow file-read* (literal \"$HOME/x\"))").unwrap()
    ));
    let rendered = render(&kept("mine", items.clone()), &vars(), &[]).unwrap();
    assert!(rendered.contains(
        "(allow file-write* (subpath \"/private/var/tmp/tool-612\") (prefix \"/Users/sv2-pat-work/612.\"))"
    ));
    let mut v = vars();
    v.uid = None;
    let rendered = render(&kept("mine", items), &v, &[]).unwrap();
    assert!(rendered.contains(&format!(
        "(subpath \"/private/var/tmp/tool-{UID_STAND_IN}\")"
    )));
    for bad in [
        "/tmp/$UIDS",
        "/tmp/$UID_x",
        "/tmp/$UID$",
        "/tmp/$USER",
        "$UID",
        "$UID/x",
    ] {
        assert!(
            parse(&format!("(allow file-read* (literal \"{bad}\"))")).is_err(),
            "{bad}"
        );
    }
}

/// The rules of a definition are a component that no profile can have
/// alone, that `sv2` replaces with its rules, and that the helper refuses.
#[test]
fn a_definitions_rules_are_a_component_the_helper_never_sees() {
    for (text, origin) in [
        ("agent/mine", Origin::Agent),
        ("browser/mine", Origin::Browser),
    ] {
        let r = Ref::parse(text).unwrap();
        assert_eq!(
            (r.origin, r.kind, r.name.as_str()),
            (origin, Kind::Component, "mine")
        );
        assert_eq!(r.to_string(), text);
        assert!(r.is_definition() && !r.is_builtin());
        assert!(check_settable(text).is_err());
        let include = format!("(include \"{text}\")\n");
        assert!(render(&kept("mine", parse(&include).unwrap()), &vars(), &[]).is_err());
        let placed = expand_placed("mine", &|s| {
            Ok(Some(if s == "mine" {
                include.clone()
            } else {
                "(allow signal)\n".into()
            }))
        })
        .unwrap();
        assert_eq!(placed.len(), 1);
        assert_eq!(placed[0].policy, text);
    }
    for bad in [
        "agent/",
        "agent/a/b",
        "browser/Mine",
        "agent/../x",
        "sv2/agent/x",
    ] {
        assert!(Ref::parse(bad).is_none(), "{bad}");
    }
}

/// A component whose rules moved has none left, and names a reference.
#[test]
fn a_component_that_moved_is_empty_and_says_where() {
    let moved: Vec<&Builtin> = BUILTINS.iter().filter(|b| b.moved_to().is_some()).collect();
    assert_eq!(moved.len(), 1);
    for b in moved {
        assert!(parse(b.text).unwrap().is_empty(), "{}", b.name);
        assert!(Ref::parse(b.moved_to().unwrap()).is_some(), "{}", b.name);
    }
}

/// The workspace component has one write rule for each directory a
/// session can be given, by the parameter the helper passes for it.
#[test]
fn the_workspace_writes_each_directory_a_session_is_given() {
    let text = builtin("sv2/component/workspace").unwrap().text;
    let rules: Vec<&str> = text
        .lines()
        .filter(|l| l.starts_with("(if (param \"SV_WRITE_"))
        .collect();
    let wanted: Vec<String> = (0..crate::MAX_WRITE_DIRS)
        .map(|i| {
            let p = format!("{}{i}", crate::PROFILE_PARAM_WRITE);
            format!("(if (param \"{p}\") (allow file-write* (subpath (param \"{p}\"))))")
        })
        .collect();
    assert_eq!(rules, wanted);
    // And nothing else of the workspace is written.
    assert!(!text.contains("(allow file-write*\n    (subpath \"__WORKSPACE__\")"));
}

#[test]
fn lists_the_builtins_a_policy_includes() {
    let items = parse("(include \"sv2/default\")\n(allow signal)").unwrap();
    let found = builtins_included(&items);
    assert!(found.contains(&"sv2/default"));
    assert!(!found.contains(&IOS_SIMULATOR_COMPONENT));
    assert!(!found.contains(&IOS_STUB_COMPONENT));
    assert!(found.contains(&"sv2/component/core"));
    let items = parse("(include \"sv2/component/core\")").unwrap();
    assert_eq!(builtins_included(&items), ["sv2/component/core"]);
}

#[test]
fn the_kept_policy_reads_back() {
    let k = kept(
        "mine",
        parse("(include \"sv2/component/core\")\n(allow signal)").unwrap(),
    );
    let text = k.text();
    assert_eq!(
        text,
        ";; sv2-policy-name: mine\n(include \"sv2/component/core\")\n(allow signal)\n"
    );
    let back = Kept::parse(&text).unwrap();
    assert_eq!(back.name, "mine");
    assert_eq!(to_text(&back.items), to_text(&k.items));
    assert_eq!(back.fingerprint(), k.fingerprint());
    for bad in [
        "",
        "(allow signal)\n",
        ";; sv2-policy-name: \n",
        ";; sv2-policy-name: Mine\n",
        ";; sv2-policy-name: mine\n(allow default)\n",
        " ;; sv2-policy-name: mine\n",
    ] {
        assert!(Kept::parse(bad).is_err(), "{bad:?}");
    }
    // Another text, another fingerprint.
    let other = kept("mine", parse("(include \"sv2/component/core\")").unwrap());
    assert_ne!(other.fingerprint(), k.fingerprint());
    assert_eq!(
        Kept::default_policy().text(),
        ";; sv2-policy-name: sv2/default\n(include \"sv2/default\")\n"
    );
    assert!(Kept::default_policy().includes("sv2/component/core"));
    assert!(!other.includes("sv2/component/network"));
}

#[test]
fn reads_the_policy_line_of_a_rendered_file() {
    assert_eq!(
        rendered_policy("(version 1)\n;; sv2-policy: work 00000000000000ff\n"),
        Some(("work".to_string(), 255))
    );
    for bad in [
        "",
        ";; sv2-policy: work ff\n",
        ";; sv2-policy: Work 00000000000000ff\n",
        ";; sv2-policy: work 00000000000000fg\n",
        ";;sv2-policy: work 00000000000000ff\n",
    ] {
        assert_eq!(rendered_policy(bad), None, "{bad:?}");
    }
}

/// A component is not given to a profile alone; a policy is.
#[test]
fn only_policies_can_be_set() {
    assert!(check_settable("sv2/default").is_ok());
    assert!(check_settable("mine").is_ok());
    let e = check_settable("sv2/component/core").unwrap_err();
    assert!(
        e.message()
            .contains("sv2/component/core is a component, not a policy"),
        "{e:?}"
    );
    assert!(check_settable("sv2/default-ps").is_ok());
    assert!(check_settable(NO_INTERNET_POLICY).is_ok());
    assert!(
        e.message()
            .contains("(sv2/default, sv2/default-ps, sv2/default-ios, sv2/no-internet, sv2/default-ssh-to-self, sv2/default-ssh-remote)"),
        "{e:?}"
    );
    for b in BUILTINS.iter().filter(|b| b.is_component()) {
        assert!(check_settable(b.reference).is_err(), "{}", b.reference);
    }
    assert!(check_settable("Bad")
        .unwrap_err()
        .message()
        .contains("does not name"));
    // The ones a user picks come first.
    let first_component = BUILTINS.iter().position(Builtin::is_component).unwrap();
    assert!(BUILTINS[first_component..]
        .iter()
        .all(Builtin::is_component));
}

/// The four forms of a reference, and nothing else.
#[test]
fn references_say_whose_and_what() {
    for (text, origin, kind, name) in [
        ("sv2/default", Origin::Builtin, Kind::Policy, "default"),
        (
            "sv2/component/network",
            Origin::Builtin,
            Kind::Component,
            "network",
        ),
        ("reference", Origin::User, Kind::Policy, "reference"),
        ("component/tools", Origin::User, Kind::Component, "tools"),
    ] {
        let r = Ref::parse(text).unwrap();
        assert_eq!(
            (r.origin, r.kind, r.name.as_str()),
            (origin, kind, name),
            "{text}"
        );
        assert_eq!(r.to_string(), text);
    }
    for bad in [
        "",
        "sv2",
        "sv2/",
        "component",
        "component/",
        "sv2/sv2/x",
        "x/y",
        "Default",
        "sv2/component/",
    ] {
        assert!(Ref::parse(bad).is_none(), "{bad:?}");
    }
    // The words of the forms are no names.
    for reserved in [
        "sv2",
        "component",
        "component/sv2",
        "sv2/component/component",
        "component/component",
    ] {
        assert!(Ref::parse(reserved).is_none(), "{reserved:?}");
    }
}

/// A name of the user's that is also a built-in's is still the user's:
/// only sv2/ names a built-in, so one added later changes nothing.
#[test]
fn a_users_name_never_means_a_builtin() {
    let read = files(&[
        (
            "mine",
            "(include \"default\")\n(include \"component/network\")",
        ),
        ("default", "(allow signal)"),
        ("component/network", "(allow sysctl-read)"),
    ]);
    assert_eq!(
        to_text(&expand_user_includes("mine", &read).unwrap()),
        "(allow signal)\n(allow sysctl-read)\n"
    );
    // Without a file of that name, the built-in is named as the likely meaning.
    let read = files(&[("mine", "(include \"component/network\")")]);
    let e = expand_user_includes("mine", &read).unwrap_err();
    assert!(
        e.error
            .error
            .message()
            .contains("sv2's is \"sv2/component/network\""),
        "{e:?}"
    );
    let read = files(&[("mine", "(include \"sv2/component/nope\")")]);
    let e = expand_user_includes("mine", &read).unwrap_err();
    assert!(
        e.error.error.message().contains("which sv2 does not have"),
        "{e:?}"
    );
}

/// The built-ins' kinds are their directories: every file is listed, with
/// the kind of the directory it is in.
#[test]
fn every_builtin_file_is_listed_with_its_directorys_kind() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for (dir, kind) in [("policies", Kind::Policy), ("components", Kind::Component)] {
        let mut files: Vec<String> = std::fs::read_dir(src.join(dir))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        files.sort();
        let mut listed: Vec<String> = BUILTINS
            .iter()
            .filter(|b| b.kind == kind)
            .map(|b| format!("{}.sb", b.name))
            .collect();
        listed.sort();
        assert_eq!(files, listed, "{dir}");
    }
}

/// The parts of a rendered profile are the profile, and each says where
/// it is from and which of the policy's items brought it.
#[test]
fn a_profile_is_its_parts() {
    let items = parse(
        "(include \"sv2/component/fsevents\")\n\n(allow signal)\n(include \"sv2/default\")\n",
    )
    .unwrap();
    let kept = kept("mine", items);
    let all = parts(&kept, &vars(), &[2222]).unwrap();
    let joined: String = all.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(joined, render(&kept, &vars(), &[2222]).unwrap());

    let from: Vec<(Source, Option<usize>, u32)> =
        all.iter().map(|p| (p.source, p.item, p.line)).collect();
    assert_eq!(from[0], (Source::First, None, 1));
    assert_eq!(
        from[1],
        (Source::Builtin("sv2/component/fsevents"), Some(0), 0)
    );
    // The policy's own rule, with the line it is on.
    assert_eq!(from[2], (Source::Own, Some(1), 3));
    assert_eq!(all[2].text, "(allow signal)\n");
    // Everything sv2/default brings is for the third item.
    assert_eq!(from[3], (Source::Builtin("sv2/default"), Some(2), 0));
    assert_eq!(from[4], (Source::Builtin("sv2/component/core"), Some(2), 0));
    assert!(from[3..from.len() - 1]
        .iter()
        .all(|(source, item, _)| matches!(source, Source::Builtin(_)) && *item == Some(2)));
    assert_eq!(from[from.len() - 1], (Source::Last, None, 0));
    // A component's text starts on line 1 of its file: after the empty
    // line that the part starts with.
    let core = builtin("sv2/component/core").unwrap().text;
    assert_eq!(all[4].text.lines().nth(1), core.lines().next());
}

/// What `validate` says of the policy `mine` among these files.
fn verdict(list: &[(&str, &str)]) -> Verdict {
    let placed = expand_placed("mine", &files(list)).unwrap();
    validate("mine", &placed, &vars()).unwrap()
}

fn errors(policy: &str) -> Vec<String> {
    let r = verdict(&[("mine", policy)]);
    assert_eq!(r.notes, Vec::<String>::new(), "{policy}");
    r.errors
}

fn notes(policy: &str) -> Vec<String> {
    let r = verdict(&[("mine", policy)]);
    assert_eq!(r.errors, Vec::<String>::new(), "{policy}");
    r.notes
}

/// No rule of a built-in policy or component, as rendered between the fixed
/// parts, is kept from applying by another (crate::shadow): a deny written
/// before the allow that undoes it loads, runs, and denies nothing, as in
/// the profile of sv (issue 435).
#[test]
fn no_builtin_rule_is_kept_from_applying() {
    for b in BUILTINS {
        let placed = [Placed {
            item: Item::Include {
                name: b.reference.to_string(),
                line: 1,
            },
            policy: b.reference.to_string(),
            accept: Vec::new(),
        }];
        let r = validate("sv2/default", &placed, &vars()).unwrap();
        assert!(
            r.errors.is_empty() && r.notes.is_empty(),
            "{}:\n{}\n{}",
            b.reference,
            r.errors.join("\n"),
            r.notes.join("\n")
        );
    }
}

/// The rule the design doc gives as the one that does nothing: a deny
/// before the include whose allow undoes it. After the include it does what
/// it says, and there is nothing to say.
#[test]
fn a_rule_of_the_users_that_never_applies_is_an_error() {
    assert_eq!(
        errors("(include \"sv2/default\")\n(deny file-write* (subpath \"$WORKSPACE/vendor\"))"),
        Vec::<String>::new()
    );
    assert_eq!(
        errors("(deny file-write* (subpath \"$HOME/.ssh\"))\n(include \"sv2/default\")"),
        ["mine, line 1: (deny file-write* (subpath \"/Users/sv2-pat-work/.ssh\")) never applies: (allow file-write* (subpath \"/Users/sv2-pat-work\")), in sv2/component/workspace, line 29, comes later and matches all that it does, and the last rule that matches wins. Write the rule after that one; or, to keep it as it is, write on the line above it: ;; sv2-accept: never-applies"]
    );
    // The same on a directory of the workspace: the directory a session
    // writes is a parameter, read as the whole workspace.
    let e = errors("(deny file-write* (subpath \"$WORKSPACE/vendor\"))\n(include \"sv2/default\")");
    assert_eq!(e.len(), 1, "{e:?}");
    assert!(
        e[0].starts_with("mine, line 1: (deny file-write* (subpath \"/Users/sandvault/pat/work/vendor\")) never applies: (allow file-write* (subpath \"/Users/sandvault/pat/work\")), in sv2/component/workspace, line 45, comes later"),
        "{e:?}"
    );
    // A rule in a component of the user's is named by that component and
    // its line there.
    let r = verdict(&[
        (
            "mine",
            "(include \"component/early\")\n(include \"sv2/default\")",
        ),
        (
            "component/early",
            ";; why\n(deny file-write* (subpath \"$HOME/.ssh\"))",
        ),
    ]);
    assert_eq!(r.errors.len(), 1, "{r:?}");
    assert!(r.errors[0].starts_with("component/early, line 2: (deny file-write* "));
    // And a rule of the user's that another of the user's undoes, by the
    // line of each.
    let e = errors("(deny mach-lookup (global-name \"a.b\"))\n\n(allow mach-lookup (global-name-prefix \"a.\"))");
    assert_eq!(e.len(), 1, "{e:?}");
    assert!(
        e[0].starts_with("mine, line 1: (deny mach-lookup (global-name \"a.b\")) never applies: (allow mach-lookup (global-name-prefix \"a.\")), in mine, line 3, comes later"),
        "{e:?}"
    );
}

/// An allow of what the fixed last part denies can never apply, and no
/// order of the policy's rules changes that.
#[test]
fn an_allow_the_last_part_undoes_is_an_error() {
    let e = errors(
        "(include \"sv2/default\")\n(allow file-read* (subpath \"/Library/Keychains\"))\n(allow mach-lookup (global-name \"com.apple.appleeventsd\"))\n(allow network-outbound (remote tcp \"localhost:22\"))",
    );
    assert_eq!(e.len(), 3, "{e:?}");
    assert_eq!(
        e[0],
        "mine, line 2: (allow file-read* (subpath \"/Library/Keychains\")) never applies: (deny file-read* (subpath \"/Library/Keychains\")), in the part every profile ends with, matches all that it does, and no rule of a policy comes after that part. Take the rule out; or, to keep it, write on the line above it: ;; sv2-accept: never-applies"
    );
    assert!(
        e[1].starts_with("mine, line 3: (allow mach-lookup "),
        "{e:?}"
    );
    assert!(
        e[2].starts_with("mine, line 4: (allow network-outbound "),
        "{e:?}"
    );
    // The one file there that every profile may read is not undone.
    assert_eq!(
        errors("(include \"sv2/default\")\n(allow file-read* (literal \"/Library/Keychains/System.keychain\"))"),
        Vec::<String>::new()
    );
}

/// A deny of a wildcard operation after an allow of a narrower one under
/// it: the narrower operation wins whatever the order, so `(deny network*)`
/// after `sv2/default` leaves the network open.
#[test]
fn a_wide_rule_of_the_users_that_does_not_undo_is_an_error() {
    assert_eq!(
        errors("(include \"sv2/default\")\n(deny network*)"),
        ["mine, line 2: (deny network*) does not undo (allow network-bind network-outbound (subpath \"/Users/sv2-pat-work\") (subpath \"/Users/sandvault/pat/work\") (subpath \"/private/tmp\") (subpath \"/private/var/folders\")), in sv2/component/workspace, line 78 and (allow network-inbound (local ip)), in sv2/component/network, line 9: a rule on a narrower operation wins whatever the order. Name the narrower operations in the rule; or, to keep it as it is, write on the line above it: ;; sv2-accept: does-not-undo"]
    );
    // A rule of the user's counts too.
    let e = errors("(allow ipc-posix-shm-read-data)\n(deny ipc-posix-shm*)");
    assert_eq!(e.len(), 1, "{e:?}");
    assert!(
        e[0].starts_with("mine, line 2: (deny ipc-posix-shm*) does not undo (allow ipc-posix-shm-read-data), in mine, line 1: "),
        "{e:?}"
    );
    // Before the allow it is not a trap, and neither is one where the two
    // do not overlap.
    for policy in [
        "(deny network*)\n(include \"sv2/component/network\")",
        "(include \"sv2/component/network\")\n(deny network* (subpath \"/x\"))",
    ] {
        assert_eq!(errors(policy), Vec::<String>::new(), "{policy}");
    }
}

/// A built-in rule that another built-in rule keeps from applying: the
/// order of the includes did it, and the include is what the message names.
#[test]
fn includes_in_an_order_that_undoes_one_are_an_error() {
    assert_eq!(
        errors("(include \"sv2/component/core\")\n(include \"sv2/component/workspace\")\n(include \"sv2/component/basic-read\")"),
        ["mine, line 2, (include \"sv2/component/workspace\"): (allow file-read* (literal \"/Users\") (literal \"/Users/sandvault\") (literal \"/Users/sandvault/pat\") (subpath \"/Users/sandvault/pat/work\") (subpath \"/Users/sv2-pat-work\")), in sv2/component/workspace, line 17, never applies: (deny file-read* (subpath \"/Users\")), in sv2/component/basic-read, line 20, comes later and matches all that it does, and the last rule that matches wins. Change the order of the includes; or, to keep it, write on the line above this include: ;; sv2-accept: never-applies"]
    );
    assert_eq!(
        errors("(include \"sv2/component/basic-read\")\n(include \"sv2/component/workspace\")"),
        Vec::<String>::new()
    );
    // The include that brings the rule is the one named, whatever brings
    // the other.
    let e = errors("(include \"sv2/default\")\n(include \"sv2/component/basic-read\")");
    assert_eq!(e.len(), 1, "{e:?}");
    assert!(e[0].starts_with("mine, line 1, (include \"sv2/default\"): (allow file-read* "));
}

/// Overriding a built-in rule is what a policy is for: said, not refused.
#[test]
fn a_builtin_rule_the_user_overrides_is_a_note() {
    assert_eq!(
        notes("(include \"sv2/default\")\n(deny file-write* (subpath \"/tmp\"))"),
        ["mine, line 2: (deny file-write* (subpath \"/tmp\")) overrides (allow file-write* (subpath \"/tmp\")) in sv2/component/workspace, line 29"]
    );
    assert_eq!(
        notes("(include \"sv2/default\")\n(allow file-read* (subpath \"/Users\"))"),
        ["mine, line 2: (allow file-read* (subpath \"/Users\")) overrides (deny file-read* (subpath \"/Users\")) in sv2/component/basic-read, line 20"]
    );
    // Each built-in rule it overrides: workspace's Unix sockets, the
    // network's three, and localhost's, which repeats a part of the
    // network's first.
    let n = notes("(include \"sv2/default\")\n(deny network-outbound)");
    assert_eq!(n.len(), 5, "{n:?}");
    assert!(
        n.iter().any(|n| n.contains("in sv2/component/localhost")),
        "{n:?}"
    );
    assert!(n.iter().all(|n| n
        .starts_with("mine, line 2: (deny network-outbound) overrides (allow network-outbound")));
    // A deny on a narrower operation, written first, holds against the
    // wide allows that come after it.
    let n = notes("(deny file-read-data (subpath \"$HOME/x\"))\n(include \"sv2/default\")");
    assert_eq!(
        n,
        [
            "mine, line 1: (deny file-read-data (subpath \"/Users/sv2-pat-work/x\")) holds against (allow file-read*) in sv2/component/basic-read, line 13, which comes later: a rule on a narrower operation wins whatever the order",
            "mine, line 1: (deny file-read-data (subpath \"/Users/sv2-pat-work/x\")) holds against (allow file-read* (subpath \"/Users/sv2-pat-work\")) in sv2/component/workspace, line 17, which comes later: a rule on a narrower operation wins whatever the order"
        ]
    );
}

/// `;; sv2-accept: WORD` on the line above a rule or an include accepts
/// that finding for it, and only that one.
#[test]
fn a_finding_is_accepted_on_the_line_above() {
    let early = "(deny file-write* (subpath \"$HOME/.ssh\"))\n(include \"sv2/default\")";
    assert_eq!(errors(early).len(), 1);
    assert_eq!(
        errors(&format!(";; sv2-accept: never-applies\n{early}")),
        Vec::<String>::new()
    );
    // Other comments may stand between, and the mark may be written with
    // one semicolon or more.
    assert_eq!(
        errors(&format!(
            "; sv2-accept: never-applies\n;; until 1.2 changes the order\n{early}"
        )),
        Vec::<String>::new()
    );
    // The other word accepts the other finding, not this one.
    assert_eq!(
        errors(&format!(";; sv2-accept: does-not-undo\n{early}")).len(),
        1
    );
    assert_eq!(
        errors("(include \"sv2/default\")\n;; sv2-accept: does-not-undo\n(deny network*)"),
        Vec::<String>::new()
    );
    // Both words on one line, for a rule with both.
    let both = "(allow network-outbound (remote ip))\n;; sv2-accept: never-applies does-not-undo\n(deny network* (remote ip))\n(allow network* (remote ip))";
    assert_eq!(errors(both), Vec::<String>::new());
    assert_eq!(errors(&both.replace(" does-not-undo", "")).len(), 1);
    assert_eq!(errors(&both.replace(" never-applies", "")).len(), 1);
    // Above an include of sv2's: for the rules it brings.
    let order = "(include \"sv2/component/core\")\n;; sv2-accept: never-applies\n(include \"sv2/component/workspace\")\n(include \"sv2/component/basic-read\")";
    assert_eq!(errors(order), Vec::<String>::new());
    // Above an include of the user's: for every rule that comes through it,
    // and for no other.
    let mine = ";; sv2-accept: never-applies\n(include \"component/early\")\n(deny file-read* (subpath \"$HOME/x\"))\n(include \"sv2/default\")";
    let r = verdict(&[
        ("mine", mine),
        ("component/early", early.lines().next().unwrap()),
    ]);
    assert_eq!(r.errors.len(), 1, "{r:?}");
    assert!(
        r.errors[0].starts_with("mine, line 3: (deny file-read* "),
        "{r:?}"
    );
    // A note is not an error, and needs no accepting.
    let n = notes(";; sv2-accept: never-applies\n(include \"sv2/default\")\n(deny file-write* (subpath \"/tmp\"))");
    assert_eq!(n.len(), 1, "{n:?}");
}

#[test]
fn a_mark_that_accepts_nothing_it_can_name_is_refused() {
    let refused = |text: &str| {
        Error::from(expand_placed("mine", &files(&[("mine", text)])).unwrap_err()).shown()
    };
    assert_eq!(
        refused(";; sv2-accept: never\n(allow signal)"),
        "policy mine, line 1: sv2-accept: takes never-applies or does-not-undo, not 'never' (prim quokka)"
    );
    assert_eq!(
        refused("(allow signal)\n;; sv2-accept:\n(allow signal)"),
        "policy mine, line 2: sv2-accept: names what it accepts: never-applies or does-not-undo (bashful thimble)"
    );
    // Not above a rule or an include: an empty line between, the end of the
    // text, or inside a rule.
    for text in [
        ";; sv2-accept: never-applies\n\n(allow signal)",
        "(allow signal)\n;; sv2-accept: never-applies\n",
        "(allow file-read*\n    ;; sv2-accept: never-applies\n    (subpath \"/a\"))",
    ] {
        let e = refused(text);
        assert!(
            e.contains("sv2-accept: goes on the line above a rule or an include, with nothing but comments between ("),
            "{text}: {e}"
        );
    }
    // Words about it, in a comment that does not start with it, are not it;
    // and what the helper keeps has no comments, so it reads nothing of it.
    let placed = expand_placed(
        "mine",
        &files(&[(
            "mine",
            ";; write ;; sv2-accept: nope above a rule\n(allow signal)",
        )]),
    )
    .unwrap();
    assert_eq!(placed[0].accept, Vec::<Why>::new());
    assert_eq!(placed[0].policy, "mine");
}

/// The SOURCE of each tag in `text`, in order, and the number of lines with
/// a deny that has none.
fn tag_sources(text: &str) -> (Vec<String>, usize) {
    let start = "(with message (string-append \"sv2:\" (param \"SV_TAG\") \"/";
    let mut sources = Vec::new();
    let mut untagged = 0;
    for line in text.lines() {
        let code = line.split(';').next().unwrap();
        if !code.contains("(deny") {
            assert!(!code.contains(start), "a message without a deny: {line}");
            continue;
        }
        match code.split_once(start) {
            Some((_, rest)) => sources.push(rest.split_once('"').unwrap().0.to_string()),
            None => untagged += 1,
        }
    }
    (sources, untagged)
}

/// The line of `needle` in `text`, from 1.
fn line_of(text: &str, needle: &str) -> u32 {
    let i = text.lines().position(|l| l.contains(needle)).unwrap();
    u32::try_from(i + 1).unwrap()
}

/// Every deny of a rendered profile carries a tag, which names where the
/// deny is: whatever no rule allowed, a built-in and its line, the
/// policy's own line, or the fixed last part and its line.
#[test]
fn every_deny_is_tagged_with_its_source() {
    let items = parse(
        "(include \"sv2/default\")\n(deny file-read* (subpath \"$HOME/secret\"))\n(allow file-read* (subpath \"$HOME/x\"))\n",
    )
    .unwrap();
    let text = render(&kept("mine", items), &vars(), &[2222]).unwrap();
    let (sources, untagged) = tag_sources(&text);
    assert_eq!(untagged, 0, "{text}");
    let component = builtin("sv2/component/basic-read").unwrap().text;
    let basic_read: Vec<String> = component
        .lines()
        .enumerate()
        .filter(|(_, l)| l.starts_with("(deny"))
        .map(|(i, _)| format!("builtin:basic-read:{}", i + 1))
        .collect();
    assert_eq!(basic_read.len(), 2);
    let last_denies: Vec<String> = LAST
        .lines()
        .enumerate()
        .filter(|(_, l)| l.starts_with("(deny"))
        .map(|(i, _)| format!("required:{}", i + 1))
        .collect();
    assert_eq!(last_denies.len(), 3);
    let ports = format!("required:{}", line_of(LAST, "__SSH_PORT_RULES__"));
    let mut want = vec!["unlisted".to_string()];
    want.extend(basic_read);
    want.push("policy:2".to_string());
    want.extend(last_denies);
    want.extend([ports.clone(), ports]);
    assert_eq!(sources, want);
    // The rule of the policy's own, as written in the profile.
    assert!(text.contains("(deny file-read* (with message (string-append \"sv2:\" (param \"SV_TAG\") \"/policy:2\")) (subpath \"/Users/sv2-pat-work/secret\"))\n"));
    // The policy as kept has no tag.
    assert!(
        !kept("mine", parse("(deny file-read* (subpath \"/x\"))").unwrap())
            .text()
            .contains("message")
    );
}

/// The first part denies only by default: its fixed denies would be
/// tagged with a line of its own, which `required:LINE` cannot tell from
/// one of the last part.
#[test]
fn the_first_part_denies_only_by_default() {
    let (sources, untagged) = tag_sources(&tag_denies(FIRST, &source_required).unwrap());
    assert_eq!((sources, untagged), (vec!["unlisted".to_string()], 0));
}

/// Every built-in is tagged where it denies, in every policy that sv2
/// has; and a deny that does not start its line is refused rather than
/// left without a tag.
#[test]
fn every_built_in_can_be_tagged() {
    for b in BUILTINS {
        let tagged = tag_denies(b.text, &|l| source_builtin(b.name, l)).unwrap();
        let (sources, untagged) = tag_sources(&tagged);
        assert_eq!(untagged, 0, "{}", b.reference);
        assert_eq!(
            sources.len(),
            b.text
                .lines()
                .filter(|l| l.split(';').next().unwrap().contains("(deny"))
                .count()
        );
    }
    for b in BUILTINS.iter().filter(|b| !b.is_component()) {
        let text = render(
            &kept(
                b.reference,
                parse(&format!("(include \"{}\")", b.reference)).unwrap(),
            ),
            &vars(),
            &[],
        )
        .unwrap();
        assert_eq!(tag_sources(&text).1, 0, "{}", b.reference);
    }
    let tag = |t: &str| tag_denies(t, &source_required);
    assert_eq!(
        tag("(deny mach-lookup\n  (global-name \"a\"))\n").unwrap(),
        "(deny mach-lookup (with message (string-append \"sv2:\" (param \"SV_TAG\") \"/required:1\"))\n  (global-name \"a\"))\n"
    );
    assert_eq!(
        tag(";; x\n  (deny file-read* file-write* (regex #\"^/a\")) ; why\n").unwrap(),
        ";; x\n  (deny file-read* file-write* (with message (string-append \"sv2:\" (param \"SV_TAG\") \"/required:2\")) (regex #\"^/a\")) ; why\n"
    );
    for bad in [
        "(allow file-read*) (deny file-write*)\n",
        "(deny file-read*) (deny file-write*)\n",
        "(deny\n file-read*)\n",
        "(denyx file-read*)\n",
    ] {
        assert!(tag(bad).is_err(), "{bad:?}");
    }
}

// ---------------------------------------------------------------------------
// Caveats, and the SSH marks
// ---------------------------------------------------------------------------

#[test]
fn caveats_are_comments_with_their_key() {
    let text = "\
;; sv2-caveat: first
(allow file-read* (subpath \"$HOME/a\"))
   ;sv2-caveat:   second, trimmed  
; not one: sv2-caveat: third
(allow signal) ; sv2-caveat: not a comment line of its own
";
    assert_eq!(
        caveats_in(text).unwrap(),
        [(1, "first".to_string()), (3, "second, trimmed".to_string())]
    );
    for (bad, words) in [
        (";; sv2-caveat:\n", "needs what to warn of"),
        (";; sv2-caveat:    \n", "needs what to warn of"),
        (";; sv2-caveat: a\tb\n", "control characters"),
    ] {
        let e = caveats_in(bad).unwrap_err();
        assert_eq!(e.line, 1, "{bad:?}");
        assert!(e.error.message().contains(words), "{bad:?}: {e:?}");
    }
    let long = format!(";; sv2-caveat: {}\n", "x".repeat(MAX_CAVEAT_BYTES + 1));
    assert!(caveats_in(&long)
        .unwrap_err()
        .error
        .message()
        .contains("at most"));
    let longest = format!(";; sv2-caveat: {}\n", "x".repeat(MAX_CAVEAT_BYTES));
    assert_eq!(caveats_in(&longest).unwrap().len(), 1);
}

/// A policy whose caveat cannot be printed is refused as its other
/// mistakes are, with its line.
#[test]
fn expanding_refuses_an_empty_caveat() {
    let read = files(&[
        ("mine", "(include \"component/c\")\n"),
        ("component/c", "\n;; sv2-caveat:\n"),
    ]);
    let e = expand_user_includes("mine", &read).unwrap_err();
    assert_eq!(e.policy, "component/c");
    assert_eq!(e.error.line, 2);
}

/// A policy has the caveats of its own text and of what it includes, at
/// any depth, the built-ins too; each once, where it is first said.
#[test]
fn a_policy_has_the_caveats_of_what_it_includes() {
    let read = files(&[
        (
            "mine",
            ";; sv2-caveat: mine says\n(include \"component/a\")\n(include \"sv2/default-ssh-to-self\")\n(include \"component/b\")\n",
        ),
        ("component/a", ";; sv2-caveat: a says\n(include \"component/b\")\n"),
        ("component/b", ";; sv2-caveat: b says\n;; sv2-caveat: a says\n"),
    ]);
    let got = caveats("mine", &read).unwrap();
    let pairs: Vec<(&str, &str)> = got
        .iter()
        .map(|c| (c.from.as_str(), c.text.as_str()))
        .collect();
    let ssh = caveats_in(builtin(SSH_TO_SELF_COMPONENT).unwrap().text).unwrap();
    assert!(ssh.len() >= 2);
    let mut want = vec![
        ("mine", "mine says"),
        ("component/a", "a says"),
        ("component/b", "b says"),
    ];
    want.extend(ssh.iter().map(|(_, t)| (SSH_TO_SELF_COMPONENT, t.as_str())));
    assert_eq!(pairs, want);
    // A built-in alone: its components' caveats.
    let got = caveats(SSH_REMOTE_POLICY, &files(&[])).unwrap();
    assert!(
        got.iter().all(|c| c.from == SSH_REMOTE_COMPONENT),
        "{got:?}"
    );
    assert_eq!(
        got.len(),
        caveats_in(builtin(SSH_REMOTE_COMPONENT).unwrap().text)
            .unwrap()
            .len()
    );
    // No caveats, no list.
    assert!(caveats(DEFAULT_POLICY, &files(&[])).unwrap().is_empty());
    // A mistake in one is said with whose it is.
    let read = files(&[
        ("mine", "(include \"component/c\")\n"),
        ("component/c", ";; sv2-caveat:\n"),
    ]);
    assert_eq!(caveats("mine", &read).unwrap_err().policy, "component/c");
}

/// With both SSH marks, in either order, `ssh-remote` decides: what only
/// `ssh-to-self` says ("only from 127.0.0.1") is not true, and left out.
#[test]
fn with_both_ssh_marks_only_what_is_true_is_said() {
    let texts = |list: Vec<Caveat>| -> Vec<String> {
        let mut t: Vec<String> = list.into_iter().map(|c| c.text).collect();
        t.sort();
        t
    };
    let remote = texts(caveats(SSH_REMOTE_COMPONENT, &files(&[])).unwrap());
    let own = texts(caveats(SSH_TO_SELF_COMPONENT, &files(&[])).unwrap());
    assert!(own.iter().any(|t| !remote.contains(t)));
    let (a, b) = (SSH_TO_SELF_COMPONENT, SSH_REMOTE_COMPONENT);
    for (first, second) in [(a, b), (b, a)] {
        let text = format!("(include \"{first}\")\n(include \"{second}\")\n");
        let read = files(&[("mine", text.as_str())]);
        assert_eq!(texts(caveats("mine", &read).unwrap()), remote);
    }
}

/// Of the built-ins, only the SSH marks have caveats, and every one of
/// those warns of the shell outside sandbox-exec and of the user's own
/// account. Looked for by a word or two, so that they can be reworded.
#[test]
fn the_ssh_marks_have_no_rules_and_say_their_caveats() {
    for b in BUILTINS {
        let said = caveats_in(b.text).unwrap();
        let mark = [SSH_TO_SELF_COMPONENT, SSH_REMOTE_COMPONENT].contains(&b.reference);
        assert_eq!(!said.is_empty(), mark, "{}", b.reference);
        if mark {
            assert!(parse(b.text).unwrap().is_empty(), "{}", b.reference);
            assert!(
                said.iter().any(|(_, t)| t.contains("out of the sandbox")),
                "{}",
                b.reference
            );
            assert!(
                said.iter().any(|(_, t)| t.contains("your account")),
                "{}",
                b.reference
            );
        }
    }
    let own = caveats_in(builtin(SSH_TO_SELF_COMPONENT).unwrap().text).unwrap();
    assert!(own.iter().any(|(_, t)| t.contains("proxy")));
    let remote = caveats_in(builtin(SSH_REMOTE_COMPONENT).unwrap().text).unwrap();
    assert!(remote.iter().any(|(_, t)| t.contains("authorized_keys")));
}

/// sv2/default-ssh-to-self and sv2/default-ssh-remote are sv2/default and
/// one mark more.
#[test]
fn the_ssh_policies_are_default_and_a_mark() {
    let includes = |reference: &str| -> Vec<String> {
        parse(builtin(reference).unwrap().text)
            .unwrap()
            .into_iter()
            .map(|item| match item {
                Item::Include { name, .. } => name,
                _ => panic!("{reference} has a rule"),
            })
            .collect()
    };
    for (policy, mark) in [
        (SSH_TO_SELF_POLICY, SSH_TO_SELF_COMPONENT),
        (SSH_REMOTE_POLICY, SSH_REMOTE_COMPONENT),
    ] {
        let mut expected = includes(DEFAULT_POLICY);
        assert!(!expected.iter().any(|n| n == mark));
        expected.push(mark.to_string());
        assert_eq!(includes(policy), expected, "{policy}");
    }
}

#[test]
fn the_marks_say_where_sshd_takes_a_login() {
    let of = |text: &str| kept("mine", parse(text).unwrap()).ssh_login();
    assert_eq!(of(""), SshLogin::Refused);
    assert_eq!(of("(include \"sv2/default\")"), SshLogin::Refused);
    assert_eq!(
        of("(include \"sv2/default-ssh-to-self\")"),
        SshLogin::FromThisMac
    );
    assert_eq!(
        of("(include \"sv2/component/ssh-to-self\")"),
        SshLogin::FromThisMac
    );
    assert_eq!(
        of("(include \"sv2/default-ssh-remote\")"),
        SshLogin::FromAnywhere
    );
    // Both: the wider one decides, in either order.
    assert_eq!(
        of("(include \"sv2/component/ssh-remote\")\n(include \"sv2/component/ssh-to-self\")"),
        SshLogin::FromAnywhere
    );
    assert_eq!(
        of("(include \"sv2/component/ssh-to-self\")\n(include \"sv2/component/ssh-remote\")"),
        SshLogin::FromAnywhere
    );
    assert_eq!(Kept::default_policy().ssh_login(), SshLogin::Refused);
}

/// A profile whose policy has a mark gets no rule on this Mac's SSH ports,
/// and its file says why; every other profile gets one a port.
#[test]
fn a_mark_leaves_the_ssh_ports_open() {
    let closed = render(
        &kept("mine", parse("(include \"sv2/default\")").unwrap()),
        &vars(),
        &[2222],
    )
    .unwrap();
    assert!(closed.contains(&ssh_port_rule(22)));
    assert!(closed.contains(&ssh_port_rule(2222)));
    assert!(!closed.contains(SSH_OPEN_KEY));
    assert_eq!(
        crate::local_ports_left_open(&closed, &[22, 2222]),
        Vec::<u16>::new()
    );
    for (policy, about) in [
        (SSH_TO_SELF_POLICY, SshLogin::FromThisMac.about()),
        (SSH_REMOTE_POLICY, SshLogin::FromAnywhere.about()),
    ] {
        let items = parse(&format!("(include \"{policy}\")")).unwrap();
        let open = render(&kept("mine", items), &vars(), &[2222]).unwrap();
        assert!(!open.contains(&ssh_port_rule(22)), "{policy}");
        assert!(!open.contains(&ssh_port_rule(2222)), "{policy}");
        assert_eq!(
            crate::local_ports_left_open(&open, &[22, 2222]),
            vec![22, 2222]
        );
        assert!(
            open.contains(&format!("{SSH_OPEN_KEY}mine (sshd: login {about})")),
            "{policy}"
        );
        // The rest of the last part is there all the same.
        assert!(open.contains("(subpath \"/Library/Keychains\")"));
    }
}

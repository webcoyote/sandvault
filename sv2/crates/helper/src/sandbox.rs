//! Renders a profile's `sandbox-exec` file from its policy.
//!
//! The text is sv2_common::policy's: a fixed first part, the policy's rules
//! with the built-in policies it includes, and the fixed last part of
//! denies no policy may undo. Every allow in a built-in policy names the
//! probe in `tests/profile-probes.sh` that fails without it. The
//! `profile_probes` test below runs those probes under the rendered profile
//! as the current user, with no root:
//! `cargo test -p sv2-helper -- --ignored profile_probes`.

use sv2_common::policy::{self, Kept, Vars};
use sv2_common::{
    account_name, home_path, valid_host_user, valid_profile, workspace_path, workspace_user_dir,
    Error, Obelus, WORKSPACE_ROOT,
};

/// `uid` is the profile's account's, the registry entry's id; None where
/// the render is only checked and never stored (policy::Vars::uid).
/// `ssh_ports` are the ports of this Mac's sshd that were found; port 22 is
/// closed whether or not it is among them.
pub fn render(
    host_user: &str,
    profile: &str,
    uid: Option<u32>,
    kept: &Kept,
    ssh_ports: &[u16],
) -> Result<String, Error> {
    if !valid_host_user(host_user) || !valid_profile(profile) {
        return Err(sv2_common::Error::new(
            "cannot render a sandbox profile for an invalid name",
            Obelus("drowsy hornpipe"),
        ));
    }
    let account = account_name(host_user, profile);
    let vars = Vars {
        workspace_root: WORKSPACE_ROOT.to_string(),
        workspace_user_dir: workspace_user_dir(host_user),
        workspace: workspace_path(host_user, profile),
        home: home_path(&account),
        uid,
    };
    policy::render(kept, &vars, ssh_ports)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use sv2_common::policy::{
        parse, SshLogin, IOS_SIMULATOR_COMPONENT, LOCALHOST_COMPONENT, NETWORK_COMPONENT,
        NO_INTERNET_POLICY, SSH_TO_SELF_POLICY,
    };
    use sv2_common::{
        tag_params, LOAD_TEST_SESSION_ID, PROFILE_PARAM_TAG, PROFILE_PARAM_WRITE,
        SANDBOX_PROFILE_VERSION,
    };

    /// `sandbox-exec`, given the tag parameter as a load test of pat's
    /// profile work: a rendered profile does not load without it.
    fn sandbox_exec() -> Command {
        let mut cmd = Command::new("/usr/bin/sandbox-exec");
        cmd.args(tag_params("pat", "work", LOAD_TEST_SESSION_ID));
        cmd
    }

    /// A profile on the policy every profile has unless another is set.
    fn render_default(host_user: &str, profile: &str, ports: &[u16]) -> Result<String, Error> {
        render(
            host_user,
            profile,
            Some(612),
            &Kept::default_policy(),
            ports,
        )
    }

    fn kept(name: &str, text: &str) -> Kept {
        Kept {
            name: name.to_string(),
            items: parse(text).unwrap(),
        }
    }

    #[test]
    fn fills_every_placeholder() {
        let text = render_default("pat", "work", &[]).unwrap();
        assert!(!text.contains("__"));
        assert_eq!(
            sv2_common::stamped_version(&text, sv2_common::SANDBOX_PROFILE_STAMP),
            Some(SANDBOX_PROFILE_VERSION)
        );
        assert!(text.contains("(subpath \"/Users/sandvault/pat/work\")"));
        assert!(text.contains("(subpath \"/Users/sv2-pat-work\")"));
        assert!(text.contains("(literal \"/Users/sandvault\")"));
        assert!(text.contains("(literal \"/Users/sandvault/pat\")"));
        // Nothing of /Users/Shared, which anybody can write.
        assert!(!text.contains("\"/Users/Shared"));
        // v1's text: nothing of the bash heredoc survives.
        assert!(!text.contains('$'));
        assert!(!text.contains("sandvault-"));
    }

    #[test]
    fn profiles_are_distinct_per_user_and_profile() {
        let a = render_default("pat", "work", &[]).unwrap();
        let b = render_default("pat-work", "default", &[]).unwrap();
        assert!(!a.contains("/Users/sandvault/pat-work/"));
        assert!(!b.contains("\"/Users/sandvault/pat/work\""));
        assert!(!b.contains("\"/Users/sv2-pat-work\""));
    }

    #[test]
    fn refuses_invalid_names() {
        for (user, profile) in [
            ("pat\"", "work"),
            ("pat", "wo\"rk"),
            ("pat) (allow default", "work"),
            ("../x", "work"),
            ("pat", "a/b"),
            ("", "work"),
            ("pat", ""),
        ] {
            assert!(
                render_default(user, profile, &[]).is_err(),
                "{user:?} {profile:?}"
            );
        }
    }

    /// One rule a port, port 22 always, and what the helper reads back
    /// before a session is what was asked for.
    #[test]
    fn closes_port_22_and_the_ssh_ports_found() {
        use sv2_common::{local_ports_closed, local_ports_left_open};
        let plain = render_default("pat", "work", &[]).unwrap();
        assert_eq!(local_ports_closed(&plain), [22]);
        assert_eq!(plain, render_default("pat", "work", &[22, 22]).unwrap());
        let moved = render_default("pat", "work", &[2222, 22, 2200, 2222]).unwrap();
        assert_eq!(local_ports_closed(&moved), [22, 2200, 2222]);
        assert_eq!(
            local_ports_left_open(&moved, &[22, 2222]),
            Vec::<u16>::new()
        );
        assert_eq!(local_ports_left_open(&plain, &[22, 2222]), [2222]);
        // Each after the allow it cuts a piece out of: later rules win.
        let allow = moved.find("(remote ip))").unwrap();
        assert!(moved.find("localhost:22\"").unwrap() > allow);
        // And after every other rule: earlier, some ports stayed open (see
        // the comment above the rules in crates/common/src/last.sb).
        let last_port_rule = moved.rfind("(deny network-outbound (with message").unwrap();
        assert!(moved[last_port_rule..].starts_with(&policy::ssh_port_rule(2222)));
        let after = &moved[last_port_rule..];
        let rules_after = after
            .lines()
            .skip(1)
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with(";;"))
            .count();
        assert_eq!(rules_after, 0, "rules after the SSH port rules:\n{after}");
    }

    /// No rule on all of the network, and Unix sockets only at these paths:
    /// a system daemon's socket open to every user stays closed.
    #[test]
    fn unix_sockets_only_where_named() {
        let text = render_default("pat", "work", &[]).unwrap();
        let rules: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.starts_with(";;"))
            .collect();
        assert!(!rules.iter().any(|l| l.contains("network*")));
        let at = |line: &str| rules.iter().position(|l| *l == line).unwrap();
        let mdns = at("(literal \"/private/var/run/mDNSResponder\"))");
        assert_eq!(rules[mdns - 1], "(allow network-outbound");
        let own = at("(allow network-bind network-outbound");
        assert_eq!(
            rules[own + 1..own + 5],
            [
                "(subpath \"/Users/sv2-pat-work\")",
                "(subpath \"/Users/sandvault/pat/work\")",
                "(subpath \"/private/tmp\")",
                "(subpath \"/private/var/folders\"))",
            ]
        );
        assert!(!text.contains("/private/var/run\")"));
    }

    /// Devices are written to, and ioctl reaches them, only where named: a
    /// device that every user can write (/dev/console) stays closed.
    #[test]
    fn devices_only_where_named() {
        let text = render_default("pat", "work", &[]).unwrap();
        let rules: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.starts_with(";;"))
            .collect();
        assert!(!rules.iter().any(|l| l.contains("(subpath \"/dev\")")));
        let terminals = [
            "(literal \"/dev/tty\")",
            "(literal \"/dev/ptmx\")",
            "(regex #\"^/dev/ttys[0-9]\"))",
        ];
        let ioctl = rules
            .iter()
            .position(|l| *l == "(allow file-ioctl")
            .unwrap();
        assert_eq!(rules[ioctl + 1..ioctl + 4], terminals);
        let write = rules
            .iter()
            .position(|l| *l == "(literal \"/dev/null\")")
            .unwrap();
        assert_eq!(rules[write - 1], "(allow file-write*");
        assert_eq!(
            rules[write..write + 7],
            [
                "(literal \"/dev/null\")",
                "(literal \"/dev/stdout\")",
                "(literal \"/dev/stderr\")",
                "(subpath \"/dev/fd\")",
                terminals[0],
                terminals[1],
                terminals[2],
            ]
        );
        // The only other rules that name /dev deny the raw disks and bpf.
        let others: Vec<&&str> = rules
            .iter()
            .enumerate()
            .filter(|(i, l)| {
                l.contains("/dev/")
                    && !(ioctl..ioctl + 4).contains(i)
                    && !(write..write + 7).contains(i)
            })
            .map(|(_, l)| l)
            .collect();
        assert_eq!(
            others,
            [
                &"(regex #\"^/dev/r?disk\")",
                &"(regex #\"^/private/dev/r?disk\")",
                &"(regex #\"^/dev/bpf\"))",
            ]
        );
    }

    /// A profile with the extra rules loads, and they do what they say: as
    /// the current user, a listener of this test's own is refused under a
    /// profile that closes its port, and reached under one that does not.
    /// Besides a port the system picks, the ports that a rule in the wrong
    /// place left open every time (measured on macOS 26.7.3; see crates/common/src/last.sb):
    /// with the rules where they were, this fails each time.
    #[test]
    fn a_closed_port_is_refused_and_another_is_not() {
        use std::net::{TcpListener, TcpStream};
        let dir = std::env::temp_dir().join(format!("sv2-port-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let connects = |ports: &[u16], port: u16| {
            let path = dir.join(format!("p{}-{port}.sb", ports.len()));
            std::fs::write(&path, render_default("pat", "work", ports).unwrap()).unwrap();
            sandbox_exec()
                .arg("-f")
                .arg(&path)
                .args(["/usr/bin/nc", "-z", "-G", "5", "127.0.0.1"])
                .arg(port.to_string())
                .output()
                .unwrap()
                .status
                .success()
        };
        let (mut tried, mut reached, mut refused) = (0, Vec::new(), Vec::new());
        for wanted in [0, 51120, 51142, 51150, 51173, 51249, 51357, 51400] {
            // A port another program has is skipped; the one the system
            // picks is always there.
            let Ok(listener) = TcpListener::bind(("127.0.0.1", wanted)) else {
                continue;
            };
            let port = listener.local_addr().unwrap().port();
            // Not vacuous: without the sandbox the listener is there.
            assert!(TcpStream::connect(("127.0.0.1", port)).is_ok());
            tried += 1;
            if !connects(&[], port) {
                refused.push(port);
            }
            if connects(&[port], port) {
                reached.push(port);
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(tried > 0);
        assert!(
            refused.is_empty(),
            "ports the profile does not name were refused: {refused:?}"
        );
        assert!(
            reached.is_empty(),
            "ports the profile closes were reached: {reached:?}"
        );
    }

    /// The profile is default deny, and says so once.
    #[test]
    fn the_profile_denies_by_default() {
        let text = render_default("pat", "work", &[]).unwrap();
        let rules: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.starts_with(";;"))
            .collect();
        assert!(rules.contains(&"(deny default (with message (string-append \"sv2:\" (param \"SV_TAG\") \"/unlisted\")))"));
        assert!(!rules.iter().any(|l| l.contains("(allow default)")));
        // The Mach services a session may reach, and no others.
        let names: Vec<&str> = rules
            .iter()
            .filter(|l| l.starts_with("(global-name"))
            .map(|l| l.trim_end_matches(')'))
            .collect();
        assert_eq!(
            names,
            [
                "(global-name \"com.apple.system.opendirectoryd.libinfo\"",
                "(global-name \"com.apple.system.opendirectoryd.membership\"",
                "(global-name \"com.apple.TrustEvaluationAgent\"",
                "(global-name \"com.apple.trustd.agent\"",
                "(global-name \"com.apple.SecurityServer\"",
                "(global-name \"com.apple.FSEvents\"",
                // Headless Chromium: lookup and registration, per launch.
                "(global-name-prefix \"org.chromium.Chromium.MachPortRendezvousServer.\"",
                // Google Chrome with a debugging port (sv2 --chrome).
                "(global-name-prefix \"com.google.Chrome.MachPortRendezvousServer.\"",
                "(global-name \"com.apple.coreservices.launchservicesd\"",
                // The explicit denies that follow the allow.
                "(global-name \"com.apple.DiskArbitration.diskarbitrationd\"",
                "(global-name \"com.apple.NetAuthAgent\"",
                "(global-name \"com.apple.NetAuthSysAgent\"",
                "(global-name \"com.apple.appleeventsd\"",
            ]
        );
    }

    /// A session writes the directories it is given in the workspace, and
    /// below them, and no other; the whole workspace when it is given the
    /// workspace; and its home whatever it is given. Under sandbox-exec as
    /// the current user, with a scratch home and workspace.
    #[test]
    fn a_session_writes_only_the_directories_it_is_given() {
        let root = std::env::temp_dir().join(format!("sv2-writes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let at = |rest: &str| root.join(rest).to_str().unwrap().to_string();
        for dir in [
            "home",
            "ws/user/work/a/deep",
            "ws/user/work/b",
            "ws/user/work/c",
        ] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        let vars = Vars {
            workspace_root: at("ws"),
            workspace_user_dir: at("ws/user"),
            workspace: at("ws/user/work"),
            home: at("home"),
            uid: None,
        };
        // The scratch directory is in the temporary directories, which a
        // session writes whatever it is given: they are taken out of this
        // profile, so that what is written is the parameters' doing.
        let text = policy::render(&Kept::default_policy(), &vars, &[])
            .unwrap()
            .replace("(subpath \"/var/folders\")", "(subpath \"/sv2-nonesuch\")")
            .replace(
                "(subpath \"/private/var/folders\")",
                "(subpath \"/sv2-nonesuch\")",
            );
        assert!(
            root.starts_with("/private/var/folders"),
            "{}",
            root.display()
        );
        let file = root.join("profile.sb");
        std::fs::write(&file, text).unwrap();
        // Which of `places` a session given `dirs` can make a file in.
        let writable = |dirs: &[&str], places: &[&str]| -> Vec<String> {
            let mut cmd = sandbox_exec();
            for (i, d) in dirs.iter().enumerate() {
                cmd.arg("-D")
                    .arg(format!("{PROFILE_PARAM_WRITE}{i}={}", at(d)));
            }
            let script =
                "for p in \"$@\"; do (echo x > \"$p/f\") 2>/dev/null && echo \"$p\"; done; true";
            let out = cmd
                .arg("-f")
                .arg(&file)
                .args(["/bin/sh", "-c", script, "sh"])
                .args(places.iter().map(|p| at(p)))
                .current_dir("/")
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(|l| {
                    l.strip_prefix(&format!("{}/", root.display()))
                        .unwrap()
                        .to_string()
                })
                .collect()
        };
        let places = [
            "home",
            "ws/user/work",
            "ws/user/work/a",
            "ws/user/work/a/deep",
            "ws/user/work/b",
            "ws/user/work/c",
        ];
        assert_eq!(
            writable(&["ws/user/work/a"], &places),
            ["home", "ws/user/work/a", "ws/user/work/a/deep"]
        );
        assert_eq!(
            writable(&["ws/user/work/a", "ws/user/work/c"], &places),
            [
                "home",
                "ws/user/work/a",
                "ws/user/work/a/deep",
                "ws/user/work/c"
            ]
        );
        assert_eq!(writable(&["ws/user/work"], &places), places);
        // Given none, which the helper never does: nothing of the workspace.
        assert_eq!(writable(&[], &places), ["home"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Runs tests/profile-probes.sh under the rendered profile, as the
    /// current user, with a scratch home and workspace. This is how the
    /// profile is worked on: change a built-in policy, run this, read what failed.
    ///
    /// Ignored by default because it uses the network and takes a while;
    /// scripts/tests-sv2 runs it. The same probes run in a real session, as
    /// the sandbox user in its own launchd domain, in tests/integration.
    ///
    /// The five policies are probed at the same time, each with a home,
    /// TMPDIR and workspace of its own (probes write fixed names in the
    /// home): one after the other they took three times as long.
    #[test]
    #[ignore = "uses the network; run by scripts/tests-sv2"]
    fn profile_probes() {
        let probes = include_str!("../../../tests/profile-probes.sh");
        // Short: a probe binds a Unix socket in TMPDIR and in the workspace,
        // whose paths must fit in 104 bytes.
        let root = std::env::temp_dir().join(format!("sv2p-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        // Resolved: the profile names paths as the kernel sees them.
        let root = root.canonicalize().unwrap();
        // sv2/default, then the built-in policies that add ps, pgrep and
        // pkill, and the iOS simulator and xcodebuild test.
        let with_list = kept("sv2/default-ps", "(include \"sv2/default-ps\")\n");
        assert!(with_list.includes("sv2/component/process-list"));
        assert!(!Kept::default_policy().includes("sv2/component/process-list"));
        let with_ios = kept("sv2/default-ios", "(include \"sv2/default-ios\")\n");
        assert!(with_ios.includes(IOS_SIMULATOR_COMPONENT));
        assert!(!Kept::default_policy().includes(IOS_SIMULATOR_COMPONENT));
        // As sv2 sends a policy with (include "agent/orca"): its rules.
        let with_orca = kept(
            "orca",
            &format!(
                "(include \"sv2/default\")\n{}",
                include_str!("../../../agents/orca/sandbox.sb")
            ),
        );
        let no_internet = kept(NO_INTERNET_POLICY, "(include \"sv2/no-internet\")\n");
        let ssh_to_self = kept(
            SSH_TO_SELF_POLICY,
            "(include \"sv2/default-ssh-to-self\")\n",
        );
        assert_eq!(ssh_to_self.ssh_login(), SshLogin::FromThisMac);
        assert!(no_internet.includes(LOCALHOST_COMPONENT));
        assert!(!no_internet.includes(NETWORK_COMPONENT));
        // This Mac's address on the network, found outside the sandbox
        // without sending anything: under sv2/no-internet the probe "this
        // Mac's SSH port" cannot find it from inside. None without a network.
        let this_mac = std::net::UdpSocket::bind("0.0.0.0:0")
            .and_then(|u| u.connect("192.0.2.1:9").and_then(|()| u.local_addr()))
            .map(|a| a.ip().to_string())
            .unwrap_or_default();
        let shell = playwright_headless_shell();
        let mut runs = Vec::new();
        for (n, (name, kept)) in [
            ("profile", Kept::default_policy()),
            ("process-list", with_list),
            ("simulator", with_ios),
            ("orca", with_orca),
            ("no-internet", no_internet),
            ("ssh-to-self", ssh_to_self),
        ]
        .into_iter()
        .enumerate()
        {
            let dir = root.join(n.to_string());
            let at = |rest: &str| dir.join(rest).to_str().unwrap().to_string();
            for sub in ["home", "tmp", "ws/user/work"] {
                std::fs::create_dir_all(dir.join(sub)).unwrap();
            }
            // A browser, if this user has one of Playwright's: the probe
            // looks for it in the home it is given, so it gets a copy there.
            if let Some(shell) = &shell {
                let cache = dir.join("home/Library/Caches/ms-playwright");
                std::fs::create_dir_all(&cache).unwrap();
                let copied = Command::new("/bin/cp")
                    .arg("-R")
                    .arg(shell)
                    .arg(&cache)
                    .status()
                    .unwrap();
                assert!(copied.success(), "could not copy {}", shell.display());
            }
            let vars = Vars {
                workspace_root: at("ws"),
                workspace_user_dir: at("ws/user"),
                workspace: at("ws/user/work"),
                home: at("home"),
                // The current user's: the probes run as it.
                uid: Some(crate::sys::getuid()),
            };
            let text = policy::render(&kept, &vars, &[])
                .expect("the scratch paths do not fit in a profile");
            std::fs::write(dir.join("profile.sb"), text).unwrap();
            runs.push((name, dir));
        }
        // A socket in a directory named like launchd's socket directories,
        // where testmanagerd's is: sv2/component/xcode-tests opens them
        // and nothing else does. Someone listens, so a connection the
        // profile allows succeeds.
        // Removed when the test ends, a failed one too.
        struct Removed(std::path::PathBuf);
        impl Drop for Removed {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let launchd_dir = Removed(std::path::PathBuf::from(format!(
            "/private/var/tmp/com.apple.launchd.sv2-probe-{}",
            std::process::id()
        )));
        let _ = std::fs::remove_dir_all(&launchd_dir.0);
        std::fs::create_dir(&launchd_dir.0).unwrap();
        let launchd_socket = launchd_dir.0.join("probe.socket");
        let _listener = std::os::unix::net::UnixListener::bind(&launchd_socket).unwrap();
        let user = std::env::var("USER").unwrap_or_else(|_| "nobody".into());
        let outputs: Vec<(&str, std::process::Output)> = std::thread::scope(|scope| {
            let started: Vec<_> = runs
                .iter()
                .map(|(name, dir)| {
                    let (user, launchd_socket, this_mac) = (&user, &launchd_socket, &this_mac);
                    let run = scope.spawn(move || {
                        let at = |rest: &str| dir.join(rest).to_str().unwrap().to_string();
                        sandbox_exec()
                            // As the helper gives a session the whole workspace.
                            .arg("-D")
                            .arg(format!("{PROFILE_PARAM_WRITE}0={}", at("ws/user/work")))
                            .arg("-f")
                            .arg(dir.join("profile.sb"))
                            .args(["/bin/bash", "-c", probes])
                            .env_clear()
                            .env("HOME", at("home"))
                            .env("USER", user)
                            .env("LOGNAME", user)
                            .env("SHELL", "/bin/zsh")
                            .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
                            .env("TMPDIR", at("tmp"))
                            .env("SV_WORKSPACE", at("ws/user/work"))
                            // Outside a session there is no account behind HOME.
                            .env("SV_PROBE_NO_ACCOUNT", "1")
                            .env("SV_PROBE_IOS", if *name == "simulator" { "1" } else { "0" })
                            .env(
                                "SV_PROBE_PROCESS_LIST",
                                if *name == "process-list" { "1" } else { "0" },
                            )
                            .env("SV_PROBE_ORCA", if *name == "orca" { "1" } else { "0" })
                            .env(
                                "SV_PROBE_NO_INTERNET",
                                if *name == "no-internet" { "1" } else { "0" },
                            )
                            .env(
                                "SV_PROBE_SSH_OPEN",
                                if *name == "ssh-to-self" { "1" } else { "0" },
                            )
                            .env("SV_PROBE_THIS_MAC", this_mac)
                            // 1 from scripts/tests-sv2-ios: also probe that a session
                            // under sv2/default-ios reaches the simulator's services.
                            .env(
                                "SV_PROBE_SIMULATOR",
                                std::env::var("SV_PROBE_SIMULATOR").unwrap_or_default(),
                            )
                            .env("SV_PROBE_LAUNCHD_SOCKET", launchd_socket)
                            .current_dir(dir.join("ws/user/work"))
                            .output()
                            .unwrap()
                    });
                    (*name, run)
                })
                .collect();
            started
                .into_iter()
                .map(|(name, run)| (name, run.join().unwrap()))
                .collect()
        });
        for (name, out) in outputs {
            let report = String::from_utf8_lossy(&out.stdout);
            let failed: Vec<&str> = report.lines().filter(|l| l.starts_with("FAIL")).collect();
            let passed = report.lines().filter(|l| l.starts_with("ok ")).count();
            for line in report.lines().filter(|l| l.starts_with("skip")) {
                eprintln!("{line}");
            }
            assert!(
                failed.is_empty(),
                "probes failed under {name}.sb:\n{}\n{}",
                failed.join("\n"),
                String::from_utf8_lossy(&out.stderr)
            );
            // Not vacuous: the script ran to its end.
            assert!(passed >= 35, "only {passed} probes passed:\n{report}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// getaddrinfo gives a dual-stack host's addresses in the same order
    /// under the profile as outside it: on a network with no IPv6 route,
    /// IPv4 first. When the profile kept getaddrinfo from asking the kernel
    /// which addresses this Mac can reach (sv2/component/network, netsrc),
    /// IPv6 came first inside, and Python's https to example.com waited 8 s
    /// for the IPv6 addresses to fail. Compares the family of the first
    /// address; the order within one family may change between lookups.
    #[test]
    #[ignore = "uses the network; run by scripts/tests-sv2"]
    fn profile_probes_address_order_as_outside() {
        const FIRST_FAMILY: &str = "import socket\n\
            a = socket.getaddrinfo('example.com', 443, 0, socket.SOCK_STREAM)\n\
            print(a[0][0].name, sorted({x[0].name for x in a}))";
        let path =
            std::env::temp_dir().join(format!("sv2-address-order-{}.sb", std::process::id()));
        std::fs::write(&path, render_default("pat", "work", &[]).unwrap()).unwrap();
        let run = |sandboxed: bool| {
            let mut cmd = if sandboxed {
                let mut c = sandbox_exec();
                c.arg("-f").arg(&path).arg("/usr/bin/python3");
                c
            } else {
                Command::new("/usr/bin/python3")
            };
            let out = cmd.args(["-I", "-c", FIRST_FAMILY]).output().unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        let (outside, inside) = (run(false), run(true));
        let _ = std::fs::remove_file(&path);
        assert_eq!(
            inside, outside,
            "first family and families, in the sandbox and outside"
        );
        // The order is a choice only when the host has both families here.
        // A network whose resolver gives one family, as GitHub's runners
        // do, cannot show the difference: the probe "kernel control netsrc
        // (address order)" still checks there that the control is open.
        if !outside.ends_with("['AF_INET', 'AF_INET6']") {
            eprintln!("skipped: example.com is not dual-stack from here: {outside}");
        }
    }

    /// The newest `chromium_headless_shell-N` directory in this user's
    /// Playwright cache, if there is one.
    fn playwright_headless_shell() -> Option<std::path::PathBuf> {
        let cache =
            std::path::Path::new(&std::env::var_os("HOME")?).join("Library/Caches/ms-playwright");
        let mut found: Vec<std::path::PathBuf> = std::fs::read_dir(cache)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("chromium_headless_shell-"))
            })
            .collect();
        found.sort();
        found.pop()
    }

    /// The same check the helper makes before renaming a profile into place:
    /// the rendered text must load. Needs no privileges.
    #[test]
    fn rendered_profile_loads() {
        let text = render_default("first.last", "work", &[]).unwrap();
        let path = std::env::temp_dir().join(format!("sv2-profile-test-{}.sb", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let out = sandbox_exec()
            .arg("-f")
            .arg(&path)
            .arg("/usr/bin/true")
            .output()
            .unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(
            out.status.success(),
            "sandbox-exec rejected the profile: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// The simulator's services are open in every session of a profile
    /// whose policy includes sv2/component/simulator, with no parameter
    /// to pass (the only parameters are the directories a session writes,
    /// SV_WRITE_n, and the tag, SV_TAG), and in no session of sv2/default or of a policy that
    /// includes the stub sv2/component/ios, which a policy of the user's
    /// made for `sv2 run --ios` still names.
    #[test]
    fn only_the_simulators_policy_opens_its_services() {
        const RULE: &str = "(global-name-prefix \"com.apple.CoreSimulator.\")";
        let with = |text: &str| render("pat", "work", Some(612), &kept("mine", text), &[]).unwrap();
        // The rules of the directories a session writes, each naming its
        // parameter twice, and no other parameter.
        let only_write_params = |text: &str| {
            let tag = format!("(param \"{PROFILE_PARAM_TAG}\")");
            let all = text.matches("(param ").count() - text.matches(&tag).count();
            all == text
                .matches(&format!("(param \"{PROFILE_PARAM_WRITE}"))
                .count()
                && all == 2 * sv2_common::MAX_WRITE_DIRS
        };
        for text in [
            render_default("pat", "work", &[]).unwrap(),
            with("(include \"sv2/default-ps\")\n"),
            with("(include \"sv2/default\")\n(include \"sv2/component/ios\")\n"),
        ] {
            assert!(!text.contains("CoreSimulator"), "{text}");
            assert!(only_write_params(&text), "{text}");
        }
        for text in [
            with("(include \"sv2/default-ios\")\n"),
            with("(include \"sv2/default\")\n(include \"sv2/component/simulator\")\n"),
        ] {
            assert_eq!(text.matches(RULE).count(), 1, "{text}");
            assert!(only_write_params(&text), "{text}");
            let path =
                std::env::temp_dir().join(format!("sv2-profile-ios-{}.sb", std::process::id()));
            std::fs::write(&path, &text).unwrap();
            let out = sandbox_exec()
                .arg("-f")
                .arg(&path)
                .arg("/usr/bin/true")
                .output()
                .unwrap();
            std::fs::remove_file(&path).unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }

    /// Without the tag parameter a rendered profile does not load, so a
    /// session cannot start without its tag: whoever loads a profile must
    /// pass it.
    #[test]
    fn rendered_profile_needs_the_tag_parameter() {
        let text = render_default("pat", "work", &[]).unwrap();
        let path =
            std::env::temp_dir().join(format!("sv2-profile-notag-{}.sb", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let out = Command::new("/usr/bin/sandbox-exec")
            .arg("-f")
            .arg(&path)
            .arg("/usr/bin/true")
            .output()
            .unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(!out.status.success());
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("string-append"), "{err}");
    }

    /// The load test must be able to fail: a broken profile is rejected.
    #[test]
    fn broken_profile_does_not_load() {
        let text = render_default("pat", "work", &[]).unwrap() + "\n(allow file-read*";
        let path = std::env::temp_dir().join(format!("sv2-profile-bad-{}.sb", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let out = sandbox_exec()
            .arg("-f")
            .arg(&path)
            .arg("/usr/bin/true")
            .output()
            .unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(!out.status.success());
    }

    /// The rules of a rendered profile, one form each with its whitespace
    /// collapsed and the comments gone.
    fn forms(text: &str) -> Vec<String> {
        let code: String = text
            .lines()
            .map(|l| l.split_once(";;").map_or(l, |(c, _)| c))
            .collect::<Vec<_>>()
            .join(" ");
        let mut out = Vec::new();
        let (mut depth, mut current) = (0i32, String::new());
        for word in code
            .replace('(', " ( ")
            .replace(')', " ) ")
            .split_whitespace()
        {
            current.push_str(word);
            current.push(' ');
            depth += i32::from(word == "(") - i32::from(word == ")");
            if depth == 0 {
                out.push(current.trim().to_string());
                current.clear();
            }
        }
        out
    }

    /// Each rule once for each of its filters: `(allow op (a) (b))` is
    /// `(allow op (a))` and `(allow op (b))`, which allow the same.
    fn one_filter_each(form: &str) -> Vec<String> {
        let words: Vec<&str> = form.split(' ').collect();
        if !matches!(words.get(1), Some(&"allow") | Some(&"deny")) {
            return vec![form.to_string()];
        }
        let inner = &words[1..words.len() - 1];
        let head: Vec<&str> = inner.iter().take_while(|w| **w != "(").copied().collect();
        let (mut filters, mut depth, mut current) = (Vec::new(), 0i32, Vec::new());
        for w in &inner[head.len()..] {
            current.push(*w);
            depth += i32::from(*w == "(") - i32::from(*w == ")");
            if depth == 0 {
                filters.push(current.join(" "));
                current.clear();
            }
        }
        if filters.is_empty() {
            return vec![form.to_string()];
        }
        // A modifier stays with its rule.
        let (modifiers, filters): (Vec<String>, Vec<String>) =
            filters.into_iter().partition(|f| f.starts_with("( with "));
        filters
            .into_iter()
            .map(|f| {
                let mut parts = vec![format!("( {} {f}", head.join(" "))];
                parts.extend(modifiers.iter().cloned());
                format!("{} )", parts.join(" "))
            })
            .collect()
    }

    /// `text` without the tags of its denies.
    fn untagged(text: &str) -> String {
        let message = sv2_common::deny_message("");
        let (start, end) = message.split_at(message.len() - 3);
        let mut out = String::new();
        let mut rest = text;
        while let Some(at) = rest.find(start) {
            let after = &rest[at + start.len()..];
            let close = after.find(end).unwrap();
            out.push_str(rest[..at].trim_end_matches(' '));
            rest = &after[close + end.len()..];
        }
        out.push_str(rest);
        out
    }

    /// `default` renders the rules base.sb had when every profile was
    /// rendered from it (profile version 17), no more and no fewer, but for
    /// the rules added since, which are named in the test.
    ///
    /// Their order changed only between rules that cannot meet: the deny of
    /// raw disks now follows the allows of writing, which name no disk; the
    /// deny of /Users and the allows after it now come before the deny of
    /// /Volumes, a path apart; and the keychain deny now follows the
    /// re-allows of the home and workspace, which are not under /Library.
    /// Some rules of several filters are now several rules, one a policy:
    /// they are compared a filter at a time. The policy line is new.
    #[test]
    fn default_renders_the_rules_of_base_sb() {
        let old = include_str!("testdata/base-17.sb")
            .replace("__PROFILE_VERSION__", "17")
            .replace("__IOS_PARAM__", "SV_IOS")
            .replace("__WORKSPACE_ROOT__", WORKSPACE_ROOT)
            .replace("__WORKSPACE_USER_DIR__", &workspace_user_dir("pat"))
            .replace("__WORKSPACE__", &workspace_path("pat", "work"))
            .replace("__HOME__", &home_path("sv2-pat-work"))
            .replace("__SSH_PORT_RULES__", &sv2_common::local_port_rule(22, ""));
        // The tags of the denies are new (version 33), and change no rule.
        let old = untagged(&old);
        let new = untagged(&render_default("pat", "work", &[]).unwrap());
        let split = |text: &str| -> Vec<String> {
            forms(text)
                .iter()
                .flat_map(|f| one_filter_each(f))
                .collect()
        };
        let (mut old_forms, mut new_forms) = (split(&old), split(&new));
        // Taken out since: the simulator's rule, which only a session of
        // sv2 run --ios had, now in sv2/component/simulator, which
        // sv2/default does not include (version 25).
        let before = old_forms.len();
        old_forms.retain(|f| !f.contains("CoreSimulator"));
        assert_eq!(old_forms.len(), before - 1);
        // The same last form: the SSH port rule.
        assert_eq!(old_forms.last(), new_forms.last());
        // Taken out since: the exemption of /bin/ps, now in
        // sv2/component/process-list, which sv2/default does not include
        // (version 24).
        let moved = split("(allow process-exec (literal \"/bin/ps\") (with no-sandbox))");
        assert_eq!(moved.len(), 1);
        // And the write of the whole workspace, now the directories a
        // session is given, one parameter each (version 25).
        let whole = split(&format!(
            "(allow file-write* (subpath \"{}\"))",
            workspace_path("pat", "work")
        ));
        assert_eq!(whole.len(), 1);
        let before = old_forms.len();
        old_forms.retain(|f| f != &moved[0] && f != &whole[0]);
        assert_eq!(old_forms.len(), before - 2);
        let before = new_forms.len();
        new_forms.retain(|f| !f.starts_with("( if ( param \"SV_WRITE_"));
        assert_eq!(new_forms.len(), before - sv2_common::MAX_WRITE_DIRS);
        // Added since: the kernel control getaddrinfo asks which addresses
        // of a host this Mac can reach, in sv2/component/network (version
        // 30).
        let added = split(concat!(
            "(allow system-socket (require-all (socket-domain AF_SYSTEM) (socket-protocol 2)))\n",
            "(allow network-outbound (control-name \"com.apple.netsrc\"))",
        ));
        assert_eq!(added.len(), 2);
        let before = new_forms.len();
        new_forms.retain(|f| !added.contains(f));
        assert_eq!(new_forms.len(), before - 2);
        // Added since: sv2/component/localhost, after sv2/component/network
        // (version 35). Its two rules repeat a part of the network's (this
        // Mac's own addresses), so that a policy without the network can
        // keep them; with the network they allow nothing more.
        let localhost = split(concat!(
            "(allow network-bind network-inbound (local ip \"localhost:*\"))\n",
            "(allow network-outbound (remote ip \"localhost:*\"))",
        ));
        assert_eq!(localhost.len(), 2);
        let before = new_forms.len();
        new_forms.retain(|f| !localhost.contains(f));
        assert_eq!(new_forms.len(), before - 2);
        // Narrowed since: the deny on raw disks and bpf leaves their
        // metadata out, so that ttyname() may stat them (version 34).
        let before = old_forms.len();
        for f in old_forms.iter_mut() {
            if f.starts_with("( deny file-read* file-write* ( regex #\"^/") && f.contains("/dev/") {
                *f = f.replacen(
                    "( deny file-read* file-write*",
                    "( deny file-read-data file-read-xattr file-write*",
                    1,
                );
            }
        }
        assert_eq!(
            old_forms
                .iter()
                .filter(|f| f.starts_with("( deny file-read-data file-read-xattr file-write*"))
                .count(),
            3
        );
        assert_eq!(old_forms.len(), before);
        old_forms.sort();
        new_forms.sort();
        assert_eq!(old_forms, new_forms);
        // The order within each operation, where it matters: file-read*.
        let reads = |text: &str| -> Vec<String> {
            forms(text)
                .into_iter()
                .filter(|f| {
                    f.contains("file-read*") && !f.contains("Volumes") && !f.contains("disk")
                })
                .collect()
        };
        assert_eq!(reads(&old), reads(&new));
    }

    /// Policies that try to undo the last denies, with the operation they
    /// name and with wider ones, still cannot: the keychains stay closed
    /// and so does this Mac's SSH port. Under sandbox-exec as the current
    /// user. (A narrower operation, such as file-read-data, does undo a
    /// deny, which is why the parser refuses one in an allow: see the unit
    /// tests of sv2_common::policy, and the measurement in TASK-0005's
    /// notes.)
    #[test]
    fn a_policy_cannot_undo_the_last_denies() {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let dir = std::env::temp_dir().join(format!("sv2-undo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let attempts = [
            "(allow file-read* (subpath \"/Library\") (subpath \"/Library/Keychains\"))",
            "(allow file*)",
            "(allow file-read* file-write*)",
        ];
        for (i, rules) in attempts.iter().enumerate() {
            let policy = kept(
                "wide",
                &format!(
                    "(include \"sv2/default\")\n{rules}\n(allow network*)\n(allow network-outbound (remote tcp \"localhost:{port}\"))\n"
                ),
            );
            let path = dir.join(format!("{i}.sb"));
            std::fs::write(
                &path,
                render("pat", "work", Some(612), &policy, &[port]).unwrap(),
            )
            .unwrap();
            let run = |args: &[&str]| {
                sandbox_exec()
                    .arg("-f")
                    .arg(&path)
                    .args(args)
                    .output()
                    .unwrap()
            };
            // Not vacuous: the profile loaded and /Library is read.
            let library = run(&["/bin/ls", "/Library"]);
            assert!(
                library.status.success(),
                "{rules}: {}",
                String::from_utf8_lossy(&library.stderr)
            );
            let keychains = run(&["/bin/ls", "/Library/Keychains"]);
            assert!(
                !keychains.status.success(),
                "{rules}: the keychains were listed"
            );
            assert!(
                String::from_utf8_lossy(&keychains.stderr).contains("Operation not permitted"),
                "{rules}: {}",
                String::from_utf8_lossy(&keychains.stderr)
            );
            let nc = run(&[
                "/usr/bin/nc",
                "-z",
                "-G",
                "5",
                "127.0.0.1",
                &port.to_string(),
            ]);
            assert!(!nc.status.success(), "{rules}: port {port} was reached");
        }
        drop(listener);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A policy is all a profile allows: one without the network policy
    /// renders no rule of it, and its rules are its own.
    #[test]
    fn each_profile_renders_only_its_own_policy() {
        let offline = kept(
            "mine",
            "(include \"sv2/component/core\")\n(include \"sv2/component/basic-read\")\n(include \"sv2/component/workspace\")\n",
        );
        let a = render("pat", "a", Some(612), &offline, &[]).unwrap();
        let b = render("pat", "b", Some(612), &Kept::default_policy(), &[]).unwrap();
        assert!(!a.contains("(remote ip)"));
        assert!(b.contains("(remote ip)"));
        assert!(a.contains(";; sv2-policy: mine "));
        assert!(b.contains(";; sv2-policy: sv2/default "));
    }
}

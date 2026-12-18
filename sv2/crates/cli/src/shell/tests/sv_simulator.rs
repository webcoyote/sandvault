//! Tests of sv-simulator (guest/sv-simulator.zsh), run as the current user
//! against a stand-in for xcrun: no simulator is made, booted or deleted.
//!
//! The stand-in keeps its devices as files, prints `simctl list` in the
//! shapes Xcode 27.2 prints, takes half a second to create a device (so
//! that two callers that do not wait for each other both create one), and
//! logs what it is asked to do.

use super::SIMULATOR_HELPER;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const STAND_IN: &str = r#"#!/bin/bash
# xcrun, for sv-simulator's tests. STUB is its directory.
set -euo pipefail
log() { echo "$*" >> "$STUB/log"; }
if [[ "${1:-}" == --find ]]; then echo /stub/simctl; exit 0; fi
[[ "${1:-}" == simctl ]] || exit 64
shift
case "$1" in
    list)
        case "$2" in
            runtimes)
                echo "== Runtimes =="
                echo "iOS 26.1 (26.1 - 23B80) - com.apple.CoreSimulator.SimRuntime.iOS-26-1"
                echo "iOS 27.2 (27.2 - 24B91016s) - com.apple.CoreSimulator.SimRuntime.iOS-27-2-iPhone19-4"
                echo "iOS 27.2 (27.2 - 24B8117) - com.apple.CoreSimulator.SimRuntime.iOS-27-2"
                echo "iOS 28.0 (28.0 - 25A1) - com.apple.CoreSimulator.SimRuntime.iOS-28-0 (unavailable, runtime path not found)"
                echo "tvOS 27.2 (27.2 - 24K150) - com.apple.CoreSimulator.SimRuntime.tvOS-27-2"
                ;;
            devicetypes)
                echo "== Device Types =="
                echo "iPhone 17 Pro (com.apple.CoreSimulator.SimDeviceType.iPhone-17-Pro)"
                echo "iPhone 18 Pro (com.apple.CoreSimulator.SimDeviceType.iPhone-18-Pro)"
                echo "iPhone Duo (com.apple.CoreSimulator.SimDeviceType.iPhone-Duo)"
                echo "iPad (A16) (com.apple.CoreSimulator.SimDeviceType.iPad-A16)"
                ;;
            devices)
                echo "== Devices =="
                echo "-- iOS 27.2 --"
                for f in "$STUB"/devices/*; do
                    [[ -f "$f" ]] || continue
                    { read -r name; read -r state; } < "$f"
                    echo "    $name (${f##*/}) ($state) "
                done
                echo "-- tvOS 27.2 --"
                ;;
        esac
        ;;
    create)
        sleep 0.5
        udid="$(/usr/bin/uuidgen)"
        printf '%s\nShutdown\n' "$2" > "$STUB/devices/$udid"
        log "create $2 $3 $4"
        echo "$udid"
        ;;
    bootstatus)
        f="$STUB/devices/$2"
        { read -r name; read -r state; } < "$f"
        prefs="$HOME/Library/Developer/CoreSimulator/Devices/$2/data/Library/Preferences/com.apple.Accessibility.plist"
        a11y=no
        if [[ "$state" == Shutdown && -f "$prefs" ]] \
            && [[ "$(/usr/bin/plutil -extract AccessibilityEnabled raw "$prefs")" == true ]] \
            && [[ "$(/usr/bin/plutil -extract ApplicationAccessibilityEnabled raw "$prefs")" == true ]]; then
            a11y=yes
        fi
        printf '%s\nBooted\n' "$name" > "$f"
        log "boot $name a11y=$a11y"
        echo "Monitoring boot status for $name ($2)."
        ;;
    shutdown)
        { read -r name; read -r state; } < "$STUB/devices/$2"
        printf '%s\nShutdown\n' "$name" > "$STUB/devices/$2"
        log "shutdown $name"
        ;;
    delete)
        { read -r name; read -r state; } < "$STUB/devices/$2"
        rm "$STUB/devices/$2"
        log "delete $name"
        ;;
    *) exit 64 ;;
esac
"#;

/// A home, the helper, and the stand-in, removed afterwards.
struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(tag: &str) -> Fixture {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("sv2-svsim-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("home")).unwrap();
        std::fs::create_dir_all(root.join("stub/devices")).unwrap();
        std::fs::write(root.join("stub/log"), "").unwrap();
        for (name, text) in [("sv-simulator", SIMULATOR_HELPER), ("xcrun", STAND_IN)] {
            let path = root.join(name);
            std::fs::write(&path, text).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        Fixture { root }
    }

    /// The helper with `args`, as a session of profile `work` that has the
    /// simulator with a limit of `limit` (none: no simulator).
    fn command(&self, limit: Option<u32>, args: &[&str]) -> Command {
        let mut c = Command::new(self.root.join("sv-simulator"));
        c.args(args)
            .env_clear()
            .env("HOME", self.root.join("home"))
            .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
            .env("SV_PROFILE", "work")
            .env("SV_SIMULATOR_XCRUN", self.root.join("xcrun"))
            .env("STUB", self.root.join("stub"))
            // A run waiting for a slot looks again every 0.1 s, not every
            // second: the tests that wait took seconds more.
            .env("SV_SIMULATOR_POLL_SECONDS", "0.1")
            .stdin(Stdio::null());
        if let Some(n) = limit {
            c.env("SV_SIMULATORS", n.to_string());
        }
        c
    }

    fn output(&self, limit: Option<u32>, args: &[&str]) -> Output {
        self.command(limit, args).output().unwrap()
    }

    fn spawn(&self, limit: Option<u32>, args: &[&str]) -> Child {
        self.command(limit, args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    }

    fn log(&self) -> Vec<String> {
        std::fs::read_to_string(self.root.join("stub/log"))
            .unwrap()
            .lines()
            .map(String::from)
            .collect()
    }

    fn file(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    /// A device of the stand-in's, as if made earlier.
    fn device(&self, udid: &str, name: &str, state: &str) {
        std::fs::write(
            self.root.join("stub/devices").join(udid),
            format!("{name}\n{state}\n"),
        )
        .unwrap();
    }

    fn devices(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(self.root.join("stub/devices"))
            .unwrap()
            .map(|e| {
                let text = std::fs::read_to_string(e.unwrap().path()).unwrap();
                text.replace('\n', " ").trim_end().to_string()
            })
            .collect();
        v.sort();
        v
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn wait_for(path: &Path) {
    let start = Instant::now();
    while !path.exists() {
        assert!(start.elapsed() < Duration::from_secs(20), "{path:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn without_the_simulator_it_says_why_and_how_to_get_it() {
    let f = Fixture::new("noaccess");
    for args in [
        &["run", "/usr/bin/true"][..],
        &["device"],
        &["status"],
        &["stop"],
    ] {
        let out = f.output(None, args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert_eq!(text(&out.stdout), "");
        let err = text(&out.stderr);
        let lines: Vec<&str> = err.lines().collect();
        assert_eq!(
            lines,
            [
                "Error: the iOS simulator is not available in this session: the policy of profile 'work' does not include sv2/component/simulator, or did not when the session started (forlorn teaspoon)",
                "To give every session of the profile the simulator, run on the host: sv2 profile set work --policy sv2/default-ios",
                "and then start a new session.",
            ],
            "{args:?}"
        );
    }
    // Nothing asked of the simulator, and the command did not run.
    assert!(f.log().is_empty());
    // Outside sv2 altogether.
    let out = f
        .command(None, &["device"])
        .env_remove("SV_PROFILE")
        .output()
        .unwrap();
    assert!(text(&out.stderr).contains("this is not a session of sv2 (wandering kazoo)"));
    // A limit that is no number.
    let out = f
        .command(Some(1), &["device"])
        .env("SV_SIMULATORS", "0")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("(lopsided gazebo)"));
}

#[test]
fn a_device_is_made_once_with_accessibility_on_and_reused() {
    let f = Fixture::new("reuse");
    let first = f.output(Some(1), &["device"]);
    assert!(first.status.success(), "{}", text(&first.stderr));
    let udid = text(&first.stdout);
    assert_eq!(udid.trim().len(), 36, "{udid}");
    let second = f.output(Some(1), &["device"]);
    assert_eq!(text(&second.stdout), udid);
    // The newest iOS runtime that is not one device's, and the newest
    // iPhone; accessibility on before the first boot; booted once.
    assert_eq!(
        f.log(),
        [
            "create sv-simulator-1-iOS-27-2 com.apple.CoreSimulator.SimDeviceType.iPhone-18-Pro com.apple.CoreSimulator.SimRuntime.iOS-27-2",
            "boot sv-simulator-1-iOS-27-2 a11y=yes",
        ]
    );
    // run gives the command the same device, and its status.
    let out = f.output(
        Some(1),
        &[
            "run",
            "/bin/sh",
            "-c",
            "echo \"$SV_SIMULATOR_SLOT $SV_SIMULATOR_UDID\"; exit 3",
        ],
    );
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(text(&out.stdout), format!("1 {udid}"));
}

/// Callers that ask at the same moment wait for each other: one device for
/// the slot, not one each.
#[test]
fn callers_at_the_same_moment_make_one_device_for_a_slot() {
    let f = Fixture::new("race");
    let children: Vec<Child> = (0..4).map(|_| f.spawn(Some(1), &["device"])).collect();
    let udids: Vec<String> = children
        .into_iter()
        .map(|c| {
            let out = c.wait_with_output().unwrap();
            assert!(out.status.success(), "{}", text(&out.stderr));
            text(&out.stdout)
        })
        .collect();
    assert!(udids.iter().all(|u| *u == udids[0]), "{udids:?}");
    let creates = f.log().iter().filter(|l| l.starts_with("create")).count();
    assert_eq!(creates, 1, "{:?}", f.log());
    assert_eq!(f.devices().len(), 1);
}

/// Each run notes when it starts and ends, on which device; at no time do
/// more run than the limit, or two on one device. A run waits (up to 20
/// seconds) until `together` runs have started before it holds its slot for
/// 0.4 seconds more: a slot whose device is still being made must not let
/// the other runs finish before it starts.
fn runs_at_once(f: &Fixture, limit: u32, runs: usize, together: usize) -> usize {
    let events = f.file("events");
    let _ = std::fs::remove_file(&events);
    let script = format!(
        "echo \"+ $SV_SIMULATOR_UDID\" >> '{0}'; \
         n=0; while [ \"$(grep -c '^+' '{0}')\" -lt {1} ] && [ $n -lt 200 ]; do sleep 0.1; n=$((n+1)); done; \
         sleep 0.4; echo \"- $SV_SIMULATOR_UDID\" >> '{0}'",
        events.display(),
        together
    );
    let children: Vec<Child> = (0..runs)
        .map(|_| f.spawn(Some(limit), &["run", "/bin/sh", "-c", &script]))
        .collect();
    for c in children {
        let out = c.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", text(&out.stderr));
    }
    let mut running: Vec<String> = Vec::new();
    let mut most = 0;
    for line in std::fs::read_to_string(&events).unwrap().lines() {
        let (sign, udid) = line.split_once(' ').unwrap();
        if sign == "+" {
            assert!(!running.iter().any(|u| u == udid), "two runs on {udid}");
            running.push(udid.to_string());
            most = most.max(running.len());
        } else {
            running.retain(|u| u != udid);
        }
    }
    assert!(running.is_empty());
    most
}

#[test]
fn the_slots_bound_the_runs_at_once() {
    let f = Fixture::new("slots");
    assert_eq!(runs_at_once(&f, 1, 3, 1), 1);
    assert_eq!(runs_at_once(&f, 2, 4, 2), 2);
    assert_eq!(f.devices().len(), 2, "{:?}", f.devices());
}

/// The lock is the process's: a run that is killed, or whose command is,
/// leaves its slot free with nothing to clean up.
#[test]
fn a_killed_run_leaves_its_slot_free() {
    let f = Fixture::new("killed");
    let pid_file = f.file("pid");
    let script = format!("echo $$ > '{}'; exec sleep 60", pid_file.display());
    for kill_the_helper in [true, false] {
        let _ = std::fs::remove_file(&pid_file);
        let mut held = f.spawn(Some(1), &["run", "/bin/sh", "-c", &script]);
        wait_for(&pid_file);
        let command_pid = std::fs::read_to_string(&pid_file).unwrap();
        let victim = if kill_the_helper {
            held.id().to_string()
        } else {
            command_pid.trim().to_string()
        };
        assert!(Command::new("/bin/kill")
            .args(["-9", &victim])
            .status()
            .unwrap()
            .success());
        let _ = held.wait();
        let start = Instant::now();
        let out = f.output(Some(1), &["run", "/usr/bin/true"]);
        assert!(out.status.success(), "{}", text(&out.stderr));
        assert!(
            !text(&out.stderr).contains("waiting"),
            "{kill_the_helper}: {}",
            text(&out.stderr)
        );
        assert!(start.elapsed() < Duration::from_secs(5));
        let _ = Command::new("/bin/kill")
            .arg(command_pid.trim())
            .stderr(Stdio::null())
            .status();
    }
}

#[test]
fn stop_leaves_a_slot_in_use_and_says_how_many_are_booted() {
    let f = Fixture::new("stop");
    // A device someone made by hand, booted: stopped too.
    f.device("11111111-2222-3333-4444-555555555555", "Mine", "Booted");
    assert!(f.output(Some(2), &["device"]).status.success());
    let pid_file = f.file("pid");
    let script = format!("echo $$ > '{}'; exec sleep 60", pid_file.display());
    // Slot 1 is free again; this run takes it.
    let mut held = f.spawn(Some(2), &["run", "/bin/sh", "-c", &script]);
    wait_for(&pid_file);
    let status = text(&f.output(Some(2), &["status"]).stdout);
    assert!(
        status.contains("slot 1 (in use): sv-simulator-1-iOS-27-2"),
        "{status}"
    );
    assert!(status.contains("slot 2 (free): no device yet"), "{status}");
    assert!(status.contains("booted: 2 simulators"), "{status}");
    let out = f.output(Some(2), &["stop"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "stopped 1 simulator; still booted: 1\n");
    assert!(text(&out.stderr).contains("slot 1 is in use"));
    assert_eq!(
        f.devices(),
        ["Mine Shutdown", "sv-simulator-1-iOS-27-2 Booted"]
    );
    let pid = std::fs::read_to_string(&pid_file).unwrap();
    let _ = Command::new("/bin/kill").arg(pid.trim()).status();
    let _ = held.wait();
    let out = f.output(Some(2), &["stop"]);
    assert_eq!(text(&out.stdout), "stopped 1 simulator; still booted: 0\n");
}

/// Devices of sv2 --ios (sv2-ios-PID) go once their session has ended; a
/// device of this helper's on an older runtime goes when its slot gets one
/// on the newest.
#[test]
fn devices_left_behind_are_deleted() {
    let f = Fixture::new("old");
    let mut gone = Command::new("/usr/bin/true").spawn().unwrap();
    let dead = gone.id();
    gone.wait().unwrap();
    let alive = std::process::id();
    f.device(
        "AAAAAAAA-0000-0000-0000-000000000001",
        &format!("sv2-ios-{dead}"),
        "Booted",
    );
    f.device(
        "AAAAAAAA-0000-0000-0000-000000000002",
        &format!("sv2-ios-{alive}"),
        "Booted",
    );
    f.device(
        "AAAAAAAA-0000-0000-0000-000000000003",
        "sv-simulator-1-iOS-26-1",
        "Shutdown",
    );
    let out = f.output(Some(1), &["device"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        f.devices(),
        [
            "sv-simulator-1-iOS-27-2 Booted".to_string(),
            format!("sv2-ios-{alive} Booted"),
        ]
    );
    let err = text(&out.stderr);
    assert!(err.contains(&format!("deleted sv2-ios-{dead}")), "{err}");
}

#[test]
fn usage() {
    let f = Fixture::new("usage");
    let out = f.output(Some(1), &[]);
    assert_eq!(out.status.code(), Some(2));
    let out = f.output(Some(1), &["bogus"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).starts_with("Error: unknown command 'bogus' (crooked bandstand)"));
    let out = f.output(Some(1), &["run"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("(barefoot metronome)"));
    assert!(f.log().is_empty());
}

/// The helper's obelus (docs/OBELUS.md): one for each place, two lowercase
/// words, and none that sv2 or sv2-helper has.
#[test]
fn every_obelus_of_the_helper_is_its_own() {
    let mut found: Vec<String> = Vec::new();
    let mut fails = 0;
    for line in SIMULATOR_HELPER.lines() {
        if line.contains("fail \"") {
            fails += 1;
            // fail "MESSAGE" "OBELUS": the quoted words after `" "`.
            let parts: Vec<&str> = line.split('"').collect();
            let obelus = (2..parts.len())
                .rev()
                .find(|&i| parts[i - 1] == " ")
                .map(|i| parts[i].to_string());
            found.push(obelus.unwrap_or_else(|| panic!("no obelus in: {line}")));
        } else if let Some(at) = line.find("Error: ").filter(|_| !line.contains("($2)")) {
            let rest = &line[at..];
            let open = rest.rfind('(').unwrap();
            let close = rest.rfind(')').unwrap();
            found.push(rest[open + 1..close].to_string());
        }
    }
    // Each call of fail, and the one error printed without it.
    assert_eq!(fails + 1, found.len());
    assert!(found.len() >= 15, "{found:?}");
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut rust = String::new();
    let mut stack = vec![crates.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("sv_simulator.rs") {
                rust.push_str(&std::fs::read_to_string(&p).unwrap());
            }
        }
    }
    for (i, o) in found.iter().enumerate() {
        let words: Vec<&str> = o.split(' ').collect();
        assert!(
            words.len() == 2
                && words
                    .iter()
                    .all(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_lowercase())),
            "{o:?}"
        );
        assert!(!found[..i].contains(o), "{o} twice");
        assert!(!rust.contains(&format!("\"{o}\"")), "{o} is sv2's too");
    }
}

/// An agent of a profile with the simulator is told to take one through
/// sv-simulator, and not to make its own.
#[test]
fn the_agent_is_told_to_use_the_helper() {
    let told = super::IOS_TOLD;
    assert!(told.contains("sv-simulator run COMMAND"), "{told}");
    assert!(told.contains("$SV_SIMULATOR_UDID"));
    assert!(told.contains("do not use `xcrun simctl create`"));
    assert!(!told.contains("UDID=$(xcrun simctl create"));
}

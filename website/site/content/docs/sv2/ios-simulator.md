+++
title = "iOS simulator"
description = "Give an sv2 profile a headless iOS simulator and xcodebuild test with the sv2/default-ios policy, and understand what it grants."
weight = 80
+++

```bash
sv2 profile set ios --policy sv2/default-ios
sv2 -p ios claude
```

The simulator comes with the profile's policy, not with a flag: every session of a profile on `sv2/default-ios` can run an iOS simulator **inside the sandbox account**, without a window, and run `xcodebuild test` against it, UI tests included. The agent drives it with `xcrun simctl` and `iosef`, like any other tool. Nothing of it runs as you.

`sv2` makes no simulator when a session starts. A session gets one when it asks `sv-simulator`, which every session has on its `PATH`. The simulators belong to the profile's sandbox account: every session of the profile shares them, and they outlive the session that booted them. `sv2 herdr` works on such a profile, and its panes can use the simulator too.

## What the simulator policy grants

> **Warning:** the simulator loosens the sandbox for code running in it, in every session of the profile. Read this before you set the policy.

- **The simulator, and every app in it, runs as the sandbox account but outside the sandbox profile.** macOS starts them for the account; they are not children of the session, so the profile does not hold them. An app the agent builds and runs there is the agent's own code, free of the profile.
- **The account still holds it.** Your home directory stays closed to it by its permissions (mode 750 on current macOS), and so does everything else the sandbox account has no right to.
- **What the profile adds on top is lost for that code.** It can connect to this Mac's SSH port (where sshd still refuses the sandbox accounts), and read what any user of this Mac can read, such as `/Users/Shared` and `/Volumes`.
- **Every session of the profile, all the time.** Put the simulator in a profile of its own for iOS work. `sv2/default` and `sv2/default-ps` do not have it: under them the simulator's services are closed, and `xcrun simctl` fails.
- **An iOS app in a simulator is not confined the way it is on a phone.** It is an ordinary process of whoever runs the simulator. That is why the simulator runs in the sandbox account and not in yours.

`sv2 profile set` says this when you give a profile the simulator, and every session of the profile says it again before it starts.

### What `xcodebuild test` adds

`xcodebuild test` needs three more rules, in the component `sv2/component/xcode-tests`. Without any one of them it fails. Each opens something to every session of the profile:

- **It can keep the Mac awake.** xcodebuild holds a "prevent idle sleep" assertion while tests run, and stops with "Failed to prevent system sleep during UI testing" when it can't, unit tests too. So can any program in the session (`caffeinate`), for as long as it runs.
- **It can connect to launchd's socket directories in `/private/var/tmp`.** xcodebuild reaches the test runner through testmanagerd's socket there, in a directory with a random name, so the rule opens every `/private/var/tmp/com.apple.launchd.*` directory: testmanagerd's sockets and the simulator's web inspector's. Each of these directories belongs to one account and only it can open it, so in practice they are the sandbox account's own. The rest of `/private/var/tmp` stays closed.
- **It can reach Xcode's service hub.** xcodebuild starts Xcode's DTServiceHub, which asks two of Xcode's own services (`com.apple.dt.instruments.dtarbiter.xpc` and `com.apple.dt.instruments.dtsecurity.xpc`) to let it talk to the simulator. Without them the tests hang until xcodebuild gives up ("The test runner hung before establishing connection").

The component has a fourth rule, which `xcodebuild test` does not need. During a run, xcodebuild posts distributed notifications for Xcode's window (`IDETestProgressNotification`, `IDETestsDidCompleteNotification`). Refused, it carries on but prints "attempt to post distributed notification ... thwarted by sandboxing" and a backtrace for each. The rule allows posting them, which only quiets that: macOS's check names no notification, so the rule cannot either, but nothing is delivered, because the service that delivers them (distnoted) stays closed to every session.

A fifth rule, also not needed, lets xcodebuild read LaunchServices' database of file types (the sandbox account's own, read-only). Without it, each run prints two `DVTAssertions` warnings that a property list "does not conform" to `com.apple.property-list`, and "is missing modelName" for the Mac and the simulator.

`sv2/default` and `sv2/default-ps` have none of these rules.

`sv2/default-ios` is `sv2/default` with the components `sv2/component/simulator` and `sv2/component/xcode-tests`. A policy of your own gets the simulator by including the first, and `xcodebuild test` by including both. See [Policies](@/docs/sv2/policies.md).

## Requirements

- Xcode with an iOS simulator runtime. Without it a session of the profile still starts, with a warning.
- `iosef`, which taps and reads the screen. It is installed in the sandbox home with `uv tool install iosef` the first time a session of the profile starts. `uv` comes from Homebrew, and `sv2` installs it when it is missing. Without Homebrew there is no `uv`, and a session of the profile starts with a warning and without `iosef` (see [Without Homebrew](@/docs/sv2/troubleshooting.md#without-homebrew)). Profiles on other policies get neither.

## Sharing the simulators: `sv-simulator`

A simulator serves one user at a time: a UI test taps through the app on the device's one screen, so two test runs on one device break each other, and each booted simulator takes about 2 GB of memory. So a profile has a number of slots, **one by default**, each with a device of its own, and `sv-simulator` hands them out:

```bash
sv-simulator run COMMAND [ARGS...]   # take a free slot, run COMMAND on its device
sv-simulator device                  # boot a device and print its identifier
sv-simulator status                  # the slots, their devices, what is booted
sv-simulator stop                    # shut down every simulator not in use
```

`sv-simulator run` takes a free slot, waiting while every one is taken, finds or creates the slot's device (the newest iPhone on the newest iOS runtime, named `sv-simulator-SLOT-RUNTIME`), boots it if it is not booted, and runs COMMAND with the device's identifier in `$SV_SIMULATOR_UDID`. The slot is free again when COMMAND ends, however it ends: the lock belongs to the `sv-simulator` process, and macOS lets go of it when the process exits, killed or not.

With the default of one slot, two sessions that run tests at the same time run them one after the other on the same device. To let a profile use more devices at once:

```bash
sv2 profile set ios --simulators=2      # also: sv2 profile add NAME --simulators=N
```

Sessions started from then on have the new limit (from 1 to 16).

- **The lock is advisory.** A command run without `sv-simulator` (`xcrun simctl boot`, `xcodebuild test` on a device of its own) skips the queue. The agent's prompt tells it to use `sv-simulator`; tell your own scripts. It bounds memory and keeps tests from colliding; it is not a security control.
- **Devices are kept.** A slot's device is reused by the next run, booted or not, so only the first run waits for a boot (about a minute). When a newer iOS runtime is installed, the slot gets a device on it, and its old device is deleted.
- **Simulators stay booted** until something stops them: `sv-simulator stop` in a session, or from the host `sv2 -p ios shell sv-simulator stop`. It leaves alone a simulator whose slot is in use. Nothing shuts them down when the last session of the profile ends: a session cannot see the others (the process list is closed to it), and a `herdr` server outlives the session that started it.
- Accessibility is turned on in a device before its first boot, so `iosef describe` works the first time, without restarting a service of the simulator's.
- Devices named `sv2-ios-PID`, which `sv2 --ios` made and left behind when a session was killed, are deleted the next time `sv-simulator` runs, unless their session still runs.
- In a session of a profile without the simulator, `sv-simulator` says so, and which command gives the profile access.

## Simulators per test run: `--test-simulators`

One `xcodebuild test` run with parallel testing on (a scheme's test plan or testable set to "Execute in parallel") clones its destination and runs the tests on the clones: up to 5 of them on a Mac with 10 or more cores, by Xcode's own table, each a booted simulator. `sv-simulator` does not see the clones, so its limit does not bound them. To bound them, give the profile a limit:

```bash
sv2 profile set ios --test-simulators=1        # no clones: tests run one after another on the device
sv2 profile set ios --test-simulators=2        # at most 2 clones per run
sv2 profile set ios --test-simulators=default  # Xcode decides again
```

`profile add` takes it too. Each session of the profile starts by writing the limit into the sandbox account's Xcode preferences (`IDEMaxParallelTestingSimulators` in `com.apple.dt.Xcode`), which `xcodebuild` reads whatever command line a script gives it, so project scripts need no change. Without the setting, which is the default, the session deletes that preference and Xcode's behavior is its own. Sessions started from then on have the new value (from 1 to 16); a session that runs already is changed when the next one starts, since they share the account.

**How the two limits combine.** `--simulators` is how many test runs (and other commands) get a device at once through `sv-simulator`; `--test-simulators` is how many simulators each of those runs may boot. At most `--simulators` × `--test-simulators` simulators run for the profile's tests at once, about 2 GB each: the defaults (1 slot, Xcode's own number) allow up to 5 on a Mac with 10 or more cores. With `--test-simulators=1` a run uses only its slot's device, so the slots alone bound the simulators.

**A session can override it.** It is a limit on resources, not a security control: `xcodebuild test -parallel-testing-worker-count N` on the command line runs N clones whatever the preference says, and a session can change its own preferences until the next session sets them again. (`-parallel-testing-enabled YES` and `-maximum-parallel-testing-workers N` do not raise it; `-parallel-testing-enabled NO` turns cloning off.) The agent's prompt asks it to leave the limit alone.

## Using it

An agent whose definition has a `system_prompt` (claude, pi, muse) is told how to use the simulator through `sv-simulator`. For other agents, and for you in `sv2 -p ios shell`:

```bash
sv-simulator run sh -c '
  xcrun simctl install "$SV_SIMULATOR_UDID" build/My.app
  xcrun simctl launch "$SV_SIMULATOR_UDID" com.example.my
  iosef describe --device "$SV_SIMULATOR_UDID"        # what is on the screen
  iosef tap --device "$SV_SIMULATOR_UDID" --name "Sign In"
  xcrun simctl io "$SV_SIMULATOR_UDID" screenshot screen.png'
```

To run an app's tests, unit and UI, on the slot's device:

```bash
sv-simulator run sh -c 'xcodebuild test -project My.xcodeproj -scheme My \
    -destination "id=$SV_SIMULATOR_UDID"'
```

## Things to know

- There is no window to watch. A screenshot saved in the workspace is how you see the screen.
- `iosef view` does not work without a window; `simctl io ... screenshot` does.
- A booted simulator takes about 2 GB of memory and a few hundred processes, and its files stay in the sandbox home until it is deleted. Several booted at once can run a Mac out of memory: keep the limit low.
- A simulator a session made itself, without `sv-simulator`, stays until something deletes it: `xcrun simctl list devices` in a session of the profile shows them, and `xcrun simctl delete UDID` removes one.

## Upgrading from `--ios`

`sv2 --ios` is gone: it fails, and names the command that gives the profile the simulator (`sv2 profile set NAME --policy sv2/default-ios`). `$SV_IOS_SIMULATOR_UDID` is no longer set: `sv-simulator run` sets `$SV_SIMULATOR_UDID` for its command. The `sv2-ios-PID` devices `--ios` left behind are deleted by `sv-simulator`.

`sv2/component/ios` is kept, and grants nothing. A policy of your own that includes it (one `sv2 policy new` made with "iOS simulator: yes") still loads, without the simulator; `sv2` and `sv2 doctor` say so, and what to change: include `sv2/component/simulator` in its place, then `sv2 profile set NAME --policy YOURS`.

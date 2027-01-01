+++
title = "iOS simulator"
description = "Give an sv2 profile a headless iOS simulator and xcodebuild test with the sv2/default-ios policy, and understand what it grants."
weight = 80
+++

An agent can build an iOS app, run it in a simulator, tap through it and run its tests. The simulator has no window. It runs in the sandbox's account, not yours.

## What the simulator policy grants

> **Warning:** Code that an agent runs in the simulator escapes the sandbox rules. An agent can write an app to do this on purpose. Use a separate profile for iOS work, so that your other projects keep their full protection.

The simulator runs as the sandbox's macOS account, but macOS starts it outside the sandbox rules. An app running in it:

- **still can't** read your home folder, or anything else the sandbox's account has no permission for;
- **can** read what every user of this Mac can read, such as `/Users/Shared` and external disks in `/Volumes`;
- **can** see the command lines of every user's processes, which the [default policy hides](@/docs/sv2/process-list.md);
- **can** connect to this Mac's SSH port, though the sandbox's account still can't log in.

An app in a simulator isn't confined as it would be on an iPhone. This applies to every session of the profile, whether or not the session uses the simulator.

To let `xcodebuild test` work, the policy also lets sessions keep your Mac awake, connect to Xcode's testing services and read file type information.

## Set it up

You need Xcode with an iOS simulator runtime, and [Homebrew](https://brew.sh).

```bash
sv2 profile add ios --policy sv2/default-ios
sv2 -p ios claude
```

The first session installs `iosef`, which the agent uses to read the screen and tap. Without Homebrew, sessions still start, but [without `iosef`](@/docs/sv2/troubleshooting.md#without-homebrew).

## Use the simulator

Claude, pi and Muse are told how to use the simulator. For other agents, describe these commands in your prompt or in the project's `AGENTS.md`.

`sv-simulator run` starts a simulator and runs a command with the simulator's ID in `$SV_SIMULATOR_UDID`. To run an app's tests:

```bash
sv-simulator run sh -c 'xcodebuild test -project My.xcodeproj -scheme My \
    -destination "id=$SV_SIMULATOR_UDID"'
```

To install an app and use it:

```bash
sv-simulator run sh -c '
  xcrun simctl install "$SV_SIMULATOR_UDID" build/My.app
  xcrun simctl launch "$SV_SIMULATOR_UDID" com.example.my
  iosef describe --device "$SV_SIMULATOR_UDID"        # what is on the screen
  iosef tap --device "$SV_SIMULATOR_UDID" --name "Sign In"
  xcrun simctl io "$SV_SIMULATOR_UDID" screenshot screen.png'
```

To see the screen yourself, have the agent save a screenshot in the workspace. `iosef view` doesn't work, because there's no window.

The first run takes about a minute, while the simulator boots. Later runs reuse it.

## Limit memory use

Each running simulator takes about 2 GB of memory, and several can run your Mac out of memory. Simulators keep running after a session ends. To stop them:

```bash
sv2 -p ios shell sv-simulator stop     # stops any that aren't in use
```

In a session, run `sv-simulator stop`. `sv-simulator status` shows what's running.

Two settings limit how many run at once. Each takes a number from 1 to 16 and applies to new sessions.

| Setting | What it limits | Default |
|---|---|---|
| `--simulators=N` | How many `sv-simulator run` commands can work at the same time, each on its own simulator. Others wait their turn. | 1 |
| `--test-simulators=N` | How many simulators one `xcodebuild test` run can use. | Xcode decides |

```bash
sv2 profile set ios --simulators=2
sv2 profile set ios --test-simulators=1
```

Multiply the two to get the most simulators that tests can run at once. With the defaults, that can be up to 5 on a Mac with 10 or more cores.

These limits prevent accidents. An agent can get around them, for example by running `xcrun simctl boot` itself or passing `-parallel-testing-worker-count` to `xcodebuild`.

### Simulators per test run: `--test-simulators`

When a project runs tests in parallel, Xcode makes copies of the simulator and boots them all. `--test-simulators=1` stops that, and tests run one after another. `--test-simulators=default` lets Xcode decide again. You don't need to change your project.

### Delete old simulators

`sv-simulator` deletes its own simulator when you install a newer iOS runtime. If an agent made one without `sv-simulator`, delete it in a session:

```bash
xcrun simctl list devices
xcrun simctl delete UDID
```

## Use the simulator in your own policy

Include these in your [policy](@/docs/sv2/policies.md). The second is needed only for `xcodebuild test`.

```scheme
(include "sv2/default")
(include "sv2/component/simulator")
(include "sv2/component/xcode-tests")
```

## Upgrading from `--ios`

`sv2 --ios` no longer works. Set the policy on the profile with `sv2 profile set NAME --policy sv2/default-ios`.

- In scripts, run commands with `sv-simulator run`, and use `$SV_SIMULATOR_UDID` in place of `$SV_IOS_SIMULATOR_UDID`.
- In your own policies, replace `sv2/component/ios` with `sv2/component/simulator`, then set the policy again. The old name no longer allows anything.

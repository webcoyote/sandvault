+++
title = "iOS simulator"
description = "Give an sv2 profile a headless iOS simulator with the sv2/default-ios policy, and understand what it grants."
weight = 80
+++

```bash
sv2 profile set ios --policy sv2/default-ios
sv2 -p ios claude
```

The simulator comes with the profile's policy, not with a flag: every session of a profile on `sv2/default-ios` can run an iOS simulator **inside the sandbox account**, without a window. The agent drives it with `xcrun simctl` and `iosef`, like any other tool. Nothing of it runs as you.

`sv2` makes no simulator when a session starts. The session creates one, boots it (30 to 90 seconds) and deletes it when it is done, or uses one that is already booted. The simulators belong to the profile: every session of it sees the same ones, and they outlive the session that made them. `sv2 herdr` works on such a profile, and its panes can use the simulator too.

## What the simulator policy grants

> **Warning:** the simulator loosens the sandbox for code running in it, in every session of the profile. Read this before you set the policy.

- **The simulator, and every app in it, runs as the sandbox account but outside the sandbox profile.** macOS starts them for the account; they are not children of the session, so the profile does not hold them. An app the agent builds and runs there is the agent's own code, free of the profile.
- **The account still holds it.** Your home directory stays closed to it by its permissions (mode 750 on current macOS), and so does everything else the sandbox account has no right to.
- **What the profile adds on top is lost for that code.** It can connect to this Mac's SSH port (where sshd still refuses the sandbox accounts), and read what any user of this Mac can read, such as `/Users/Shared` and `/Volumes`.
- **Every session of the profile, all the time.** Put the simulator in a profile of its own for iOS work. `sv2/default` and `sv2/default-ps` do not have it: under them the simulator's services are closed, and `xcrun simctl` fails.
- **An iOS app in a simulator is not confined the way it is on a phone.** It is an ordinary process of whoever runs the simulator. That is why the simulator runs in the sandbox account and not in yours.

`sv2 profile set` says this when you give a profile the simulator, and every session of the profile says it again before it starts.

`sv2/default-ios` is `sv2/default` with the component `sv2/component/simulator`. A policy of your own gets the simulator by including that component. See [Policies](@/docs/sv2/policies.md).

## Requirements

- Xcode with an iOS simulator runtime. Without it a session of the profile still starts, with a warning.
- `iosef`, which taps and reads the screen. It is installed in the sandbox home with `uv tool install iosef` the first time a session of the profile starts. `uv` comes from Homebrew, and `sv2` installs it when it is missing. Profiles on other policies get neither.

## Using it

An agent whose definition has a `system_prompt` (claude, pi, muse) is told how to use the simulator. For other agents, and for you in `sv2 -p ios shell`:

```bash
xcrun simctl list devices booted                           # one already booted?
UDID=$(xcrun simctl create my-iphone com.apple.CoreSimulator.SimDeviceType.iPhone-17 \
    com.apple.CoreSimulator.SimRuntime.iOS-27-2)            # see: xcrun simctl list
xcrun simctl boot "$UDID"; xcrun simctl bootstatus "$UDID" -b
xcrun simctl install "$UDID" build/My.app
xcrun simctl launch "$UDID" com.example.my
iosef describe --device "$UDID"                            # what is on the screen
iosef tap --device "$UDID" --name "Sign In"
xcrun simctl io "$UDID" screenshot screen.png
xcrun simctl shutdown "$UDID"; xcrun simctl delete "$UDID" # when done
```

## Things to know

- There is no window to watch. A screenshot saved in the workspace is how you see the screen.
- `iosef view` does not work without a window; `simctl io ... screenshot` does.
- A booted simulator takes about 2 GB of memory and a few hundred processes, and its files stay in the sandbox home until it is deleted. Several booted at once can run a Mac out of memory: share one between sessions.
- A simulator a session did not delete stays until something deletes it: `xcrun simctl list devices` in a session of the profile shows them, and `xcrun simctl delete UDID` removes one.

## Upgrading from `--ios`

`sv2 --ios` is gone: it fails, and names the command that gives the profile the simulator (`sv2 profile set NAME --policy sv2/default-ios`). `$SV_IOS_SIMULATOR_UDID` is no longer set.

`sv2/component/ios` is kept, and grants nothing. A policy of your own that includes it (one `sv2 policy new` made with "iOS simulator: yes") still loads, without the simulator; `sv2` and `sv2 doctor` say so, and what to change: include `sv2/component/simulator` in its place, then `sv2 profile set NAME --policy YOURS`.

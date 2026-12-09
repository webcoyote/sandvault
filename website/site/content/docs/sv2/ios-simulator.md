+++
title = "iOS simulator"
description = "Give an sv2 session its own headless iOS simulator, and understand what --ios grants."
weight = 80
+++

```bash
sv2 --ios claude
```

The session gets an iOS simulator of its own, running **inside the sandbox account**, without a window. The agent drives it with `xcrun simctl` and `iosef`, like any other tool. Nothing of it runs as you.

`sv2` creates the simulator when the session starts (the newest iPhone of the newest iOS runtime), names it in `$SV_IOS_SIMULATOR_UDID`, and shuts it down and deletes it when the session ends. It boots while the session is already running, in 30 to 90 seconds.

## What `--ios` grants

> **Warning:** `--ios` loosens the sandbox for code running in the simulator. Read this before you use it.

- **The simulator, and every app in it, runs as the sandbox account but outside the sandbox profile.** macOS starts them for the account; they are not children of the session, so the profile does not hold them. An app the agent builds and runs there is the agent's own code, free of the profile.
- **The account still holds it.** Your home directory stays closed to it by its permissions (mode 750 on current macOS), and so does everything else the sandbox account has no right to.
- **What the profile adds on top is lost for that code.** It can connect to this Mac's SSH port (where sshd still refuses the sandbox accounts), and read what any user of this Mac can read, such as `/Users/Shared` and `/Volumes`.
- **Only a session started with `--ios`.** Without the option, the simulator's services are closed to a session, and `xcrun simctl` fails.
- **An iOS app in a simulator is not confined the way it is on a phone.** It is an ordinary process of whoever runs the simulator. That is why the simulator runs in the sandbox account and not in yours.

`--ios` needs a profile whose policy includes `sv2/component/ios`; `sv2/default` does. See [Policies](@/docs/sv2/policies.md).

## Requirements

- Xcode with an iOS simulator runtime.
- `iosef`, which taps and reads the screen. It is installed in the sandbox home with `uv tool install iosef` the first time. `uv` comes from Homebrew, and `sv2` installs it when it is missing.

## Using it

An agent whose definition has a `system_prompt` (claude, pi, muse) is told how to use the simulator. For other agents, and for you in `sv2 --ios shell`:

```bash
xcrun simctl bootstatus "$SV_IOS_SIMULATOR_UDID" -b        # wait for the boot
xcrun simctl install "$SV_IOS_SIMULATOR_UDID" build/My.app
xcrun simctl launch "$SV_IOS_SIMULATOR_UDID" com.example.my
iosef describe --device "$SV_IOS_SIMULATOR_UDID"           # what is on the screen
iosef tap --device "$SV_IOS_SIMULATOR_UDID" --name "Sign In"
xcrun simctl io "$SV_IOS_SIMULATOR_UDID" screenshot screen.png
```

## Things to know

- There is no window to watch. A screenshot saved in the workspace is how you see the screen.
- `iosef view` does not work without a window; `simctl io ... screenshot` does.
- A simulator takes about 2 GB in the sandbox home while it exists, and a few hundred processes while it runs.
- If a session is killed before its simulator is deleted, the next `sv2 --ios` in that profile deletes it.
- `sv2 herdr` refuses `--ios`, because herdr's panes outlive the session and the simulator does not.

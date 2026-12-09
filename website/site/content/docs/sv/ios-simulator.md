+++
title = "iOS Simulator"
description = "Let sandboxed agents test iOS apps through an HTTP bridge to a per-session iOS Simulator on the host."
weight = 90
+++

SandVault can expose the iOS Simulator to sandboxed AI agents for app testing. The simulator runs on the host, because it is a GUI app and cannot run inside the sandbox. An HTTP bridge on localhost translates requests from the sandbox into `xcrun simctl` and [`iosef`](https://github.com/riwsky/iosef) commands.

## Requirements

- Xcode with at least one iOS runtime installed (Xcode → Settings → Platforms).
- Homebrew. It is used to install `uv`, which installs `iosef`. SandVault installs both automatically on first use.

## Start a session with a simulator

```bash
sv --ios claude
sv --ios shell
```

The simulator boots headless by default. Add `--ios-gui` (`-I`) to also show the Simulator.app window, which is useful for debugging or watching what an agent does:

```bash
sv --ios-gui shell
```

Simulator.app is left running when the session exits, so other simulators (yours or other tools') aren't disrupted.

## Drive the simulator from the sandbox

Inside the sandbox, `SV_IOS_SIMULATOR_ENDPOINT` points at the HTTP bridge, for example `http://127.0.0.1:52861`.

Every request must carry the session's token, which is in `SV_IOS_BRIDGE_TOKEN`: send it as `Authorization: Bearer $SV_IOS_BRIDGE_TOKEN`, or append `?token=$SV_IOS_BRIDGE_TOKEN` to the URL. Without it the bridge answers `403 Forbidden`.

`sv` returns as soon as the bridge is listening, but the simulator takes a while to finish booting. Poll `/ready` until it succeeds before sending other requests; until then, other endpoints return `503 Service Unavailable`.

```bash
AUTH="Authorization: Bearer $SV_IOS_BRIDGE_TOKEN"

# Check whether the simulator is ready
curl -H "$AUTH" $SV_IOS_SIMULATOR_ENDPOINT/ready

# Read the accessibility tree
curl -H "$AUTH" $SV_IOS_SIMULATOR_ENDPOINT/describe

# Tap a button by accessibility name
curl -X POST -H "$AUTH" -H 'Content-Type: application/json' \
  -d '{"name":"Sign In"}' \
  $SV_IOS_SIMULATOR_ENDPOINT/tap

# Launch an app by bundle id
curl -X POST -H "$AUTH" -H 'Content-Type: application/json' \
  -d '{"bundle_id":"com.apple.Preferences"}' \
  $SV_IOS_SIMULATOR_ENDPOINT/launch

# Take a screenshot; the reply is the path of the saved image
curl -H "$AUTH" $SV_IOS_SIMULATOR_ENDPOINT/view          # in points (small)
curl -H "$AUTH" $SV_IOS_SIMULATOR_ENDPOINT/view_pixels   # in native pixels, PNG
```

The accessibility tree from `/describe` is the most reliable source of tap positions.

### Full endpoint list

See [`guest/home/bin/prompts/ios-simulator.md`](https://github.com/webcoyote/sandvault/blob/main/guest/home/bin/prompts/ios-simulator.md) for every endpoint. This file is automatically included in your agent's prompt when you use `--ios` or `--ios-gui`. For a runnable example, see [`tests/sv1/ios-simulator/scripts/tests`](https://github.com/webcoyote/sandvault/tree/main/tests/sv1/ios-simulator/scripts/tests).

## Muse Code

`sv --ios muse` boots the simulator, but Muse Code is not told the bridge exists. It is the one agent with no way to inject a system prompt. `SV_IOS_SIMULATOR_ENDPOINT` is still set in its environment, so mention it in your prompt or in the project's `AGENTS.md`.

## herdr

`--ios` is refused with `sv herdr`. See [herdr & agentsview](@/docs/sv/integrations.md#run-many-agents-with-herdr).

## How it works

- Each `--ios` session creates and boots a fresh scratch simulator on the host, named `sandvault-<session-id>`, and deletes it on exit. Parallel sessions each get their own.
- A Python HTTP bridge (`helpers/sv-ios-bridge`) listens on a dynamic localhost port and fronts a whitelisted set of `iosef` and `xcrun simctl` subcommands.
- `.app` bundles passed to `/install` must live in the profile's shared folder (`/Users/Shared/sv-$USER`, or `/Users/Shared/sv-$USER-<name>` for another profile). The bridge rejects paths outside it.
- Each session gets its own token, so only that session can drive its simulator.
- All subprocess calls use explicit argument lists, not shells.
- Real devices are not supported; `simctl` and `iosef` target simulators only.

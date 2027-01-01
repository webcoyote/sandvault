+++
title = "iOS Simulator"
description = "Let an agent in the sandbox test iOS apps in a simulator, and understand the risk."
weight = 90
+++

An agent can install, run and tap through an iOS app in a simulator.

> **Warning:** The simulator runs in **your account**, outside the sandbox. An app in a simulator isn't confined as it would be on an iPhone, so an app that an agent builds can do what other programs in your account can. Use `--ios` only if you trust the agent's code that far. With [`sv2`](@/docs/sv2/ios-simulator.md), the simulator runs in the sandbox's account instead.

```bash
sv --ios claude          # no window
sv --ios-gui claude      # show the simulator's window
```

You need:

- Xcode with an iOS runtime (Xcode → Settings → Platforms);
- Homebrew, which `sv` uses to install the other tools it needs.

Each session gets a new simulator, which is deleted when the session ends. If you use `--ios-gui`, the Simulator app stays open afterwards. Real devices aren't supported.

## Drive the simulator from the sandbox

Agents other than Muse Code are told how to do this, so you need this section only for your own scripts.

The sandbox controls the simulator by sending HTTP requests to the address in `SV_IOS_SIMULATOR_ENDPOINT`. Each request needs the session's token:

```bash
AUTH="Authorization: Bearer $SV_IOS_BRIDGE_TOKEN"

# Wait until the simulator has started
until curl -sf -H "$AUTH" $SV_IOS_SIMULATOR_ENDPOINT/ready; do sleep 2; done

# Install an app and launch it
curl -X POST -H "$AUTH" -H 'Content-Type: application/json' \
  -d "{\"app_path\":\"$SHARED_WORKSPACE/build/My.app\"}" \
  $SV_IOS_SIMULATOR_ENDPOINT/install
curl -X POST -H "$AUTH" -H 'Content-Type: application/json' \
  -d '{"bundle_id":"com.example.my"}' \
  $SV_IOS_SIMULATOR_ENDPOINT/launch

# See what's on the screen, then tap a button
curl -H "$AUTH" $SV_IOS_SIMULATOR_ENDPOINT/describe
curl -X POST -H "$AUTH" -H 'Content-Type: application/json' \
  -d '{"name":"Sign In"}' \
  $SV_IOS_SIMULATOR_ENDPOINT/tap

# Take a screenshot; the reply is the image's path
curl -H "$AUTH" $SV_IOS_SIMULATOR_ENDPOINT/view
```

Use `/describe` to find things to tap. It's more reliable than a screenshot.

An app you install must be in the profile's shared folder.

### Full endpoint list

| Request | What it does | Parameters |
|---|---|---|
| `GET /ready` | Says `OK` when the simulator is ready | |
| `GET /describe` | Lists what's on the screen | `?x=&y=&depth=`, optional |
| `POST /tap` | Taps an element or a point | `{"name":"..."}`, `{"identifier":"..."}`, `{"role":"..."}` or `{"x":N,"y":N}` |
| `POST /type` | Types into the current field | `{"text":"..."}` |
| `POST /swipe` | Swipes | `{"from_x":N,"from_y":N,"to_x":N,"to_y":N}` |
| `GET /view` | Takes a small screenshot | |
| `GET /view_pixels` | Takes a full-size screenshot | |
| `POST /install` | Installs an app | `{"app_path":"..."}` |
| `POST /uninstall` | Removes an app | `{"bundle_id":"..."}` |
| `POST /launch` | Starts an app | `{"bundle_id":"..."}` |
| `POST /terminate` | Stops an app | `{"bundle_id":"..."}` |
| `POST /openurl` | Opens a link | `{"url":"..."}` |
| `GET /log` | Shows recent log messages | `?last=30s`, optional |

Add `?format=json` to get a reply as JSON. You can send the token as `?token=...` instead of in a header.

| Error | Meaning |
|---|---|
| `403 Forbidden` | The token is missing or wrong. |
| `503 Service Unavailable` | The simulator is still starting. |

## Muse Code

`sv --ios muse` starts the simulator, but can't tell Muse Code about it. Describe the requests above in your prompt or in the project's `AGENTS.md`.

## herdr

You can't use `--ios` with [`sv herdr`](@/docs/sv/integrations.md#run-many-agents-with-herdr).

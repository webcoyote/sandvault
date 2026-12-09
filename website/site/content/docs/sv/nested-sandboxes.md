+++
title = "Nested sandboxes & GUI apps"
description = "Run swift, xcodebuild, and other self-sandboxing tools inside SandVault, understand the -x / --no-sandbox trade-offs, and why GUI apps cannot run."
weight = 110
+++

## Why some tools fail in the sandbox

Besides running in a separate macOS user account, SandVault runs applications under macOS `sandbox-exec`, which further limits what they can reach.

Some applications, like `swift`, already run inside their own sandbox. macOS does not support nested (recursive) sandboxes, so these applications fail inside sandvault. There are two ways around this.

## Option 1: turn off the tool's own sandbox

Inside SandVault, `SV_SESSION_ID` is set (by sv2 too). Build scripts can check it and disable the tool's sandbox only when running there.

### swift

```bash
ARGS=()

# Disable sandboxing when running inside sandvault to avoid nested sandbox-exec
if [[ -n "${SV_SESSION_ID:-}" ]]; then
    ARGS+=(--disable-sandbox)
fi

swift build "${ARGS[@]}" "$@"
```

### xcodebuild

`xcodebuild` runs `swift`, so it needs the same treatment:

```bash
ARGS=()

# Disable sandboxing when running inside sandvault to avoid nested sandbox-exec
if [[ -n "${SV_SESSION_ID:-}" ]]; then
    export SWIFTPM_DISABLE_SANDBOX=1
    export SWIFT_BUILD_USE_SANDBOX=0
    ARGS+=("-IDEPackageSupportDisableManifestSandbox=1")
    ARGS+=("-IDEPackageSupportDisablePackageSandbox=1")
    # shellcheck disable=SC2016 # Expressions don't expand in single quotes # that is intentional
    ARGS+=('OTHER_SWIFT_FLAGS=$(inherited) -disable-sandbox')
fi

xcodebuild \
    build \
    "${ARGS[@]}" \
    ...
```

## Option 2: run without sandbox-exec (-x)

If a tool can't turn off its own sandbox, run SandVault without `sandbox-exec` using `-x` / `--no-sandbox`. The app still runs as the sandbox user.

```bash
sv -x           claude
sv --no-sandbox codex
sv --no-sandbox shell $HOME/projects/my-app -- xcodebuild ...
```

> **Warning:** Disabling `sandbox-exec` removes part of the defense in depth:
>
> - No protection against reading or writing removable drives (`/Volumes/...`).
> - No protection against writing files that have `o+w` (`0002`, world-writable) permissions.

`sv herdr` refuses `--no-sandbox`; see [herdr & agentsview](@/docs/sv/integrations.md#the-herdr-server-outlives-the-session).

### Find world-writable files

Before relying on `-x`, check which files on your Mac are world-writable. Run this from your own account, not inside SandVault:

```bash
find / \
     -path "/Users/sandvault-$USER" -prune \
  -o -path "/Users/Shared/sv-$USER" -prune \
  -o -perm -o=w -print 2>/dev/null
```

## GUI applications

GUI applications (for example, browsers or Claude Desktop) cannot run in the sandbox account. macOS security limitations prevent it.

The issue appears to be that an application cannot report to a WindowServer owned by a different user. Old internet posts suggest workarounds with `sudo su`, `sudo launchctl asuser`, and `sudo launchctl bsexec`, but Apple's later macOS security improvements have likely closed those doors.

If you find a way that works, please [send a pull request](https://github.com/webcoyote/sandvault).

For web and app testing, SandVault instead offers a [headless browser](@/docs/sv/browser.md) and an [iOS Simulator bridge](@/docs/sv/ios-simulator.md), where the simulator runs on the host.

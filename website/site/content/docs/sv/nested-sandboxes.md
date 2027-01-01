+++
title = "Nested sandboxes & GUI apps"
description = "Run swift, xcodebuild and other tools that have their own sandbox, and understand the risks of --no-sandbox."
weight = 110
+++

Some tools, such as `swift`, run parts of their work in a sandbox of their own. macOS doesn't allow one sandbox inside another, so these tools fail in SandVault. Turn off the tool's own sandbox if you can (option 1). Turning off SandVault's (option 2) leaves you with less protection.

## Option 1: turn off the tool's own sandbox

`SV_SESSION_ID` is set in every session, so a build script can turn off the tool's sandbox only when it runs in SandVault.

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

> **Warning:** With `-x`, an agent can read and change files on your external and network drives, and any file on your Mac that every user may write. Only the separate account still protects you. Disconnect drives you care about first.

```bash
sv -x claude
sv -x shell /Users/Shared/sv-$USER/repos/my-app -- xcodebuild ...
```

You can't use it with [`sv herdr`](@/docs/sv/integrations.md#the-herdr-server-outlives-the-session).

### Find world-writable files

To see which files an agent could change with `-x`, run this in your own account:

```bash
find / \
     -path "/Users/sandvault-$USER" -prune \
  -o -path "/Users/Shared/sv-$USER" -prune \
  -o -perm -o=w -print 2>/dev/null
```

## GUI applications

Apps with windows, such as browsers and Claude Desktop, can't run in the sandbox. macOS doesn't let another account's apps show windows on your screen.

To test web pages and apps, use the [headless browser](@/docs/sv/browser.md) or the [iOS Simulator](@/docs/sv/ios-simulator.md).

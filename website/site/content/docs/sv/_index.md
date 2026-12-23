+++
title = "SandVault sv"
description = "Documentation for sv, SandVault's original tool, which gets security fixes. sv runs AI agents and shell commands in a sandboxed macOS user account."
sort_by = "weight"
template = "docs-section.html"
page_template = "docs-page.html"
weight = 2
+++

`sv` runs shell commands and AI agents in a limited macOS user account, as an alternative to running them in a virtual machine. It can also give sandboxed agents a headless browser and the iOS Simulator for testing web and iOS apps.

## Features

- **Built-in agents:** Claude Code, OpenAI Codex, OpenCode, Google Gemini, pi and Muse Code, plus the [herdr](https://herdr.dev) agent multiplexer.
- **Web and iOS testing:** sandboxed access to Chrome or Lightpanda, and to the iOS Simulator.
- **No VM:** switching to the sandbox account is instant.
- **No password after setup:** switching accounts doesn't ask for one.
- **Shared workspace:** you and the sandbox can both use `/Users/Shared/sv-$USER`.
- **Two layers of isolation:** a limited user account, plus `sandbox-exec`.
- **Clean uninstall:** `sv uninstall` removes everything it set up.

## Moving from sv to sv2

`sv2` replaces `sv` on Macs with Apple silicon. `sv` gets security fixes, and stays the tool to use on an Intel Mac.

`sv2` ships in the same Homebrew package. To move an `sv` sandbox to it:

```bash
brew upgrade sandvault            # sv and sv2
sv2 host install                  # asks for your password, once
sv2 profile migrate --dry-run     # shows what would move
sv2 profile migrate               # /Users/Shared/sv-$USER -> the sv2 profile "default"
```

`sv` stays installed and works as before, and you can move back. On a Mac with Apple silicon, `sv` shows a notice about `sv2` once a month; see [Hide the sv2 notice](@/docs/sv/usage.md#hide-the-sv2-notice). See [Migrating from sv](@/docs/sv2/migrating-from-sv.md) for what carries over, and the [sv2 documentation](@/docs/sv2/_index.md).

## Quick start

```bash
brew install sandvault
sv claude     # run Claude Code in the sandbox
sv shell      # open a shell in the sandbox
```

> **Tip:** Some common questions, such as using your own editor or how agent logins work, are answered in the [sv2 FAQ](@/docs/sv2/faq.md). The ideas are the same for `sv`, but its paths and commands differ.

## Why SandVault?

After trying Docker containers, Podman, `sandbox-exec`, and virtualization, SandVault's author wanted something that:

- Works natively on macOS without virtualization overhead.
- Provides meaningful isolation without too much complexity.
- Lets agents run in their "no prompts" modes safely:
  - Claude Code with `--dangerously-skip-permissions`
  - OpenAI Codex with `--dangerously-bypass-approvals-and-sandbox`
  - OpenCode with `OPENCODE_PERMISSION='{"*":"allow"}'`
  - Google Gemini with `--yolo`
  - pi with `--approve` to trust project-local files (pi needs no permission bypass)
  - Muse Code with `--yolo`, which disables both its approval prompts and its own sandbox. SandVault is already the sandbox, and Muse's nested one defaults to proxy-only network and workspace-only writes.
- Runs herdr unmodified (it is a multiplexer, not an agent).
- Automates Chrome for web testing via the Chrome DevTools Protocol.
- Automates the iOS Simulator for app testing via `xcrun simctl` and `iosef`.
- Keeps a clean separation between trusted and untrusted code.

SandVault uses macOS's Unix heritage and its user account system to build a simple but effective sandbox.

## Documentation

**Getting started**

- [Install](@/docs/sv/install.md): Homebrew, git, non-admin setup, and maintenance commands
- [Quick start](@/docs/sv/quick-start.md): run each agent or a shell
- [Usage](@/docs/sv/usage.md): agent arguments, one-off commands, stdin, SSH mode, native install, `SANDVAULT_ARGS`

**Working in the sandbox**

- [Cloning repositories](@/docs/sv/sv-clone.md): `sv-clone`, remotes, and getting changes back safely
- [Profiles](@/docs/sv/profiles.md): separate sandboxes with isolated credentials
- [Clipboard](@/docs/sv/clipboard.md): moving text in and out of the sandbox
- [GitHub access](@/docs/sv/github.md): read-only GitHub API access with `sv-gh-token`
- [Shell configuration](@/docs/sv/configuration.md): bring your own zsh config

**Automation and integrations**

- [Browser automation](@/docs/sv/browser.md): Lightpanda or Chrome over CDP
- [iOS Simulator](@/docs/sv/ios-simulator.md): drive a simulator through an HTTP bridge
- [herdr & agentsview](@/docs/sv/integrations.md): many agents in one terminal, and a session dashboard

**Reference**

- [Nested sandboxes & GUI apps](@/docs/sv/nested-sandboxes.md): `swift`, `xcodebuild`, and `-x`
- [Security model](@/docs/sv/security-model.md): what the sandbox can and cannot reach
- [Troubleshooting](@/docs/sv/troubleshooting.md): rebuilds, the keychain popup, and umask problems

+++
title = "SandVault sv"
description = "Documentation for sv, SandVault's original tool, which gets security fixes. sv runs AI agents and shell commands in a sandboxed macOS user account."
sort_by = "weight"
template = "docs-section.html"
page_template = "docs-page.html"
weight = 2
+++

`sv` runs AI agents and shell commands in a separate macOS account, so they can't read your home folder or passwords.

> **Note:** On a Mac with Apple silicon, use [`sv2`](@/docs/sv2/_index.md) instead. `sv` gets only security fixes. It's still the tool to use on an Intel Mac.

An agent in the sandbox can still use the internet and send out anything you give it. Read the [security model](@/docs/sv/security-model.md) before you rely on it.

## Quick start

```bash
brew install sandvault
sv claude     # run Claude Code in the sandbox
sv shell      # open a shell in the sandbox
```

The first `sv` command sets up the sandbox and asks for your password. You and the sandbox share the folder `/Users/Shared/sv-$USER`, where `$USER` is your macOS username. Put projects there, or copy one in with [`sv-clone`](@/docs/sv/sv-clone.md).

The [sv2 FAQ](@/docs/sv2/faq.md) answers common questions. Most answers also apply to `sv`, but the commands and folders differ.

## Moving from sv to sv2

`sv2` comes in the same Homebrew package, and needs Apple silicon:

```bash
brew upgrade sandvault
sv2 install                       # asks for your password
sv2 profile migrate --dry-run     # shows what would move
sv2 profile migrate               # moves your workspace
```

`sv` stays installed, and you can move back. See [Migrating from sv](@/docs/sv2/migrating-from-sv.md) for what carries over.

`sv` shows a notice about `sv2` once a month. You can [hide it](@/docs/sv/usage.md#hide-the-sv2-notice).

## Documentation

**Start here**

- [Install](@/docs/sv/install.md): install, rebuild and uninstall
- [Quick start](@/docs/sv/quick-start.md): run an agent or a shell
- [Security model](@/docs/sv/security-model.md): what the sandbox can and can't reach
- [Cloning repositories](@/docs/sv/sv-clone.md): copy a project in, and get changes back safely

**Everyday use**

- [Usage](@/docs/sv/usage.md): pass arguments, run single commands and set options
- [Profiles](@/docs/sv/profiles.md): keep separate sandboxes for separate work
- [Clipboard](@/docs/sv/clipboard.md): copy text in and out
- [GitHub access](@/docs/sv/github.md): let an agent read issues, pull requests and CI logs
- [Shell configuration](@/docs/sv/configuration.md): use your own zsh settings

**Testing and tools**

- [Browser automation](@/docs/sv/browser.md): test web pages in a headless browser
- [iOS Simulator](@/docs/sv/ios-simulator.md): test iOS apps
- [herdr & agentsview](@/docs/sv/integrations.md): run many agents, and see past sessions
- [Nested sandboxes & GUI apps](@/docs/sv/nested-sandboxes.md): fix `swift` and `xcodebuild`
- [Troubleshooting](@/docs/sv/troubleshooting.md): fix common problems

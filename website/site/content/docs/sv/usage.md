+++
title = "Usage"
description = "Pass arguments to agents, run single commands, and set options for sv."
weight = 30
+++

## Command syntax

```text
sv [options] command [PATH] [-- args ...]
```

`command` is an agent or `shell`. `PATH` is the folder to start in. Everything after `--` goes to the command.

```bash
sv gemini -- --continue             # pass an argument to the agent
sv shell /Users -- pwd              # run one command, then exit
```

## Send input on stdin

```bash
cat PROMPT.md | sv gemini
echo ABC | sv shell -- tr 'A-Z' 'a-z'     # prints abc
```

## Options reference

| Option | Meaning |
|---|---|
| `-P`, `--profile NAME` | Use a separate sandbox. See [Profiles](@/docs/sv/profiles.md). |
| `-b`, `--browser` | Start a headless browser. Same as `--lightpanda`. See [Browser automation](@/docs/sv/browser.md). |
| `--chrome` | Start Chrome as the headless browser |
| `--lightpanda` | Start Lightpanda as the headless browser |
| `-i`, `--ios` | Start an iOS simulator. See [iOS Simulator](@/docs/sv/ios-simulator.md). |
| `-I`, `--ios-gui` | The same, and show its window |
| `-N`, `--native-install` | [Install agents inside the sandbox](#install-agents-natively), not with Homebrew |
| `-s`, `--ssh` | [Connect over SSH](#connect-over-ssh) |
| `-D`, `--pbcopy=decline` | Make `pbcopy` fail, for programs that can copy through your terminal. See [Clipboard](@/docs/sv/clipboard.md#programs-that-fall-back-to-osc-52). |
| `-x`, `--no-sandbox` | Turn off part of the protection, for tools that need it. See [the risks](@/docs/sv/nested-sandboxes.md#option-2-run-without-sandbox-exec-x). |
| `-r`, `--rebuild` | Rebuild the sandbox and fix file permissions |
| `-n`, `--no-build` | Stop with an error if the sandbox needs changes |
| `--fix-permissions` | Fix problems caused by a [restrictive umask](@/docs/sv/troubleshooting.md#permission-denied-errors-from-a-restrictive-umask) |
| `-v`, `--verbose` | Show more detail. `-vv` and `-vvv` show more still. |
| `-h`, `--help` | Show help |
| `--version` | Show the version |

## Set default options with SANDVAULT_ARGS

To use the same options every time, put them in `SANDVAULT_ARGS` in your shell profile, such as `~/.zshrc`:

```bash
export SANDVAULT_ARGS="--verbose --native-install"
```

`sv claude` then means `sv --verbose --native-install claude`. Use quotes inside it for arguments with spaces:

```bash
export SANDVAULT_ARGS='shell "/Users/Shared/my project"'
```

## Install agents natively

By default, `sv` installs agents on your Mac with Homebrew. To install an agent inside the sandbox with its own installer, use `-N`:

```bash
sv -N claude
```

The first run installs it, and later runs reuse it. This works with every agent. Codex, Gemini and pi are installed with `npm`.

## Connect over SSH

`sv` can enter the sandbox over SSH, which you may prefer with `tmux` or `screen`:

```bash
sv --ssh gemini
```

### Authorize additional SSH keys

> **Warning:** Anyone with a key you add here can log in to the sandbox's account, and read and change everything in it.

Put each **public** key in its own file, then run any `sv` command to apply it:

```bash
cp ~/.ssh/id_ed25519_laptop.pub ~/.config/codeofhonor/sandvault/authorized_keys.d/laptop
sv build
```

To remove a key's access, delete its file and run `sv build` again. `sv` ignores files that aren't SSH public keys. If you put a private key there by mistake, `sv` stops and doesn't copy it.

## Hide the sv2 notice

On a Mac with Apple silicon, `sv` says once a month that `sv2` replaces it. To hide that:

```bash
export SV_NO_SV2_NOTICE=1
```

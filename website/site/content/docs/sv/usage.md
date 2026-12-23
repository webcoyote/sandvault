+++
title = "Usage"
description = "Pass arguments to agents, run one-off shell commands, pipe stdin, connect over SSH, use native installers, and set default options with SANDVAULT_ARGS."
weight = 30
+++

## Command syntax

```text
sv [options] command [-- args ...]
```

Everything after `--` goes to the command (`claude`, `codex`, `opencode`, `gemini`, `pi`, `muse`, `herdr`, or `shell`).

## Pass arguments to an agent

```text
sv <agent> [PATH] [-- AGENT_ARGUMENTS]
```

```bash
sv gemini -- --continue
```

## Run a shell command and exit

```text
sv shell [PATH] -- [SHELL_COMMAND]
```

```bash
sv shell /Users -- pwd      # output: /Users
```

## Send input on stdin

```text
<producer> | sv shell [PATH] [-- SHELL_COMMAND]
```

```bash
echo "pwd ; exit" | sv shell /Users       # output: /Users
echo ABC | sv shell -- tr 'A-Z' 'a-z'     # output: abc
cat PROMPT.md | sv gemini
```

## Connect over SSH

By default, `sv` runs commands by impersonating the limited user. This is roughly `sudo launchctl asuser <uid> sudo -u sandvault-$USER COMMAND`, so the session runs in the sandbox user's own macOS login context, not yours.

SandVault also configures the sandbox account for SSH (`ssh sandvault-$USER@127.0.0.1`), and everything works the same way. Use `-s` or `--ssh` to have `sv` connect over SSH. This is handy if you prefer `tmux` or `screen`.

```bash
sv gemini          # impersonation (default)
sv --ssh gemini    # SSH
```

### Authorize additional SSH keys

To let other keys SSH into the sandbox user, put each public key in its own file in `~/.config/codeofhonor/sandvault/authorized_keys.d/`, then run any `sv` command to apply it:

```bash
cp ~/.ssh/id_ed25519_laptop.pub ~/.config/codeofhonor/sandvault/authorized_keys.d/laptop
sv build
```

How it works:

- Those files are the source of truth. On every run, SandVault regenerates the sandbox user's `authorized_keys` from them plus its own key.
- Deleting a file revokes that key on the next run.
- Files that are not SSH public keys are ignored with a warning.
- A private key left in the directory stops the build; it is never copied into the sandbox.

## Install agents natively

By default, SandVault installs AI tools with Homebrew on the host side. With `--native-install` (`-N`), each tool is installed inside the sandbox with its own installer instead:

| Agent | Native installer |
|---|---|
| Claude Code | `curl -fsSL https://claude.ai/install.sh \| bash` |
| Codex | `npm install -g @openai/codex` |
| OpenCode | `curl -fsSL https://opencode.ai/install \| bash` |
| Gemini | `npm install -g @google/gemini-cli` |
| pi | `npm install -g @earendil-works/pi-coding-agent` |
| Muse Code | `curl -fsSL https://dev.meta.ai/install.sh \| bash` |
| herdr | `curl -fsSL https://herdr.dev/install.sh \| sh` |

Tools are installed on first run and reused afterwards. It works with every agent:

```bash
sv --native-install claude
sv -N claude
sv -N codex
sv -N herdr
```

## Set default options with SANDVAULT_ARGS

`SANDVAULT_ARGS` supplies default arguments that are prepended to every `sv` command line. Add it to your shell profile (`~/.zshrc`, `~/.bashrc`, and so on):

```bash
export SANDVAULT_ARGS="--verbose --ssh"
```

Now these are equivalent:

```bash
sv claude
sv --verbose --ssh claude
```

To make native install the default:

```bash
export SANDVAULT_ARGS="--native-install"
```

Shell quoting works, so arguments with spaces are fine:

```bash
export SANDVAULT_ARGS='shell "/Users/me/my project"'
```

Arguments you type are appended after `SANDVAULT_ARGS`, so they are processed afterwards.

## Hide the sv2 notice

On a Mac with Apple silicon, `sv` says once a month, in a terminal, that `sv2` replaces it. To hide that notice:

```bash
export SV_NO_SV2_NOTICE=1
```

## Options reference

From `sv --help`:

| Option | Meaning |
|---|---|
| `-P`, `--profile NAME` | Use a named [profile](@/docs/sv/profiles.md) (separate sandbox, keys, workspace) |
| `-s`, `--ssh` | Connect via SSH instead of account impersonation |
| `-r`, `--rebuild` | Rebuild configuration and file permissions/ACLs |
| `-v`, `--verbose` | Verbose output; `-vv` / `-vvv` for more |
| `-h`, `--help` | Show help |
| `-n`, `--no-build` | Refuse to make any sandbox changes; error if changes are needed |
| `-x`, `--no-sandbox` | Disable `sandbox-exec` restrictions (see [Nested sandboxes](@/docs/sv/nested-sandboxes.md)) |
| `-b`, `--browser` | Launch a headless browser (alias of `--lightpanda`; see [Browser automation](@/docs/sv/browser.md)) |
| `--chrome` | Use Google Chrome / Chromium as the browser backend |
| `--lightpanda` | Use Lightpanda as the browser backend (default) |
| `-i`, `--ios` | Boot the iOS Simulator and expose an HTTP bridge (see [iOS Simulator](@/docs/sv/ios-simulator.md)) |
| `-I`, `--ios-gui` | Also show the Simulator.app window (implies `--ios`) |
| `-N`, `--native-install` | Use native installers instead of Homebrew for AI tools |
| `-D`, `--pbcopy=decline` | Make `pbcopy` in the session fail, so programs that fall back to OSC 52 copy to your clipboard (see [Clipboard](@/docs/sv/clipboard.md#programs-that-fall-back-to-osc-52)) |
| `--fix-permissions` | Fix umask and file permissions (standalone or with `build`) |
| `--version` | Show version information |

The old `-c`/`--clone` option has been removed; use [`sv-clone`](@/docs/sv/sv-clone.md) instead.

Environment variables:

- `SV_PROFILE`: default profile name (`--profile` overrides it).
- `SANDVAULT_ARGS`: default arguments, prepended to the command line.
- `SV_NO_SV2_NOTICE=1`: hide the monthly notice that `sv2` replaces `sv`.

+++
title = "Security model"
description = "What a SandVault sandbox protects, what it doesn't, and how it compares with virtual machines and containers."
template = "page.html"

[extra]
hide_description = true

# The "what a sandbox can reach" panel. tag: rw, ro, no or net.
[extra.vault]
account = "sv2-$USER-default"
policy = "sv2/default"
footer = "The workspace is shared: you and the agent both read and write it."
items = [
  { tag = "rw", path = "/Users/sandvault/$USER/default", note = "workspace" },
  { tag = "rw", path = "/Users/sv2-$USER-default", note = "sandbox home" },
  { tag = "rw", path = "temporary directories" },
  { tag = "ro", path = "/usr /bin /opt /Applications …" },
  { tag = "no", path = "/Users/$USER", note = "your home" },
  { tag = "no", path = "/Volumes/*" },
  { tag = "no", path = "/Library/Keychains", note = "but System.keychain" },
  { tag = "no", path = "localhost:22", note = "ssh" },
  { tag = "no", path = "your clipboard & terminal", note = "but OSC 52" },
  { tag = "net", path = "internet", note = "open by default" },
]
+++

An AI agent that runs in your own account can read what you can read: SSH keys,
cloud credentials, browser cookies and private files. A malicious web page,
GitHub issue or dependency can talk an agent into sending them to someone else.
Turning off the agent's approval prompts removes your chance to notice.

SandVault runs the agent in a separate macOS account, with extra sandbox rules
enforced by Apple's `sandbox-exec`. The agent can't read your home folder or
your keychain, so it can't leak what's in them.

## The risks that remain

SandVault doesn't make an agent harmless. Know these before you rely on it:

- **An agent can send out anything you give it.** The network is open by
  default, so your source code and any token in the sandbox can leave. Don't
  put secrets where the sandbox can read them. If the work doesn't need the
  internet, use the [`sv2/no-internet`](@/docs/sv2/no-internet.md) policy.
- **The agent's code is dangerous in your account.** The sandbox protects you
  only while the code runs inside it. Read changes before you build or run them
  yourself, and don't run git in a folder the agent can write. Work from
  [your own clone](@/docs/sv2/git-copies.md) to avoid that.
- **Services on your Mac are open to it.** An agent can connect to a database,
  development server or other program of yours that listens on this Mac. If it
  doesn't ask for a password, the agent can use it.
- **It isn't a virtual machine.** The sandbox shares the macOS kernel with you.
  A security hole in the kernel or in Apple's sandbox would be a way out.

## What a sandbox can and cannot do

This is what `sv2` allows with its default policy, `sv2/default`:

| | |
|---|---|
| **Write files** | Its own home folder, temporary folders and its whole workspace. You can [limit it to one project](@/docs/sv2/usage.md#what-a-session-writes). |
| **Read files** | System files, applications and its workspace. Not your home folder, other users' homes, external disks or the keychains in `/Library/Keychains`. The exception is `System.keychain`, which holds only public certificates. |
| **Network** | Any internet address, and any port on this Mac except SSH. |
| **SSH to this Mac** | Blocked in both directions: the agent can't connect to the SSH port, and nobody can log in to the sandbox account. [SSH to self](@/docs/sv2/ssh-to-self.md) removes this protection for a profile. |
| **Clipboard** | It has its own. Yours is separate unless you [copy text across](@/docs/sv2/clipboard.md) or your terminal allows OSC 52 (see below). |
| **Terminal** | It can't type into your terminal. |
| **Processes** | It can start and stop its own. It can't run `ps`, `pgrep` or `pkill`, which would show it every user's command lines. You can allow them with the policy [`sv2/default-ps`](@/docs/sv2/process-list.md#allow-the-process-list-for-a-profile). |
| **Scheduled jobs** | It can't add `cron` or `at` jobs. |
| **Screen Sharing** | It can connect, but can't log in as itself, because a sandbox account has no password. |

[Policies](@/docs/sv2/policies.md) change what a sandbox may read, write and
reach. Some limits stay in place whatever the policy says.

<!-- vault -->

## What it doesn't protect against

These apply to every sandbox:

- **Your clipboard, if your terminal allows OSC 52.** An agent could put a
  harmful command on your clipboard for you to paste later. Some terminals
  would also let it read what you last copied. Turn OSC 52 off in your
  terminal, or set it to ask. See
  [Clipboard](@/docs/sv2/clipboard.md#osc-52-the-route-sv2-cannot-close).
- **Secrets in environment variables.** If you export an API key in your shell
  and then start an app from that terminal, a sandbox may be able to read the
  key. The same goes for `launchctl setenv` and a launch agent's
  `EnvironmentVariables`. Keep secrets in the keychain or a file only you can
  read, and load them only for the command that needs them.
- **Secrets in files you share with every sandbox.** Everything in
  `~/.config/sandvault2/home` and `~/.config/sandvault2/root` is copied to all
  of your profiles. See [Configuration](@/docs/sv2/configuration.md).
- **Which programs you run.** A sandbox can see the names and paths of running
  programs, though not their arguments.
- **Whether a file exists.** A sandbox can check whether a file exists in
  `/Library/Keychains`, and may be able to in `/Volumes`, but can't read it.
  It can't do this in your home folder.

These apply when you turn on a feature:

- **GitHub access.** Anything running in the sandbox can use, or leak, a deploy
  key or token you put there. Give read-only access to one repository where you
  can. See [Git and GitHub](@/docs/sv2/git-and-github.md).
- **The iOS simulator.** Apps in the simulator run as the sandbox account but
  aren't held by the sandbox rules. This applies to every session of the
  profile. See
  [what it grants](@/docs/sv2/ios-simulator.md#what-the-simulator-policy-grants).
- **Chrome.** A page that breaks out of Chrome gets the same access as the
  agent, because Chrome's own protection can't run inside the sandbox. See
  [Browser](@/docs/sv2/browser.md#chrome-runs-with-no-sandbox).
- **SSH to self.** The agent gets a way to run commands outside the sandbox
  rules. See [SSH to self](@/docs/sv2/ssh-to-self.md).

## What keeps the agent contained

Two macOS features work together. The separate account has no administrator
rights, and file permissions keep it out of your home folder. Apple's
`sandbox-exec` then blocks things that permissions alone would allow, such as
external disks.

`sv2` keeps each profile's policy where the sandbox isn't allowed to change it.
Some optional policies do give the agent a way out, if you choose to use them:
[SSH to self](@/docs/sv2/ssh-to-self.md) and the
[iOS simulator](@/docs/sv2/ios-simulator.md#what-the-simulator-policy-grants).

## Compared with the alternatives

If you need a stronger boundary than a separate account, run your agent in a
virtual machine. [ClodPod](https://github.com/webcoyote/clodpod), by the same
author, runs Claude Code in a macOS VM.

| | SandVault sv2 | SandVault sv | macOS VM | Linux container |
|---|---|---|---|---|
| What separates it from you | Separate account and `sandbox-exec`, which denies by default | Separate account and `sandbox-exec` | Hypervisor | Namespaces, inside a Linux VM on macOS |
| Startup | Instant | Instant | VM boot | Container start |
| Runs macOS tools (Xcode, `swift`, Homebrew) | Yes | Yes | Yes, inside the VM | No |
| iOS simulator | Yes, in the sandbox account | Yes, in your account | Inside the VM | No |
| Shares your Mac's kernel | Yes | Yes | No | Shares the VM's kernel |
| Password after setup | None | None | n/a | n/a |

## Report a problem

[Open an issue](https://github.com/webcoyote/sandvault/issues) on GitHub. If you
use the original `sv`, see its own [security model](@/docs/sv/security-model.md).

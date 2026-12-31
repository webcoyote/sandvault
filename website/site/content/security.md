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

Running an AI agent in your own account is dangerous because it gains access to
your credentials, including SSH keys, AWS keys, PGP keys,
browser cookies, and more.
While AI agents are designed to have restricted access to your home
directory, researchers have repeatedly found gaps.

SandVault is designed so you can run a coding agent with its approval
prompts turned off (`--dangerously-skip-permissions`, `--yolo` and friends)
without granting it access to your credentials.

macOS has always isolated one user account from another. SandVault creates
a separate, standard (non-admin) account for your agents and runs every
session there inside a `sandbox-exec` profile that restricts it further.

- **The macOS user account** keeps the agent out of your home directory,
  keychain, and login session.
- **The `sandbox-exec` profile** adds what file permissions can't express: no
  `/Volumes`, no keychains in `/Library/Keychains` but the public
  `System.keychain`, no SSH port on this Mac.
- **A shared workspace** is the one place you and the agent both read and
  write.

## What a sandbox can and cannot do

Under sv2's default policy (`sv2/default`), a sandbox:

| | |
|---|---|
| **Can write** | its own home, its temporary directories, and in its workspace the directory the session starts in and below ([more](@/docs/sv2/usage.md#what-a-session-writes)). Nowhere else. |
| **Can read** | system files and applications. Not your home directory, other users' homes, `/Volumes`, or the keychains in `/Library/Keychains`, except `System.keychain`, which holds only the public CA certificates that tools need to check TLS connections. |
| **Network** | Unrestricted, except this Mac's SSH port. An agent that's talked into it, by a prompt injection in an issue, a web page or a dependency, can send anything it can read to anywhere. Don't put secrets where the sandbox can read them, including `~/.config/sandvault2/home`, which is copied into every sandbox. Under the policy [`sv2/no-internet`](@/docs/sv2/no-internet.md), only this Mac's own addresses. |
| **Local services** | Can connect to every other port on this Mac, so any service of yours that listens here and doesn't ask for a password is open to it. |
| **SSH** | Can't connect to this Mac's SSH port (22, and another one if `/etc/services` or sshd's configuration names it), and sshd refuses a login as a sandbox account from anywhere. A policy that includes `sv2/component/ssh-to-self` or `sv2/component/ssh-remote` lifts both for its profile, and its sessions can get a shell outside `sandbox-exec`: see [SSH to self](@/docs/sv2/ssh-to-self.md). |
| **Scheduled jobs** | Can't add a `cron` or `at` job, which would run outside the sandbox: macOS doesn't let a sandboxed process run `crontab` or `at`. |
| **Screen Sharing** | Can connect to it, but can't log in: a sandbox account has no password and can't set one. |
| **Clipboard** | Has its own. It meets yours when you run `sv2 clipboard copy` or `paste`, or through OSC 52 if your terminal allows it. Set your terminal to refuse OSC 52, or to ask. |
| **Terminal** | Runs on a terminal of its own, so it can't type into yours. |
| **Processes** | Starts and signals its own. Can't run `ps`, `pgrep` or `pkill`, which show the command lines of every user's processes, unless you [allow the process list](@/docs/sv2/process-list.md). |

[Policies](@/docs/sv2/policies.md) can change what a profile's sandbox may
read, write and reach, within limits no policy can undo.

<!-- vault -->

## What it doesn't protect against

- **It isn't a virtual machine.** The sandbox shares the kernel with you.
  A kernel or `sandbox-exec` vulnerability is a way out.
- **The names of your programs are visible.** A sandbox can list the
  processes running on this Mac with their program paths, though not
  their arguments. See [Process list](@/docs/sv2/process-list.md).
- **Your launchd jobs are readable.** `launchctl dumpstate` in a sandbox
  prints the state of every launchd job on this Mac, yours included: each
  job's program, arguments and environment variables. Apps you start from
  a terminal are launchd jobs too, and inherit that shell's environment.
  No `sandbox-exec` rule stops it, because launchd answers without asking
  the sandbox. Don't keep tokens or passwords in launchd job environments
  (`launchctl setenv`, `EnvironmentVariables` in a launch agent, or
  variables exported in a shell you launch apps from).
- **The iOS simulator widens access.** On a profile whose policy has it
  (`sv2/default-ios`), the simulator and its apps run as the sandbox
  account but outside the `sandbox-exec` profile, in every session. See
  [what it grants](@/docs/sv2/ios-simulator.md#what-the-simulator-policy-grants).
- **Credentials you give it are its own.** A deploy key or GitHub token
  installed in a sandbox can be used, or sent elsewhere, by anything
  running there. Prefer read-only, single-repository grants.
- **OSC 52.** A program in a session can set your clipboard with an
  escape sequence if your terminal allows it. Set your terminal to refuse
  or ask. See [Clipboard](@/docs/sv2/clipboard.md#osc-52-the-route-sv2-cannot-close).
- **Chrome runs with `--no-sandbox`** inside the sandbox, because it can't
  set up its own sandbox there. A page that breaks out of Chrome gets the
  sandbox account's access. See [Browser](@/docs/sv2/browser.md#chrome-runs-with-no-sandbox).
- **Your shared configuration reaches every sandbox.** Files in
  `~/.config/sandvault2/home` and `~/.config/sandvault2/root` are copied
  into every sandbox of yours. Don't put secrets there. See
  [Configuration](@/docs/sv2/configuration.md).
- **Existence checks are untested.** No one has measured whether
  operations outside `file-read*`, such as `file-test-existence`, are
  covered by its denies. A sandbox may be able to tell that a file exists
  where it can't read it, in `/Library/Keychains` for example.

## The rule sv2 is built on

Almost every sandbox escape found in `sv` was a *confused deputy*:
the host user or root doing an ordinary file or git operation on a path
the sandbox controls. So sv2 starts from one rule:

> The host user and root never read, write, or run tools inside the
> workspace or the sandbox home. The sandbox user does every operation
> there.

The rule binds sv2's own code (`sv2` and its root helper), not you: you can
still edit files in the workspace by hand. It has two stated exceptions:
`sv2 repair`, and the renames done by `sv2 profile migrate`.

Features that broke the rule were removed: SSH mode, `sv-clone`, the
agentsview setup, nested `sv`, and `SANDVAULT_ARGS`. The only code that
runs as root is a helper application with almost no dependencies, and it trusts
nothing it's passed.

| Actor | Trust |
|---|---|
| Root helper | The only code that runs as root. Trusts nothing it's passed. |
| Admin who runs `sv2 install` | Trusted. Decides who may create sandboxes. |
| Host user | Trusted with their own sandboxes. **Not** trusted by root or by other users. |
| Sandbox user | Hostile. Runs arbitrary code, concurrently, at all times. |
| Adversary | Steers the agent; can plant something now that fires on a later run. |

A few consequences:

- **A sandbox can't change its own policy.** The source is in your
  configuration, the rendered file belongs to root, and the helper refuses
  a caller that is a sandbox account.
- **Definitions must be out of the sandbox's reach.** `sv2` refuses agent,
  browser and policy directories that a sandbox could change, because they
  decide what runs as you or what the sandbox may do.
- **Credentials are narrow and made inside the sandbox.** A
  [deploy key](@/docs/sv2/git-and-github.md) is generated by the sandbox
  account for one repository, and you add it to GitHub yourself.

## Compared with the alternatives

What a SandVault sandbox protects, what it doesn't, and how it compares with virtual machines and containers.

| | SandVault sv2 | SandVault sv | macOS VM | Linux container |
|---|---|---|---|---|
| Isolation boundary | Separate account + default-deny `sandbox-exec` | Separate account + `sandbox-exec` | Hypervisor | Namespaces, inside a Linux VM on macOS |
| Startup cost | Instant | Instant | VM boot | Container start |
| Runs macOS tools (Xcode, `swift`, Homebrew) | Yes | Yes | Yes, inside the VM | No |
| iOS simulator | Yes, in the sandbox account | Yes, on the host via a bridge | Inside the VM | No |
| Shares the host kernel | Yes | Yes | No | Shares the VM's kernel |
| Password after setup | None | None | n/a | n/a |

If you need a stronger boundary than a separate account, run your agent in
a virtual machine. [ClodPod](https://github.com/webcoyote/clodpod), by the
same author, runs Claude Code inside a macOS VM.

## Read more

- [sv2 security model summary](@/docs/sv2/security-model.md) and
  [policies](@/docs/sv2/policies.md)
- [sv security model](@/docs/sv/security-model.md)
- Found a problem? [Open an issue](https://github.com/webcoyote/sandvault/issues).

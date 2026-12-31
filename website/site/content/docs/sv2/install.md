+++
title = "Install"
description = "Install sv2 with Homebrew, allow other users, upgrade, and uninstall."
weight = 10
+++

## Requirements

- A Mac with Apple silicon.
- Homebrew. It installs `sv2` and, unless you use [`--native`](@/docs/sv2/usage.md#options), the agents that have a Homebrew package. `sv2` doesn't install Homebrew for you. See [Without Homebrew](@/docs/sv2/troubleshooting.md#without-homebrew) for what works without it.

## Install

```bash
brew install sandvault    # installs sv and sv2
sv2 install               # asks for your password, once
```

This is the only time `sv2` needs your password for everyday use. After that, you can create, enter and remove sandboxes without `sudo`.

### What `sv2 install` does

- Copies the helper to `/Library/PrivilegedHelperTools`.
- Writes a sudoers file that lets members of the `sv2-users` group call the helper.
- Adds you to the `sv2-users` group.
- Keeps sandbox accounts from logging in over SSH.

It also creates a hidden account named `sandvault`, so that no one else can be given `/Users/sandvault`, where workspaces live, as their home folder.

## Allow other users

To let another user of the Mac have sandboxes:

```bash
sv2 host user allow USER
```

To take that away again:

```bash
sv2 host user deny USER
```

After `deny`, the user can no longer create or enter sandboxes. Their existing profiles are not removed.

Allowing or denying a user asks for your password (`sudo`). The user doesn't need to be an administrator.

## Upgrade

```bash
brew upgrade sandvault
```

Most upgrades need nothing more. If an upgrade changes the helper or a file it installed, `sv2` won't start a session until you run `sv2 install` again, and it tells you what's out of date. Running it updates everything, including each profile's sandbox file, and asks for your password.

## Uninstall

```bash
sv2 profile remove NAME    # for each profile; keeps a workspace with files in it
sv2 uninstall              # asks for your password
brew uninstall sandvault   # if installed with Homebrew
```

Run `sv2 uninstall` **before** `brew uninstall`: the helper, the sudoers file and the sandbox accounts live outside Homebrew's folder, and only `sv2` can remove them.

- `sv2 uninstall` won't run while profiles exist; it lists them.
- `sv2 uninstall --all-profiles` also removes every profile of every user. Your own profiles are removed as [`sv2 profile remove`](@/docs/sv2/usage.md#profiles) removes them: it first saves the work in their git repositories, as [`sv2 repo remove`](@/docs/sv2/git-copies.md#projects-the-agent-started-and-removing-its-copies) does, and deletes the unchanged copies of `~/.config/sandvault2/root` from their workspaces, so a workspace with nothing else in it is removed too. It can't do either for other users' profiles.
- Workspaces that still have files in them are kept in `/Users/sandvault`, and `uninstall` lists them. Empty ones are removed.
- The hidden `sandvault` account stays as long as any workspace does. Empty the workspaces and run `sv2 uninstall` again to remove both.
- What `sv2 audit` kept of your sessions, in `~/.local/state/sandvault2/audit` (each session's record with its full command line, and the paths and services each was denied), is deleted by `sv2 uninstall`, and that of one profile by `sv2 profile remove NAME`; their recorders are stopped first. Each removes only yours: another user of the Mac removes their own with `rm -r ~/.local/state/sandvault2/audit`. See [What is kept, and removing it](@/docs/sv2/troubleshooting.md#a-command-fails-in-a-sandbox-see-what-was-refused).

> **Note:** When `sv2` removes a profile, macOS may ask whether your terminal may administer your computer. See [Troubleshooting](@/docs/sv2/troubleshooting.md#macos-asks-whether-your-terminal-may-administer-your-computer).

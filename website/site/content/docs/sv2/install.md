+++
title = "Install"
description = "Install sv2 with Homebrew, allow other users, upgrade, and uninstall."
weight = 10
+++

## Install

You need a Mac with Apple silicon and [Homebrew](https://brew.sh).

```bash
brew install sandvault    # installs sv2, and the older sv
sv2 install               # asks for your password
```

After this, you can create, use and remove sandboxes without `sudo`.

`sv2 install` needs your password because it installs a small helper that creates the sandbox accounts, and gives you permission to use it. It also creates a hidden account named `sandvault` and blocks SSH logins to sandbox accounts.

If you can't use Homebrew, see [what works without it](@/docs/sv2/troubleshooting.md#without-homebrew).

## Upgrade

```bash
brew upgrade sandvault
```

After some upgrades, `sv2` asks you to run `sv2 install` again before it starts a session. It tells you what's out of date, and asks for your password.

## Allow other users

An administrator can let another user of the Mac have sandboxes. That user doesn't need to be an administrator.

```bash
sv2 host user allow USER
sv2 host user deny USER     # take it away again
```

Both commands ask for your password. After `deny`, the user can't create or enter sandboxes, but their existing profiles stay.

## Uninstall

Run `sv2 uninstall` **before** `brew uninstall`. Homebrew can't remove the sandbox accounts.

```bash
sv2 profile remove NAME    # for each profile
sv2 uninstall              # asks for your password
brew uninstall sandvault
```

`sv2 uninstall` stops and lists your profiles if you still have any.

Your work is kept:

- A workspace that has files in it stays in `/Users/sandvault`. Empty ones are removed.
- Work in the agent's git repositories is [saved to your clone](@/docs/sv2/git-copies.md#projects-the-agent-started-and-removing-its-copies) first.

To remove everything at once, `sv2 uninstall --all-profiles` removes every profile **of every user** of the Mac. It saves the git work in your profiles, but can't do that for other users.

The hidden `sandvault` account stays while any workspace does. To remove it too, empty the workspaces and run `sv2 uninstall` again.

Uninstalling also deletes your [record of past sessions](@/docs/sv2/troubleshooting.md#what-sv2-records-about-your-sessions). Other users remove their own with `rm -r ~/.local/state/sandvault2/audit`.

macOS may ask whether your terminal may administer your computer when `sv2` removes a profile. Choose **Allow**. See [Troubleshooting](@/docs/sv2/troubleshooting.md#macos-asks-whether-your-terminal-may-administer-your-computer) if you chose otherwise.

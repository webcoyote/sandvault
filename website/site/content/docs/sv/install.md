+++
title = "Install"
description = "Install SandVault with Homebrew, set it up for a non-admin user, and maintain, rebuild, or uninstall it."
weight = 10
+++

## Install with Homebrew

```bash
brew install sandvault
sv build
```

`sv build` sets up the sandbox and asks for your password. After that, using the sandbox doesn't ask for one. If you skip `sv build`, the first `sv` command does the same.

The package also includes [`sv2`](@/docs/sv2/_index.md), which replaces `sv` on Macs with Apple silicon.

## Uninstall

```bash
sv uninstall          # the current profile's sandbox
sv uninstall --all    # all of your sandboxes
brew uninstall sandvault
```

Run `sv uninstall` before `brew uninstall`. Your files in `/Users/Shared/sv-$USER` are kept. Deploy keys are deleted from your Mac, but not from GitHub.

## Maintenance

| Task | Command | Short form |
|---|---|---|
| Set up the sandbox without running anything | `sv build` | `sv b` |
| Rebuild it, and fix permissions in the shared folder | `sv build --rebuild` | `sv b -r` |
| Fix "Permission denied" errors caused by a [restrictive umask](@/docs/sv/troubleshooting.md#permission-denied-errors-from-a-restrictive-umask) | `sv --fix-permissions` | |
| Show the version | `sv --version` | |
| Show help | `sv --help` | `sv -h` |

## Set up SandVault for a non-admin user

> **Warning:** These steps briefly give the user full control of the Mac without a password. Don't skip the last command, which takes it away again.

Setting up the sandbox needs administrator rights. After installing SandVault with Homebrew, an administrator can set it up for a standard user, here named `somebody`:

```bash
echo 'somebody ALL=(ALL) NOPASSWD: ALL' | sudo tee /etc/sudoers.d/tmp-somebody
sudo -u somebody -i sv build
sudo rm /etc/sudoers.d/tmp-somebody
```

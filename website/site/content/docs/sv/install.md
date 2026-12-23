+++
title = "Install"
description = "Install SandVault with Homebrew, set it up for a non-admin user, and maintain, rebuild, or uninstall it."
weight = 10
+++

## Install with Homebrew

```bash
brew install sandvault
```

The Homebrew package also includes `sv2`, which replaces `sv` on Macs with Apple silicon. It is separate from `sv`, which gets security fixes. See the [sv2 documentation](@/docs/sv2/_index.md) and [Moving from sv to sv2](@/docs/sv/_index.md#moving-from-sv-to-sv2).

## First run

The first `sv` command sets up the sandbox. To set it up without running anything, use `sv build` (see [Maintenance](#maintenance) below). After setup, switching into the sandbox does not prompt for a password.

## Set up SandVault for a non-admin user

Setting up SandVault needs administrator rights: it creates a new user account, shared directories, a sudoers file, and more. A standard account that cannot run `sudo` cannot configure SandVault by itself.

An administrator can set it up on behalf of a standard user (here, `somebody`) by granting temporary admin rights and revoking them afterwards. This assumes SandVault is already installed with `brew install sandvault`:

```bash
echo 'somebody ALL=(ALL) NOPASSWD: ALL' | sudo tee /etc/sudoers.d/tmp-somebody
sudo -u somebody -i sv build
sudo rm /etc/sudoers.d/tmp-somebody
```

> **Warning:** Remember the last step. Until `/etc/sudoers.d/tmp-somebody` is removed, `somebody` has passwordless root access.

## Maintenance

| Task | Command | Short form |
|---|---|---|
| Build SandVault without running a command | `sv build` | `sv b` |
| Rebuild, including all file permissions and ACLs in the shared folder | `sv build --rebuild` | `sv b -r` |
| Fix permissions under a restrictive umask (such as `077`) | `sv --fix-permissions` or `sv --fix-permissions build` | |
| Uninstall the current profile's sandbox | `sv uninstall` | `sv u` |
| Uninstall all your sandboxes and sweep orphan files | `sv uninstall --all` | |
| Show the version | `sv --version` | |
| Show help | `sv --help` | `sv -h` |

`sv uninstall` keeps your files in the shared folder (`/Users/Shared/sv-$USER`) and deletes only what SandVault put there: the `_sandvault/` folder (including deploy keys) and `SANDVAULT-README.md`.

For more on rebuilding and permission problems, see [Troubleshooting](@/docs/sv/troubleshooting.md).

+++
title = "Troubleshooting"
description = "Fix a misbehaving SandVault sandbox: rebuild or reinstall, clear the keychain security popup, and fix umask permission errors."
weight = 140
+++

## Rebuild or reinstall

This fixes most problems, and keeps your files in the shared folder:

```bash
sv --rebuild build
```

If that doesn't help, reinstall the sandbox. This deletes its deploy keys.

```bash
sv uninstall
sv build
```

## Security popup asking for the login keychain

macOS may show a dialog about the login keychain ([screenshot](https://webcoyote.github.io/images/shared/sandvault/security-keychain.jpg)). This can happen when files you copied into the shared folder have the wrong permissions. Rebuild once to fix them:

```bash
sv --rebuild build
```

## "Permission denied" errors from a restrictive umask

Your `umask` sets the permissions of new files. A strict one, such as `077`, can stop the sandbox from reading files it needs. Check yours:

```bash
umask
```

If it isn't `022`, run:

```bash
sv --fix-permissions
```

If you installed Homebrew with a strict `umask`, you may also need to let other users read its folder:

```bash
sudo chmod -R o+rX /opt/homebrew
```

## swift or xcodebuild fails

They have a sandbox of their own, which can't run inside SandVault. See [Nested sandboxes](@/docs/sv/nested-sandboxes.md).

## Still stuck?

Add `-v`, `-vv` or `-vvv` to any `sv` command to see more detail. Report bugs on [GitHub](https://github.com/webcoyote/sandvault/issues).

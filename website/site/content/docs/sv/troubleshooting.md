+++
title = "Troubleshooting"
description = "Fix a misbehaving SandVault sandbox: rebuild or reinstall, clear the keychain security popup, and fix umask permission errors."
weight = 140
+++

## Rebuild or reinstall

If your sandbox misbehaves, a rebuild or an uninstall/reinstall usually fixes it. Both keep your files in the shared sandbox folder. An uninstall deletes only what SandVault put there, including deploy keys.

```bash
# Force rebuild
sv --rebuild build

# Uninstall, then reinstall
sv uninstall
sv build
```

## Security popup asking for the login keychain

**Symptom:** a macOS security dialog about the login keychain appears. ([See a screenshot of the dialog.](https://webcoyote.github.io/images/shared/sandvault/security-keychain.jpg))

**Cause:** files in the shared SandVault folder (`/Users/Shared/sv-$USER`) may not have the correct ACLs. This happens when another user's files are copied into that folder.

**Fix:** run a rebuild, or add the rebuild flag to any command. You only need to do this once.

```bash
sv --rebuild build
sv -r shell
```

## "Permission denied" errors from a restrictive umask

**Symptom:** `sv` reports "Permission denied" errors.

**Cause:** your shell may have a restrictive `umask`, such as `077` instead of the default `022`. Check it:

```bash
umask
```

SandVault detects this and warns you.

**Fix:** add `--fix-permissions`, either on its own or with `build`:

```bash
sv --fix-permissions
sv --fix-permissions build
```

If you installed Homebrew while using a restrictive umask, you may also need to fix its directory permissions:

```bash
sudo chmod -R o+rX /opt/homebrew
```

## Still stuck?

- Add `-v`, `-vv`, or `-vvv` to any `sv` command for more verbose output.
- Report bugs at [github.com/webcoyote/sandvault](https://github.com/webcoyote/sandvault).

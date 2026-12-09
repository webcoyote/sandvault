+++
title = "Security model"
description = "What SandVault's sandbox can and cannot access, and how a limited user account plus sandbox-exec provide defense in depth."
weight = 130
+++

## Two layers of defense

SandVault isolates agents with two independent mechanisms:

1. **A limited macOS user account** (`sandvault-$USER`). Commands run as this standard user, in its own macOS login context, not yours. Ordinary Unix file permissions keep it out of your files.
2. **macOS `sandbox-exec`**, which further restricts what resources the processes can reach.

If one layer fails, the other still applies. You can turn off the second layer with `-x` / `--no-sandbox` when a tool needs it; see [Nested sandboxes](@/docs/sv/nested-sandboxes.md) for what that costs.

## What the sandbox can and cannot do

The sandbox:

- Cannot access your home directory.
- Runs with standard user privileges.
- Cannot write anywhere outside its shared folder, its home directory and the temporary directories.
- Has no access to mounted drives.

## Filesystem access

```text
- writable:  /Users/Shared/sv-$USER         -- only accessible by you & sandvault-$USER
- writable:  /Users/sandvault-$USER         -- sandvault's home directory
- writable:  /tmp, /var/folders, /dev       -- temporary directories and devices
- readable:  /usr, /bin, /etc, /opt         -- system directories
- no access: /Users/*                       -- other user directories
- no access: /Volumes/*                     -- mounted/remote/network drives (the main disk stays readable)
- no access: /dev/disk*, /dev/bpf*          -- raw disks and packet capture
- no access: /Library/Keychains            -- system keychains, except System.keychain
```

The shared folder `/Users/Shared/sv-$USER` is where you and the sandbox exchange files. Use [`sv-clone`](@/docs/sv/sv-clone.md) to copy repositories into it.

## Things to keep in mind

The sandbox limits what an agent can reach, but some features deliberately relax limitations. Know their trade-offs:

- **Files from the sandbox are untrusted.** Do not run `git fetch sandvault` on the host; the repository's config is sandbox-writable. See [Cloning repositories](@/docs/sv/sv-clone.md#remotes-for-local-repositories).
- **Running without `sandbox-exec`** (`-x` / `--no-sandbox`) removes protection for removable drives under `/Volumes/...` and for world-writable (`o+w`) files. See [Nested sandboxes](@/docs/sv/nested-sandboxes.md#option-2-run-without-sandbox-exec-x).
- **Chrome runs with `--no-sandbox`.** Pages don't get Chrome's own per-page sandbox. See [Browser automation](@/docs/sv/browser.md).
- **GitHub tokens can leak through prompt injection.** Issue and PR text is untrusted input; anything the token can read, a prompt-injected agent can send elsewhere. See [GitHub access](@/docs/sv/github.md#security-caveats).
- **Deploy keys are read-only unless you pass `-w`.** See [Cloning repositories](@/docs/sv/sv-clone.md#deploy-keys).
- **The clipboard is isolated, except for OSC 52.** The sandbox's `pbcopy` and `pbpaste` cannot touch your clipboard. But any program in a session can write the terminal escape sequence OSC 52, and whether that reaches your clipboard is your terminal's setting. Set your terminal to refuse OSC 52, or to ask. See [Clipboard](@/docs/sv/clipboard.md).
- **SSH keys you authorize can log in to the sandbox user.** Manage them in `~/.config/codeofhonor/sandvault/authorized_keys.d/`. See [Usage](@/docs/sv/usage.md#authorize-additional-ssh-keys).

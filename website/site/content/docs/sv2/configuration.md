+++
title = "Configuration"
description = "Copy your dotfiles into every sv2 sandbox home, and files into the top of every workspace."
weight = 40
+++

`sv2` keeps two directories on your Mac whose contents it copies into each profile: one for the sandbox home, one for the workspace.

| Directory | Copied to |
|---|---|
| `~/.config/sandvault2/home/` | Each profile's sandbox home |
| `~/.config/sandvault2/root/` | The top of each profile's workspace |

> **Warning:** Do not put secrets in either directory. Every sandbox of yours gets what is in them.

## Files for the sandbox home

Put the files you want in every sandbox home, such as `.zshrc`, `.gitconfig` or a `bin` directory, into:

```text
~/.config/sandvault2/home/
```

They are copied into a profile's sandbox home when you next run `sv2` in that profile, and again whenever the directory has changed. `sv2` says so when it copies, and `sv2 doctor` shows which profiles are up to date.

## Files for the workspace

Files you want at the top of every profile's workspace (`/Users/sandvault/$USER/PROFILE`), such as an `AGENTS.md` or a `.claude` directory, go into:

```text
~/.config/sandvault2/root/
```

They are copied the same way, and under the same rules, as the home directory. The sandbox account does the copying, so the copies belong to it.

## How copying works

Both directories follow the same rules:

- **Symbolic links are followed.** A link to a file kept elsewhere arrives as the file.
- **Files of the same name are replaced.** A file in the sandbox with the same name as one of yours is overwritten.
- **Nothing is deleted while a profile exists.** A file you take out of the directory stays in the sandboxes it was already copied to. When you remove a profile, files copied from `~/.config/sandvault2/root` that are still unchanged are deleted from its workspace, along with directories left empty, so an otherwise empty workspace can go too.
- **Changes in the sandbox are temporary.** A change made inside the sandbox to a copied file lasts until your own copy changes.

### Turning copying off

Set `SV_NO_SYNC` to turn off both copies.

## What a session's environment says

Every session has these, under the same names `sv` uses, so a script reads one name in either:

| Variable | Value |
|---|---|
| `SV_SESSION_ID` | A new UUID for each session. Set means "in a sandbox". |
| `SV_HOST_USER` | Your user name on the Mac. |
| `SV_PROFILE` | The profile's name, `default` for the default profile. |
| `SV_WORKSPACE` | The profile's workspace, `/Users/sandvault/$USER/PROFILE`. |

`sv` sets the same four, and keeps `SHARED_WORKSPACE` beside `SV_WORKSPACE`.

## Paths that point into your home

The sandbox cannot read your home directory, so paths in these files that point into it will not work there. A `.gitconfig` that names a hooks directory is one example: keep the hooks in `~/.config/sandvault2/home` too, and name them by their place in the sandbox home.

## PATH and shell startup files

- `sv2` puts `~/.local/bin`, `~/bin` and Homebrew ahead of the system's directories in `PATH` **after** your startup files have run, so a `.zprofile` of yours cannot undo it.
- `.zprofile` runs once a session, and what it exports reaches both the agent and the shell.
- Aliases and functions defined in `.zprofile` do **not** reach an interactive `sv2 shell`, which is not a login shell (so that macOS does not reorder `PATH` again). Define those in `.zshrc`.

## Related

- Your git identity in the sandbox: [Git and GitHub](@/docs/sv2/git-and-github.md#your-name-on-commits).
- The rules of the sandbox itself: [Policies](@/docs/sv2/policies.md).

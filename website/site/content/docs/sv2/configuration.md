+++
title = "Configuration"
description = "Copy your dotfiles into every sv2 sandbox home, and files into the top of every workspace."
weight = 40
+++

To use your own dotfiles, scripts or other files in every sandbox, put them in one of these folders on your Mac:

| Folder | Copied to |
|---|---|
| `~/.config/sandvault2/home/` | The home folder of each of your sandboxes |
| `~/.config/sandvault2/root/` | The top of each of your workspaces |

> **Warning:** Don't put secrets in either folder. Every one of your sandboxes gets a copy, and an agent can read it and send it out.

For example, to use your zsh and git settings:

```bash
mkdir -p ~/.config/sandvault2/home
cp ~/.zshrc ~/.gitconfig ~/.config/sandvault2/home/
```

Check the files for tokens and passwords first.

## When files are copied

`sv2` copies the files the next time you run it in a profile, and again whenever you change them. `sv2 doctor` shows which profiles are up to date.

- **Your version wins.** A file with the same name in the sandbox is replaced. Changes an agent makes to its copy last until you next change yours.
- **Removing a file from the folder doesn't remove it from sandboxes** that already have it.
- **Links are followed.** If you link to a file somewhere else, the sandbox gets the file itself.

Set `SV_NO_SYNC` in your environment to turn off copying.

## Detect a sandbox in a script

These environment variables are set in every session:

| Variable | Value |
|---|---|
| `SV_SESSION_ID` | A different ID for each session. If it's set, the script is running in a sandbox. |
| `SV_HOST_USER` | Your macOS username. |
| `SV_PROFILE` | The profile's name. |
| `SV_WORKSPACE` | The profile's workspace, `/Users/sandvault/$USER/PROFILE`. |

The older `sv` sets the same variables.

## Related

- [Your name on commits](@/docs/sv2/git-and-github.md#your-name-on-commits)
- [Policies](@/docs/sv2/policies.md): what the sandbox may reach

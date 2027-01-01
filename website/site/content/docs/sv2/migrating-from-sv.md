+++
title = "Migrating from sv"
description = "Move an sv workspace into an sv2 profile with sv2 profile migrate, what carries over, and how to go back."
weight = 110
+++

`sv2 profile migrate` moves your files from an [`sv`](@/docs/sv/_index.md) workspace to an `sv2` profile. `sv` stays installed, and you can [move back](#going-back-to-sv).

These don't move, so plan to set them up again:

- **Agent logins.** Log in again in a session.
- **Deploy keys and GitHub tokens.** Make new ones with [`sv2 github`](@/docs/sv2/git-and-github.md).
- **The agents' own settings and memory,** which are in the old sandbox's home folder.
- **Anything that stores the full path of a project.** Recreate Python virtual environments, and run `direnv allow` again.

## Move a workspace

1. Install `sv2`, and quit any `sv` sessions:

   ```bash
   brew upgrade sandvault
   sv2 install
   ```

2. See what would move:

   ```bash
   sv2 profile migrate --dry-run
   ```

3. Move it:

   ```bash
   sv2 profile migrate            # the default sv workspace
   sv2 profile migrate research   # the sv profile "research"
   ```

   If you have an `sv` profile that is itself named `default`, give it another name:

   ```bash
   sv2 profile migrate NAME --from /Users/Shared/sv-$USER-default
   ```

4. Read the list at the end. It shows anything that needs your attention, with the command to run.

5. **Check your shared configuration.** For the default workspace, your files in `sv`'s `user/` folder are copied to `~/.config/sandvault2/home`.

   > **Warning:** An agent could have changed those files, and every `sv2` sandbox now gets them. Look them over before you start a session.

Migrating never replaces a file. If `sv2`'s workspace already has something with the same name, that item stays where it was, and is listed. If the move is interrupted, run the command again.

For a profile other than the default, `user/` isn't copied. `sv2` lists how its files differ so that you can choose.

## What is different from sv

- **Projects can stay where they are.** Run `sv2` in a git repository of yours, and the agent [works in its own copy](@/docs/sv2/git-copies.md). You don't need `sv-clone`.
- **Each profile has a policy** that sets what it can reach. The default one blocks `ps`, `pgrep` and `pkill`. See [Policies](@/docs/sv2/policies.md).
- **The browser and iOS simulator are settings of a profile,** not options of a session. The simulator runs in the sandbox's account, without a window.
- **You need your password only** to install, uninstall, and allow or deny users.
- **You can add agents** with a [configuration file](@/docs/sv2/custom-agents.md).

### Removed features

| Removed | Use instead |
|---|---|
| `sv-clone` and the `/sv` skill | [Your own clone](@/docs/sv2/git-copies.md), and [`sv2 github key`](@/docs/sv2/git-and-github.md#deploy-keys) for a deploy key |
| `sv-gh-token` | [`sv2 github token`](@/docs/sv2/git-and-github.md#a-read-only-token-for-gh) |
| SSH mode (`--ssh`) | Not needed for tmux or screen. For `ssh localhost` in a session, see [SSH to self](@/docs/sv2/ssh-to-self.md). |
| `SANDVAULT_ARGS` | [Options a profile keeps](@/docs/sv2/usage.md#options-a-profile-keeps), or a shell alias |
| `--fix-permissions` | `sv2 repair` |
| `--ios-gui` | None. The simulator has no window. |
| The agentsview setup | None |
| Running `sv` inside `sv` | None |

### Changes for your scripts

`$USER` is your macOS username, and `PROFILE` is the profile's name.

| | `sv` | `sv2` |
|---|---|---|
| Workspace | `/Users/Shared/sv-$USER`, or `/Users/Shared/sv-$USER-PROFILE` | `/Users/sandvault/$USER/PROFILE` |
| Sandbox home | `/Users/sandvault-$USER`, or `/Users/sandvault-$USER-PROFILE` | `/Users/sv2-$USER-PROFILE` |
| Sandbox account | `sandvault-$USER`, or `sandvault-$USER-PROFILE` | `sv2-$USER-PROFILE` |
| Your own scripts | `user/bin` in the workspace | `~/.config/sandvault2/home/bin` |
| Browser address | `$SV_BROWSER_ENDPOINT` in the whole session | `$SV_BROWSER_ENDPOINT` in a command run with `sv-browser run` |
| iOS simulator | HTTP requests to `$SV_IOS_SIMULATOR_ENDPOINT` | `xcrun simctl` and `iosef`, with `sv-simulator run` |

In `sv2`, the default profile's name, `default`, is part of its paths.

`SV_WORKSPACE`, `SV_SESSION_ID`, `SV_HOST_USER` and `SV_PROFILE` work in both. `sv2` doesn't set `SHARED_WORKSPACE`, `INITIAL_DIR` or `SV_VERBOSE`.

## If something doesn't work afterwards

- **The sandbox can't open a file.** Run `sv2 repair PATH`. Migrating lists any files whose permissions it couldn't fix.
- **The iOS simulator fails with `OSLogErrorDomain Code=6`.** `sv` left folders behind that block it. Quit all `sv` sessions and run `sv2 doctor`, which prints the command that removes them.
- **You want to know what was moved.** Each run has a log: `~/.local/state/sandvault2/logs/migrate-PROFILE-DATE-TIME.log`.

## Going back to sv

These steps are for the default profile.

1. Quit all `sv2` sessions, then remove the profile. Files in the workspace are kept.

   ```bash
   sv2 profile remove default
   ```

2. Make sure the `sv` workspace exists:

   ```bash
   sv build
   ```

3. Move the files back:

   ```bash
   find /Users/sandvault/$USER/default -mindepth 1 -maxdepth 1 \
       -exec mv -n {} /Users/Shared/sv-$USER/ \;
   ```

   This never replaces a file. Look in `/Users/sandvault/$USER/default` afterwards for anything left over.

4. Fix the permissions for `sv`:

   ```bash
   sv --rebuild build
   ```

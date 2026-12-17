+++
title = "Migrating from sv"
description = "Move an sv workspace into an sv2 profile with sv2 profile migrate, what carries over, and how to go back."
weight = 110
+++

`sv2 profile migrate` moves an [`sv`](@/docs/sv/_index.md) workspace into an `sv2` profile. Your files are renamed into `/Users/sandvault/$USER/PROFILE`, on the same disk, and never copied. `sv` stays installed and is not changed.

## What is different from sv

- **No password after the install.** `sudo` is needed to install, to uninstall, and to allow or deny a user. Creating, entering and removing sandboxes needs none, and works for users who are not administrators (when granted permission by an administrator).
- **Profiles.** Each profile is a sandbox of its own: its own macOS account, home directory and workspace.
- **`sv2` does no work inside the sandbox's directories.** Neither `sv2` nor its root helper reads, writes or runs tools in a workspace or a sandbox home; the sandbox account does that itself. Most of the ways out of the `sv` sandbox that were found and fixed were of that kind. See [Security](@/security.md#the-rule-sv2-is-built-on).
- **No nested sandboxes.** `sv2` can't be run from inside a sandbox, because macOS `sandbox-exec` doesn't support nesting. `sv` imitated nesting; `sv2`, with its separate profiles, doesn't.
- **Default-deny sandbox.** The `sandbox-exec` configuration starts from "deny everything" to minimize attack surface, and each profile has a [policy](@/docs/sv2/policies.md) you can change.
- **No `ps`, `pgrep` or `pkill` by default.** They show the command lines of every user's processes, so the default policy refuses them. See [Process list](@/docs/sv2/process-list.md) to allow them for a profile.
- **Agents are added with a configuration file.** You don't need to change `sv2` to add one. See [Custom agents](@/docs/sv2/custom-agents.md).

### Removed features

These `sv` features are not in `sv2`:

| Removed | Replacement |
|---|---|
| SSH mode (`--ssh`) | None needed for tmux or screen, which work without it. Inbound SSH from other machines is out of scope. |
| `sv-clone` and the `/sv` skill | [`sv2 github key`](@/docs/sv2/git-and-github.md) |
| The agentsview setup | None |
| Nested `sv` | None |
| `SANDVAULT_ARGS` | A shell alias |
| `--fix-permissions` | `sv2 profile repair` |

### A session, side by side

What a script or an agent finds in a session of each. `$USER` is your user name on the Mac, and `PROFILE` the profile's name.

| | `sv` | `sv2` |
|---|---|---|
| Workspace | `/Users/Shared/sv-$USER`, or `/Users/Shared/sv-$USER-PROFILE` | `/Users/sandvault/$USER/PROFILE`. The default profile is named `default`. |
| Sandbox account and its group | `sandvault-$USER`, or `sandvault-$USER-PROFILE` | `sv2-$USER-PROFILE`, so `sv2-$USER-default` for the default profile |
| Sandbox home | `/Users/sandvault-$USER`, or `/Users/sandvault-$USER-PROFILE` | `/Users/sv2-$USER-PROFILE` |
| `SV_WORKSPACE` | The workspace (since sandvault 1.48.0) | The workspace |
| `SHARED_WORKSPACE` | The workspace | Not set |
| `SV_SESSION_ID`, `SV_HOST_USER`, `SV_PROFILE` | Set. `SV_PROFILE` is `default` for the default profile. | The same |
| Set only by `sv` | `INITIAL_DIR` and `SV_VERBOSE`; `SV_NO_SANDBOX` and `SV_NATIVE_INSTALL` when their options are given | None of these |
| `PATH`, first to last | The workspace's `user/bin` and `user/.local/bin`, then `~/bin`, `~/.local/bin`, Homebrew, the system's | `~/.local/bin`, `~/bin`, `sv2`'s `pbcopy` and `pbpaste`, Homebrew, the system's. A `bin` in `~/.config/sandvault2/home` becomes `~/bin`. Before sandvault 1.49.0, a login shell the session did not start itself (a herdr or tmux pane, `zsh -l`) had the system's directories first. |
| `--ios` | A simulator on the host, run as you. The session reaches it through an HTTP bridge, at `$SV_IOS_SIMULATOR_ENDPOINT` with the token in `$SV_IOS_BRIDGE_TOKEN`. `--ios-gui` shows its window. | No option: a profile on the policy `sv2/default-ios` can run simulators in every session, with no window, as the sandbox account. The agent makes and drives them with `xcrun simctl` and `iosef`. See [iOS simulator](@/docs/sv2/ios-simulator.md). |
| Credentials | None of yours. `sv-gh-token` installs a token for `gh`; `sv-clone -k` (or `-w`) makes a deploy key. | None of yours. `sv2 github token login` installs a token for `gh`; `sv2 github key` makes a deploy key. See [Git and GitHub](@/docs/sv2/git-and-github.md). |

The two credentials do the same in both, and neither carries over: make them again for `sv2`.

- **The `gh` token** is a fine-grained one: classic tokens are refused. Made as GitHub's form is filled in for you, it can read issues, pull requests, files, CI runs and CI status, and write nothing: no new issue, pull request or comment. It reaches only the repositories chosen on GitHub's form; for any other, GitHub answers `Resource not accessible by personal access token`.
- **`gh auth refresh -s SCOPE` cannot widen it.** A fine-grained token has no scopes, only the permissions chosen on GitHub's form. The command starts `gh`'s own browser login instead, for a token with at least the `repo` scope, which can write to every repository you can reach. Don't complete it: make a new token on GitHub's form and install it with `sv2 github token login`.
- **A deploy key** lets `git` reach one repository over SSH (`git@github.com:...`): read-only, or with push when made with `--write` (`-w` for `sv-clone`). It does nothing for `https://` addresses or for `gh`.

## Steps

### 1. Look first

```bash
sv2 profile migrate --dry-run
```

### 2. Move

```bash
sv2 profile migrate            # /Users/Shared/sv-$USER   -> the sv2 profile "default"
sv2 profile migrate research   # /Users/Shared/sv-$USER-research -> the sv2 profile "research"
```

An existing `sv` profile named `default` needs a name of its own:

```bash
sv2 profile migrate NAME --from /Users/Shared/sv-$USER-default
```

## What `sv2 profile migrate` does

- **Reports as it goes.** It prints one line for each step (move, repair, fix the repositories, copy settings) with what it did, shows progress while it works, and ends with a numbered list of anything that needs you, each with an example and the command to run.
- **Logs every detail.** Each entry moved, skipped, repaired or copied goes to a log it names at the end: `~/.local/state/sandvault2/logs/migrate-PROFILE-DATE-TIME.log`.
- **Creates the sv2 profile** when there is none.
- **Never replaces anything.** It moves each entry at the top of the workspace. A name the sv2 workspace already has is skipped and listed. Run it again after a stop halfway and it goes on; after a run that finished, it moves nothing.
- **Repairs permissions.** It gives what it moved the access `sv2 profile repair` gives, and lists what it could not repair with what to do. Files that `sv`'s sandbox account still owns are made yours too, with no `sudo`.
- **Handles hard links.** A file with a second hard link (cargo's `target/` and pnpm's `node_modules/` are full of them) cannot be repaired, because its other name may be outside the workspace. In a session, the sandbox gives each such name a file of its own, an APFS clone, which takes no extra space. A file the sandbox cannot read is left, and listed.
- **Fixes repositories.** In a session of the profile, the sandbox repairs the paths that linked git worktrees record (`git worktree repair`), and removes a `core.sshCommand` that `sv-clone` set to a key in `_sandvault`.
- **Copies your settings, for the default workspace only.** It copies `sv`'s `user/` into `~/.config/sandvault2/home`, since `sv2` has one such directory for every profile. For another profile it lists how that profile's `user/` differs, and copies nothing. It copies only files and directories: no symbolic links, no file with a second hard link, and no `.git`. It replaces nothing already there.

> **Warning:** `sv`'s sandbox could write `user/`. Look over what was copied into `~/.config/sandvault2/home` before your next session: every profile gets it. See [Configuration](@/docs/sv2/configuration.md).

## What does not carry over

- **Agent logins.** They are in the Keychain of `sv`'s account. Log in again in a session.
- **Deploy keys.** `sv`'s stay in `_sandvault`; make new ones using `sv2 github key`.
- **The `sv` sandbox home** (`/Users/sandvault-$USER`), with the agents' settings and memory in it.
- **Other absolute paths.** Anything else that recorded the old path breaks: Python virtual environments (make them again), direnv's list of allowed `.envrc` files (run `direnv allow` again), and the project memory of agents that keep it by path.

## After migrating: the iOS simulator

`sv`'s sandbox account may have left directories in `/private/var/tmp`, named `com.apple.SERVICE`, that only it can use. A service of an `sv2` sandbox that needs a directory of the same name can't write there. The symptom is far from the cause: inside the iOS simulator, logging fails with `OSLogErrorDomain Code=6` (`_OSLogErrorPOSIXErrno=13`), and simulator services break.

`sv2 profile migrate` lists such entries under "Needs your attention", and `sv2 doctor` reports them afterwards, each with the command that removes them. Neither removes anything itself. Run the command once no `sv` session is open:

```bash
sv2 doctor
```

## Going back to sv

To move a profile's files from `sv2` back to `sv`:

### 1. Remove the sv2 profile

Quit sv2 sessions first, then remove the profile. Note: removing the profile is safe, as it does not delete its workspace files.

```bash
sv2 profile remove
```

### 2. Make the sv workspace

```bash
sv build
```

This creates `sv`'s account and workspace if they're gone, so the files have somewhere to go.

### 3. Move the files back

Move every entry, including names that start with a dot:

```bash
find /Users/sandvault/$USER/default -mindepth 1 -maxdepth 1 \
    -exec mv -n {} /Users/Shared/sv-$USER/ \;
```

`mv -n` never replaces anything: an entry whose name the `sv` workspace already has stays where it is, so look in `/Users/sandvault/$USER/default` afterwards for anything left over.

### 4. Give them sv's owner and access

```bash
sv --rebuild build
```

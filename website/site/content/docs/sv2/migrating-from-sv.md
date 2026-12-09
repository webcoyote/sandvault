+++
title = "Migrating from sv"
description = "Move an sv workspace into an sv2 profile with sv2 migrate, what carries over, and how to go back."
weight = 110
+++

`sv2 migrate` moves an [`sv`](@/docs/sv/_index.md) workspace into an `sv2` profile. Your files are renamed into `/Users/sandvault/$USER/PROFILE`, on the same disk, and never copied. `sv` stays installed and is not changed.

## What is different from sv

- **No password after the install.** `sudo` is needed to install, to uninstall, and to allow or deny a user. Creating, entering and removing sandboxes needs none, and works for users who are not administrators (when granted permission by an administrator).
- **Profiles.** Each profile is a sandbox of its own: its own macOS account, home directory and workspace.
- **`sv2` does no work inside the sandbox's directories.** Neither `sv2` nor its root helper reads, writes or runs tools in a workspace or a sandbox home; the sandbox account does that itself. Most of the ways out of the `sv` sandbox that were found and fixed were of that kind. See [Security](@/security.md#the-rule-sv2-is-built-on).
- **No nested sandboxes.** `sv2` can't be run from inside a sandbox, because macOS `sandbox-exec` doesn't support nesting. `sv` imitated nesting; `sv2`, with its separate profiles, doesn't.
- **Default-deny sandbox.** The `sandbox-exec` configuration starts from "deny everything" to minimize attack surface, and each profile has a [policy](@/docs/sv2/policies.md) you can change.
- **Agents are added with a configuration file.** You don't need to change `sv2` to add one. See [Custom agents](@/docs/sv2/custom-agents.md).

### Removed features

These `sv` features are not in `sv2`:

| Removed | Replacement |
|---|---|
| SSH mode (`--ssh`) | None needed for tmux or screen, which work without it. Inbound SSH from other machines is out of scope. |
| `sv-clone` and the `/sv` skill | [`sv2 deploy-key`](@/docs/sv2/git-and-github.md) |
| The agentsview setup | None |
| Nested `sv` | None |
| `SANDVAULT_ARGS` | A shell alias |
| `--fix-permissions` | `sv2 repair` |

## Steps

### 1. Quit your `sv` sessions

If any of its processes are still running, `sv2 migrate` asks to stop them (with `sudo`) before it moves anything.

### 2. Make the files yours

```bash
sv --fix-permissions                 # the default workspace
sv --profile P --fix-permissions     # a profile P
```

An `sv` older than the current release leaves directories its sandbox made as they are. In that case `sv2 migrate` stops before moving anything and prints the command that makes them yours.

### 3. Look first

```bash
sv2 migrate --dry-run
```

It lists what would move and what stays, and what to deal with first.

### 4. Move

```bash
sv2 migrate      # /Users/Shared/sv-$USER   -> the sv2 profile "default"
sv2 migrate P    # /Users/Shared/sv-$USER-P -> the sv2 profile "P"
```

Run `sv2 migrate P` for each `sv` profile P.

An `sv` profile that was itself named `default` needs a name of its own:

```bash
sv2 migrate NAME --from /Users/Shared/sv-$USER-default
```

`--from PATH` names a workspace somewhere else. It has to hold `_sandvault` or `SANDVAULT-README.md`, as every `sv` workspace does, so that a wrong path moves nothing.

### 5. Make new deploy keys

For each repository that used an `sv` deploy key, make a new one with the command `sv2 migrate` prints:

```bash
sv2 deploy-key OWNER/REPO            # read-only
sv2 deploy-key OWNER/REPO --write    # if it should push
```

See [Git and GitHub](@/docs/sv2/git-and-github.md#deploy-keys).

## What `sv2 migrate` does

- **Reports as it goes.** It prints one line for each step (move, repair, fix the repositories, copy settings) with what it did, shows progress while it works, and ends with a numbered list of anything that needs you, each with an example and the command to run.
- **Logs every detail.** Each entry moved, skipped, repaired or copied goes to a log it names at the end: `~/.local/state/sandvault2/logs/migrate-PROFILE-DATE-TIME.log`.
- **Creates the sv2 profile** when there is none.
- **Never replaces anything.** It moves each entry at the top of the workspace. A name the sv2 workspace already has is skipped and listed. Run it again after a stop halfway and it goes on; after a run that finished, it moves nothing.
- **Repairs permissions.** It gives what it moved the access `sv2 repair` gives, and lists what it could not repair with what to do. Files that `sv`'s sandbox account still owns are made yours too, with no `sudo`.
- **Handles hard links.** A file with a second hard link (cargo's `target/` and pnpm's `node_modules/` are full of them) cannot be repaired, because its other name may be outside the workspace. In a session, the sandbox gives each such name a file of its own, an APFS clone, which takes no extra space. A file the sandbox cannot read is left, and listed.
- **Fixes repositories.** In a session of the profile, the sandbox repairs the paths that linked git worktrees record (`git worktree repair`), and removes a `core.sshCommand` that `sv-clone` set to a key in `_sandvault`.
- **Copies your settings, for the default workspace only.** It copies `sv`'s `user/` into `~/.config/sandvault2/home`, since `sv2` has one such directory for every profile. For another profile it lists how that profile's `user/` differs, and copies nothing. It copies only files and directories: no symbolic links, no file with a second hard link, and no `.git`. It replaces nothing already there.

> **Warning:** `sv`'s sandbox could write `user/`. Look over what was copied into `~/.config/sandvault2/home` before your next session: every profile gets it. See [Configuration](@/docs/sv2/configuration.md).

## What does not carry over

- **Agent logins.** They are in the Keychain of `sv`'s account. Log in again in a session.
- **Deploy keys.** `sv`'s stay in `_sandvault`; make new ones (step 5).
- **The `sv` sandbox home** (`/Users/sandvault-$USER`), with the agents' settings and memory in it.
- **What stays in the `sv` workspace:** `_sandvault`, `SANDVAULT-README.md`, `user`, `_tests`, and directories named like `tmp.AbCdE12345`.
- **Other absolute paths.** Anything else that recorded the old path breaks: Python virtual environments (make them again), direnv's list of allowed `.envrc` files (run `direnv allow` again), and the project memory of agents that keep it by path.

## And back

To return a profile's files to `sv`:

1. Remove the sv2 profile. It keeps a workspace with files in it, and makes them yours:

   ```bash
   sv2 profile remove P
   ```

2. Move the entries back, including names that start with a dot. For sv2's `default`, the destination is `/Users/Shared/sv-$USER`:

   ```bash
   mv /Users/sandvault/$USER/P/* /Users/Shared/sv-$USER-P/
   ```

3. Give them `sv`'s owner and access again:

   ```bash
   sv --fix-permissions                 # or: sv --profile P --fix-permissions
   ```

4. Worktree paths are wrong again: run `git worktree repair` in each repository with linked worktrees, in an `sv` session. Repositories that need a deploy key need one from `sv-clone` again.

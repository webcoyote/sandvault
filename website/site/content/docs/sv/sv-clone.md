+++
title = "Cloning repositories"
description = "Use sv-clone to copy a local or remote Git repository into the SandVault shared workspace, start an agent there, and bring changes back safely."
weight = 40
+++

The sandbox cannot read your home directory. `sv-clone` runs as you, clones a repository into the shared workspace, and then starts an `sv` session in the clone.

## Clone and open a repository

```text
sv-clone [OPTIONS] URL_OR_LOCAL_PATH [-- SV_ARGS]
```

The clone goes to `/Users/Shared/sv-$USER/repos/<git-repository>`.

```bash
sv-clone https://github.com/webcoyote/sandvault.git -- codex
sv-clone ~/src/my-app -- codex
sv-clone https://github.com/webcoyote/sandvault.git -- shell
sv-clone ../my-app -- shell
```

- For a local clone, give a full or relative path that includes a directory name. The repository must have an `origin` remote; `sv-clone` stops if it doesn't.
- If the clone already exists, `sv-clone` doesn't clone again: it fetches inside the sandbox, from `origin` for a URL, or from a bundle of your local repository's `HEAD`.
- Everything after `--` is passed to `sv`. If you don't give an `sv` command, it defaults to `shell`.
- To pass arguments through to the agent too, add a second `--`:

```bash
sv-clone ~/src/my-app -- claude -- --model opus
```

## Options

| Option | Meaning |
|---|---|
| `-P`, `--profile NAME` | Clone into a named [profile](@/docs/sv/profiles.md)'s workspace |
| `-k`, `--repo-deploy-key` | Create a per-repository deploy key and upload it to GitHub (read-only) |
| `-w`, `--allow-repo-write` | Allow the deploy key to push to this repository (implies `-k`) |
| `-v`, `--verbose` | Verbose output; `-vv` / `-vvv` for more |
| `-h`, `--help` | Show help |

Run `sv-clone --help` for the full list.

### Deploy keys

The sandbox user has no Git credentials of its own. `-k` gives the sandbox pull access to one GitHub repository; `-w` also allows push. Write access is never granted unless you ask for it with `-w`, because agents run in permission-bypass mode.

```bash
sv-clone -k git@github.com:org/repo.git -- claude
```

> **Note:** `-k`/`-w` are refused when the source is a local repository inside the sandbox workspace, or one writable by the sandbox group, because the sandbox could control its remote URL. Pass an explicit URL instead.

## Remotes for local repositories

When you clone a local repository, SandVault also adds (or updates) a remote named `sandvault` in your original repository. It points at `/Users/Shared/sv-$USER/repos/<git-repository>`.

> **Warning:** Do not run `git fetch sandvault` on the host. The `sandvault` remote points into the sandbox-writable workspace, so its Git config (hooks, fsmonitor, and so on) is untrusted.

## Bring changes back

Have the sandbox write a bundle, then fetch the bundle on the host:

```bash
# Inside the sandbox:
git bundle create /Users/Shared/sv-$USER/tmp/changes.bundle HEAD
# On the host:
git fetch /Users/Shared/sv-$USER/tmp/changes.bundle
```

For read-only GitHub API access (issues, PRs, CI logs) alongside a deploy key, see [GitHub access](@/docs/sv/github.md).

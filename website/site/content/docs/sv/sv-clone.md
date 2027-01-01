+++
title = "Cloning repositories"
description = "Use sv-clone to copy a local or remote Git repository into the SandVault shared workspace, start an agent there, and bring changes back safely."
weight = 40
+++

The sandbox can't read your home folder. `sv-clone` copies a git repository into the shared folder and starts a session there.

```bash
sv-clone ~/src/my-app -- claude                              # a repository on your Mac
sv-clone https://github.com/webcoyote/sandvault.git -- codex # one on GitHub
```

The copy goes to `/Users/Shared/sv-$USER/repos/NAME`.

## Bring changes back

> **Warning:** Don't run git in the sandbox's copy, or fetch from it, in your own account. That includes `git fetch sandvault`. An agent can change the copy's settings so that git runs a program **as you**, outside the sandbox.

To get the agent's commits safely, have the sandbox pack them into one file, and fetch from that:

```bash
# In the sandbox, in the repository:
git bundle create /Users/Shared/sv-$USER/tmp/changes.bundle HEAD

# On your Mac, in your own repository:
git fetch /Users/Shared/sv-$USER/tmp/changes.bundle
git diff HEAD...FETCH_HEAD     # review the changes
git merge FETCH_HEAD           # take them
```

Read the changes before you merge, build or run them.

When you copy a repository from your Mac, `sv-clone` also adds a remote named `sandvault` to your original. It points to the sandbox's copy, so the warning above applies to it.

## Clone options

```text
sv-clone [OPTIONS] URL_OR_LOCAL_PATH [-- SV_ARGS]
```

| Option | Meaning |
|---|---|
| `-P`, `--profile NAME` | Use a [profile](@/docs/sv/profiles.md) |
| `-k`, `--repo-deploy-key` | Let the sandbox pull from this GitHub repository |
| `-w`, `--allow-repo-write` | Let it push too |
| `-v`, `--verbose` | Show more detail. `-vv` and `-vvv` show more still. |
| `-h`, `--help` | Show help |

- Everything after `--` goes to `sv`. Without it, `sv-clone` opens a shell. To pass arguments to the agent, add a second `--`:

  ```bash
  sv-clone ~/src/my-app -- claude -- --model opus
  ```

- A repository on your Mac must have a remote named `origin`. Give a path that includes a folder name, such as `../my-app`.
- If the copy already exists, `sv-clone` fetches new commits into it.

## Deploy keys

> **Warning:** With `-w`, an agent can push to your repository without asking. Use `-k`, which is read-only, unless it needs to push.

The sandbox has none of your git credentials. A deploy key gives it access to one GitHub repository:

```bash
sv-clone -k git@github.com:org/repo.git -- claude
```

`sv-clone` makes the key and adds it to GitHub. To end the access, delete the key in the repository's settings on GitHub.

If you get an error when you use `-k` or `-w` with a repository in the shared folder, give its GitHub address instead.

To let an agent read issues, pull requests and CI logs, see [GitHub access](@/docs/sv/github.md).

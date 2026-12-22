+++
title = "GitHub access"
description = "Give the sandbox's gh CLI read-only GitHub API access to issues, pull requests, and CI logs with sv-gh-token."
weight = 70
+++

`sv-gh-token` gives the sandbox's `gh` CLI read-only GitHub API access. An agent can then read issues, pull requests, review comments, and failed CI logs.

## Commands

```bash
sv-gh-token                 # same as sv-gh-token login
sv-gh-token login           # create a token and install it in the sandbox
sv-gh-token status          # show the sandbox's gh auth status
sv-gh-token logout          # remove it (revoke it on GitHub too)
sv-gh-token --profile work  # install into a profile's sandbox
```

| Option | Meaning |
|---|---|
| `-P`, `--profile NAME` | Use a named [profile](@/docs/sv/profiles.md) |
| `-o`, `--owner NAME` | Token resource owner, a user or an organization (default: you) |
| `-d`, `--days N` | Token lifetime in days, 1 to 366 (default: 90) |
| `-n`, `--no-browser` | Print the token URL instead of opening it |
| `-v`, `--verbose` | Verbose output |

## Create and install a token

1. Run `sv-gh-token login` (or just `sv-gh-token`). It opens GitHub's fine-grained token form, pre-filled with read-only permissions for `issues`, `pull_requests`, `contents`, `actions`, `statuses`, and `vulnerability_alerts` (Dependabot alerts), and a 90-day expiry. Use `--days N` to change the expiry.
2. Choose which repositories the token can reach. Prefer **Only select repositories**.
3. Generate the token, then paste it at the hidden prompt. You can also pipe it in:

```bash
pbpaste | sv-gh-token
```

Classic tokens are refused: their `repo` scope grants write access to every repository you can reach.

## Where the token lives

The token is stored by the sandbox user's own `gh`, in `~/.config/gh/hosts.yml` in the sandbox home. Git keeps using the SSH deploy keys from [`sv-clone -k`](@/docs/sv/sv-clone.md#deploy-keys).

All agents using a profile share any credential installed with `login`.

## Security caveats

> **Warning:** Issue and PR text is untrusted input to the agent. Anything the token can read, a prompt-injected agent can send elsewhere. Limit the token to selected repositories, and never grant write permissions.

## Print a token request URL

From a sandbox or a host tool, print a PAT request for a specific repository:

```bash
sv-gh-token --days 30 url Homebrew/brew
```

This prints one URL and exits without prompting. Then:

1. Open the URL on the host.
2. Choose **Only select repositories** and select the named repository.
3. Generate the token.

GitHub prefills the owner, expiry, and read permissions, and the description names the intended repository.

> **Note:** GitHub lets you edit the grant before generating, so the URL cannot guarantee the settings of the resulting token. Check them yourself.

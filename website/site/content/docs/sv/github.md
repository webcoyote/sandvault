+++
title = "GitHub access"
description = "Give the sandbox's gh CLI read-only GitHub API access to issues, pull requests, and CI logs with sv-gh-token."
weight = 70
+++

`sv-gh-token` lets an agent use the `gh` command to read issues, pull requests, review comments and CI logs.

## Security caveats

> **Warning:** Anyone who can write an issue or comment on your repository can try to trick the agent. A tricked agent can send anything the token can read to someone else. Limit the token to the repositories it needs, and never give it write access.

Every agent in the same [profile](@/docs/sv/profiles.md) can use the token.

## Create and install a token

1. Run `sv-gh-token`. It opens GitHub's form in your browser, with read-only permissions filled in.
2. Choose **Only select repositories** and pick the ones the agent needs.
3. Check the permissions, generate the token, and paste it into the terminal.

You can also pipe the token in:

```bash
pbpaste | sv-gh-token
```

`sv-gh-token` refuses classic tokens, because they can give write access to every repository you can reach.

The token is only for `gh`. To let git use a private repository, add a [deploy key](@/docs/sv/sv-clone.md#deploy-keys).

## Check or remove the token

```bash
sv-gh-token status
sv-gh-token logout
```

`logout` removes the token from the sandbox. **The token still works until you revoke it on GitHub.**

## Options

| Option | Meaning |
|---|---|
| `-P`, `--profile NAME` | Use a [profile](@/docs/sv/profiles.md) |
| `-o`, `--owner NAME` | The user or organization that owns the repositories. The default is you. |
| `-d`, `--days N` | How long the token lasts, from 1 to 366 days. The default is 90. |
| `-n`, `--no-browser` | Print the form's address instead of opening it |
| `-v`, `--verbose` | Show more detail |

## Print a token request URL

An agent can ask you for a token by printing the form's address for one repository:

```bash
sv-gh-token --days 30 url Homebrew/brew
```

Open the address on your Mac, choose **Only select repositories**, and pick the repository. Check the permissions before you generate the token, then install it with `sv-gh-token`.

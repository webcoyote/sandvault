+++
title = "Git and GitHub"
description = "Give an sv2 sandbox narrow GitHub access with deploy keys and read-only gh tokens, and set its commit identity."
weight = 60
+++

A sandbox starts with no access to your GitHub account. If you run `sv2` in [your own clone](@/docs/sv2/git-copies.md), the agent may not need any: `sv2` sends it your commits, and you push the results.

> **Warning:** An agent can misuse or leak any credential you give it. Issues and pull requests can contain text written to trick it into doing so. Give read-only access, to as few repositories as you can.

| The agent needs to | Give it |
|---|---|
| Clone, pull or push one private repository | A [deploy key](#deploy-keys) |
| Read issues, pull requests and CI logs with `gh` | A [read-only token](#a-read-only-token-for-gh) |
| Work on Projects owned by your user account | A [classic token](#a-classic-token), which is much riskier |

## Deploy keys

A deploy key works for one repository only. It's read-only unless you add `--write`.

1. Make the key, from your own account:

   ```bash
   sv2 github key acme/api              # read-only
   sv2 github key acme/api --write      # can also push
   sv2 github key -p work acme/api      # in the profile "work"
   ```

2. **Run the `gh repo deploy-key add ...` command that it prints.** That adds the key on GitHub. Check that it names the right repository and access.

3. Start a **new** session, and clone with the SSH address. An `https://` address doesn't use the key.

   ```bash
   git clone git@github.com:acme/api.git
   ```

The private key stays in the sandbox. Your own git and SSH settings don't change. Git LFS uses the key too.

If git can't reach the repository, see [Troubleshooting](@/docs/sv2/troubleshooting.md#git-can-t-reach-a-repository-after-sv2-github-key).

### What doesn't use the key

- `ssh git@github.com` typed by hand.
- Tools with their own git code, such as Cargo. Set `CARGO_NET_GIT_FETCH_WITH_CLI=true` to make Cargo use git.

Git ignores a `core.sshCommand` setting in a sandbox that has deploy keys.

### Remove a key

Delete it in the repository's settings on GitHub, under **Deploy keys**. That's what ends the access. You can then delete the key's two files from `~/.ssh/sv2-deploy-keys/` in the sandbox.

Removing a profile deletes its keys from your Mac but **not from GitHub**.

## A read-only token for gh

```bash
sv2 github token login
```

1. `sv2` opens GitHub's form in your browser, with read-only permissions filled in.
2. Choose **Only select repositories** and pick the ones the agent needs.
3. Check the permissions, generate the token, and paste it into the terminal.

The token can read issues, pull requests, files, CI runs and statuses, Dependabot alerts and code scanning alerts. It can't change anything, unless you change the permissions on the form.

| Option | What it does |
|---|---|
| `--days=N` | How long the token lasts, from 1 to 366 days. The default is 90. |
| `--owner=NAME` | The user or organization that owns the repositories. |
| `--no-browser` | Print the form's address instead of opening it. |
| `-p NAME` | Use another profile. |

Without a terminal, `login` reads the token from standard input.

### Check or remove the token

```bash
sv2 github token status
sv2 github token logout
```

`status` also shows the kind of token and how many deploy keys the profile has.

`logout` removes the token from the sandbox only. **The token still works until you revoke it** in GitHub's [token settings](https://github.com/settings/personal-access-tokens).

### Let an agent ask for a token

```bash
sv2 github token url [OWNER/REPO]
```

This prints the address of GitHub's form for one repository, and does nothing else. An agent can run it in a session and give you the link. Without a repository, it uses the one the current folder was cloned from. Check the form before you generate the token, then run `sv2 github token login`.

## A classic token

> **Warning:** A classic token can give an agent write access to **every repository you can reach**, public and private. One malicious issue could trick the agent into using it on any of them. Use a fine-grained token unless it can't do what you need.

`sv2` refuses classic tokens (those that begin with `ghp_`) by default. The usual reason to need one is [Projects owned by a user account](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/managing-your-personal-access-tokens#fine-grained-personal-access-tokens-limitations), which fine-grained tokens can't reach.

```bash
sv2 github token login --classic
```

1. `sv2` opens GitHub's form with the scopes `repo`, `read:org` and `project` checked.
2. After you paste the token, `sv2` shows what its scopes allow.
3. Answer `y` to store it. Any other answer stores nothing.

This needs a terminal, so an agent can't give itself a classic token. `--owner` and `--days` don't apply.

While the profile has the token, `sv2 github token status` shows a warning. When you're done, run `sv2 github token logout` and revoke the token in GitHub's [classic token settings](https://github.com/settings/tokens).

## Your name on commits

The first time a profile runs, it gets the `user.name` and `user.email` from your own global git settings. Later changes to yours aren't copied.

To use another name or email, either:

- put a `.gitconfig` in `~/.config/sandvault2/home`, which applies to every profile (see [Configuration](@/docs/sv2/configuration.md)), or
- run `git config --global user.email ...` in `sv2 shell`, which applies to that profile.

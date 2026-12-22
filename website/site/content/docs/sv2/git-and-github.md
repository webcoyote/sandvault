+++
title = "Git and GitHub"
description = "Give an sv2 sandbox narrow GitHub access with deploy keys and read-only gh tokens, and set its commit identity."
weight = 60
+++

A sandbox has none of your credentials. Two commands give it some, as narrowly as GitHub allows:

```bash
sv2 github key OWNER/REPO            # a key for one repository, read-only
sv2 github key OWNER/REPO --write    # the same, with push
sv2 github token login               # install a read-only token for gh
sv2 github token login --classic     # install a classic token, after asking
sv2 github token status              # show the sandbox's gh login (the default)
sv2 github token logout              # remove the token from the sandbox
sv2 github token url [OWNER/REPO]    # print the form for one repository's token
sv2 profile show NAME                # whether a profile has deploy keys and a token
```

## Deploy keys

A deploy key is an SSH key that GitHub accepts for exactly one repository, read-only unless you allow it to write. It is the narrowest credential you can hand an agent.

### Add one

On the host:

```bash
sv2 github key acme/api              # read-only
sv2 github key acme/api --write      # may also push
sv2 github key -p work acme/api      # in the profile "work"
```

`sv2` makes the key inside the sandbox and prints a `gh repo deploy-key add ...` command that adds its public half to the repository. **Run that command yourself:** it names the repository and says whether the key may write, and `sv2` adds nothing to GitHub on its own.

Then, in a **new** session, clone with the SSH form of the address:

```bash
git clone git@github.com:acme/api.git
```

An `https://` address never uses a deploy key.

### How it works

- The sandbox account makes an ed25519 key pair in its own home. The private key never leaves the sandbox.
- `sv2` keeps its own copy of the public key on the host, in `~/.local/state/sandvault2/deploy-keys/PROFILE/`, and the command it prints adds that copy, which the sandbox cannot change.
- The repository in the command is the one you typed. The sandbox is never asked which repository the key is for.
- In the sandbox, everything is in `~/.ssh/sv2-deploy-keys/`: the key pairs (named `owner--repo` in lower case), GitHub's pinned host key, and an `ssh` program that git uses.
- Each session gets `GIT_SSH_COMMAND` pointing at that program. When git connects to a repository the sandbox has a key for, it uses that key and no other, and says `sv2: using the deploy key for acme/api`. Git LFS goes through the same program and gets the same key. For anything else, it runs plain `ssh`.

Nothing is written to the sandbox's `~/.gitconfig` or `~/.ssh/config`, and your own git and SSH configuration on the host are never touched.

### Things that can surprise you

- A session that was already running when you made the **first** key does not have `GIT_SSH_COMMAND`. Start a new one. Later keys are picked up at once.
- `GIT_SSH_COMMAND` wins over `core.sshCommand`, so a `core.sshCommand` in your `.gitconfig` or a repository's configuration is ignored in a sandbox that has deploy keys.
- Only git goes through it. `ssh git@github.com` typed by hand does not use a deploy key.
- Tools with their own git client, such as Cargo's, do not use it. `CARGO_NET_GIT_FETCH_WITH_CLI=true` makes Cargo use `git`.
- The sandbox can change or delete these files, since they are in its home. That can break its own access and nothing else.

### Remove a key

Delete it in the repository's settings on GitHub ("Deploy keys"), and delete the two key files in the sandbox. Removing the profile removes its keys from the sandbox and `sv2`'s copies on the host; the entries on GitHub stay until you delete them there.

If git can't reach a repository, see [Troubleshooting](@/docs/sv2/troubleshooting.md#git-can-t-reach-a-repository-after-sv2-github-key).

## A read-only token for gh

1. Get the address of GitHub's form for a read-only token:

   ```bash
   sv2 github token url [OWNER/REPO]
   ```

   It prints one line and does nothing else. It needs no profile and no `sudo`, so an agent can run it in a session and hand you the link. With no repository, it uses the one the current directory was cloned from.

2. Open the link on the host, choose **Only select repositories**, pick the repository it names, and generate the token.

3. Install it in the sandbox:

   ```bash
   sv2 github token login
   ```

   Type `login`: plain `sv2 github token` only shows the sandbox's login, as `status` does, and changes nothing.

On a terminal, `login` prints the steps, opens GitHub's form in your browser, and asks for the token without showing it. Without a terminal, it reads the token from standard input.

| Option | What it does |
|---|---|
| `--days=N` | The token's lifetime in days, 1 to 366 (default 90). |
| `--owner=NAME` | The user or organization the token is for. |
| `--no-browser` | Print GitHub's form address instead of opening it. |
| `--classic` | Accept a classic token, after asking. See [A classic token](#a-classic-token). |
| `-p NAME` | Use another profile. |

`url` takes only `--days`: the owner is the repository's, and it never opens a browser.

To check or remove the token later:

```bash
sv2 github token status    # runs gh auth status in the sandbox; plain sv2 github token does the same
sv2 github token logout    # runs gh auth logout in the sandbox
```

After gh's own report, `status` sums up the profile's access to GitHub: the kind of token gh has (`fine-grained`, `classic`, or `not added by sv2` for one logged in some other way) and how many deploy keys `sv2 github key` made, as `sv2 profile show` lists them.

`logout` only removes the token from the sandbox. The token keeps working until you revoke it: `logout` names the page, GitHub's [token settings](https://github.com/settings/personal-access-tokens), or its [classic token settings](https://github.com/settings/tokens) for a classic token.

The form asks to read issues, pull requests, contents, Actions runs, commit statuses, Dependabot alerts and code scanning alerts, and nothing else. A token made before an alert kind was on the form can't read those alerts; make a new one and run `login` again.

> **Note:** GitHub lets you change anything on the form, so the link cannot promise what the token will be allowed to do. Check the form before you generate the token.

## A classic token

`login` refuses a classic token (one that begins with `ghp_`). A classic token is not limited to some repositories: whatever its scopes grant, they grant for every repository you can reach, and its `repo` scope can push to all of them, public and private.

But only a classic token reaches [Projects owned by a user account](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/managing-your-personal-access-tokens#fine-grained-personal-access-tokens-limitations): GitHub does not let a fine-grained token reach them. If an agent has to work on your own Projects, you can give it a classic token:

```bash
sv2 github token login --classic
```

1. On a terminal, it opens GitHub's form for a classic token, with the scopes `repo` and `read:org` (which `gh` needs) and `project` (which lets the agent change your Projects) checked.
2. When you paste the token, `sv2` asks GitHub, from the host, what the token's scopes are, and prints what each one grants.
3. It asks `Store it anyway? [y/N]`. Only `y` (or `yes`) stores it; any other answer stores nothing.

Without a terminal, `--classic` refuses a classic token and stores nothing, so an agent cannot give itself one. `--classic` takes no `--owner` or `--days`: GitHub's form for a classic token has neither. A fine-grained token is accepted with or without it.

`sv2 github token status` then ends with a warning that the profile holds a classic token, with its scopes. A later `login` with a fine-grained token, or `logout`, ends the warning. Revoke a classic token in GitHub's [classic token settings](https://github.com/settings/tokens).

Issues and pull requests are untrusted input: a prompt injection in one can make the agent use the token against any repository it reaches.

## Your name on commits

A sandbox home that has no git configuration (no `~/.gitconfig` and no `~/.config/git/config`) gets a `~/.gitconfig` at its first session, with the `user.name` and `user.email` from your own `git config --global`. It is the sandbox's file from then on, and `sv2` does not change it again.

For another identity, either:

- put a `.gitconfig` in `~/.config/sandvault2/home` (see [Configuration](@/docs/sv2/configuration.md)), which takes precedence; or
- run `git config --global user.email ...` in `sv2 shell`.

## "Detected dubious ownership"

git refuses a repository whose files belong to another account. In a session, every repository in the profile's own workspace is marked safe, so repositories you made yourself, or moved in, work. Nothing is written to `~/.gitconfig` for it.

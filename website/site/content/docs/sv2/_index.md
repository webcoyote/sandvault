+++
title = "SandVault sv2"
description = "sv2 runs AI coding agents in a separate, sandboxed macOS user account, so they can work without approval prompts and without access to your files and credentials."
sort_by = "weight"
template = "docs-section.html"
page_template = "docs-page.html"
weight = 1
+++

> **Note:** `sv2` replaces SandVault's original tool, [`sv`](@/docs/sv/_index.md), which gets security fixes. `sv2` needs a Mac with Apple silicon, and ships in the `sandvault` Homebrew package with `sv`. To move an `sv` sandbox to `sv2`, see [Migrating from sv](@/docs/sv2/migrating-from-sv.md).

## Quick start

```bash
brew install sandvault              # installs sv and sv2
sv2 install                         # asks for your password, once
sv2 profile add default             # the default sandbox and its workspace
cd /Users/sandvault/$USER/default   # the workspace, where a session starts
sv2 claude                          # run Claude Code in the default sandbox
```

`$USER` is your macOS username. A session writes the whole workspace, wherever in it you start; `--write-scope=project` holds it to the git repository you start it in, or else the directory and below. See [What a session writes](@/docs/sv2/usage.md#what-a-session-writes), and [Usage](@/docs/sv2/usage.md) for everything else.

## Your first session

The agent works in the **workspace**, a folder that you and the sandbox can both read and write. Here's one way to get a project from GitHub into it and start working.

1. **Create the default sandbox and go to its workspace.** A session starts in your current directory when it's in the workspace:

   ```bash
   sv2 profile add default
   cd /Users/sandvault/$USER/default
   ```

2. **For a private repository, give the sandbox a deploy key.** This makes a key for that one repository and prints a `gh` command that adds it on GitHub. Add `--write` if the agent should push. Skip this step for a public repository.

   ```bash
   sv2 github key OWNER/REPO
   ```

3. **Clone the repository from inside the sandbox**, so the sandbox account owns the files:

   ```bash
   sv2 shell git clone git@github.com:OWNER/REPO.git
   ```

   For a public repository, the `https://` address works too.

4. **Start the agent in the project's folder.** A session starts in your current directory, and can write the whole workspace. Once you have several projects there, `--write-scope=project` keeps the agent to the repository it starts in, so it can't change your other projects by mistake; `sv2 profile set default --write-scope=project` makes that every session's:

   ```bash
   cd REPO
   sv2 claude                          # writes the whole workspace
   sv2 --write-scope=project claude    # writes only REPO
   ```

   The first time you run an agent in a profile, log in to it there. Each profile is its own macOS account, so logins aren't shared with yours or with other profiles.

5. **Review the agent's work.** Git run in a folder the sandbox can write can be made to run a program as you, so don't run git, or an editor that does, in the workspace. For a git project, it's safer and simpler to run `sv2` in your own clone: see [Working from your own clone](@/docs/sv2/git-copies.md).

> **Note:** The agent controls the files in the workspace. Be careful about running its scripts, build steps or git hooks from your own account, where they would run as you. Run them in the sandbox instead, with `sv2 shell`.

To bring in a project that's already on your Mac, move it into the workspace and fix its permissions:

```bash
mv ~/code/PROJECT /Users/sandvault/$USER/default/
sv2 repair /Users/sandvault/$USER/default/PROJECT
```

## If you use `sv`

`sv` and `sv2` are installed by the same Homebrew package and can be used on the same Mac. They share nothing: separate accounts, workspaces and configuration. Moving over is optional; see [Migrating from sv](@/docs/sv2/migrating-from-sv.md) for what's different and how to move a workspace.

## Documentation

- [Install](@/docs/sv2/install.md): requirements, install, upgrade, uninstall.
- [Usage](@/docs/sv2/usage.md): running shells and agents, options, profiles, built-in agents.
- [Policies](@/docs/sv2/policies.md): choosing and writing the rules of a profile's sandbox.
- [Configuration](@/docs/sv2/configuration.md): your dotfiles and workspace files in every sandbox.
- [Clipboard](@/docs/sv2/clipboard.md): copying text between your clipboard and the sandbox's.
- [Git and GitHub](@/docs/sv2/git-and-github.md): deploy keys, `gh` tokens and commit identity.
- [Browser](@/docs/sv2/browser.md): a headless browser inside the sandbox.
- [iOS simulator](@/docs/sv2/ios-simulator.md): an iOS simulator inside the sandbox, and what it grants.
- [Custom agents](@/docs/sv2/custom-agents.md): adding an agent with a definition file.
- [Custom browsers](@/docs/sv2/custom-browsers.md): adding a headless browser with a definition file.
- [Security model](@/docs/sv2/security-model.md): what a sandbox can and cannot do.
- [Migrating from sv](@/docs/sv2/migrating-from-sv.md): moving an `sv` workspace into `sv2`, and back.
- [FAQ](@/docs/sv2/faq.md): logins, editors, dotfiles, updates and other common questions.
- [Troubleshooting](@/docs/sv2/troubleshooting.md): `sv2 doctor`, `sv2 audit`, `sv2 repair` and common problems.

The source is on [GitHub](https://github.com/webcoyote/sandvault).

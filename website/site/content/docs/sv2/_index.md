+++
title = "SandVault sv2"
description = "sv2 runs AI coding agents in a separate, sandboxed macOS user account, so they can work without approval prompts and without access to your files and credentials."
sort_by = "weight"
template = "docs-section.html"
page_template = "docs-page.html"
weight = 1
+++

`sv2` runs an AI coding agent in its own macOS account. The agent can work without asking you to approve each step, and it can't read your home folder, keychain or passwords.

It can still use the internet and send out anything you give it. Read [the risks that remain](@/security.md#the-risks-that-remain) before you rely on it.

## Quick start

You need a Mac with Apple silicon and [Homebrew](https://brew.sh).

```bash
brew install sandvault     # installs sv2, and the older sv
sv2 install                # asks for your password
cd ~/src/myrepo            # a git repository of yours
sv2 claude                 # run Claude Code in the sandbox
```

The first time you run an agent, log in to it. The sandbox is a separate account, so it doesn't have your login.

To use another agent, replace `claude` with a name from the list of [built-in agents](@/docs/sv2/usage.md#built-in-agents). `sv2 shell` opens a plain shell.

## Your first session

### In a git repository you already have

The agent gets its own copy of the repository. Your files don't change until you merge its work.

1. **Start the agent in your repository.** It can be anywhere on your Mac outside the workspace, and needs at least one commit.

   ```bash
   cd ~/src/myrepo
   sv2 claude
   ```

2. **Give it a task,** and exit when it's done.

3. **Review what it did,** then merge what you want. Replace `main` with your branch.

   ```bash
   git diff HEAD...sandbox-wip/main     # everything it changed
   git merge sandbox/main               # take its commits
   ```

Read the changes before you build or run them. In your account, the agent's code can do anything you can. See [Working from your own clone](@/docs/sv2/git-copies.md) for more.

If you made the profile with an earlier version of `sv2`, turn this on first with `sv2 profile set default --git=separate`.

### In the shared workspace

Use the workspace for files that aren't in git, or for a project that exists only in the sandbox. It's a folder that you and the agent can both read and write: `/Users/sandvault/$USER/default`, where `$USER` is your macOS username.

> **Warning:** An agent can set a trap in this folder that runs a program as you. Git is the easiest way to trigger it, and many editors and shell prompts run git on their own. Don't run git, or an editor that does, in the workspace. Run scripts and builds there with `sv2 shell`.

1. **Create the sandbox and go to its workspace.**

   ```bash
   sv2 profile add default
   cd /Users/sandvault/$USER/default
   ```

2. **Put a project there.** Move in files you already have, and fix their permissions so that the agent can use them:

   ```bash
   mv ~/code/PROJECT .
   sv2 repair PROJECT
   ```

   Or clone a repository from inside the sandbox. For a private one, first [give the sandbox a deploy key](@/docs/sv2/git-and-github.md#deploy-keys).

   ```bash
   sv2 shell git clone https://github.com/OWNER/REPO.git
   ```

3. **Start the agent in the project.**

   ```bash
   cd PROJECT
   sv2 claude
   ```

The agent can change everything in the workspace. To keep it to the project you start it in, use `sv2 --write-scope=project claude`. See [What a session writes](@/docs/sv2/usage.md#what-a-session-writes).

## If you use `sv`

`sv2` replaces [`sv`](@/docs/sv/_index.md), which now gets only security fixes. You can use both on the same Mac, and moving is optional. See [Migrating from sv](@/docs/sv2/migrating-from-sv.md).

## Documentation

**Start here**

- [Install](@/docs/sv2/install.md): install, upgrade and uninstall.
- [Usage](@/docs/sv2/usage.md): run agents, set options and manage profiles.
- Run many agents at once with [herdr](@/docs/sv2/usage.md#herdr-and-terminal-multiplexers), in one terminal, or [Orca](@/docs/sv2/usage.md#orca), a desktop app.
- [Working from your own clone](@/docs/sv2/git-copies.md): review and merge the agent's work.
- [Security model](@/docs/sv2/security-model.md): what a sandbox can and can't do.

**Control what a sandbox can reach**

- [Policies](@/docs/sv2/policies.md): choose or write a sandbox's rules.
- [No internet](@/docs/sv2/no-internet.md): keep a sandbox off the internet.
- [Process list](@/docs/sv2/process-list.md): allow `ps`, `pgrep` and `pkill`.
- [SSH to self](@/docs/sv2/ssh-to-self.md): let a session log in to its own account over SSH.

**Set up a sandbox**

- [Configuration](@/docs/sv2/configuration.md): bring your dotfiles.
- [Clipboard](@/docs/sv2/clipboard.md): copy text in and out.
- [Git and GitHub](@/docs/sv2/git-and-github.md): deploy keys and GitHub tokens.
- [Browser](@/docs/sv2/browser.md): test web pages in a headless browser.
- [iOS simulator](@/docs/sv2/ios-simulator.md): test iOS apps.
- [Custom agents](@/docs/sv2/custom-agents.md) and [custom browsers](@/docs/sv2/custom-browsers.md): add your own.

**Get help**

- [FAQ](@/docs/sv2/faq.md): common questions.
- [Troubleshooting](@/docs/sv2/troubleshooting.md): find and fix problems.
- [Audit JSON format](@/docs/sv2/audit-json.md): read `sv2 audit` from a script.
- [Migrating from sv](@/docs/sv2/migrating-from-sv.md): move an `sv` workspace.

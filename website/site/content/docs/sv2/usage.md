+++
title = "Usage"
description = "Run shells and AI agents in sv2 sandboxes: options, profiles, workspaces, herdr, Orca and the built-in agents."
weight = 20
+++

## Run a shell or an agent

```bash
sv2 claude         # Claude Code
sv2 codex          # OpenAI's Codex
sv2 shell          # a shell in the sandbox
sv2 herdr          # many agents in one terminal
sv2 orca           # a server for the Orca desktop app
```

If the agent isn't installed, `sv2` installs it. See [Built-in agents](#built-in-agents) for the full list.

Where you run `sv2` decides what the agent works on:

| You run `sv2` in | The agent works on |
|---|---|
| A git repository of yours | Its own copy of the repository. See [Working from your own clone](@/docs/sv2/git-copies.md). |
| The profile's workspace, `/Users/sandvault/$USER/PROFILE` | The files there, starting in the same folder. |
| Anywhere else | The workspace, starting at the top. |

Profiles made with an earlier version of `sv2` don't make their own copy of a repository until you run `sv2 profile set NAME --git=separate`.

### Run one command

```bash
sv2 shell ls -la
```

The command runs in the sandbox, and then you're back in your own account.

### Pipe input in

```bash
git diff | sv2 claude -p "review"   # give the agent the diff
sv2 shell < setup.sh                # run a script of yours in the sandbox
```

### Get help

```bash
sv2 --help          # the most used commands
sv2 help all        # every command and option
sv2 help examples   # examples
sv2 help profile    # help for one command
```

`sv2 claude --help` shows Claude Code's own help. `sv2 help claude` shows what `sv2` says about it.

You can shorten a command as long as it matches only one: `sv2 s` means `sv2 shell`.

## Profiles

Each profile is a separate sandbox, with its own macOS account, home folder, workspace, logins and [policy](@/docs/sv2/policies.md). Use separate profiles for projects that shouldn't reach each other.

```bash
sv2 profile add work            # make a profile
sv2 -p work claude              # use it
sv2 profile list                # list your profiles
sv2 profile show work           # details of one
sv2 profile remove work         # remove it
```

Without `-p`, `sv2` uses the profile `default`, and creates it the first time.

A profile name has 1 to 16 characters, using only lowercase letters (`a`–`z`) and digits.

Removing a profile keeps its workspace if there are files in it, and [saves the agent's git work](@/docs/sv2/git-copies.md#projects-the-agent-started-and-removing-its-copies) to your clones. The agent's home folder, with its logins and settings, is deleted.

### Change a profile

```bash
sv2 profile set work --policy sv2/no-internet   # what the sandbox may reach
sv2 profile set work --browser=chrome           # give it a headless browser
sv2 profile set work --write-scope=project      # an option for every session
```

See [Policies](@/docs/sv2/policies.md), [Browser](@/docs/sv2/browser.md), [iOS simulator](@/docs/sv2/ios-simulator.md) and [Options a profile keeps](#options-a-profile-keeps). `sv2 profile add` takes the same options.

### What profile show tells you

```text
sv2: Show profile work
  state:       active
  account:     sv2-pat-work
  workspace:   /Users/sandvault/pat/work (212M)
  policy:      mine
  browser:     chrome
  deploy keys: 2
  gh token:    classic
  options:     --native --write-scope=project --write-dir=lib
```

- A `+` after the workspace's size means some files couldn't be read, so the real size is larger.
- `deploy keys` and `gh token` are the [GitHub credentials](@/docs/sv2/git-and-github.md) you gave it with `sv2`. A token added another way isn't listed. `sv2 github token status` checks the sandbox itself.
- `options` lists only settings that differ from the defaults.

### Where things live

`$USER` is your macOS username, and `PROFILE` is the profile's name.

| What | Where |
|---|---|
| Workspace, which you and the agent share | `/Users/sandvault/$USER/PROFILE` |
| The agent's home folder | `/Users/sv2-$USER-PROFILE` |
| The agent's macOS account | `sv2-$USER-PROFILE` |

## Options

Put options **before** the agent's name. Everything after the name goes to the agent.

```bash
sv2 -p work claude                     # use the profile "work"
sv2 --write-scope=project claude       # write only this project
sv2 --native claude                    # use the agent's own installer
```

| Option | What it does |
|---|---|
| `-p NAME`, `--profile=NAME` | Use the profile `NAME` instead of `default`. |
| `--write-scope=project` | Let the session write only the project it starts in. See [What a session writes](#what-a-session-writes). |
| `--write-scope=workspace` | Let the session write the whole workspace. This is the default. |
| `--write-dir PATH` | With `--write-scope=project`, also let it write this folder of the workspace. Repeatable. |
| `--write-repo PATH` | With `--write-scope=project`, also let it write the git repository that `PATH` is in. Repeatable. |
| `--native` | Install the agent in the sandbox with its own installer. See [below](#homebrew-or-native-install). |
| `-D`, `--pbcopy=decline` | Make `pbcopy` fail, for programs that can copy through your terminal instead. See [Clipboard](@/docs/sv2/clipboard.md#programs-that-fall-back-to-osc-52). |
| `--audit-recorder=off` | Don't record what the sandbox refuses. Sessions start about 30 ms faster, but `sv2 audit` may have nothing to show. See [Troubleshooting](@/docs/sv2/troubleshooting.md#what-sv2-records-about-your-sessions). |
| `--color=WHEN` | `auto`, `always` or `never`. `NO_COLOR=1` in the environment also turns color off. |

The [browser](@/docs/sv2/browser.md) and the [iOS simulator](@/docs/sv2/ios-simulator.md) are settings of a profile, not options of a session.

### Homebrew or native install

By default, `sv2` uses the agent installed on your Mac with Homebrew. With `--native`, it uses a copy in the sandbox's home folder, installed with the agent's own installer. Use `--native` if you don't have Homebrew or can't write to its folder.

`gemini` and `freehand` have no Homebrew package, so they always use a copy in the sandbox.

## What a session writes

An agent in the workspace can change **everything in the workspace**, not only the project you start it in. To protect your other projects from mistakes, limit it to one:

```bash
cd /Users/sandvault/$USER/default/app
sv2 --write-scope=project claude
```

To make that the default for every session of a profile:

```bash
sv2 profile set default --write-scope=project
```

> **Warning:** Project scope prevents accidents. It won't stop an agent that is trying to reach your other projects, because all sessions of a profile share one account and home folder. Keep projects that must not reach each other in [separate profiles](#profiles).

With project scope:

- The project is the git repository you start in, even from one of its subfolders. Outside a repository, it's the folder you start in and everything below.
- You must start in the workspace. `sv2` refuses to start anywhere else.
- The agent can still **read** the whole workspace.
- It can still write its own home folder and temporary folders, so that logins and settings work.

To add another folder or repository of the workspace:

```bash
sv2 --write-scope=project --write-dir ../lib claude      # a folder
sv2 --write-scope=project --write-repo ../tools claude   # a git repository
```

A session can write at most 16 folders this way. A repository can count as two.

None of this applies when you run `sv2` in [your own clone](@/docs/sv2/git-copies.md). There, the agent works in the sandbox's home folder, and `sv2` refuses `--write-scope=project`.

### Git worktrees

With project scope, a session in a linked worktree can write that worktree and the repository's git directory, so commits work. It can't write other worktrees unless they're kept inside the git directory, as in `app/.git/trees_/feature`.

A repository whose git directory is outside the workspace is refused. Use `--write-scope=workspace` for it.

### Writing outside the workspace

Any folder you open to an agent is one it can damage, or fill with files that trick you or another program. That's why `--write-dir` and `--write-repo` refuse a path outside the workspace, and links that lead out of it.

Use the workspace to share files if you can. If another program needs them in a different place, put a link there that points into the workspace.

If you still need to open another folder, write a [policy](@/docs/sv2/policies.md) that allows it:

```scheme
;; ~/.config/sandvault2/policies/handoff.sb
(include "sv2/default")
;; Every session of the profile may read and write this folder.
(allow file-read* file-write* (subpath "/Users/Shared/handoff"))
```

```bash
sv2 profile set work --policy handoff
```

- Open one folder made for this purpose. Don't open all of `/Users/Shared`: other users and other programs keep files there, and an agent could change them or plant links among them.
- Every session of the profile gets access, whatever its `--write-*` options.
- The folder's own permissions must also let the sandbox's account write it. `sv2 profile show` gives the account's name.

### Options a profile keeps

A profile can remember options, so that every session has them:

```bash
cd /Users/sandvault/$USER/work
sv2 profile set work --write-scope=project      # write only the project
sv2 profile set work --write-dir lib            # and lib/
sv2 profile set work --no-write-dir lib         # take lib/ out again
sv2 profile set work --native                   # use the agent's own installer
```

| Turn on | Turn off |
|---|---|
| `--write-scope=project` | `--write-scope=workspace` |
| `--write-dir PATH` | `--no-write-dir PATH` |
| `--write-repo PATH` | `--no-write-repo PATH` |
| `--native` | `--no-native` |
| `-D`, `--pbcopy=decline` | `--pbcopy=default` |
| `--audit-recorder=off` | `--audit-recorder=on` |

- Give a path in full or relative to where you are. It must be in the workspace.
- `--write-dir` and `--write-repo` have no effect until the profile or the session uses `--write-scope=project`.
- `--write-scope` on the command line replaces the profile's setting for that session. To turn off any other option, change the profile.
- If a folder you added is later deleted, project-scoped sessions won't start. The error shows the command that takes it out.

The sandbox can't change these settings. `sv2 profile show` lists them.

## herdr and terminal multiplexers

`sv2 herdr` runs [herdr](https://herdr.dev), which shows many coding agents side by side in one terminal. The agents keep running after you exit. Run `sv2 herdr` again to reconnect.

herdr's panes can use the profile's browser and iOS simulator. If you change the profile's browser, herdr keeps the one it had when it first started.

Text you select with the mouse in herdr reaches your clipboard only if your terminal allows OSC 52. Read about [the risk](@/docs/sv2/clipboard.md#osc-52-the-route-sv2-cannot-close) before you allow it.

tmux and screen also work:

- **Outside the sandbox:** run `sv2` in a tmux pane as usual.
- **Inside the sandbox:** run `sv2 run shell tmux new -A -s main`. Detach, and run the same command later to reattach.

## Orca

`sv2 orca` runs the server of [Orca](https://orca.dev), an app for running coding agents across terminals and worktrees. You use the Orca app on your Mac, and the terminals and agents you open in it run in the sandbox.

> **Warning:** Pairing makes the Orca app on your Mac trust the sandbox. The app runs as you. An agent that takes over the sandbox could replace the server and send the app anything it likes. What that could make the app do, such as opening links or files, hasn't been checked.

To set it up:

1. Give the profile a policy that Orca works under. Save this as `~/.config/sandvault2/policies/orca.sb`:

   ```scheme
   (include "sv2/default")
   (include "agent/orca")
   ```

   ```bash
   sv2 profile set default --policy orca
   ```

2. Run `sv2 orca`. It installs the Orca app if you don't have it, prints a pairing link and keeps running. Press ctrl+c to stop it.
3. In the Orca app, open **Settings > Remote Orca Servers > Add Server** and paste the link.

The app reconnects by itself the next time you run `sv2 orca`. To pair another app, run `sv2 orca pair` while the server runs.

- **Treat the pairing link as a password.** It gives full control of the sandbox's account. Every account on this Mac can reach the server, including other sandboxes, and only the link keeps them out.
- **Other machines can't connect** unless you allow it with `sv2 orca serve --bind ADDRESS`.
- **Terminals keep running** after the server stops, and are there when it starts again.
- **Worktrees are in the sandbox's home folder,** in `~/orca/workspaces/`, unless you choose another place in the app.
- **`sv2 orca status` reports Orca as degraded,** because Orca's own browser doesn't start in the sandbox. Agents work without it.
- If the server stops with an error, `sv2 orca` shows the end of its log. The full log is in `~/.orca/logs/` in the sandbox's home folder.

If you wrote a policy for sv2 2.1.0 or earlier, replace `sv2/component/orca` with `agent/orca` and set the policy again. The old name no longer allows anything.

Don't write your own rule that allows every `orca-port-scan-` folder in `/private/var/tmp`. It would let the sandbox interfere with the Orca app in your account.

## Built-in agents

| Name | Description |
|---|---|
| `agy` | Google Antigravity |
| `claude` | Anthropic's Claude Code |
| `codex` | OpenAI's Codex CLI |
| `freehand` | Microsoft's Freehand, a minimal agent (alpha). It always runs commands without asking. |
| `gemini` | Google's Gemini CLI. Deprecated in favor of `agy` on June 18, 2026. |
| `herdr` | herdr, which runs [many agents in one terminal](#herdr-and-terminal-multiplexers) |
| `muse` | Meta's Muse Code |
| `opencode` | opencode, an open-source coding agent |
| `orca` | A server for the [Orca desktop app](#orca) |
| `pi` | pi, a minimal coding agent |

```bash
sv2 agent list              # every agent, including yours
sv2 agent describe claude   # what it is, what it runs with, and its homepage
```

To add or change an agent, see [Custom agents](@/docs/sv2/custom-agents.md).

## Tab completion

TAB completes commands, agents, browsers, profiles and policies. Homebrew installs the scripts for zsh, bash and fish. Open a new shell after you install or upgrade.

- **zsh** needs `compinit` in `~/.zshrc`, as for any Homebrew completion.
- **bash** needs the `bash-completion@2` package, set up as `brew info bash-completion@2` says.
- **fish** needs nothing more.

If you didn't install `sv2` with Homebrew, add the script yourself:

```bash
source <(sv2 host completions zsh)     # zsh: in ~/.zshrc, after compinit
eval "$(sv2 host completions bash)"    # bash: in ~/.bashrc
sv2 host completions fish > ~/.config/fish/completions/sv2.fish
```

## Commands that moved

The old names still work for now and print a warning. Use the new ones in your scripts.

| Old | New |
|---|---|
| `sv2 user allow\|deny USER` | `sv2 host user allow\|deny USER` |
| `sv2 completions SHELL` | `sv2 host completions SHELL` |
| `sv2 migrate` | `sv2 profile migrate` |
| `sv2 deploy-key OWNER/REPO` | `sv2 github key OWNER/REPO` |
| `sv2 gh-token ...` | `sv2 github token ...` |

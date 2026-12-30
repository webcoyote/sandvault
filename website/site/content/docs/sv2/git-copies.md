+++
title = "Working from your own clone"
description = "Run sv2 in your own git clone: the agent works in its own copy, and you review its work with ordinary git."
weight = 25
+++

Run `sv2` in a git repository of your own, anywhere outside the workspace, and the agent works in **its own copy** of it. You review and merge its work with the git, diff tool and editor you already use.

```bash
cd ~/src/myrepo
sv2 claude
git diff HEAD...sandbox-wip/main     # what the agent did, committed or not
git merge sandbox/main               # take its commits
```

Profiles you add from now on work this way. A profile from an earlier version keeps using the [shared workspace](@/docs/sv2/usage.md#what-a-session-writes) until you change it:

```bash
sv2 profile set default --git=separate    # its own copy
sv2 profile set default --git=shared      # the shared workspace
```

## Why two copies

A git repository has settings as well as files, and some of them tell git to run a program. Even `git status` can run one, and shell prompts and editors run git without asking. In a repository the sandbox can write, an agent can change those settings, and the program then runs as **you**, outside the sandbox.

With two copies, your git never reads the agent's settings. The part of git that reads the agent's copy runs inside the sandbox, and only commits and branch names come out. The agent's copy is in the sandbox home (`~/repos` there), which your account can't open, so you can't run git in it by accident.

## What happens in a session

**Before it starts**, `sv2` sends the branch you're on. The first time, it makes the agent's copy and adds a git remote to yours, called `sandbox` for the default profile and `sandbox-PROFILE` for another.

- The agent has a directory for each branch. A session starts in the one for your current branch, in the same subdirectory.
- Your commits arrive as `host/BRANCH`, and the agent's own branch moves forward to match when nothing is lost. When the agent has commits you don't, has changed the same files, or is working on the branch in another session, `sv2` leaves the branch alone and says so. Ask the agent to merge `host/BRANCH`.
- Changes you haven't committed arrive as `host-wip/BRANCH`, new files included. The agent's files don't change unless it merges them. **Files git ignores, such as `.env`, are never sent.**

**After it ends**, `sv2` fetches the agent's work and says what's new:

| Name | What it holds |
|---|---|
| `sandbox/BRANCH` | What the agent committed |
| `sandbox-wip/BRANCH` | The same, and what it hasn't committed |

Your own branches and files don't change until you merge.

> **Note:** The agent gets the history of the branch you're on. A secret that was ever committed there goes with it.

## Common operations

Run these in your clone. For a profile other than the default, use `sandbox-PROFILE` in place of `sandbox`.

```bash
git fetch sandbox                              # see its work while it still runs
git diff HEAD...sandbox-wip/main               # everything it changed
git difftool -d HEAD...sandbox-wip/main        # the same, in your diff tool
git log HEAD..sandbox/main                     # its commits
git merge sandbox/main                         # take them
git merge --squash sandbox-wip/main            # take everything, to commit yourself
git restore --source=sandbox-wip/main app.py   # take one file
git branch -r --list 'sandbox-wip/*'           # each branch it's working on
```

The three dots mean "only what the agent changed", so your own newer commits don't show up. Merge without fetching again, and you get exactly what you reviewed.

## Limits

- **Fetching is safe; running what you fetched is up to you.** Before you build, test or run the agent's code, read the diff. Take care with files that run by themselves: build scripts, `.vscode/`, `.envrc`, CI workflows, and git hooks kept in the repository, such as `.husky/`.
- **Projects of one profile aren't walled off from each other.** Every session can write the whole sandbox home, so it can change the agent's copy of your other projects. `sv2` warns you when there are any. Keep projects that must not reach each other in [separate profiles](@/docs/sv2/usage.md#profiles). `--write-scope=project` doesn't apply to these sessions, and `sv2` refuses it.
- **Submodules** arrive as the commit they point to. Changes inside one that aren't committed don't.
- **Removing a profile deletes the agent's copies.** Fetch first.
- A repository needs at least one commit.

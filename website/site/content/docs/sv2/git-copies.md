+++
title = "Working from your own clone"
description = "Run sv2 in your own git clone: the agent works in its own copy, and you review its work with ordinary git."
weight = 25
+++

Run `sv2` in a git repository of your own, and the agent works in **its own copy** of it. Your files don't change until you merge its work, which you review with your usual git, diff tool and editor.

```bash
cd ~/src/myrepo
sv2 claude
git diff HEAD...sandbox-wip/main     # what the agent did, committed or not
git merge sandbox/main               # take its commits
```

The repository can be anywhere outside the workspace, and needs at least one commit.

> **Warning:** In your account, the agent's code can do anything you can. Fetching it is safe, because nothing runs. Read the diff before you merge, build, test or run it. Look closely at files that run by themselves, such as build scripts, `.vscode/`, `.envrc`, CI workflows and git hooks kept in the repository (`.husky/`, for example).

New profiles work this way. If you made a profile with an earlier version of `sv2`, turn it on:

```bash
sv2 profile set default --git=separate    # the agent gets its own copy
sv2 profile set default --git=shared      # the agent uses the shared workspace
```

## Common operations

Run these in your clone. For a profile other than the default, use `sandbox-PROFILE` in place of `sandbox`, and your branch in place of `main`.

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

The three dots in `git diff` show only what the agent changed, leaving out newer commits of yours. If you don't fetch again between reviewing and merging, you merge exactly what you reviewed.

## What the agent gets, and what you get back

> **Warning:** The agent gets the full history of the branch you're on. If a password or key was ever committed there, the agent can read it, even if you deleted it later.

**Before a session,** `sv2` sends the agent your current branch:

- **Your commits.** The agent's branch moves forward to match yours. If the agent has commits you don't, or has changed the same files, `sv2` leaves its branch alone and tells you. Ask the agent to merge `host/BRANCH`.
- **Your uncommitted changes, including new files.** They arrive on a separate branch. If the agent should use them, ask it to merge `host-wip/BRANCH`.
- **Not files that git ignores,** such as `.env`.

Uncommitted changes inside a submodule aren't sent.

**After a session,** `sv2` fetches the agent's work into your clone and tells you what's new:

| Branch | What it holds |
|---|---|
| `sandbox/BRANCH` | What the agent committed |
| `sandbox-wip/BRANCH` | The same, and what it hasn't committed |

## Why the agent has a separate copy

If you share one repository with an agent, the agent can take over your account. A git repository has settings that can tell git to run a program. An agent could change them, and the next time you run `git status`, or your editor or shell prompt does, that program runs as you.

With separate copies, your git never uses settings the agent can change. The agent's copy is in the sandbox's home folder, which you can't open by accident.

## Projects the agent started, and removing its copies

```bash
sv2 repo list                      # the agent's repositories, and your clone of each
sv2 repo clone NAME [DIR]          # get a clone of one the agent started
sv2 repo remove NAME               # save its work in your clone, then delete it
```

Add `-p=PROFILE` for a profile other than the default. `sv2` only finds repositories in `~/repos` in the sandbox's home folder.

### What is saved when you remove a copy

`sv2 repo remove` first saves any work you don't have yet, as branches and tags in your clone. If it can't save something, or a session is still using the copy, it deletes nothing.

| Name | What it holds |
|---|---|
| `sandbox-saved/default/BRANCH` | Commits you haven't merged |
| `sandbox-saved/default-wip/BRANCH` | Uncommitted changes |
| `sandbox-saved/default-stash/0` | Each stash, newest first. To use one: `git stash apply sandbox-saved/default-stash/0` |
| `sandbox-saved/default/TAG` | A tag |

A second removal uses `default-2`, and so on. If you have no clone, the work is saved in a new repository in `~/.local/state/sandvault2/saved/PROFILE/`, which you can clone.

`sv2 profile remove` and `sv2 uninstall --all-profiles` save the repositories of your profiles the same way. **With `--force`, all three commands save nothing.**

### Files that git ignores

These can't be saved as branches, so `sv2` stops and lists them. Copy out what you need, then add `--discard-ignored` to delete the rest:

```bash
sv2 shell cat '~/repos/myrepo/main/app.db' > app.db
sv2 repo remove myrepo --discard-ignored
```

`sv2` deletes build output and downloaded packages without asking, such as `node_modules`, `target`, `build`, `dist` and `.venv`. To choose for yourself what it may delete, list names in `~/.config/sandvault2/disposable`, one on each line. You can use `*` and `?`. Your list replaces the built-in one.

## Limits

- **An agent can change its copies of your other projects** in the same profile. `sv2` warns you when there are any. Keep projects that must not reach each other in [separate profiles](@/docs/sv2/usage.md#profiles). `--write-scope=project` doesn't work here.
- **`git: 'remote-sv2' is not a git command`** means git can't find a program that comes with `sv2`. Run `sv2 doctor`, which says how to fix it.

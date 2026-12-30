+++
title = "Usage"
description = "Run shells and AI agents in sv2 sandboxes: options, profiles, workspaces, herdr, Orca and the built-in agents."
weight = 20
+++

## Run a shell or an agent

```bash
sv2 shell          # a shell in the default sandbox
sv2 claude         # Claude Code; installed with Homebrew if it's missing
sv2 agy            # Google Antigravity
sv2 herdr          # many agents in one terminal; run again to reconnect
sv2 orca           # a server the Orca desktop app pairs with
```

`sv2 --help` shows how to run an agent, the agents it knows and the commands used most. For more:

```bash
sv2 help all        # every command and option
sv2 help examples   # examples
sv2 help profile    # one command; same as sv2 profile --help
sv2 help host user  # one verb; same as sv2 host user --help
```

`sv2 claude --help` is Claude Code's own help; `sv2 help claude` is sv2's. See [Built-in agents](#built-in-agents) below.

### Shorten names

You can shorten commands: `sv2 s` means `sv2 shell`, and `sv2 help ex` means `sv2 help examples`. Some prefixes match more than one command (`sv2 p` could be `profile`, `pi` or `policy`), so type enough letters to pick one.

### Commands that moved

Some commands moved under `host`, `github` and `profile`. The old names still work for a release or two, written in full, and print a warning naming the new command.

| Old | New |
|---|---|
| `sv2 user allow\|deny USER` | `sv2 host user allow\|deny USER` |
| `sv2 completions SHELL` | `sv2 host completions SHELL` |
| `sv2 migrate` | `sv2 profile migrate` |
| `sv2 deploy-key OWNER/REPO` | `sv2 github key OWNER/REPO` |
| `sv2 gh-token ...` | `sv2 github token ...` |

`sv2 install`, `sv2 uninstall` and `sv2 repair PATH` moved too, and are back at the top level, with no warning. `sv2 host install`, `sv2 host uninstall` and `sv2 profile repair PATH` still work, written in full, also without one.

A completion script installed before the move keeps working. Print it again with `sv2 host completions SHELL` so it keeps working once the old names are gone.

### Tab completion

TAB completes commands, agents, browsers, profiles and policies in zsh, bash and fish, and after `sv2 audit --session` your most recent sessions' IDs. The completion script asks `sv2` at each TAB, so it keeps up with new profiles, policies and upgrades.

Homebrew installs the scripts with `sv2`, where its shells look for them. Open a new shell after `brew install sandvault` or `brew upgrade sandvault`:

- **zsh**: needs `compinit` in `~/.zshrc`, as for any Homebrew completion.
- **bash**: needs the `bash-completion@2` package, set up as `brew info bash-completion@2` says.
- **fish**: nothing more.

For an `sv2` you built from source, `sv2 host completions zsh|bash|fish` prints the script. Install it once:

```bash
source <(sv2 host completions zsh)     # zsh: in ~/.zshrc, after compinit
eval "$(sv2 host completions bash)"    # bash: in ~/.bashrc
sv2 host completions fish > ~/.config/fish/completions/sv2.fish
```

### Run one command

Anything after `shell` runs as one command in the sandbox, and then you're back in your own account:

```bash
sv2 shell ls -la
```

### Pipe input in

Input piped into `sv2` reaches the agent or the shell:

```bash
git diff | sv2 claude -p "review"   # give the agent the diff
sv2 shell < setup.sh                # run a host script in the sandbox
```

## Options

```bash
sv2 --native claude        # the agent's own install, in the sandbox home
sv2 -p work claude         # in the profile "work"
sv2 --write-scope=project claude  # write only the project it starts in
sv2 --write-scope=project --write-dir ../lib claude   # and ../lib
```

| Option | What it does |
|---|---|
| `-p NAME`, `-p=NAME`, `--profile=NAME` | Use the profile `NAME` instead of `default`. |
| `--native` | Install the agent with its own installer, inside the sandbox home, instead of with Homebrew on your Mac. Refused for `shell`, which has nothing to install. |
| `--write-scope=workspace` | Let the session write the whole workspace, wherever in it it starts. The default. See [What a session writes](#what-a-session-writes). |
| `--write-scope=project` | Let the session write only the project it starts in: the git repository, or the directory and below when it's in none. |
| `--write-dir PATH`, `--write-dir=PATH` | With `--write-scope=project`, let the session write `PATH` and below too. `PATH` must be in the workspace; a relative one is from your current directory. Repeatable. |
| `--write-repo PATH`, `--write-repo=PATH` | With `--write-scope=project`, let the session write the git repository `PATH` is in too: the top of its worktree and its git directory. `PATH` must be in the workspace and in a repository. Repeatable. |
| `-D`, `--pbcopy=decline` | Make `pbcopy` in the session fail, so programs that fall back to OSC 52 copy to your clipboard. See [Clipboard](@/docs/sv2/clipboard.md#programs-that-fall-back-to-osc-52). |
| `--audit-recorder=off` | Start no recorder of the session's denials, so `sv2 audit` sees only what macOS keeps in its log. It saves the recorder's start (about 30 ms), its `log stream` process, and the test denial it makes. See [Troubleshooting](@/docs/sv2/troubleshooting.md#a-command-fails-in-a-sandbox-see-what-was-refused). |
| `--color=auto`, `--color=always`, `--color=never` | Color is used on a terminal only (`auto`). Put this before the command to change that. `NO_COLOR=1` (no color) and `CLICOLOR_FORCE=1` (color in a pipe too) in the environment do the same. |

Put options **before** the agent's name. Everything after the name goes to the agent unchanged.

A profile can keep `--native`, `-D`, `--audit-recorder=off`, `--write-scope`, `--write-dir` and `--write-repo`, so every session of it has them without your typing them. See [Options a profile keeps](#options-a-profile-keeps).

`-p` can also go before a command that takes a profile: `sv2 -p work github token` is `sv2 github token -p work`. Give the profile once, before the command or after it. The other options are for running an agent, and a command that doesn't take an option refuses it.

The iOS simulator is not an option: it comes with a profile's policy, in every session of the profile (`sv2 profile set ios --policy sv2/default-ios`). `--ios` fails, and names that command. See [iOS simulator](@/docs/sv2/ios-simulator.md).

Nor is a headless browser: it is a profile's setting (`sv2 profile set work --browser=chrome`), and a command in any session of the profile starts one for itself with `sv-browser run COMMAND`. `-b=NAME` and `--browser=NAME` fail, and name that command. See [Browser](@/docs/sv2/browser.md).

### Homebrew or native install

`sv2` never mixes the two. Without `--native`, it uses the agent installed with Homebrew on your Mac, and installs it for you if it's missing. An agent with no Homebrew package, such as `gemini` or `freehand`, always uses its copy in the sandbox's home. With `--native`, it uses only the copy installed in the sandbox's home. Use `--native` if Homebrew is missing, or if you can't write to Homebrew's folder (for example, as a user who isn't an administrator).

## Profiles

Each profile is a separate sandbox, with its own macOS account, home folder and workspace.

```bash
sv2 profile add NAME       # make a profile
sv2 profile list           # list profiles, one line each
sv2 profile show NAME      # everything about one profile
sv2 profile remove NAME    # remove one; keeps a workspace with files, saves git work
sv2 profile set NAME --simulators=2   # a setting of the profile's
sv2 profile set NAME --browser=chrome # the browser sv-browser starts
sv2 profile set NAME --write-dir lib  # an option of sv2 run every session has
```

`--browser=BROWSER` (also accepted by `profile add`) is the headless browser that `sv-browser run COMMAND` starts in the profile's sessions; none unless set, and `--browser=none` takes it away. See [Browser](@/docs/sv2/browser.md).

`--simulators=N` (also accepted by `profile add`) is how many iOS simulators the profile's sessions may use at once through `sv-simulator`; 1 unless set. `--test-simulators=N` is how many simulators one `xcodebuild test` run may use (1: no clones for parallel testing); Xcode decides unless set. `--SETTING=default` returns a setting to its default. See [iOS simulator](@/docs/sv2/ios-simulator.md#simulators-per-test-run-test-simulators).

`list` is the default: plain `sv2 profile` lists too.

`sv2 profile list` shows each profile in a line:

```text
PROFILE  STATE   POLICY       BROWSER
default  active  sv2/default  -
work     active  mine         chrome
```

`sv2 profile show NAME` shows the rest of how one is set up:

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

- The size after the workspace is its disk use. A `+` after it means some files in it could not be read, so there is more. The sandbox's home is not counted.
- `deploy keys` is how many repositories `sv2 github key` made a key for. See [Git and GitHub](@/docs/sv2/git-and-github.md).
- `gh token` is the kind of token `sv2 github token login` stored: `fine-grained` or `classic`. A token stored by an older `sv2`, or with `gh` in the sandbox, isn't shown; `sv2 github token status` asks the sandbox itself.
- `browser` is the browser `sv2 profile set --browser` gave it.
- `options` are the [options a profile keeps](#options-a-profile-keeps), as you'd type them. Only what differs from the default is shown: no `--write-scope` means the whole workspace.
- `-` and `none` mean none.
- These come from what `sv2` keeps on your Mac, not from the sandbox, which could change its own files.

What `sv2` says after a command that changes something is laid out the same way: a line naming what it did, then a `key: value` line for each part of it. For example, `sv2 profile add work`:

```text
sv2: Add workspace work
  account:     sv2-pat-work
  workspace:   /Users/sandvault/pat/work
  policy:      sv2/default
```

- The first run of `sv2` creates the `default` profile.
- Making a profile can take a while. On a terminal, one line names the step under way (`Creating the account ...`) and is erased when the step is done, as `sv2 repair` shows how far its walk has got. In a pipe or a file these lines are left out.
- A profile name is 1 to 16 characters, each a lowercase letter (`a`–`z`) or a digit.
- Each profile has a policy: the rules for its sandbox. See [Policies](@/docs/sv2/policies.md).

### Where things live

`$USER` is your macOS username, and `PROFILE` is the profile's name.

| What | Where |
|---|---|
| Workspace | `/Users/sandvault/$USER/PROFILE` |
| Sandbox account | `sv2-$USER-PROFILE` |
| Sandbox home | `/Users/sv2-$USER-PROFILE` |

You and the sandbox can both read and write everything in the workspace, so it's where you put what the agent should work on. See [Your first session](@/docs/sv2/_index.md#your-first-session).

### What a session writes

> **Note:** This is about sessions that work in the workspace. In a profile with `--git=separate`, the default for new ones, a session started in a git clone of your own works in the sandbox's copy instead. See [Working from your own clone](@/docs/sv2/git-copies.md).

A session starts in your current directory when that's in the profile's workspace. By default the session writes the **whole workspace**, wherever in it you start; started from anywhere else, it starts at the top of the workspace.

With `--write-scope=project` it writes only the **project** it starts in, so it must start in the workspace: `sv2` refuses to start anywhere else, and gives the `cd` command that goes to the workspace. If the directory is in a git repository, the project is the repository, from whichever of its directories you start in: the top of the current worktree and the repository's git directory, which a commit writes. Otherwise it's the directory it starts in, and below. The session doesn't write the rest of the workspace, so an agent working on one project doesn't change your other projects.

```bash
cd /Users/sandvault/$USER/default/app/src   # app/ is a git repository
sv2 claude                                         # writes the whole workspace
sv2 --write-scope=project claude                   # writes app/, with app/.git
sv2 --write-scope=project --write-dir ../../lib claude    # and lib/
sv2 --write-scope=project --write-repo ../../tools claude # and the repository tools/ is in
```

- In a linked worktree (`git worktree add`), a project-scoped session writes that worktree and the repository's shared git directory, so commits work there too. Worktrees kept inside the git directory, such as `app/.git/trees_/feature`, are part of it, so a session started in the repository or any of its worktrees writes all of them. Worktrees kept outside the repository, such as `../app-feature`, are written only by a session started in them.
- `sv2` finds the repository by reading files: the `.git` directory, or the `gitdir:` line of a `.git` file, and the git directory's `commondir` file. It doesn't run git, which would obey a `.git/config` the sandbox wrote. With project scope, a repository whose git directory is outside the workspace is refused; use `--write-scope=workspace` to start there anyway.
- `--write-dir PATH` adds `PATH` and below. It's repeatable, and a `PATH` outside the workspace is refused; see [Writing outside the workspace](#writing-outside-the-workspace).
- `--write-repo PATH` adds the repository `PATH` is in, found the same way. It's repeatable; a `PATH` outside the workspace, or in no repository, is refused.
- `--write-dir` and `--write-repo` count only with project scope. With the whole workspace, `sv2` says they have no effect, and doesn't look at them.
- A session can be given at most 16 directories to write; a repository can take two (its worktree and its git directory). `sv2` refuses to start a session that needs more.
- A profile can keep `--write-scope=project`, `--write-dir` and `--write-repo`, so every session of it has them. `--write-scope` on the command line wins over the profile's, either way. See [Options a profile keeps](#options-a-profile-keeps).
- The sandbox home and the temporary directories are always writable, so agents keep their logins, settings and caches.
- What a session can read doesn't change: it reads the whole workspace.
- `sv2`'s own sessions, the ones that copy in [your configuration](@/docs/sv2/configuration.md) and that `sv2 github key`, `sv2 github token` and `sv2 clipboard` run, write the whole workspace.

Project scope keeps an agent from changing other projects by mistake. It isn't a wall between projects against an agent that's trying: every session of a profile is the same account with the same home, so one session can change the startup files in the home that the next session runs, or reach a program another session left running. A session can also write a `.git` file naming another project of the workspace as its git directory, so that the next session started there writes that project too. Keep projects that must not reach each other in [separate profiles](#profiles).

> **Note:** Files you move into a workspace from somewhere else may not get the permissions that files created there get. `sv2 repair PATH` fixes them. See [Troubleshooting](@/docs/sv2/troubleshooting.md#you-or-the-sandbox-can-t-open-files-in-the-workspace).

### Writing outside the workspace

`--write-dir` and `--write-repo`, and the [options a profile keeps](#options-a-profile-keeps), only pick which parts of the workspace a session writes. A path outside the workspace is refused, and so is a link that leads out of it. Here's why:

- **The workspace is the shared folder.** You and the sandbox can both read and write it, and `sv2` set up its permissions for that. Everywhere else, the sandbox's rules decide what it can write, and by default it writes only its own home and temporary folders.
- **Some places would be dangerous to open.** `/Users/Shared` is writable by every account on the Mac, so the sandbox's rules are the only thing keeping a session out of it. Other users, their sandboxes, your other profiles and sandvault 1 keep files there. A session that could write it could change their files, or make a file or a link under a name that another program, or you, writes to later, and so redirect that write.

If you need it anyway, give the profile a [policy](@/docs/sv2/policies.md) of your own that allows the folder. That's a decision about the profile's whole sandbox, so it's made in the policy, not with an option of `sv2 run`:

```scheme
;; ~/.config/sandvault2/policies/handoff.sb
(include "sv2/default")
;; Every session of the profile may read and write this folder.
(allow file-read* file-write* (subpath "/Users/Shared/handoff"))
```

```bash
sv2 profile set work --policy handoff
```

`sv2 policy new handoff` writes the same rule if you list the folder under "folders to read and write".

- Every session of the profile gets it, wherever it starts and whatever `--write-*` options it has.
- The folder's own permissions still apply: the sandbox's account (`account` in `sv2 profile show`) must be allowed to write it.
- Allow as little as you can: one folder made for this, not `/Users/Shared` itself. Whatever a session can write, a confused or misled agent can change.
- To share files with an agent, prefer the workspace. If another program expects them somewhere else, a link from there into the workspace is safe; a link in the workspace that leads out of it is refused.

### Options a profile keeps

A profile can keep options of `sv2 run`, so every session of it has them, as if you had typed them. Set them with `sv2 profile set NAME` (or `sv2 profile add NAME`):

```bash
cd /Users/sandvault/$USER/work
sv2 profile set work --write-scope=project      # every session writes only its project
sv2 profile set work --write-dir lib            # and lib/
sv2 profile set work --write-repo tools         # and the git repo tools/ is in
sv2 profile set work --no-write-dir lib         # take one out
sv2 profile set work --write-scope=workspace    # the whole workspace again (the default)
sv2 profile set work --native -D                # the agent's own install; pbcopy fails
sv2 profile set work --no-native --pbcopy=default   # off again
sv2 profile set work --audit-recorder=off                # no recorder; --audit-recorder=on undoes it
```

| Kept with | Taken out with | What every session gets |
|---|---|---|
| `--write-scope=project` | `--write-scope=workspace` | `--write-scope=project`. Without it, the whole workspace. |
| `--write-dir PATH` | `--no-write-dir PATH` | `--write-dir`, with project scope. Repeatable. |
| `--write-repo PATH` | `--no-write-repo PATH` | `--write-repo`, with project scope. Repeatable. |
| `--native` | `--no-native` | `--native`, for an agent with an install of its own. `shell`, and an agent with none, run as they would without it; the option on the command line refuses them instead. |
| `-D`, `--pbcopy=decline` | `--pbcopy=default` | `--pbcopy=decline`. |
| `--audit-recorder=off` | `--audit-recorder=on` | `--audit-recorder=off`: no recorder. On, the default, isn't kept. `sv2 run --audit-recorder=on` is refused: a session's command line can't undo what its profile keeps. |

- Give a path as you would to `sv2 run`: relative to your current directory, or in full. `sv2` keeps it from the **top of the workspace**, so it names the same directory wherever a session starts: `--write-dir ../lib`, run in `/Users/sandvault/$USER/work/app`, is kept as `lib`. `sv2 profile show` shows the kept form. A path outside the workspace is refused.
- `--no-write-dir PATH` finds the path the same way, so give it from where you are, or in full.
- The paths are checked again when each project-scoped session starts, as the command line's are. One that's gone, or that a link now takes out of the workspace, stops the session, and the error names the `sv2 profile set ... --no-write-dir PATH` that takes it out.
- A profile that writes the whole workspace keeps its paths, which then have no effect; `sv2 profile set` and each session say so. `--write-scope=project` makes them count again.
- The default, `--write-scope=workspace`, isn't kept: a profile made by `sv2 profile add`, or by an older `sv2`, writes the whole workspace until you give it `--write-scope=project`.
- `--write-scope` on the command line wins over the profile's for that session, either way. Everything else the command line gives adds to what the profile keeps, and can't turn off what the profile keeps for one session: change the profile instead.
- They're kept with the profile's other settings on your Mac (`~/.local/state/sandvault2/settings/PROFILE`), which the sandbox can't write, so a session can't give itself more to write. `sv2 profile show` shows them, and `sv2 profile remove` takes them away.

## herdr and terminal multiplexers

`sv2 herdr` runs [herdr](https://herdr.dev), which shows many coding agents side by side in one terminal. herdr's server and its panes keep running in the sandbox after you exit, and running `sv2 herdr` again reconnects to them.

Its panes have what every session of the profile has: on a profile with a browser, `sv-browser run COMMAND` in a pane starts one for COMMAND (the browser the profile had when herdr's server started); on a profile whose policy has the iOS simulator (`sv2/default-ios`), the panes can use it. `sv2 herdr` always makes `pbcopy` fail (as `-D` does), so herdr's mouse selections reach your clipboard through OSC 52.

tmux and screen work too, in either place:

- **On the host:** run `sv2` inside a host tmux pane. Nothing special is needed.
- **Inside the sandbox:** run `sv2 run shell tmux new -A -s main`, detach, and reattach later with the same command. The tmux server runs as the sandbox account, under the `sandbox-exec` profile.

## Orca

`sv2 orca` runs the server of [Orca](https://orca.dev), an app for running coding agents across terminals and worktrees, in the sandbox. The Orca app on your Mac pairs with it, and every terminal and agent you open from the app then runs as the sandbox account.

Orca is a desktop app, installed on your Mac, not in the sandbox, so `--native` doesn't apply to it. If it isn't in `/Applications`, `sv2 orca` installs it with Homebrew (`brew install --cask stablyai/orca/orca`), or you can download it from [orca.dev](https://orca.dev).

To pair:

1. Run `sv2 orca`. It prints a pairing link and keeps running; ctrl+c stops it.
2. In the Orca app, open **Settings > Remote Orca Servers > Add Server** and paste the link.

The app keeps the pairing: when you run `sv2 orca` again, after a restart too, it reconnects by itself. To pair another app while the server runs, run `sv2 orca pair`.

- **It listens on this Mac only** (127.0.0.1). Every account on this Mac can reach that address, sandboxes included, so only the pairing link keeps them out: it gives full control of the sandbox account, so treat it as a password. To reach the server from another machine, give an address yourself: `sv2 orca serve --bind ADDRESS`.
- **The Orca app trusts the server it pairs with.** The app runs as you, outside the sandbox, and the server runs inside it, so an agent that has taken over the sandbox can stop sv2's server and serve the app anything it likes on that port. What a server can make the app do (open links or files, show content) hasn't been checked, so pairing extends some trust from your Mac to the sandbox.
- **Its terminals keep running** after the server stops, and are there again when it starts. As in herdr's panes, `sv-browser run COMMAND` starts a browser for a command in one of them, when the profile has a browser.
- **The server's log** goes to a file in the sandbox's home, `~/.orca/logs/`, and `sv2 orca` shows the end of it when the server stops with an error. `sv2 orca serve --json` shows Orca's own output instead.
- **Orca's own browser** doesn't start in the sandbox, and `sv2 orca status` reports Orca as degraded for that reason. Agents work without it.
- **Orca's worktrees** are in the sandbox's home (`~/orca/workspaces/`), not in the workspace, unless you choose another place in the app.

Orca keeps the lock files of its port scanner in `/private/var/tmp/orca-port-scan-UID`, where UID is the user ID of the account it runs as. `sv2/default` doesn't allow writing there, so give the profile a policy that includes `agent/orca`, the [sandbox rules of Orca's definition](@/docs/sv2/custom-agents.md#sandbox-rules), which allow that one directory for the profile's own account. In a policy of your own, `~/.config/sandvault2/policies/orca.sb`:

```scheme
(include "sv2/default")
(include "agent/orca")
```

Then apply it: `sv2 profile set NAME --policy orca`. See [Policies](@/docs/sv2/policies.md).

A policy written for sv2 2.1.0 or earlier includes `sv2/component/orca` instead, which no longer allows anything. `sv2` says so when a session starts: include `agent/orca` in its place, and set the policy again.

sv2 fills in the account's UID when it writes the profile's sandbox file, so the same policy works for every profile. `sv2 policy show orca --expanded` shows the path with the UID of your `default` profile's account, or with `UID` in its place before `sv2 profile add` has made that account.

Don't write a rule for every `orca-port-scan-` directory instead: the sandbox could then create the one the Orca app on your Mac uses, before the app does, and put links in it.

## Built-in agents

| Name | Description |
|---|---|
| `agy` | Google Antigravity |
| `claude` | Anthropic's Claude Code |
| `codex` | OpenAI's Codex CLI |
| `freehand` | Microsoft's Freehand, a minimal agent harness (alpha). It runs commands without asking, and has no setting to change that. The first time in a folder, it asks whether to load the folder's `AGENTS.md` and skills. Homebrew has no package of it, so it's always installed in the sandbox's home. |
| `gemini` | Google's Gemini CLI (deprecated in favor of `agy` on June 18, 2026). Homebrew no longer packages it, so it's always installed in the sandbox's home. |
| `herdr` | herdr: a terminal multiplexer for coding agents |
| `muse` | Meta's Muse Code |
| `opencode` | opencode, an open-source coding agent |
| `orca` | Orca: a remote server for the Orca desktop app. See [Orca](#orca). |
| `pi` | pi, a minimal coding agent |

`shell` is built in too. For more about any agent, including its homepage:

```bash
sv2 agent list              # every agent: built-in or yours
sv2 agent describe claude   # what it is, what it runs with, and its homepage
```

To add or change an agent, see [Custom agents](@/docs/sv2/custom-agents.md).

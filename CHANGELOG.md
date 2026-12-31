# Changelog

All notable user-facing changes to SandVault are documented in this file.

This repository ships two programs, each with its own version and its own
changes:

- **sv2** (sandvault2), for Macs with Apple silicon. `sv2 --version`.
- **sv** (sandvault), the original program. It gets security fixes,
  and is the one to use on an Intel Mac. `sv --version`.

From 2.0.0, a release has sv2's version. Releases 1.44.0 to 1.55.0 have
sv's version, and those before 1.44.0 are sv only.

## [2.3.0] - 2026-12-31

### sv2 2.3.0

#### Added
- Run `sv2` in a git clone of your own, outside the workspace, and the agent works in its own copy of the repository in the sandbox home, which your account can't open, so your git never reads settings or hooks the agent could change. Before a session, `sv2` sends the branch you're on (your commits as `host/BRANCH`, uncommitted changes as `host-wip/BRANCH`, never files git ignores, such as `.env`) and starts the session in that branch's directory. The agent's branch moves forward only when nothing of its own is lost; otherwise `sv2` says so. After the session, `sv2` fetches the agent's work into your clone as `sandbox/BRANCH` (its commits) and `sandbox-wip/BRANCH` (also what it hasn't committed), for you to review and merge with ordinary git. See [Working from your own clone](https://sandvault.codeofhonor.com/docs/sv2/git-copies/) ([#548](https://github.com/webcoyote/sandvault/pull/548))
- `sv2 profile set NAME --git=separate` gives a profile its own copies of your clones, and `--git=shared` returns it to the shared workspace. New profiles have `--git=separate` ([#548](https://github.com/webcoyote/sandvault/pull/548))
- git reaches the agent's copy of a repository at the address `sv2::PROFILE/NAME` (`git fetch`, `push` and `clone`), through `git-remote-sv2`, which comes with `sv2` and must be on your `PATH`. The git on the agent's side runs in the sandbox ([#548](https://github.com/webcoyote/sandvault/pull/548))
- `sv2 repo list` lists the agent's repositories and your clone of each, `sv2 repo clone NAME [DIR]` makes a clone for you of one the agent started, and `sv2 repo remove NAME` deletes the agent's copy. Add `-p=PROFILE` for a profile other than the default ([#548](https://github.com/webcoyote/sandvault/pull/548))
- `sv2 doctor` checks that git finds `git-remote-sv2`, that it answers, and that your git config doesn't refuse it ([#548](https://github.com/webcoyote/sandvault/pull/548))

#### Changed
- `sv2 repo remove`, `sv2 profile remove` and `sv2 uninstall --all-profiles` first save the work in the agent's repositories that you don't have yet (commits, uncommitted changes, tags and stashes) as `sandbox-saved/...` branches and tags in your clone, or, with no clone, in a new repository in `~/.local/state/sandvault2/saved/PROFILE/`. If anything can't be saved, or a session is still working there, nothing is deleted. Files git ignores stop the removal and are listed, unless they are build output such as `node_modules` or `target` (`~/.config/sandvault2/disposable` replaces that list); `--discard-ignored` loses them, and `--force` saves nothing. See [Projects the agent started, and removing its copies](https://sandvault.codeofhonor.com/docs/sv2/git-copies/#projects-the-agent-started-and-removing-its-copies) ([#548](https://github.com/webcoyote/sandvault/pull/548))
- `sv2 uninstall --all-profiles` removes your own profiles as `sv2 profile remove` does: it also deletes the unchanged copies of `~/.config/sandvault2/root` from their workspaces, so a workspace with nothing else in it is removed too ([#548](https://github.com/webcoyote/sandvault/pull/548))
- A session started in a git repository in the workspace warns that the sandbox can change the repository's settings so that git you run there, or your shell prompt or editor, starts a program as you, and suggests running `sv2` from a clone of your own ([#548](https://github.com/webcoyote/sandvault/pull/548))
- `sv2 profile remove` is much faster when the sandbox's home holds many files, such as iOS simulators ([#547](https://github.com/webcoyote/sandvault/pull/547))

#### Fixed
- `sv2 profile remove` no longer hangs on a named pipe (FIFO) the sandbox left in its home or temporary directories. A removal step that runs for more than 10 minutes now stops with an error saying to run it again ([#547](https://github.com/webcoyote/sandvault/pull/547))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [2.2.0] - 2026-12-26

### sv2 2.2.0

#### Added
- The policy `sv2/no-internet` and the component `sv2/component/localhost`. Under `sv2/no-internet` a sandbox connects only to this Mac's own addresses (development servers, `sv-browser`, a model served on this Mac) and looks up no host names; the rest is as in `sv2/default`. Agents that call their provider's API on the internet can't reach it under this policy. A server on this Mac that fetches for the sandbox, such as a proxy, still reaches the internet. To use it, run `sv2 profile set NAME --policy sv2/no-internet`. See [No internet](https://sandvault.codeofhonor.com/docs/sv2/no-internet/) ([#540](https://github.com/webcoyote/sandvault/pull/540))
- `sv2 freehand` runs [Freehand](https://github.com/microsoft/FreeHand), Microsoft's minimal agent harness (alpha), in the sandbox. Homebrew has no package of it, so its own installer puts it in the sandbox's home on first run, with or without `--native` ([#541](https://github.com/webcoyote/sandvault/pull/541))
- An agent's or a browser's definition can bring the sandbox rules it needs: `[sandbox] rules = "sandbox.sb"`, a file in the format of a policy. A profile gets them only when its policy says `(include "agent/NAME")` or `(include "browser/NAME")`. `sv2 policy list`, `policy show` and `policy check` know them, and `sv2 agent describe` says when there are any. See [Custom agents](https://sandvault.codeofhonor.com/docs/sv2/custom-agents/#sandbox-rules) ([#542](https://github.com/webcoyote/sandvault/pull/542))
- A path in a policy can have `$UID` in it, the user ID of the sandbox's account ([#542](https://github.com/webcoyote/sandvault/pull/542))

#### Changed
- `sv2/default`, `sv2/default-ps` and `sv2/default-ios` include `sv2/component/localhost` after `sv2/component/network`. It allows nothing the network doesn't already, so what these policies allow is unchanged ([#540](https://github.com/webcoyote/sandvault/pull/540))
- `sv2 policy new` asks about the network in two questions: Internet (other hosts and DNS), then, only when that is no, This Mac (servers on localhost, `sv-browser`, local models). Internet yes gives the network as before; no and yes gives the same includes as `sv2/no-internet`; no and no leaves out IP networking, as "no" to the network did before. A policy made before asks nothing new: `sv2 policy new NAME --again` reads the missing This Mac answer as no when the network was no, so it is not widened, and as yes when the network was yes. See [Writing a policy with questions](https://sandvault.codeofhonor.com/docs/sv2/policies/#writing-a-policy-with-questions) ([#540](https://github.com/webcoyote/sandvault/pull/540))
- Orca's sandbox rule is in its definition, as `agent/orca`. `sv2/component/orca` still loads and no longer allows anything: in a policy that includes it, include `agent/orca` in its place, then run `sv2 profile set NAME --policy POLICY`. sv2 says so when a session starts, and in `sv2 doctor` ([#542](https://github.com/webcoyote/sandvault/pull/542))
- `sv2 install` and `sv2 uninstall` are top-level commands again, with no warning; `sv2 host install` and `sv2 host uninstall`, written in full, still work, also without one. Shortened forms such as `sv2 host i` no longer do: use `sv2 i`. Help, tab completion and messages name `sv2 install` and `sv2 uninstall` ([#544](https://github.com/webcoyote/sandvault/pull/544))
- Run `sv2 install` after upgrading: the sandbox profiles changed ([#540](https://github.com/webcoyote/sandvault/pull/540), [#542](https://github.com/webcoyote/sandvault/pull/542))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [2.1.0] - 2026-12-25

### sv2 2.1.0

#### Added
- **`sv2 audit`** shows what the sandbox refused, session by session ([#478](https://github.com/webcoyote/sandvault/issues/478)). Run it on your Mac, not in a sandbox, after a command fails: it needs no setup before the failure and no password, and it changes no policy. It lists your recent sessions, newest first, with the start time, profile, terminal, how many distinct denials each had and the command; the sessions of the terminal you run it in come first, in bold, and sessions with no denials are counted, not listed (`--all` lists every one). In a narrow terminal it leaves out the terminal, then the command, then the start time. The short sessions sv2 runs for itself, such as copying your files into the sandbox, are listed only when they were refused something, as `sv2 itself: unpack home`. See [Troubleshooting](https://sandvault.codeofhonor.com/docs/sv2/troubleshooting/#a-command-fails-in-a-sandbox-see-what-was-refused)
  - `sv2 audit --session ID` (the start of the ID is enough) shows one session's denials, each once, with how often, the processes that met it and the rule that refused it, grouped by what you can do: allowed by a rule in your policy (green), refused on purpose by a built-in or by your policy (yellow), or refused by a rule no policy can undo (red). Where sv2 knows a fix, such as `ps` needing `sv2/default-ps`, it says so. Denials that happen in nearly every command and break nothing are hidden but counted; `--all` shows them. A session of a profile removed since says so
  - `sv2 audit -p PROFILE --last DURATION` shows the denials of a profile's sessions over a time (`30m`, `2h`, `7d`; the default is the last hour). With none in the time it says how to look further back; of a profile that doesn't exist, and was never recorded, it says so
  - `sv2 audit watch` shows each new denial as it happens, until ^C: by default of the sessions of the terminal you run it in and of those started after it; `-p PROFILE`, `--session ID` or `--every-session` chooses others. A denial is shown once a profile, and a burst of one process is one line. `-p` of a profile that doesn't exist says so, rather than wait
  - `sv2 audit suggest` prints rules you could copy into a policy of your own for what a session was refused, each with what else it would let through, and none for a denial that should stay. It prints only: it writes no policy
  - `sv2 audit --session ID --save FILE` writes the session's denials to FILE as JSON, for `sv2 policy check --replay`. It does not replace a file that is there unless you add `--force`
  - Tab completion offers each audit command's own options, and after `--session` your 10 most recent sessions
  - `--json` prints the list, a session, a profile's denials or watch's lines as JSON, for a script
  - Color on a terminal, none in a pipe or with `NO_COLOR`; `sv2 --color=always audit` or `sv2 --color=never audit` (before the command) wins over both
  - It needs an administrator's account, as macOS lets only administrators read the system log. For a user who is not one, sessions start no recorder, without a warning, `sv2 audit` and `sv2 audit watch` say they need an administrator, and `sv2 doctor` says so in a note. In a sandbox, `sv2 audit` says to run it on your Mac
  - A session never looks recorded whole when it was not: when its saved log reaches its 32 MiB limit, `log stream` stops, the recorder cannot save or is stopped, or the recorder is gone without finishing, `sv2 audit --session` says when recording stopped and why (`"recording-stopped"` in JSON), and the list marks the session. A recorder that is stopped (SIGTERM, SIGHUP, SIGINT) stops its `log stream` too
  - Denials of targets on sv2's danger list, such as `~/.ssh` or a keychain, are in a group of their own, "Best left denied", not with those a rule could allow
  - Session records and saved-log lines it cannot read are counted and said
  - Each session records its own denials: just before `sv2 shell` or `sv2 run` (an agent too) starts a session, sv2 starts a recorder that follows the system log (`log stream`) for that session alone and saves what it reads, and the session starts once it follows the log, so its first denials are kept. It runs apart from the session and the terminal, and stops by itself a few seconds after the session ends. Some Macs show denials as they happen but don't keep them in the log (one on macOS 27.3.1 does; another on the same version keeps them), and without the recorder `sv2 audit` found nothing there afterwards. If the recorder can't start, the session starts anyway and sv2 says so once. Where macOS keeps denials, `sv2 audit` reads the log too, and a denial found both ways counts once. sv2's own short sessions get no recorder
  - `sv2 run --audit-recorder=off` starts no recorder for that session, and `sv2 profile set NAME --audit-recorder=off` keeps it off for the profile's sessions (`--audit-recorder=on` turns it back on). It saves the recorder's 30 ms at start, its `log stream` process and its test denial. `sv2 audit --session` then says the session was not recorded and shows only what macOS kept (`"recorder": "off"` in JSON)
  - What the recorders, `sv2 audit` and `sv2 audit watch` read is saved in `~/.local/state/sandvault2/audit/logs`, readable by you alone, for 30 days, so denials macOS has dropped from its log are still shown
  - `sv2 doctor` checks that a tagged denial comes through `log stream` and is understood, and says whether macOS keeps denials in its log
- `sv2 policy check NAME --replay FILE` says which of the denials `sv2 audit --save` wrote to FILE the policy NAME allows now, without starting a session, so you can test an edited policy against what the session met. It answers for Mach services, and for file reads, writes, metadata, creation and Unix-socket connects on paths that exist, and lists the rest as ones it cannot tell. It replays writes with the directories the session could write (`--write-scope`, `--write-dir`, `--write-repo`), which the session's record and the saved file keep; from a file without them, a write in the workspace is one it cannot tell. See [From a denial to a rule that fixes it](https://sandvault.codeofhonor.com/docs/sv2/policies/#from-a-denial-to-a-rule-that-fixes-it)
- Every denial of a session carries a tag in the system log, `sv2:USER-PROFILE-SESSIONID/RULE`, naming your account, the profile, the session and the rule that refused it, so you can tell your sessions' denials from other apps' and from each other. The account, profile and session ID are then in the system log, which any admin of the Mac can read. See [Denials in the system log](https://sandvault.codeofhonor.com/docs/sv2/policies/#denials-in-the-system-log)
- Before each session, sv2 writes a record of it in `~/.local/state/sandvault2/audit/sessions`, readable by you alone: the session ID, profile, what it was for, the command, when it started, its terminal, the policy and the version of the profile's sandbox file. `sv2 audit` reads it to say which session is which. Records and saved logs older than 30 days are removed by the recorders (at most once a day) and when `sv2 audit` runs. `sv2 profile remove NAME` deletes your records and saved logs of that profile's sessions, and `sv2 host uninstall` deletes all of yours and the folder, stopping their recorders first; another user's are theirs to remove

#### Changed
- `sv2 repair PATH` is a top-level command again, with no warning; `sv2 profile repair PATH` still works, also without one. Help, tab completion and messages name `sv2 repair`
- A session may look at the raw disk and packet-filter devices in `/dev` (zsh does as it starts on a terminal, to find the terminal's name), but still not read or write them.
- Run `sv2 host install` after upgrading: the helper and the sandbox profiles changed. A session started before it runs under the old profile, whose denials have no tag, so `sv2 audit` cannot find them and says so: start it again

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [2.0.0] - 2026-12-23

sv2 is out of pre-release, and from this release on a release has sv2's version: this one is 2.0.0, and the one before it was 1.55.0. sv2 replaces sv on Macs with Apple silicon. sv gets security fixes, and stays the tool to use on an Intel Mac. Both are still in the `sandvault` Homebrew package.

To move an sv sandbox to sv2:

```bash
brew upgrade sandvault            # sv and sv2
sv2 host install                  # asks for your password, once
sv2 profile migrate --dry-run     # shows what would move
sv2 profile migrate               # /Users/Shared/sv-$USER -> the sv2 profile "default"
```

`sv2 profile migrate` moves the files without copying them, `sv` stays installed, and you can move back. See [Migrating from sv](https://sandvault.codeofhonor.com/docs/sv2/migrating-from-sv/).

### sv2 2.0.0

#### Changed
- The version goes from 0.14.0 to 2.0.0, with no other change to sv2. An sv2 installed with 0.14.0 needs no `sv2 host install` after the upgrade

### sv 1.56.0

#### Changed
- sv gets security fixes. `sv --help` says so, with the command that moves a sandbox to sv2
- On a Mac with Apple silicon, sv prints a notice once a month, in a terminal, that sv2 replaces it. Set `SV_NO_SV2_NOTICE=1` to hide it

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.55.0] - 2026-12-22

### sv 1.55.0

#### Fixed
- The iOS bridge taps an element whose label starts with `-`, such as `-5`. Such a tap was refused with "Missing value for '--name <name>'" ([#527](https://github.com/webcoyote/sandvault/pull/527))

### sv2 0.14.0 (pre-release)

#### Added
- `sv2 github token status` ends with a "GitHub access" summary: the kind of token `gh` has (fine-grained, classic, or one not added by sv2) and how many deploy keys sv2 made for the profile ([#525](https://github.com/webcoyote/sandvault/pull/525))

#### Changed
- `sv2 github token` pre-fills the fine-grained token form with read access to code scanning alerts (`security_events=read`), so an agent in the sandbox can list a repository's alerts. The access is read-only: the agent cannot dismiss an alert. A token made before this release does not have the permission; make a new one to get it ([#526](https://github.com/webcoyote/sandvault/pull/526))
- The messages of `sv2 github key` and `sv2 github token login` and `logout` are clearer ([#525](https://github.com/webcoyote/sandvault/pull/525))

#### Fixed
- `sv2 github token logout` links to the page that revokes the kind of token sv2 stored. It named the fine-grained page even for a classic token ([#525](https://github.com/webcoyote/sandvault/pull/525))
- `sv2 github token logout` prints nothing after an error from `gh`, where it followed the error with a message that read as success ([#525](https://github.com/webcoyote/sandvault/pull/525))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.54.0] - 2026-12-21

### sv 1.54.0

#### Changed
- `sv-gh-token` pre-fills the fine-grained token form with read access to Dependabot alerts (`vulnerability_alerts=read`), so an agent in the sandbox can list a repository's alerts. The access is read-only: the agent cannot dismiss an alert. A token made before this release does not have the permission; make a new one to get it ([#520](https://github.com/webcoyote/sandvault/pull/520))

### sv2 0.13.0 (pre-release)

#### Changed
- `sv2 github token` pre-fills the fine-grained token form with read access to Dependabot alerts (`vulnerability_alerts=read`), so an agent in the sandbox can list a repository's alerts. The access is read-only: the agent cannot dismiss an alert. A token made before this release does not have the permission; make a new one to get it ([#520](https://github.com/webcoyote/sandvault/pull/520))
- Claude runs with `CLAUDE_CODE_EVEN_MORE_DANGEROUSLY_SKIP_PERMISSIONS=1` as well as `--dangerously-skip-permissions`, which turns off the prompts the flag leaves in place. Being a variable, it also reaches the `claude` subcommands that take no flag ([#519](https://github.com/webcoyote/sandvault/pull/519))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.53.0] - 2026-12-20

### sv2 0.12.0 (pre-release)

#### Changed
- A session that writes the whole workspace (`--write-scope=workspace`, the default) starts from any directory: when the current directory is outside the profile's workspace, or cannot be read, the session starts at the top of the workspace instead of being refused. Only a session of `--write-scope=project` must start in the workspace, since it writes the project it starts in ([#517](https://github.com/webcoyote/sandvault/pull/517))
- The errors that refuse a `--write-scope=project` session started in the wrong place say why: they name where the scope comes from (the command line or the profile), give the `cd` command that goes to the workspace, and offer `--write-scope=workspace` as the way around it ([#517](https://github.com/webcoyote/sandvault/pull/517))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.52.0] - 2026-12-19

### sv2 0.11.0 (pre-release)

#### Changed
- **A session starts without a banner.** The `sv2: Start session` block (agent, policy, writes, browser) and the line `sv2: running PROGRAM as USER` are gone. What is left is what you have to act on, each a one-line warning: a policy that has changed since it was set on the profile, or `--write-dir` and `--write-repo` given to a session that writes the whole workspace. A script that reads the banner needs changing ([#515](https://github.com/webcoyote/sandvault/pull/515))
- `sv2 agent describe NAME` says what the agent runs with, as `runs with:`: its bypass flag, its variables and what its definition says they grant. The banner said this before ([#515](https://github.com/webcoyote/sandvault/pull/515))
- `sv2` no longer wraps what it says at 80 columns: each line is whole and the terminal wraps it, so a path or a command on it can be copied in one piece ([#514](https://github.com/webcoyote/sandvault/pull/514))
- The error for starting `sv2` outside the profile's workspace is shorter, and the `cd` command that goes there stands on a line of its own, to copy ([#514](https://github.com/webcoyote/sandvault/pull/514))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.51.0] - 2026-12-19

### sv2 0.10.0 (pre-release)

#### Added
- Add `sv2 profile set NAME --browser=BROWSER` (also `sv2 profile add`), which gives a profile a headless browser, and `sv-browser`, on the `PATH` of every session and of herdr's panes, which starts it: `sv-browser run COMMAND` starts a browser for COMMAND alone, with a fresh profile, gives COMMAND its address in `$SV_BROWSER_ENDPOINT`, and stops it and removes its directory when COMMAND ends, is killed, or `sv-browser` gets a signal. Each command has its own browser, so agents share no cookies, tabs or logins, and nothing is left running. Setting it installs what the browser needs on your Mac, as `-b` did; `--browser=none` takes it away; `sv2 profile list` shows it. An agent with a system prompt is told to use `sv-browser run`. `sv2 herdr` no longer refuses a profile with a browser: its panes can start one. See [Browser](https://sandvault.codeofhonor.com/docs/sv2/browser/) ([#501](https://github.com/webcoyote/sandvault/pull/501), [#503](https://github.com/webcoyote/sandvault/pull/503))
- A profile keeps options of `sv2 run`, so every session of it has them: `sv2 profile set NAME` (also `sv2 profile add`) takes `--write-scope=project` (`--write-scope=workspace`, the default, keeps nothing), `--write-dir PATH` and `--write-repo PATH` (repeatable; `--no-write-dir PATH` and `--no-write-repo PATH` take one out), `--native` (`--no-native`) and `-D`/`--pbcopy=decline` (`--pbcopy=default`). A path is given from the current directory, as to `sv2 run`, and kept from the top of the workspace, so it names the same directory wherever a session starts; one outside the workspace is refused, and one that has gone stops a project-scoped session with the command that takes it out. They add to the command line's, but for `--write-scope`, where the command line wins. A kept `--native` applies to agents with an install of their own and leaves `shell` alone. `sv2 profile show NAME` shows them, as `options`, with only what differs from the defaults. See [Options a profile keeps](https://sandvault.codeofhonor.com/docs/sv2/usage/#options-a-profile-keeps) ([#505](https://github.com/webcoyote/sandvault/pull/505))
- **`--write-scope=project`** (on `sv2 run` and the agent shortcuts) holds a session to the project it starts in, so an agent working on one project does not change the others: the git repository, from any directory of it (the top of the current worktree, its git directory and the git directory its worktrees share, so commits work from a linked worktree too; worktrees kept inside the git directory, `.git/trees_/NAME`, are written with it), or, started in no repository, the directory and below. The session says at start what it writes. `--write-dir PATH` adds a directory and `--write-repo PATH` the git repository PATH is in (both repeatable, also `=PATH`, in the workspace only); with the default, `--write-scope=workspace`, which writes the whole workspace as before, they have no effect, and `sv2` says so. The sandbox home and the temporary directories stay writable, what a session reads does not change, and sv2's own sessions (unpacking your configuration, `github key`, `github token`, `clipboard`, `profile migrate`, `profile repair`) write the whole workspace. This keeps an agent from changing other projects by mistake; it is not a wall against one that tries. See [What a session writes](https://sandvault.codeofhonor.com/docs/sv2/usage/#what-a-session-writes) ([#505](https://github.com/webcoyote/sandvault/pull/505), [#510](https://github.com/webcoyote/sandvault/pull/510))
  - A path outside the workspace is refused, also through a link. To let a profile write a folder elsewhere, give it a policy that allows it; [Writing outside the workspace](https://sandvault.codeofhonor.com/docs/sv2/usage/#writing-outside-the-workspace) says why sv2 does not, and what to keep in mind with `/Users/Shared`
  - Run `sv2 host install` after upgrading: the helper and the sandbox profiles changed
- `sv2 orca` runs the server of [Orca](https://orca.dev) in the sandbox, for the Orca app on your Mac to pair with ([#409](https://github.com/webcoyote/sandvault/issues/409)). Orca's port scanner needs the new component `sv2/component/orca` in the profile's policy, which allows the scanner's lock directory of the profile's own account, its UID filled in by sv2. See [Orca](https://sandvault.codeofhonor.com/docs/sv2/usage/#orca) ([#502](https://github.com/webcoyote/sandvault/pull/502), [#511](https://github.com/webcoyote/sandvault/pull/511)) — thanks @tallpsmith!
- Add `sv2 profile show NAME`, which shows everything about one profile: its state, account, workspace and its size, policy, browser, deploy keys, GitHub token and the options it keeps. `sv2 profile list` is now a short table, one line a profile ([#512](https://github.com/webcoyote/sandvault/pull/512))
- Options may come before a command, as before an agent: `sv2 -p work github token` runs as `sv2 github token -p work` does. `github` and `clipboard` take the profile only, and other commands take no options before them; the error says where to write them ([#498](https://github.com/webcoyote/sandvault/pull/498))

#### Changed
- **`sv2` refuses to start from outside the profile's workspace**, and the error ends with the `cd` command that goes there ([#505](https://github.com/webcoyote/sandvault/pull/505))
- **`sv2 -b=NAME` and `--browser=NAME` fail**, naming `sv2 profile set PROFILE --browser=NAME`, and go in a later release. No browser starts when a session starts ([#501](https://github.com/webcoyote/sandvault/pull/501))
- **What `sv2` says it did is laid out differently**: one block for each command, a header and aligned `key: value` lines that fit 80 columns, in place of a run of long `sv2:` lines. This goes for session start, `profile add`, `set`, `remove`, `repair` and `migrate`, `doctor`, `policy`, `agent new`, `browser new`, `github key`, `github token` and `clipboard`. `sv2 profile set` shows each change as old → new, and `sv2 doctor` ends with how many checks to put right. A script that reads these lines needs changing. Run `sv2 host install` after upgrading: the helper changed ([#512](https://github.com/webcoyote/sandvault/pull/512))

#### Fixed
- On a network without IPv6, a connection from a session to a host that has IPv6 and IPv4 addresses no longer waits about 4 s for each IPv6 address to fail first: Python's https to example.com took 8 s, and now takes as long as outside the sandbox. The sandbox kept the system from learning which addresses this Mac can reach, so the IPv6 ones came first. Run `sv2 host install` to get the new sandbox profile ([#507](https://github.com/webcoyote/sandvault/pull/507))
- A session of a profile with the iOS simulator on a Mac without Homebrew warns that `uv`, and so `iosef`, cannot be installed, and starts. Before, it said nothing, and `iosef` was missing. The docs say what works without Homebrew: see [Without Homebrew](https://sandvault.codeofhonor.com/docs/sv2/troubleshooting/#without-homebrew) ([#501](https://github.com/webcoyote/sandvault/pull/501))
- Git LFS over SSH uses the repository's deploy key. Before, after `sv2 github key OWNER/REPO`, `git clone` worked in a session but LFS files failed with `Permission denied (publickey)`. Run `sv2 github key` again in an existing sandbox to get the fix ([#496](https://github.com/webcoyote/sandvault/pull/496))
- `sv2 policy check`, `policy edit` and `policy new` work on a component. Before, they failed on every component, the built-in ones included, with `sandbox-exec does not load it` ([#499](https://github.com/webcoyote/sandvault/pull/499))

### Thanks to 2 contributors!

- [@tallpsmith](https://github.com/tallpsmith)
- [@webcoyote](https://github.com/webcoyote)

## [1.50.0] - 2026-12-16

### sv 1.50.0

#### Changed
- Set `CLAUDE_CODE_EVEN_MORE_DANGEROUSLY_SKIP_PERMISSIONS=1` for Claude Code in the sandbox, so it skips its remaining permission prompts: the sandbox, not the agent, is the security boundary ([#479](https://github.com/webcoyote/sandvault/pull/479))

### sv2 0.9.0 (pre-release)

#### Added
- Add the policy `sv2/default-ios` and the component `sv2/component/simulator`: every session of a profile on it can use the iOS simulator, with no flag, `sv2 herdr` and its panes included. `sv2` makes no simulator when a session starts; the profile's sessions share its simulators through `sv-simulator` (below). Such a session gets Xcode's check, `uv` and `iosef` as `--ios` sessions did, and no other session does. The simulator and its apps run as the sandbox account but outside the sandbox profile, in every session of the profile: `sv2 profile set` says so. To use it, run `sv2 profile set NAME --policy sv2/default-ios`, or include `sv2/component/simulator` in a policy of your own. See [iOS simulator](https://sandvault.codeofhonor.com/docs/sv2/ios-simulator/) ([#491](https://github.com/webcoyote/sandvault/pull/491)) — thanks @tallpsmith for the report!
- `xcodebuild test`, unit and UI tests, works against the simulator in a session of a profile on `sv2/default-ios`, through the new component `sv2/component/xcode-tests`, which `sv2/default-ios` includes. Such a session can keep the Mac awake, connect to launchd's socket directories in `/private/var/tmp` and reach Xcode's service hub; `sv2/default` has none of these. xcodebuild no longer prints "attempt to post distributed notification ... thwarted by sandboxing" and a backtrace during each run: the component allows posting distributed notifications, which reach nobody, since distnoted, which delivers them, stays closed to every session. Nor does it print `DVTAssertions` warnings that a property list "does not conform", or "is missing modelName": the component lets it read the sandbox account's LaunchServices database of file types, read-only. See [iOS simulator](https://sandvault.codeofhonor.com/docs/sv2/ios-simulator/) ([#491](https://github.com/webcoyote/sandvault/pull/491)) — thanks @tallpsmith for the rules!
- Add `sv-simulator`, on the `PATH` of every session and of herdr's panes, which shares a profile's simulators between its sessions: `sv-simulator run COMMAND` takes a free slot (waiting while all are taken), finds or creates and boots the slot's device on the newest iOS runtime, and runs COMMAND with its identifier in `$SV_SIMULATOR_UDID`; `device`, `status` and `stop` too. A profile has one slot unless `sv2 profile set NAME --simulators=N` (also `sv2 profile add`) gives it more. The lock is advisory, not a security control: a command run without `sv-simulator` skips the queue, and the agent's prompt tells it to use it. Devices are kept and reused, and stay booted until `sv-simulator stop`. Accessibility is on in a device before its first boot, so `iosef describe` works the first time. Devices named `sv2-ios-PID` that `--ios` left behind are deleted. In a session without the simulator, `sv-simulator` says why and how to get it. See [iOS simulator](https://sandvault.codeofhonor.com/docs/sv2/ios-simulator/) ([#491](https://github.com/webcoyote/sandvault/pull/491)) — thanks @tallpsmith for the report!
- Add `sv2 profile set NAME --test-simulators=N` (also `sv2 profile add`, 1 to 16), which limits the simulators one `xcodebuild test` run uses when parallel testing clones its destination; 1 means no clones. Without the setting, Xcode decides as before. A session can override it: it is a resource limit, not a security control. Any setting's flag takes the word `default`, which takes the setting out of the profile: `--test-simulators=default`, `--simulators=default` ([#491](https://github.com/webcoyote/sandvault/pull/491))
- Show each workspace's disk use, the number of deploy keys and the kind of GitHub token (fine-grained or classic) in `sv2 profile list`. A token stored before this release shows as `-` until the next `sv2 github token login` ([#489](https://github.com/webcoyote/sandvault/pull/489))
- Add `sv2 github token login --classic`, which accepts a classic GitHub token, needed to reach Projects owned by a user account. On a terminal it shows what the token's scopes grant and stores it only after you confirm; `sv2 github token status` warns that the profile holds a classic token ([#482](https://github.com/webcoyote/sandvault/pull/482))

#### Changed
- Group the management commands under `profile`, `github` and `host`: `sv2 profile migrate` and `sv2 profile repair` (were `migrate`, `repair`), `sv2 github key` (was `deploy-key`), `sv2 github token` (was `gh-token`), and `sv2 host install`, `uninstall`, `user` and `completions`. **The old names still work when written in full, print a warning naming the new command, and go in a later release.** Completion scripts installed before this release keep working ([#485](https://github.com/webcoyote/sandvault/pull/485))
- List what exists when `sv2 profile`, `sv2 policy`, `sv2 agent` or `sv2 browser` is run without a verb, instead of failing with "needs a subcommand". `sv2 github token` without a verb shows status; it stores a token only as `sv2 github token login` ([#488](https://github.com/webcoyote/sandvault/pull/488))
- Name the step under way while `sv2 profile add`, or the first run, makes a profile, so a slow step no longer looks like a hang. On a terminal only ([#487](https://github.com/webcoyote/sandvault/pull/487))
- Point at `sv2 doctor` when `sv2 host install`, `sv2 profile add` or making the default profile on the first run stops partway ([#486](https://github.com/webcoyote/sandvault/pull/486))
- `sv2/default` no longer gives the iOS simulator in any session. **`sv2 --ios` fails**, naming `sv2 profile set NAME --policy sv2/default-ios`, and goes in a later release. `$SV_IOS_SIMULATOR_UDID` is no longer set, and no session start creates, boots or deletes a simulator ([#491](https://github.com/webcoyote/sandvault/pull/491))
- `sv2/component/ios` grants nothing. A policy of your own that includes it (`sv2 policy new` with "iOS simulator: yes") still loads, without the simulator; `sv2` and `sv2 doctor` say what to change. `sv2 policy new` no longer asks about the simulator ([#491](https://github.com/webcoyote/sandvault/pull/491))
- Run `sv2 host install` after upgrading: the helper and the sandbox profiles changed ([#491](https://github.com/webcoyote/sandvault/pull/491))

#### Fixed
- Label the rules that come from your own components in `sv2 policy show --expanded` with `;; from component/NAME`. Before, they followed the base policy's text as bare lines, as if the includes were missing ([#480](https://github.com/webcoyote/sandvault/pull/480)) — thanks @tallpsmith for the report!
- `sv2 profile remove` says when the account's directory under `/private/var/folders` stays because macOS protects it from everybody, root included (System Integrity Protection marks every account's directory there), with what is left in it that macOS protects too (a LaunchServices data vault, trustd's directory), and warns when anything else is left there ([#491](https://github.com/webcoyote/sandvault/pull/491))

### Thanks to 2 contributors!

- [@tallpsmith](https://github.com/tallpsmith)
- [@webcoyote](https://github.com/webcoyote)

## [1.49.0] - 2026-12-14

### sv 1.49.0

#### Changed
- Remove the sandbox account's temporary files in `sv uninstall` and `sv uninstall --all`: its entries in `/private/tmp` and `/private/var/tmp`, and its own directories under `/private/var/folders`. Left behind, they could only be removed by root, and the service directories in `/private/var/tmp` got in the way of later sandbox accounts ([#476](https://github.com/webcoyote/sandvault/pull/476))

### sv2 0.8.0 (pre-release)

#### Added
- Add `sv2 completions zsh|bash|fish`, which prints a shell completion script for commands, verbs, agents, browsers, profiles and policies ([#470](https://github.com/webcoyote/sandvault/pull/470))
- Add the policy `sv2/default-ps` and the component `sv2/component/process-list`, which let a sandbox run `ps`, `pgrep` and `pkill`. `pgrep` and `pkill` did not work in a sandbox before. To use them, run `sv2 profile set NAME --policy sv2/default-ps`, or include `sv2/component/process-list` in a policy of your own. See [Process list](https://sandvault.codeofhonor.com/docs/sv2/process-list/) ([#475](https://github.com/webcoyote/sandvault/pull/475)) — thanks @tallpsmith for the report!
- Report, in `sv2 migrate` and `sv2 doctor`, service directories in `/private/var/tmp` that belong to an sv account or to an account that no longer exists, with the command that removes them. They break the iOS simulator's logging in a sandbox (`OSLogErrorDomain Code=6`) ([#476](https://github.com/webcoyote/sandvault/pull/476)) — thanks @tallpsmith for the report!

#### Changed
- Refuse `ps` in a sandbox under the default policy, `sv2/default`: it shows the command lines of every user's processes on the Mac, secrets in them included. **Existing profiles on `sv2/default` lose `ps` at the next `sv2 install`.** To allow it for a profile, use `sv2/default-ps` as above ([#475](https://github.com/webcoyote/sandvault/pull/475))
- Remove the sandbox account's temporary files in `sv2 profile remove`: its entries in `/private/tmp` and `/private/var/tmp`, and its own directories under `/private/var/folders` ([#476](https://github.com/webcoyote/sandvault/pull/476))
- Say which directory to give when `sv2 migrate --from` names the wrong one: a sandvault 1 sandbox home is refused with the workspace that belongs to it, and the other refusals say what a sandvault 1 workspace is called ([#476](https://github.com/webcoyote/sandvault/pull/476))
- Print less output from `sv2 policy set` ([#474](https://github.com/webcoyote/sandvault/pull/474))

#### Fixed
- Keep Homebrew ahead of the system directories on `PATH` in login shells the launcher does not start, such as a tmux pane, so `env bash` finds Homebrew's bash instead of the bash 3.2 of macOS ([#475](https://github.com/webcoyote/sandvault/pull/475)) — thanks @tallpsmith for the report!

### Thanks to 2 contributors!

- [@tallpsmith](https://github.com/tallpsmith)
- [@webcoyote](https://github.com/webcoyote)

## [1.48.0] - 2026-12-09

### sv 1.48.0

#### Added
- Set `SV_WORKSPACE` in a session, the same as `SHARED_WORKSPACE`, so a script reads the workspace the same way in sv and sv2 ([#460](https://github.com/webcoyote/sandvault/pull/460))

#### Changed
- Always set `SV_PROFILE` in a session, to `default` for the default profile, as in sv2, so a program can rely on it. `default` now names the default profile everywhere (`sv --profile default` is plain `sv`). If you had a profile actually named `default`, sv warns that it can no longer be opened; `sv uninstall --all` removes it ([#460](https://github.com/webcoyote/sandvault/pull/460))

#### Fixed
- Make `sv uninstall --all` work; it used to stop with "Unknown option: --all". `--all` with any other command is now an error ([#463](https://github.com/webcoyote/sandvault/pull/463))

### sv2 0.7.0 (pre-release)

#### Changed
- Use sv's names for the environment, so a script checks one name in either sandbox: a session has `SV_HOST_USER`, `SV_PROFILE`, `SV_WORKSPACE` and now `SV_SESSION_ID` (a UUID for each session), in place of `SV2_HOST_USER`, `SV2_PROFILE` and `SV2_WORKSPACE`. sv2's own variables are renamed the same way: `SV_NO_SYNC`, `SV_NO_BROWSER_INSTALL`, `SV_POLICY_ROOT`, `SV_PBCOPY_DECLINE`. The old names are no longer read. An agent definition may not set an `SV_` variable ([#460](https://github.com/webcoyote/sandvault/pull/460))
- Start each `sv2 doctor` line with a mark (✓ fine, · a note, ✗ a problem; `+`, `-`, `x` without UTF-8), colored as `--color`, `NO_COLOR` and the terminal decide, with a blank line after each note and problem ([#459](https://github.com/webcoyote/sandvault/pull/459))
- Make `sv2 doctor` name what it refuses and what is at stake when an agent definition or the policy directory is somewhere a sandbox could write ([#459](https://github.com/webcoyote/sandvault/pull/459))
- Walk again only the entries the sandbox unlocked, not the whole workspace, in `sv2 repair`, `sv2 migrate` and the repair after `sv2 profile add`; the progress line says what is happening ([#459](https://github.com/webcoyote/sandvault/pull/459))
- Count and log hard-linked files that you and the sandbox can both already read instead of listing them under "Needs your attention" in `sv2 repair`; they are still never changed ([#459](https://github.com/webcoyote/sandvault/pull/459))
- Write the `sv2 repair` log whenever there is something to list, show its path as a clickable link on terminals that support it, and shorten the reasons in the `repair` and `migrate` logs ([#459](https://github.com/webcoyote/sandvault/pull/459))

#### Fixed
- Stop a long path in `sv2 migrate` and `sv2 repair` output from leaving the word before it alone on a line ([#459](https://github.com/webcoyote/sandvault/pull/459))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.47.0] - 2026-12-08

### sv2 0.6.0 (pre-release)

#### Added
- Add layered help: `sv2 --help` shows a short page, `sv2 help all` lists every command and option, `sv2 help examples` shows examples, and `sv2 help COMMAND` or `sv2 COMMAND --help` describes one command ([#456](https://github.com/webcoyote/sandvault/pull/456))
- Add `--color=auto|always|never`; without it, sv2 honors `NO_COLOR`, `CLICOLOR_FORCE` and `TERM=dumb`, and colors output only on a terminal ([#456](https://github.com/webcoyote/sandvault/pull/456))
- Accept `-p=NAME` wherever `-p NAME` works, and `--flag=VALUE` for `--policy`, `--from`, `--owner` and `--days` ([#456](https://github.com/webcoyote/sandvault/pull/456))
- Suggest "Did you mean NAME?" for a mistyped command or agent, and list the browsers when `-b` is given without a value ([#456](https://github.com/webcoyote/sandvault/pull/456))

#### Changed
- Print errors as `Error: MESSAGE` and problems sv2 continues past as `Warning: MESSAGE`; lines that only inform keep the `sv2:` prefix ([#456](https://github.com/webcoyote/sandvault/pull/456))
- End every error and warning with an obelus, a unique two-word marker such as `(dapper mackerel)` that identifies where the message came from, to quote in bug reports ([#456](https://github.com/webcoyote/sandvault/pull/456))
- Show usage errors with the command's usage and a pointer to `sv2 help COMMAND`, and exit with status 2; invalid values for `--days`, `--owner` and `--native` are now usage errors ([#456](https://github.com/webcoyote/sandvault/pull/456))

#### Fixed
- Make errors that only repeated the operating system's or sshd's text say what sv2 was doing when it failed ([#456](https://github.com/webcoyote/sandvault/pull/456))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.46.0] - 2026-12-07

### sv 1.46.0

#### Added

- Add `-D` / `--pbcopy=decline`, which makes `pbcopy` fail in the session so programs that fall back to OSC 52 copy to your clipboard through the terminal instead ([#447](https://github.com/webcoyote/sandvault/pull/447), [#453](https://github.com/webcoyote/sandvault/pull/453))

#### Fixed

- Fix copying a selection in `sv herdr` not reaching your clipboard: herdr now copies through OSC 52, if your terminal allows it. Restart a herdr server that is already running to pick up the fix ([#447](https://github.com/webcoyote/sandvault/pull/447)) — thanks @tallpsmith for the report!
- Fix `sv` printing many `getcwd: cannot access parent directories` errors when run from a directory the sandbox user cannot read, such as `sv --rebuild build` from your home folder ([#452](https://github.com/webcoyote/sandvault/pull/452))

### sv2 0.5.0 (pre-release)

#### Added

- Add `-D` / `--pbcopy=decline`, which makes `pbcopy` fail in the session so programs that fall back to OSC 52 copy to your clipboard through the terminal instead ([#447](https://github.com/webcoyote/sandvault/pull/447), [#453](https://github.com/webcoyote/sandvault/pull/453))

#### Fixed

- Fix copying a selection in herdr not reaching your clipboard: herdr now copies through OSC 52, if your terminal allows it. Restart a herdr server that is already running to pick up the fix ([#447](https://github.com/webcoyote/sandvault/pull/447)) — thanks @tallpsmith for the report!

### Thanks to 2 contributors!

- [@tallpsmith](https://github.com/tallpsmith)
- [@webcoyote](https://github.com/webcoyote)

## [1.45.0] - 2026-12-03

### sv 1.45.0

#### Added

- Add `sv-gh-token url OWNER/REPO` to print a GitHub link that requests a read-only token for one repository, without opening a browser or installing a shared credential ([#438](https://github.com/webcoyote/sandvault/pull/438), [#439](https://github.com/webcoyote/sandvault/pull/439)) — thanks @MikeMcQuaid!

#### Fixed

- Fix the `sv` sandbox profile so it blocks writes to raw disks and `/dev/bpf` devices; installed profiles are rewritten on the next run ([#436](https://github.com/webcoyote/sandvault/pull/436)) — thanks @jesserobbins for the report!

### sv2 0.4.0 (pre-release)

#### Added

- Add `sv2 gh-token url [OWNER/REPO]`, which prints a GitHub link that requests a read-only token for one repository, using the current checkout's origin when no repository is given ([#441](https://github.com/webcoyote/sandvault/pull/441))
- Add `sv2 policy list [all|policies|components]` to show only the policies table or only the components table

#### Changed

- Refuse a policy that contains a rule another rule keeps from applying, instead of loading a profile with rules that silently do nothing ([#440](https://github.com/webcoyote/sandvault/pull/440)) — thanks @jesserobbins for the idea!

#### Fixed

- Fix `sv2 profile remove` leaving the profile folder behind when its workspace held only unchanged copies of `~/.config/sandvault2/root` ([#437](https://github.com/webcoyote/sandvault/pull/437))

### Thanks to 3 contributors!

- [@jesserobbins](https://github.com/jesserobbins)
- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@webcoyote](https://github.com/webcoyote)

## [1.44.0] - 2026-12-02

### sv 1.44.0

#### Added

- Add `sv clipboard copy` and `sv clipboard paste` to move text between the host and sandbox clipboards, and give each session its own clipboard through `pbcopy`/`pbpaste` ([#413](https://github.com/webcoyote/sandvault/pull/413))

#### Fixed

- Fix `sv` so its root-level ownership passes also change the owner of workspace directories

### sv2 0.3.0 (pre-release)

#### Added

- Add sv2, the next-generation sandbox (pre-release). It ships with a default-deny sandbox profile, isolated shell sessions with their own terminal, and the `sv2 doctor`, `sv2 repair`, and `sv2 profile` commands
- Add `sv2 migrate` to move an existing sandvault setup to sv2. It brings over your git setup and PATH order, and offers to stop the sandvault 1 sandbox for you
- Add agent definitions so sv2 can run Claude Code, Codex, Gemini, OpenCode, Pi, Antigravity (`agy`), muse, and herdr in a sandbox. Create your own with `sv2 agent new`, and see them with `sv2 agent list` and `sv2 agent describe`
- Add browsers inside the sv2 sandbox (Chrome, Lightpanda, Moli, and Moli-lite), chosen with `-b=NAME` / `--browser=NAME` ([#354](https://github.com/webcoyote/sandvault/pull/354))
- Add `sv2 --ios` to run the iOS simulator inside the sandbox
- Add `sv2 deploy-key` and `sv2 gh-token` to give sandboxes repository credentials
- Add `sv2 policy` for per-profile sandbox rules built from reusable components, with an interactive `sv2 policy new`
- Add `sv2 clipboard copy` and `sv2 clipboard paste`, which need `--force` to paste a password

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.43.0] - 2026-11-27

### Fixed

- A sandboxed process can no longer test the password of any account on the Mac, or read its directory record, through `dscl` ([#403](https://github.com/webcoyote/sandvault/pull/403))
- Lightpanda now loads HTTPS sites that it previously rejected with `PeerFailedVerification`, such as example.com ([#400](https://github.com/webcoyote/sandvault/pull/400))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.42.0] - 2026-11-26

### Changed

- `sv` refuses to run from a checkout that the sandbox can write to (under `/Users/Shared/sv-*`, `/Users/sandvault-*`, or owned by a sandvault group). Set `SV_ALLOW_WORKSPACE_INSTALL=1` to override ([#392](https://github.com/webcoyote/sandvault/pull/392))
- `sv-clone -k`/`-w` refuses to add a deploy key when the local source repository is inside the sandbox workspace; pass the repository URL instead ([#392](https://github.com/webcoyote/sandvault/pull/392))
- `sv-clone` rejects repository names that contain anything other than letters, digits, `.`, `_`, and `-` ([#392](https://github.com/webcoyote/sandvault/pull/392))
- The iOS simulator bridge requires a per-session auth token and only installs apps from the current profile's workspace ([#392](https://github.com/webcoyote/sandvault/pull/392))
- The sandbox user is in the SSH access group only when you use `--ssh`. A rebuild without `--ssh` removes it ([#392](https://github.com/webcoyote/sandvault/pull/392))
- agentsview opt-in and decline choices are stored in host-only config (`~/.config/codeofhonor/sandvault/`). Existing choices are migrated automatically ([#392](https://github.com/webcoyote/sandvault/pull/392))
- `sv uninstall --all` no longer deletes unrecognized session directories ([#392](https://github.com/webcoyote/sandvault/pull/392))
- The sandbox profile is updated, so the next `sv` run rebuilds it and asks for `sudo` once ([#395](https://github.com/webcoyote/sandvault/pull/395))

### Fixed

- Playwright's Chromium builds can now load pages inside the sandbox ([#395](https://github.com/webcoyote/sandvault/pull/395)) — thanks @adimoldovan!
- Fixed several security issues where a sandboxed process could redirect host-side file writes, clones, or permission changes outside the workspace through symlinks or hard links ([#392](https://github.com/webcoyote/sandvault/pull/392))
- A sandboxed process can no longer block builds by creating the build lock file first ([#392](https://github.com/webcoyote/sandvault/pull/392))
- `sv-clone` no longer acts on the wrong repository when run from a git hook or another context that sets `GIT_DIR` ([#392](https://github.com/webcoyote/sandvault/pull/392))
- The `/sv` skill's terminal launcher now works with the Bash version that ships with macOS ([#392](https://github.com/webcoyote/sandvault/pull/392))

### Thanks to 2 contributors!

- [@adimoldovan](https://github.com/adimoldovan)
- [@webcoyote](https://github.com/webcoyote)

## [1.41.0] - 2026-11-24

### Added
- Read-only GitHub API token (`sv-gh-token`) available inside the sandbox ([#389](https://github.com/webcoyote/sandvault/pull/389))
- Workspace README is now rendered from a template file ([#378](https://github.com/webcoyote/sandvault/pull/378))

### Fixed
- Run sudo sessions in the sandbox user's own launchd domain ([#390](https://github.com/webcoyote/sandvault/pull/390))
- Fix TLS certificate verification for Go programs inside the sandbox ([#389](https://github.com/webcoyote/sandvault/pull/389))
- Allow FSEvents mach-lookup so file watchers work in the sandbox ([#388](https://github.com/webcoyote/sandvault/pull/388))
- Prevent deploy-key installation from following planted symlinks ([#386](https://github.com/webcoyote/sandvault/pull/386))
- Keep iOS bridge state host-only and run it in a host-only working directory ([#385](https://github.com/webcoyote/sandvault/pull/385))
- Allow Chrome/Chromium mach-lookup for multi-process IPC in the sandbox ([#384](https://github.com/webcoyote/sandvault/pull/384))
- Deny per-user mach lookups except an explicit allowlist ([#381](https://github.com/webcoyote/sandvault/pull/381))
- Auto-rewrite stale sandbox profiles when the version changes ([#381](https://github.com/webcoyote/sandvault/pull/381))
- Write the workspace README atomically to prevent symlink-redirect attacks ([#378](https://github.com/webcoyote/sandvault/pull/378))

### Thanks to 2 contributors!

- [@jesserobbins](https://github.com/jesserobbins)
- [@webcoyote](https://github.com/webcoyote)

## [1.40.0] - 2026-11-23

### Added

- Add profiles: `sv --profile NAME` (or `SV_PROFILE`) runs the agent in a separate sandbox with its own home, Keychain, shared workspace, and SSH keys, and profiles cannot read each other's files. Without a profile, `sv` works as before. `sv profiles list` shows every sandbox you own, `sv uninstall --all` removes all of them and cleans up leftover files, and `sv-clone --profile NAME` clones into that profile's workspace ([#366](https://github.com/webcoyote/sandvault/pull/366))

### Fixed

- Fix a security issue where code inside the sandbox could tamper with a cloned repo's git config so that re-running `sv-clone` sent the deploy key to a different repository or ran commands on the host. Fetches now run inside the sandbox, and the repo URL comes from the host ([#365](https://github.com/webcoyote/sandvault/pull/365))
- Fix agent subcommands such as `pi update`, `gemini mcp list`, and `opencode mcp list` failing or being treated as chat prompts when run inside the sandbox. pi only gets `--approve` on commands that accept it, so `pi mcp` and `pi auth` work again, and its startup banner now matches the flags it actually passes ([#360](https://github.com/webcoyote/sandvault/pull/360)) — thanks @jesserobbins!

### Thanks to 2 contributors!

- [@jesserobbins](https://github.com/jesserobbins)
- [@webcoyote](https://github.com/webcoyote)

### Added

- **Profiles**: `sv --profile work cl` runs the agent in a separate sandbox (`sandvault-$USER-work`) with its own home, Keychain, shared workspace, and SSH keys. Profiles cannot read each other's files. ([#328](https://github.com/webcoyote/sandvault/issues/328))
  - `--profile NAME` flag (or `SV_PROFILE` env var) selects a profile; without it, behavior is unchanged
  - `sv profiles list` shows all sandboxes owned by the current user
  - `sv uninstall --all` removes every owned sandbox and sweeps orphan files
  - `sv-clone --profile NAME` clones into the profile's workspace
  - `scripts/kill-sandvault --profile NAME` kills a specific profile's processes

## [1.39.0] - 2026-11-11

### Fixed

- Fix "Permission denied" errors when a user other than the one who installed sandvault (e.g. a shared Homebrew install) runs `sv`, and stop multiple host users sharing one install from overwriting each other's SSH authorized keys. ([#352](https://github.com/webcoyote/sandvault/pull/352))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.38.0] - 2026-11-08

### Added

- Add `sv herdr` (alias `sv hd`) to run the [herdr](https://herdr.dev) agent multiplexer inside the sandbox, so you can manage many coding agents as panes in one terminal session. herdr installs on demand, `--no-sandbox` is refused, and `--browser`/`--ios` print a warning ([#316](https://github.com/webcoyote/sandvault/pull/316)) — thanks @tallpsmith!

### Thanks to 2 contributors!

- [@tallpsmith](https://github.com/tallpsmith)
- [@webcoyote](https://github.com/webcoyote)

## [1.37.0] - 2026-10-30

### Fixed

- Headless Chrome no longer moves its renderer into the background, which could make browser automation input (such as typing into a page) stall on Macs with no display
- Errors from copying the shared workspace's `user` files into the sandbox home directory are now shown instead of hidden

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.36.0] - 2026-10-29

### Changed
- Chrome now runs inside the sandbox, so it can no longer reach host files via `file://` URLs ([#318](https://github.com/webcoyote/sandvault/pull/318))
- Lightpanda is now the default browser because it uses fewer resources ([#318](https://github.com/webcoyote/sandvault/pull/318))

### Fixed
- Browser processes are now shut down properly instead of being left running ([#318](https://github.com/webcoyote/sandvault/pull/318))
- iOS simulator creation now picks an iPhone model that the chosen iOS runtime supports, falling back to an older runtime if needed, instead of failing with "Incompatible device" ([#314](https://github.com/webcoyote/sandvault/pull/314))
- When the iOS simulator can't be created, the error now includes the underlying `simctl` message ([#314](https://github.com/webcoyote/sandvault/pull/314))

### Removed
- The `--endpoint` command-line option is removed ([#318](https://github.com/webcoyote/sandvault/pull/318))

### Thanks to 1 contributor!
- [@webcoyote](https://github.com/webcoyote)

## [1.35.0] - 2026-10-17

### Fixed

- Locale environment variables (such as `LANG` and `LC_*`) now pass through to the sandbox, so programs inside it use your locale settings ([#291](https://github.com/webcoyote/sandvault/pull/291))

### Thanks to 2 contributors!

- [@jeffbowen](https://github.com/jeffbowen)
- [@webcoyote](https://github.com/webcoyote)

## [1.34.0] - 2026-10-15

### Fixed

- Copies home-directory files into the sandbox as the sandvault user instead of root, so symlinks or hard links in the host-writable source can no longer expose root-only files inside the sandbox. Copied files now get the correct owner and follow the sandvault user's umask, and `.ssh` permissions are tightened explicitly afterward.

### Thanks to 2 contributors!

- [@hs-matt](https://github.com/hs-matt)
- [@webcoyote](https://github.com/webcoyote)

## [1.33.0] - 2026-10-14

### Fixed

- Passwordless sudo now works for usernames that contain dots ([#302](https://github.com/webcoyote/sandvault/pull/302)) — thanks @liudonggalaxy!

### Thanks to 1 contributor!

- [@liudonggalaxy](https://github.com/liudonggalaxy)

## [1.32.0] - 2026-10-03

### Fixed

- Sessions now clean up after themselves when they exit. Previously every `sv --browser` session leaked its headless Chrome process and `chrome-data-<id>` profile, and every `sv --ios` session leaked a booted simulator and its cloned device, because starting the session with `exec` discarded the cleanup handler. Sessions now run as a supervised child that forwards the exit status and relays HUP/TERM, so closing a terminal window also tears the session down. ([#272](https://github.com/webcoyote/sandvault/pull/272))
- Piped and non-interactive invocations work again: `echo cmd | sv s` and `sv s -- tr A-Z a-z` no longer exit immediately with no output, because the session supervisor now passes your stdin through instead of reading EOF from `/dev/null`. ([#272](https://github.com/webcoyote/sandvault/pull/272))
- `sv -N opencode` no longer loops re-running the installer and then falsely reporting that opencode is "not installed". The wrapper now targets `~/.opencode/bin/opencode`, leaves your shell config alone with `--no-modify-path`, and blocks recursion. An existing opencode in `~/.local/bin` is still reused rather than re-downloaded, and a failed install now shows the "not installed" guidance instead of a bare error-trap line. ([#239](https://github.com/webcoyote/sandvault/pull/239)) — thanks @jeffbowen!
- Running `scripts/tests` from a checkout created by `sv-clone` no longer deletes that checkout and any uncommitted work in it. The clone tests now get a unique per-run workspace instead of hardcoding the path where `sv-clone` puts a contributor's own checkout. ([#256](https://github.com/webcoyote/sandvault/pull/256))
- Installing on a machine without Claude Code no longer creates stray directories or prints misleading output about the `/sv` skill. ([#255](https://github.com/webcoyote/sandvault/pull/255))
- Browser and iOS simulator teardown now runs reliably on every session exit, rather than being gated behind a check meant for the user-wide cleanup that only `uninstall` performs. ([#274](https://github.com/webcoyote/sandvault/pull/274))

### Thanks to 2 contributors!

- [@jeffbowen](https://github.com/jeffbowen)
- [@webcoyote](https://github.com/webcoyote)

## [1.31.0] - 2026-09-08

### Added

- Muse Code is now a first-class agent: run it with `sv muse` (shortcut `sv m`), and pass arguments through with `--`. It is installed automatically on first run via the `muse-code` Homebrew cask, or with the upstream installer under `--native-install`. Muse runs with `--yolo`, which disables both its approval prompts and its own nested sandbox, since sandvault already provides the sandbox. Two current limitations: the `agentsview` dashboard does not yet cover muse sessions, and `sv --browser muse` / `sv --ios muse` start the browser and simulator but cannot announce the endpoints to muse — read `SV_BROWSER_ENDPOINT` and `SV_IOS_SIMULATOR_ENDPOINT` from its environment, or mention them in your prompt or `AGENTS.md`. ([#238](https://github.com/webcoyote/sandvault/pull/238)) — thanks @jeffbowen!

### Changed

- The sandbox account can no longer mount or unmount disks, including via `diskutil`, `hdiutil`, network shares (`smb://`), and Finder automation. ([#233](https://github.com/webcoyote/sandvault/pull/233))

### Fixed

- Starting the iOS simulator without full Xcode installed now explains the actual problem and how to fix it, instead of failing with a confusing error or a Python traceback. The Command Line Tools alone do not include `simctl`, so the message points to the Mac App Store and the follow-up `xcode-select -s` step. ([#233](https://github.com/webcoyote/sandvault/pull/233))

### Thanks to 2 contributors!

- [@jeffbowen](https://github.com/jeffbowen)
- [@webcoyote](https://github.com/webcoyote)

## [1.30.0] - 2026-08-29

### Changed

- LightPanda now runs inside the sandbox rather than on the host, so browser automation is subject to the same isolation as the rest of the sandboxed environment ([#230](https://github.com/webcoyote/sandvault/pull/230))

### Fixed

- iOS device commands no longer hang indefinitely: `iosef` calls now time out, and device description polling is bounded by wall-clock time ([#231](https://github.com/webcoyote/sandvault/pull/231))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.29.0] - 2026-08-23

### Added

- `sv-agentsview-setup` now re-syncs on every run once enabled, so an agent added after you opt in gets its mirror symlink and config scan path automatically instead of staying invisible in agentsview until you reset the opt-in state. ([#225](https://github.com/webcoyote/sandvault/pull/225)) — thanks @jesserobbins!
- Extra SSH keys can be placed in an `authorized_keys.d` directory, letting other machines reach the sandvault user without hand-editing a generated file that upgrades overwrite. `authorized_keys` is regenerated in full each run, so deleting a file revokes that key, and private keys are rejected outright. ([#224](https://github.com/webcoyote/sandvault/pull/224)) — thanks @MikeMcQuaid!

### Fixed

- Declining a newly detected agent is now remembered permanently instead of re-prompting on every run. Remove the entry from the decline list to re-enable it. ([#225](https://github.com/webcoyote/sandvault/pull/225)) — thanks @jesserobbins!
- A hand-written scalar value for a managed key in `config.toml` is no longer silently split into individual characters and rewritten; the setup now fails with a clear error instead. ([#225](https://github.com/webcoyote/sandvault/pull/225)) — thanks @jesserobbins!
- A hand-edited `config.toml` no longer triggers a confirmation prompt on every run. Comment and formatting differences introduced by the config writer are ignored, and only genuinely missing scan paths prompt. ([#225](https://github.com/webcoyote/sandvault/pull/225)) — thanks @jesserobbins!
- Configuration errors during agentsview setup are now surfaced rather than being swallowed, and error messages name the script that failed. ([#225](https://github.com/webcoyote/sandvault/pull/225)) — thanks @jesserobbins!

### Thanks to 4 contributors!

- [@gamepoet](https://github.com/gamepoet)
- [@jesserobbins](https://github.com/jesserobbins)
- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@webcoyote](https://github.com/webcoyote)

## [1.28.0] - 2026-08-19

### Fixed

- Sandvault now uses a dedicated keychain instead of the macOS-managed login keychain, so the security prompt no longer appears when starting an agent after a reboot on macOS 26.6 and later. Existing Claude Code credentials are migrated automatically; when migration isn't possible, the old keychain is preserved and recovery instructions are provided. Keychain setup failures are also no longer fatal, so a keychain problem can't break the rest of the session. ([#208](https://github.com/webcoyote/sandvault/pull/208)) — thanks @MikeMcQuaid! — thanks @remonh87 for the report!

### Thanks to 3 contributors!

- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@remonh87](https://github.com/remonh87)
- [@webcoyote](https://github.com/webcoyote)

## [1.27.0] - 2026-08-04

### Added

- `pi` is now a first-class agent: run it with `sv pi` (or `sv p`), alongside the other supported agents. Installs via Homebrew by default, or from npm with `sv -N pi`, and is covered by `--fix-permissions`. Sessions are exported to agentsview, with pi's credential directory kept private. ([#182](https://github.com/webcoyote/sandvault/pull/182)) — thanks @jesserobbins!

### Thanks to 1 contributor!

- [@jesserobbins](https://github.com/jesserobbins)

## [1.26.0] - 2026-07-30

### Fixed

- Support login keychains on macOS 27 ([#191](https://github.com/webcoyote/sandvault/pull/191)) — thanks @MikeMcQuaid!

### Thanks to 1 contributor!

- [@MikeMcQuaid](https://github.com/MikeMcQuaid)

## [1.25.0] - 2026-07-26

### Added

- Add `sv-visible-browser` script to launch a visible Chrome browser session ([#187](https://github.com/webcoyote/sandvault/pull/187))

### Changed

- Connect SSH mode to the loopback interface instead of `$HOSTNAME` for more reliable local connections ([#189](https://github.com/webcoyote/sandvault/pull/189))
- Make deploy keys opt-in via the `-k`/`-w` flags in `sv-clone` ([#186](https://github.com/webcoyote/sandvault/pull/186)) — thanks @jesserobbins!

### Fixed

- Fix deploy-key origin rewrite on machines configured with git `insteadOf` ([#186](https://github.com/webcoyote/sandvault/pull/186))
- Fix deploy-key read-only detection in `sv-clone` ([#186](https://github.com/webcoyote/sandvault/pull/186))

### Removed

- Remove `--no-sandbox` flag for the Chrome browser so it now runs sandboxed ([#187](https://github.com/webcoyote/sandvault/pull/187))

### Thanks to 2 contributors!

- [@jesserobbins](https://github.com/jesserobbins)
- [@webcoyote](https://github.com/webcoyote)

## [1.24.0] - 2026-07-12

### Fixed

- Trust shared Sandvault repos so Git stays usable in shared-workspace worktrees owned by the host user ([#179](https://github.com/webcoyote/sandvault/pull/179)) — thanks @MikeMcQuaid!
- Warm up the Codex host helper so it works even when Homebrew leaves it quarantined ([#183](https://github.com/webcoyote/sandvault/pull/183)) - thanks @MikeMcQuaid!

### Thanks to 1 contributor!

- [@MikeMcQuaid](https://github.com/MikeMcQuaid)

## [1.23.0] - 2026-06-27

### Fixed

- Neutralize guest-controlled git configuration during host-side git operations, closing a sandbox-escape vector ([#177](https://github.com/webcoyote/sandvault/pull/177))
- Prevent symlink-following during the buildhome ownership change, closing a root privilege-escalation vector ([#176](https://github.com/webcoyote/sandvault/pull/176))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.22.0] - 2026-06-10

### Fixed

- Detect and warn when a legacy `~/node_modules` directory from older native-install wrappers is present, with manual cleanup steps. The stale directory disables Bun auto-install across the sandbox home, and updating wrappers alone doesn't remove it. ([#169](https://github.com/webcoyote/sandvault/pull/169))
- Switch the `codex` and `gemini` native-install wrappers to use `$HOME/.local` as the npm prefix instead of `$HOME/node_modules`, so installs land in `~/.local/bin` and `~/.local/lib/node_modules` and no longer trip Bun's ancestor-`node_modules` heuristic that silently disabled auto-install across `$HOME`. — thanks @nichenke!

### Thanks to 2 contributors!

- [@nichenke](https://github.com/nichenke)
- [@webcoyote](https://github.com/webcoyote)

## [1.21.0] - 2026-06-10

### Changed

- `sv-clone` now uses a read-only token instead of a read-write token, reducing the blast radius of a rogue agent. ([#170](https://github.com/webcoyote/sandvault/pull/170)) — thanks @MikeMcQuaid!

### Thanks to 1 contributor!

- [@MikeMcQuaid](https://github.com/MikeMcQuaid)

## [1.20.0] - 2026-05-11

### Changed
- Harden sandbox-exec profile: block raw disk and packet-capture devices, default-deny reads under `/Users` (re-allowing only sandvault paths), and deny `/Library/Keychains` ([#164](https://github.com/webcoyote/sandvault/pull/164))

### Fixed
- Preserve unicode characters in agent arguments, fix unbound variable expansion in bash 3.2, and simplify shell-variable expansion ([#167](https://github.com/webcoyote/sandvault/pull/167)) — thanks @MikeMcQuaid!
- Error trap handler now writes to stderr instead of stdout ([#165](https://github.com/webcoyote/sandvault/pull/165))

### Thanks to 2 contributors!
- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@webcoyote](https://github.com/webcoyote)

## [1.19.0] - 2026-05-09

### Added

- Support for the lightpanda browser ([#161](https://github.com/webcoyote/sandvault/pull/161))

### Fixed

- Translate quoted `~` in `INITIAL_DIR` to the sandvault user's `HOME` ([#159](https://github.com/webcoyote/sandvault/pull/159)) — thanks @vre!

### Thanks to 2 contributors!

- [@vre](https://github.com/vre)
- [@webcoyote](https://github.com/webcoyote)

## [1.18.0] - 2026-05-04

### Fixed
- Fix Homebrew path resolution when sandvault is installed under `libexec` instead of `Cellar`

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.17.0] - 2026-05-04

### Added
- Export agentsview from sandbox sessions using `sv-agentsview-setup` script.

### Changed
- Consolidate sandvault-managed paths under `_sandvault/`.

### Fixed
- File ACLs avoid creating files with the `execute` ACL.

### Thanks to 2 contributors!

- [@jesserobbins](https://github.com/jesserobbins) — thanks @jesserobbins!
- [@webcoyote](https://github.com/webcoyote)

## [1.16.0] - 2026-05-01

### Fixed

- Fix race condition and collisions in UID/GID allocation.
- Fix TOCTOU vulnerability in shared-folder ACL removal.

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.15.0] - 2026-04-29

### Fixed

- Fix stdin processing so piped input works with `sv claude` and `sv claude -- -p` (e.g. `echo "who are you" | sv claude`) ([#150](https://github.com/webcoyote/sandvault/pull/150))

### Removed

- Remove `.zlogin`/`.zlogout` handling in the guest shell ([#150](https://github.com/webcoyote/sandvault/pull/150))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.14.0] - 2026-04-28

### Added
- New `/sv` Claude Code skill for handing tasks off to sandvault directly from Claude Code
- Automatically symlink `/sv` skill into `~/.claude/skills/` during `sv build`

### Fixed
- Fix skill link path and improve terminal compatibility for the `/sv` skill

### Thanks to 2 contributors!

- [@jesserobbins](https://github.com/jesserobbins)
- [@webcoyote](https://github.com/webcoyote)

## [1.13.0] - 2026-04-26

### Changed
- Increase Chrome and iOS simulator startup timeouts from 5s to 15s for better reliability under load ([#146](https://github.com/webcoyote/sandvault/pull/146))
- Pass `VERBOSE` environment variable through to sandboxed processes

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.12.0] - 2026-04-25

### Added
- Per-repo SSH deploy keys for cloned repositories ([#139](https://github.com/webcoyote/sandvault/pull/139)) — thanks @jesserobbins!
- Standalone `sv-clone` command, replacing the previous `sv --clone` flag ([#133](https://github.com/webcoyote/sandvault/pull/133))

### Fixed
- File permissions no longer set the execute bit on regular files in the vault ([#141](https://github.com/webcoyote/sandvault/pull/141))

### Thanks to 2 contributors!

- [@jesserobbins](https://github.com/jesserobbins)
- [@webcoyote](https://github.com/webcoyote)

## [1.11.0] - 2026-04-20

### Fixed
- Fix sandvault user not being added to the sandvault group ([#131](https://github.com/webcoyote/sandvault/pull/131))

### Changed
- Forward `COLORTERM` environment variable from host to guest for proper terminal color support ([#131](https://github.com/webcoyote/sandvault/pull/131))

### Thanks to 2 contributors!

- [@jesserobbins](https://github.com/jesserobbins)
- [@webcoyote](https://github.com/webcoyote)

## [1.10.0] - 2026-04-18

### Added
- Add iOS simulator sandbox bridge for testing mobile apps in the sandbox ([#118](https://github.com/webcoyote/sandvault/pull/118))
- Make AI agents aware of browser endpoint via `SV_BROWSER_ENDPOINT` ([#116](https://github.com/webcoyote/sandvault/pull/116))

### Changed
- Move session files to shared workspace so users can manage them directly ([#117](https://github.com/webcoyote/sandvault/pull/117))

### Fixed
- Suppress noisy process-kill notifications when closing iOS simulator or browser sessions ([#118](https://github.com/webcoyote/sandvault/pull/118))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.9.0] - 2026-04-15

### Fixed
- Fix Ensure AI agent scripts write header to stderr ([#114](https://github.com/webcoyote/sandvault/pull/114)) — thanks @nichenke!

### Thanks to 2 contributors!

- [@nichenke](https://github.com/nichenke)
- [@webcoyote](https://github.com/webcoyote)

## [1.8.0] - 2026-04-14

### Fixed
- Fix OpenCode permission bypass so sandbox restrictions are properly enforced ([#111](https://github.com/webcoyote/sandvault/pull/111)) — thanks @MikeMcQuaid!

### Thanks to 2 contributors!

- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@webcoyote](https://github.com/webcoyote)

## [1.7.0] - 2026-04-13

### Fixed
- Preserve user customizations to `.gitconfig` and `.claude.json` across sandbox sessions instead of overwriting them on each launch ([#109](https://github.com/webcoyote/sandvault/pull/109))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.6.0] - 2026-04-13

### Added
- Add OpenCode agent support ([#107](https://github.com/webcoyote/sandvault/pull/107)) — thanks @MikeMcQuaid!

### Thanks to 2 contributors!

- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@webcoyote](https://github.com/webcoyote)

## [1.5.0] - 2026-04-12

### Fixed
- Fix native install for Codex and Gemini agents when nvm is in use — `.npmrc` prefix setting was breaking nvm

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.4.0] - 2026-04-12

### Fixed
- Prevent keychain login dialog from popping up during sandbox sessions ([#104](https://github.com/webcoyote/sandvault/pull/104))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.3.0] - 2026-04-11

### Added
- Native install option for AI agents (Claude, Codex, Gemini) — run agents directly on the host with sandboxed access to the current project
- `SANDVAULT_ARGS` environment variable for setting default `sv` arguments

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.2.5] - 2026-04-10

_No user-facing changes. This release includes internal CI fixes._

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.2.4] - 2026-04-10

_No user-facing changes. This release includes internal release tooling fixes._

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.2.3] - 2026-04-10

_No user-facing changes. This release includes internal CI and release tooling improvements._

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.2.2] - 2026-04-10

_No user-facing changes. This release includes internal CI and release tooling improvements._

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.2.1] - 2026-04-10

### Fixed

- Fix version number not being updated in `sv` binary during 1.2.0 release ([#94](https://github.com/webcoyote/sandvault/pull/94))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.1.34] - 2026-04-09

### Added

- Add browser automation and testing support

### Fixed

- Fix xargs error when no files synced with rsync

## [1.1.33] - 2026-04-03

### Fixed

- Fix session-exit cleanup scope bug — thanks @MikeMcQuaid!
- Warm up quarantined Homebrew tools to prevent first-run delays — thanks @MikeMcQuaid!

### Thanks to 2 contributors!

- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@webcoyote](https://github.com/webcoyote)

## [1.1.32] - 2026-04-01

### Fixed

- Fix WORKSPACE path to use Homebrew opt/ symlink instead of Cellar

## [1.1.31] - 2026-03-31

### Fixed

- Fix SSH mode when Remote Login is set to "All users" — thanks @jesserobbins!

### Thanks to 2 contributors!

- [@jesserobbins](https://github.com/jesserobbins)
- [@webcoyote](https://github.com/webcoyote)

## [1.1.30] - 2026-03-31

### Added

- Add `--fix-permissions` flag, umask detection, and permission hardening — thanks @jesserobbins!

### Thanks to 2 contributors!

- [@jesserobbins](https://github.com/jesserobbins)
- [@webcoyote](https://github.com/webcoyote)

## [1.1.29] - 2026-03-29

### Changed

- Move custom configuration to `$SHARED_WORKSPACE/user`

## [1.1.28] - 2026-03-16

### Fixed

- Fix zprofile PATH bootstrapping — thanks @MikeMcQuaid!

### Thanks to 2 contributors!

- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@webcoyote](https://github.com/webcoyote)

## [1.1.27] - 2026-03-08

### Fixed

- Fix install detection for AI agents

## [1.1.26] - 2026-03-03

### Fixed

- Fix initial directory when not cloning
- Handle user directory being a symlink — thanks @MikeMcQuaid!

### Thanks to 2 contributors!

- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@webcoyote](https://github.com/webcoyote)

## [1.1.25] - 2026-02-28

### Changed

- Speed up `--clone` for sandvault user accessible repositories — thanks @MikeMcQuaid!

### Thanks to 2 contributors!

- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@webcoyote](https://github.com/webcoyote)

## [1.1.24] - 2026-02-27

### Fixed

- Fix permissions errors when cloning repositories

### Changed

- Remove sandvault user from staff group for better isolation

## [1.1.23] - 2026-02-26

### Added

- Add `sv --clone` to clone repositories into the sandbox — thanks @MikeMcQuaid!

### Fixed

- Allow "." and ".." as repo names by resolving paths fully

### Thanks to 2 contributors!

- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@webcoyote](https://github.com/webcoyote)

## [1.1.22] - 2026-02-24

### Fixed

- Search for Claude at native install location

## [1.1.21] - 2026-02-12

### Added

- Enable running sandvault inside sandvault (nested sandboxes)

## [1.1.20] - 2026-02-10

### Changed

- Use Bash 3.2 for all scripts to ensure macOS compatibility
- Rename `VERBOSE` env-var to `SV_VERBOSE`

### Fixed

- Fix scripts to trap on error for better reliability

## [1.1.19] - 2026-02-07

### Added

- Add strict sandbox disk write rules for tighter security

### Changed

- Allow running `/bin/ps` in sandbox

## [1.1.18] - 2026-02-03

### Added

- Add `--no-sandbox` option to disable use of sandbox-exec

## [1.1.17] - 2026-02-03

### Fixed

- Fix ACL traversal for sandvault shared workspace

## [1.1.16] - 2026-02-03

### Fixed

- Fix PATH ordering: `/opt/homebrew/bin` before `/bin`

## [1.1.15] - 2026-02-03

### Fixed

- Clean up sandvault-configure sentinel files

## [1.1.14] - 2026-01-30

### Fixed

- Fix file ownership ordering for sandvault files

## [1.1.13] - 2026-01-29

### Fixed

- Fix quoting and stdin-piping for SSH mode
- Fix sudoers: move validated file to sudoers.d to avoid writing corrupted data
- Reduce sudoers privileges for better security

## [1.1.12] - 2026-01-29

### Fixed

- Revert sudoers fix (hotfix release)

## [1.1.11] - 2026-01-29

### Fixed

- Fix workspace resolution for Homebrew installations
- Remove overly permissive sudoers rule

## [1.1.10] - 2026-01-27

### Changed

- Reduce Homebrew dependencies — thanks @MikeMcQuaid!
- Improve rsync file ownership handling
- Improve SSH connectivity check
- Improve environment setup in sandbox execution

### Thanks to 2 contributors!

- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@webcoyote](https://github.com/webcoyote)

## [1.1.9] - 2026-01-24

### Added

- Add shell command argument passing support

### Fixed

- Propagate exit codes from sandbox commands

## [1.1.8] - 2026-01-23

### Added

- Show AI agent is running as sandvault user

## [1.1.7] - 2026-01-22

### Fixed

- Fix zsh profile files for non-interactive use

## [1.1.6] - 2026-01-21

### Fixed

- Fix race condition in multi-instance session cleanup

## [1.1.5] - 2026-01-21

### Fixed

- Fix TMPDIR ownership by creating it as sandvault user

## [1.1.4] - 2026-01-21

### Added

- Block access to external drives using sandbox-exec

## [1.1.3] - 2026-01-21

### Fixed

- Check SSH group membership before adding user
- Set unique TMPDIR to avoid conflicts between users

## [1.1.2] - 2026-01-20

### Changed

- Avoid unnecessary brew install commands
- Continue running when Remote Login is disabled (unless mode=SSH)

## [1.1.1] - 2026-01-19

### Added

- Add `--yolo` flag for Gemini to match Claude/Codex

## [1.1.0] - 2026-01-18

### Added

- Add support for Google Gemini
- Add support for OpenAI Codex
- Add pass-through arguments to claude/codex/shell commands
- Shorten shared directory name to `sv-$USER`
- ACL-based permissions with per-user sandboxes

### Fixed

- Fix reversed comparison that prevented sandvault shutdown
- Fix npm install location for claude & codex
- Fix missing arguments failure — thanks @MikeMcQuaid!
- Fix symlink resolution for script directory — thanks @AlessandroW!
- Fix Homebrew bootstrapping in sandbox — thanks @AlessandroW!
- Use less opinionated zshrc defaults — thanks @MikeMcQuaid!

### Changed

- Resync sandvault `$HOME` every run without password prompt
- Improve shared workspace permission management

### Removed

- Remove git-lfs dependency — thanks @MikeMcQuaid!

### Thanks to 7 contributors!

- [@AlessandroW](https://github.com/AlessandroW)
- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@KingMob](https://github.com/KingMob)
- [@redLocomotive](https://github.com/redLocomotive)
- [@jdaln](https://github.com/jdaln)
- [@jesserobbins](https://github.com/jesserobbins)
- [@webcoyote](https://github.com/webcoyote)

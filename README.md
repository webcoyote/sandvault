<a href="https://sandvault.codeofhonor.com"><img src="https://www.codeofhonor.com/images/projects/sandvault.webp" alt="SandVault" height="120" align="left"></a>

<h3 align="center">Sandvault: native macOS sandbox for AI agents without a VM</h3>
<p align="center">Let AI agents work without permission prompts, while your files, keys, and passwords stay out of reach.</p>

<p align="center">
  <a href="https://sandvault.codeofhonor.com">Website</a>
  ·
  <a href="https://sandvault.codeofhonor.com/docs/sv2">Documentation</a>
  ·
  <a href="https://sandvault.codeofhonor.com/security">Security</a>
</p>

<br clear="left">

> [!NOTE]
> This documents `sv2` (sandvault 2). For information about the previous version (`sv`), see [README-SV1.md](README-SV1.md).

- **AI integration** - Claude, Codex, Gemini, OpenCode, Pi, Muse, Antigravity, Freehand, the [Herdr](https://herdr.dev) agent multiplexer and the [Orca](https://orca.dev) server
- **Web automation** - sandboxed Chrome, Lightpanda and Moli browsers
- **iOS simulation** - develop and test iOS apps inside the sandbox
- **Fast context switching** - No VM or container overhead; instant user switching
- **Defense in depth** - Built on macOS limited user account + Apple's `sandbox-exec`


## Quick Links

1. Run [Browser Automation](#a-browser-in-the-sandbox) from within the sandbox that can be used for testing web interactions.
1. Run [iOS Simulator Automation](#an-ios-simulator) from within the sandbox that can be used for iOS app testing.
1. To run `xcodebuild` or `swift` see [Sandboxing xcodebuild and swift](#sandboxing-xcodebuild-and-swift) for details.
1. It's not possible to run GUI applications from within the sandbox; see [Running GUI Applications](#running-gui-applications) for details.


# Sandvault 2 (`sv2`)

Sandvault 2 (`sv2`) is a rewrite of sandvault (`sv`), and supports many new features.

> [!NOTE]
> `sv` is still installed alongside `sv2` (see [README-SV1.md](README-SV1.md)), but gets security fixes. New sandboxes should use `sv2`, and `sv2 profile migrate` moves an existing `sv` sandbox over. On an Intel Mac, which `sv2` does not support, keep using `sv`.

New `sv2` capabilities:

- **Profiles** Keep work, personal and experimental projects separate in their own sandboxes: each profile is its own macOS account, home directory and workspace (`sv2 profile add`).
- **Policies** Each profile may have a different policy that defines its
  file, device, and network permissions and restrictions. Start from the built-in policy and add what you need (`sv2 policy new`).
- **Add new AI agents** An agent is a small definition file, so you can add your own agents without changing any code (`sv2 agent new`).
- **Sandboxed browsers** `sv2` supports four sandboxed browser configurations, and you can add your own with no code changes (`sv2 browser new`).
- **Configuration doctor** Find sandbox problems and how to fix them (`sv2 doctor`).
- **See what a sandbox refused** After a command fails, list each session's denials and the rule behind each (`sv2 audit`).
- **Supports non-administrative users** You can grant the ability to create sandboxes to users who don't have `sudo`.
- **Migration to/from `sv`** Migrate your existing `sv` sandbox to `sv2` (`sv2 profile migrate`). Moving back to `sv` is also supported.

## Install

You need a Mac with Apple silicon (arm64).

```bash
brew install sandvault      # installs sv and sv2
sv2 install                 # asks for your password, once
```

Homebrew also installs tab completion for zsh, bash and fish. For an
`sv2` you built from source, see
[Tab completion](https://sandvault.codeofhonor.com/docs/sv2/usage/#tab-completion).


## Quick start

A session starts in the directory you run `sv2` in when that is in the
profile's workspace, and at the top of the workspace when it isn't. It
writes the whole workspace; with `--write-scope=project` it writes only the
git repository it starts in, or that directory and below when it is in
none, and must start in the workspace (see
[What a session writes](#what-a-session-writes)).

In a git repository of your own, outside the workspace, the agent works in its
own copy instead, and you review its work with ordinary git:

```bash
cd ~/src/myrepo
sv2 claude
git diff HEAD...sandbox-wip/main   # what the agent did, committed or not
git merge sandbox/main             # take its commits
```

This is `--git=separate`, which new profiles have. An older profile keeps the
shared workspace until `sv2 profile set NAME --git=separate`. `sv2 repo` lists,
clones and removes the agent's copies; a removal, also of a profile, first saves
the work you don't have as branches in your clone. See
[Working from your own clone](https://sandvault.codeofhonor.com/docs/sv2/git-copies/).

```bash
# Create the default sandbox, then go to its workspace (or a project in it)
sv2 profile add default
cd /Users/sandvault/$USER/default

# Run claude AI agent. Also: codex, agy, pi, muse, herdr, orca, opencode, gemini, freehand
sv2 claude

# Pass arguments to the agent
sv2 claude --model Fable

# Pipe stdin to the agent
SOME-COMMAND | sv2 claude

# Run a shell
sv2 shell                   # create a shell in the default sandbox
sv2 shell ls -la            # one command, then back
echo pwd | sv2 shell        # send commands via stdin

# Give a sandbox a headless browser, which a command starts for itself
sv2 profile set work --browser=chrome
sv2 -p work shell sv-browser run node test.js

# Run with a sandboxed iOS simulator: a profile whose policy allows it
sv2 profile set ios --policy sv2/default-ios
sv2 -p ios claude
```

Read the [documentation](https://sandvault.codeofhonor.com/docs) for additional capabilities and features.

## What a session writes

A session writes the profile's whole workspace, wherever in it you start
`sv2`. With `--write-scope=project` it writes only the project you start
it in: the git repository, from any directory of it (the top of the
current worktree and the repository's git directory, so the agent can
commit, from a linked worktree too), or, in no repository, the directory
and below. An agent working on one project then does not change the
others. Started from a directory outside the workspace
(`/Users/sandvault/$USER/PROFILE`), a session that writes the whole
workspace starts at its top; one of `--write-scope=project` has no project
to write, so `sv2` refuses it and gives the `cd` command that goes to the
workspace. The sandbox home and the temporary directories stay writable, so
agents keep their logins and caches. What a session can read does not
change.

```bash
cd /Users/sandvault/$USER/default/app/src
sv2 claude                                   # writes the whole workspace
sv2 --write-scope=project claude             # only the repo app/, if src/ is in it
sv2 --write-scope=project --write-dir ../../lib claude    # and lib/ (repeatable; in the workspace only)
sv2 --write-scope=project --write-repo ../../tools claude # and the git repo tools/ is in (repeatable)
```

A path outside the workspace is refused: the workspace is the folder you
and the sandbox share. To let a profile write a folder elsewhere, give it a
policy that allows it; see
[Writing outside the workspace](https://sandvault.codeofhonor.com/docs/sv2/usage/#writing-outside-the-workspace)
for why sv2 doesn't do this on its own.

A profile can keep these options, so every session of it has them. A
path is given from your current directory, as above, and kept from the top
of the workspace, so it names the same directory wherever a session starts:

```bash
cd /Users/sandvault/$USER/default/app/src
sv2 profile set default --write-scope=project      # every session writes only its project
sv2 profile set default --write-dir ../../lib      # and lib/
sv2 profile set default --no-write-dir ../../lib   # take it out
sv2 profile set default --write-scope=workspace    # the whole workspace again (the default)
```

`--write-scope` on the command line wins over the profile's for one session.

It can keep `--native`, `-D` (`--pbcopy=decline`) and `--audit-recorder=off` (no
recorder of the session's denials for `sv2 audit`) the same way. See
[Options a profile keeps](https://sandvault.codeofhonor.com/docs/sv2/usage/#options-a-profile-keeps).

Worktrees kept inside the git directory (as `.git/trees_/NAME`) are in
the git directory, so a session started in any worktree or in the
repository writes them all; worktrees kept outside the repository are
written only by a session started in them. sv2 finds the repository by
reading `.git`, its `gitdir:` line and the git directory's `commondir`
file, without running git, and refuses a repository whose git directory
is outside the workspace.

`--write-scope=project` keeps an agent
from changing other projects by mistake; it is not a wall between projects
against a hostile one. Every session of a profile is the same account with
the same home, so one session can change the home's startup files that the
next session runs, or write a `.git` file that makes the next session
started there write another project. Keep projects that must not reach each other in
separate profiles.

## Policies: what a profile's sandbox allows

Each profile has a policy: the rules its sandbox is given. A new profile
has `sv2/default`, which is what every sandbox had before policies: it
reads every file but other homes, `/Volumes` and the keychains in
`/Library/Keychains`; it writes its home, the temporary directories and
its whole workspace, unless `--write-scope=project` limits a session to one
project ([What a session writes](#what-a-session-writes)); and it has the
network, but not this Mac's SSH port.

`sv2/no-internet` is `sv2/default` without `sv2/component/network`,
which leaves `sv2/component/localhost`: a sandbox reaches this Mac's own
addresses (development servers, `sv-browser`, a local model such as
ollama) and no other host, and looks up no host names. Agents that call
their provider's API on the internet can't reach it under this policy.
Servers on this Mac that fetch for it, such as a proxy, still reach the
internet. See [No internet](https://sandvault.codeofhonor.com/docs/sv2/no-internet/).

```bash
sv2 profile set work --policy sv2/no-internet
```

`sv2/default-ssh-to-self` and `sv2/default-ssh-remote` lift the SSH
refusal for a profile: its sessions can `ssh localhost` (or, under
`ssh-remote`, anyone the agent gives a key can log in from anywhere) and
get a shell as the account, outside `sandbox-exec`. `sv2 profile add` and
`set` print a policy's caveats, its `;; sv2-caveat:` lines and those of
what it includes; `--no-policy-warnings` leaves them out. See
[SSH to self](https://sandvault.codeofhonor.com/docs/sv2/ssh-to-self/).

A policy is built of components, and a component is a piece of a policy,
not one by itself: `sv2/default` includes `sv2/component/core`,
`sv2/component/basic-read`, `sv2/component/network` and others. Each name
says whose it is and what it is:

| | Policy | Component |
|---|---|---|
| sv2's | `sv2/NAME` | `sv2/component/NAME` |
| Yours | `NAME` | `component/NAME` |
| A definition's | | `agent/NAME`, `browser/NAME` |

Yours are files: `~/.config/sandvault2/policies/NAME.sb` and
`~/.config/sandvault2/components/NAME.sb`. A name of yours never means one
of sv2's, even one sv2 adds later, and policies you copy from someone else
cannot be mistaken for sv2's.

```bash
sv2 profile add NAME --policy POLICY    # a new profile with that policy
sv2 profile set NAME --policy POLICY    # change it later
sv2 profile list                        # shows each profile's policy

sv2 policy list [all|policies|components]  # policies, then components; sv2's and yours
sv2 policy show REF [--expanded]        # its text, or the sandbox file it makes
sv2 policy new REF [--from POLICY]      # write a policy, or component/NAME, of your own
sv2 policy new NAME --again             # make it again from today's sv2/default
sv2 policy edit REF                     # edit it; a copy that does not check is not saved
sv2 policy check REF                    # parse it, load it under sandbox-exec, find rules that do nothing
sv2 policy check REF --replay FILE      # which denials saved by sv2 audit --save it allows now
sv2 policy rename OLD NEW               # yours only, and not while in use
sv2 policy remove REF                   # yours only, not while in use; written in full
```

See [Policies](https://sandvault.codeofhonor.com/docs/sv2/policies/).


## Your configuration in the sandbox

Put the files you want in every sandbox home (`.zshrc`, `.gitconfig`,
a `bin` directory) into:

```
~/.config/sandvault2/home/
```

Put the files you want at the root of every profile's workspace
(`/Users/sandvault/$USER/PROFILE`), such as a ripgrep `.ignore` file, into:

```
~/.config/sandvault2/root/
```

They are copied into a profile's sandbox home when you next run `sv2` in
that profile, and again whenever the directory has changed. `sv2` says so
when it copies, and `sv2 doctor` shows which profiles are up to date.

`SV_NO_SYNC` turns off this file synchronization when `sv2` runs.

### What a session's environment says

Every session has these, under the same names `sv` uses, so a script reads
one name in either:

| Variable | Value |
|---|---|
| `SV_SESSION_ID` | A new UUID for each session. Set means "in a sandbox". |
| `SV_HOST_USER` | Your user name on the Mac. |
| `SV_PROFILE` | The profile's name, `default` for the default profile. |
| `SV_WORKSPACE` | The profile's workspace, `/Users/sandvault/$USER/PROFILE`. |

## The clipboard

`pbcopy` and `pbpaste` in a session use the sandbox's own clipboard, so an
agent's copy works and stays in the sandbox. Your clipboard and the
sandbox's meet only when you run one of these on the host:

```bash
sv2 clipboard copy     # the sandbox's clipboard onto yours
sv2 clipboard paste    # yours into the sandbox's
```

`copy` refuses text with control characters (escape sequences) or
bidirectional overrides, and says what it copied; read its first line
before you paste into a terminal. `paste` refuses a password that your
password manager marked as concealed, as 1Password does; when the sandbox
is meant to have it, `sv2 clipboard paste --force`. Apple's Passwords
app does not mark them, so `paste` cannot tell one of its passwords from
other text: check what you copied last before you run it.

Some programs copy through `pbcopy` and fall back to OSC 52 (below) only
when `pbcopy` fails. `sv2 -D` (`--pbcopy=decline`) makes `pbcopy` in the
session fail, for those programs; `sv2 profile set PROFILE -D` does it
for every session of a profile. `sv2 herdr` does this always, so herdr's
mouse selections reach your clipboard.

A program in a session can also set your clipboard with the escape sequence
OSC 52, if your terminal allows it; sv2 cannot stop that. Set your terminal
to refuse or ask for OSC 52, and never to allow clipboard reads. See
[Clipboard](https://sandvault.codeofhonor.com/docs/sv2/clipboard/).

## Git and GitHub from a sandbox

A sandbox has none of your credentials. Two commands give it some:

```bash
sv2 github key OWNER/REPO           # a key for one repository, read-only
sv2 github key OWNER/REPO --write   # the same, with push
sv2 github token login              # a read-only token for gh
sv2 github token url [OWNER/REPO]   # print the form for one repository's token
```

`github key` makes the key inside the sandbox and prints the command that
adds its public half to the repository; you run that yourself. See
[Git and GitHub](https://sandvault.codeofhonor.com/docs/sv2/git-and-github/).

`github token url` prints one line, the address of GitHub's form for a
read-only token, and does nothing else: it needs no profile and no sudo, so
an agent can run it in a session and hand you the link. With no repository
it uses the one the current directory was cloned from. Open the link on the
host, choose **Only select repositories**, pick the repository it names,
and generate the token; then `sv2 github token login` installs it. GitHub lets you
change anything on the form, so the link cannot promise what the token
will be allowed to do. `--days N` sets its lifetime (default 90).

- **Your name on commits.** A sandbox home that has no git configuration
  (no `~/.gitconfig` and no `~/.config/git/config`) gets a `~/.gitconfig`
  with the `user.name` and `user.email` of your own
  `git config --global`, at its first session. It is the sandbox's file from
  then on, and `sv2` does not change it again. For another identity, put a
  `.gitconfig` in `~/.config/sandvault2/home`, which takes precedence, or
  run `git config --global user.email ...` in `sv2 shell`.
- **Your files in the workspace.** git refuses a repository whose files
  belong to another account ("detected dubious ownership"). In a session
  every repository in the profile's own workspace is marked safe, so ones
  you made yourself, or moved in, work. Nothing is written to
  `~/.gitconfig` for it.


## A browser in the sandbox

A profile has a headless browser when you give it one:

```bash
sv2 profile set work --browser=moli         # Moli
sv2 profile set work --browser=moli-lite    # Moli without layout: no screenshots
sv2 profile set work --browser=chrome       # Chrome, headless
sv2 profile set work --browser=lightpanda   # Lightpanda
sv2 profile set work --browser=none         # no browser
```

Setting it installs what it needs on your Mac (Homebrew) when that is
missing, and `sv2 profile list` shows it. No browser starts with a session.
A command in a session of the profile that needs one runs through
`sv-browser`:

```bash
sv-browser run node scrape.js
```

`sv-browser run COMMAND` starts a browser for COMMAND alone, with a fresh
profile, and gives COMMAND where it listens in `$SV_BROWSER_ENDPOINT`
(`http://127.0.0.1:PORT`), which Playwright's `connectOverCDP` and
Puppeteer's `connect` take. When COMMAND ends (or is killed, or
`sv-browser` gets a signal) the browser is stopped and its temporary
directory, with its profile, cookies and caches, removed. So two commands
never share cookies, tabs or logins, and nothing is left running.
`sv-browser` is on the `PATH` of every session and of the panes of
`sv2 herdr`. An agent with a system prompt (claude, pi, muse) is told to
use it.

The browser runs inside the sandbox, as the sandbox account. A page it
loads reaches what the agent reaches and nothing else.

`-b=NAME` and `--browser=NAME` on a session are gone: they fail, naming
`sv2 profile set PROFILE --browser=NAME`.

### Your own browsers

Browsers are definitions, as agents are: a directory with `browser.toml`
and the shell scripts it names, which run in the sandbox.

```bash
sv2 browser list                       # every browser: built-in, yours or a dev copy, and what it is
sv2 browser describe moli              # what it is, and its homepage
sv2 browser new mine                   # a definition from a template
sv2 browser new mine --from chrome     # a copy of a built-in, to change
```

Definitions live in `~/.config/sandvault2/browsers/NAME/` and take
precedence over the built-ins of the same name (`sv2/browsers` in this
repository). The template shows every key:

- `description`: one line for `sv2 browser list`, and `summary`, a few
  lines and the homepage's address for `sv2 browser describe`; both
  required.
- `[install.host]`: a Homebrew package `sv2` installs on your Mac, as you,
  when it is missing (Lightpanda). `optional = true` when the browser has
  another way without it (Chrome's node).
- `[install.guest]`: a script run in the sandbox before each start of the
  browser by `sv-browser run`, one at a time, which returns at once when
  there is nothing to do (Moli's curl, Chrome's headless shell).
- `[run]`: `start`, a script that runs in the sandbox and `exec`s the
  browser, listening on 127.0.0.1 on a port of its choosing, with `TMPDIR`
  a directory of its own, removed when it stops; `ready`, what the browser writes to its log when it
  listens, `{port}` standing for the port; and `told`, a line for the
  agent.

Both scripts get the program of the host's install, or nothing, as `$1`.
`sv2` refuses a definition kept where a sandbox could change it.


## An iOS simulator

```bash
sv2 profile set ios --policy sv2/default-ios
sv2 -p ios claude
```

The simulator comes with the profile's policy, not with a flag: every
session of a profile on `sv2/default-ios` can run an iOS simulator
**inside the sandbox account**, without a window, and run `xcodebuild
test` against it, UI tests included. The agent gets a simulator through
`sv-simulator` and drives it with `xcrun simctl` and `iosef`. Nothing of
it runs as you.

`sv2` makes no simulator when a session starts. The simulators belong to
the profile's sandbox account: every session of it, herdr's panes too,
shares them, and they outlive the session that booted them.

### Sharing them: `sv-simulator`

A simulator serves one user at a time (a UI test taps through the app on
the device's one screen), and each booted one takes about 2 GB of memory.
So a profile has a number of slots, **one by default**, each with a device
of its own, and `sv-simulator`, on every session's `PATH`, hands them out:

```bash
sv-simulator run COMMAND [ARGS...]   # take a free slot, run COMMAND on its device
sv-simulator device                  # boot a device and print its identifier
sv-simulator status                  # the slots, their devices, what is booted
sv-simulator stop                    # shut down every simulator not in use
sv2 profile set ios --simulators=2   # on the host: let the profile use two at once
```

`run` waits while every slot is taken, finds or creates the slot's device
(the newest iPhone on the newest iOS runtime, with accessibility on before
its first boot), boots it, and runs COMMAND with its identifier in
`$SV_SIMULATOR_UDID`. The slot is free when COMMAND ends, killed or not.
With one slot, two sessions' test runs go one after the other on the same
device. The lock is advisory: a command run without `sv-simulator` skips
the queue, so the agent's prompt tells it to use it; it bounds memory and
is not a security control. Devices are kept and reused, and simulators stay
booted until `sv-simulator stop` (from the host: `sv2 -p ios shell
sv-simulator stop`). Devices named `sv2-ios-PID` that `--ios` left behind
are deleted. In a session without the simulator, `sv-simulator` says why,
and how to get it.

### What the simulator policy grants

- **The simulator, and every app in it, runs as the sandbox account but
  outside the sandbox profile.** macOS starts them for the account; they
  are not children of the session, so the profile does not hold them. An
  app the agent builds and runs there is the agent's own code, free of the
  profile.
- **The account still holds it.** Your home directory stays closed to it,
  by its permissions (mode 750 on current macOS), and so does everything
  else the sandbox account has no right to. What the profile adds on top
  is lost for that code: it can connect to this Mac's SSH port (where sshd
  still refuses the sandbox accounts), and read what any user of this Mac
  can read, such as `/Users/Shared` and `/Volumes`.
- **Every session of the profile, all the time.** Keep a profile of its
  own for iOS work. Under `sv2/default` and `sv2/default-ps` the
  simulator's services are closed, and `xcrun simctl` fails.
- An iOS app in a simulator is not confined the way it is on a phone: it is
  an ordinary process of whoever runs the simulator. That is why the
  simulator runs in the sandbox account and not in yours.

`xcodebuild test` needs three more rules, in `sv2/component/xcode-tests`,
and each opens something to every session of the profile: it can keep the
Mac awake (a "prevent idle sleep" assertion), connect to launchd's socket
directories in `/private/var/tmp` (testmanagerd's is one; each belongs to
one account), and reach two of Xcode's own services, which let Xcode's
DTServiceHub talk to the simulator. A fourth rule lets xcodebuild post
distributed notifications, which only quiets the "thwarted by sandboxing"
backtraces it prints during each run: distnoted, which would deliver them,
stays closed, so they reach nobody. A fifth lets it read LaunchServices'
database of file types, which only quiets its warnings that a property list
"does not conform" and that a device "is missing modelName". `sv2/default`
and `sv2/default-ps` have none of them.

`sv2/default-ios` is `sv2/default` with `sv2/component/simulator` and
`sv2/component/xcode-tests`; a policy of your own gets the simulator by
including the first, and `xcodebuild test` by including both.

### Using it

You need Xcode with an iOS simulator runtime. `iosef`, which taps and reads
the screen, is installed in the sandbox home with `uv tool install iosef`
the first time a session of the profile starts (`uv` comes from Homebrew,
and `sv2` installs it when it is missing; without Homebrew a session starts
with a warning, and without `iosef`).

An agent whose definition has a `system_prompt` (claude, pi, muse) is told
to use the simulator through `sv-simulator`. For the others, and for you in
`sv2 -p ios shell`:

```bash
sv-simulator run sh -c '
  xcrun simctl install "$SV_SIMULATOR_UDID" build/My.app
  xcrun simctl launch "$SV_SIMULATOR_UDID" com.example.my
  iosef describe --device "$SV_SIMULATOR_UDID"   # what is on the screen
  iosef tap --device "$SV_SIMULATOR_UDID" --name "Sign In"
  xcrun simctl io "$SV_SIMULATOR_UDID" screenshot screen.png'
sv-simulator run sh -c 'xcodebuild test -scheme My -destination "id=$SV_SIMULATOR_UDID"'
```

- There is no window to watch. A screenshot saved in the workspace is how
  you see the screen.
- A booted simulator takes about 2 GB of memory and a few hundred
  processes: keep the profile's limit low.
- `iosef view` does not work without a window; `simctl io ... screenshot`
  does.
- `sv2 --ios` is gone: it fails, and names the command above. A policy of
  your own that includes `sv2/component/ios` (made by `sv2 policy new`
  with "iOS simulator: yes") still loads, without the simulator; `sv2`
  says what to change.


## Your own agent

```bash
sv2 agent list                      # every agent: built-in, yours or a dev copy, and what it is
sv2 agent describe claude           # what it is, what it runs with, and its homepage
sv2 agent new NAME                  # a definition from a template
sv2 agent new claude --from claude  # a copy of a built-in, to change
```

Definitions live in `~/.config/sandvault2/agents/NAME/agent.toml` and take
precedence over the built-ins of the same name. The template shows every
key; `description`, one line for `sv2 agent list`, and `summary`, a few
lines and the homepage's address for `sv2 agent describe`, are required. `sv2` refuses a definition kept where a sandbox could change it.
A program that needs more than the keys say can have a `wrapper`: a shell
script beside `agent.toml` that runs in the sandbox, is given the program
and its arguments, and runs it (`sv2/agents/herdr/run.sh` is one).

A program that needs something the sandbox refuses it can bring the rules
for it: `[sandbox]` with `rules = "sandbox.sb"`, a file in the format of a
policy, for an agent or a browser. A profile gets them only when its policy
says `(include "agent/NAME")` or `(include "browser/NAME")`.


## Migrating from `sv` to `sv2` (and back)

`sv2 profile migrate` moves a sandvault 1 (`sv`) workspace into an `sv2` profile. It's also straightforward to migrate back from `sv2` to `sv`; see [Migrating from sv](https://sandvault.codeofhonor.com/docs/sv2/migrating-from-sv/) for both.


## Troubleshooting

### Discover what's wrong

```bash
sv2 doctor
```

### See what the sandbox refused

Run on your Mac, not in a sandbox, after a command fails:

```bash
sv2 audit                     # recent sessions with denials, this terminal's first
sv2 audit --session ID        # one session's denials, grouped by what you can do
sv2 audit watch               # each new denial of this terminal's and new sessions
sv2 audit suggest             # rules a policy could have for them
sv2 audit --session ID --save FILE   # its denials, to replay against an edited policy (--force: over FILE)
sv2 audit --session ID --json # the same as JSON (also: sv2 audit --json, watch --json)
sv2 --color=always audit      # color in a pipe (--color goes before the command)
```

For the keys of the JSON, see [Audit JSON format](https://sandvault.codeofhonor.com/docs/sv2/audit-json/).

`sv2 audit` reads the system log, which macOS lets only administrators
read: for a user who is not one, sessions are not recorded and `sv2 audit`
says it needs an administrator.

What it keeps is in `~/.local/state/sandvault2/audit`, readable by you
alone, for 30 days: a record of each session (its profile, terminal and
full command line) and the denials each session met (the paths and
services refused, and the processes that met them). `sv2 profile remove
NAME` deletes those of that profile's sessions, and `sv2 uninstall`
deletes the folder; each removes only yours. Another user of the Mac
removes their own with `rm -r ~/.local/state/sandvault2/audit`.

### Repair file permissions

```bash
sv2 repair PATH
```

## Uninstall

```bash
# Remove sandbox profiles one by one:
sv2 profile list            # get a list of the sandbox profiles by name
sv2 profile remove NAME     # remove "NAME" profile but keep its files
                            # (deletes your sv2 audit records and logs of it)

# Or remove them all at once
sv2 uninstall --all-profiles

# Remove sandvault application
sv2 uninstall               # Uninstall sandvault applications, and delete
                            # your ~/.local/state/sandvault2/audit
brew uninstall sandvault    # Remove applications from your computer
```

## Security Model

A sandbox keeps an agent away from your files and passwords. Some risks remain:

- **The network is open by default.** An agent can be tricked into sending
  out anything it can read, so keep secrets out of the sandbox, or use the
  policy `sv2/no-internet`.
- **The agent's code can attack you if you run it yourself.** Read it before
  you build or run it in your own account, and don't run git in the
  workspace: work from your own clone.
- **It isn't a virtual machine.** The sandbox shares the macOS kernel with you.

See [Security](https://sandvault.codeofhonor.com/security) for the rest.

Under the default policy, a sandbox:

- Cannot access your home directory
- Runs with standard user privileges
- Cannot modify system files
- Has no access to mounted drives

```
- writable:  /Users/sandvault/$USER/PROFILE -- the profile's workspace; only you & sv2-$USER-PROFILE
                                               (--write-scope=project: only the project a session starts in)
- writable:  /Users/sv2-$USER-PROFILE       -- the sandbox account's home directory
- readable:  /usr, /bin, /etc, /opt         -- system directories
- no access: /Users/*                       -- other user directories

- writable:  /tmp, /var/folders, /dev       -- temporary directories and devices
- no access: /Volumes/*                     -- mounted/remote/network drives (the main disk stays readable)
- no read/write: /dev/disk*, /dev/bpf*      -- raw disks and packet capture (stat still works)
- no access: /Library/Keychains            -- system keychains, except System.keychain
```

### Sandboxing xcodebuild and swift

For `swift` (and `xcodebuild`, which runs `swift`), you can set the following variables in your build scripts to run inside sandvault:

For `swift`:

```bash
ARGS=()

# Disable sandboxing when running inside sandvault to avoid nested sandbox-exec
if [[ -n "${SV_SESSION_ID:-}" ]]; then
    ARGS+=(--disable-sandbox)
fi

swift build "${ARGS[@]}" "$@"
```

For `xcodebuild`:

```bash
ARGS=()

# Disable sandboxing when running inside sandvault to avoid nested sandbox-exec
if [[ -n "${SV_SESSION_ID:-}" ]]; then
    export SWIFTPM_DISABLE_SANDBOX=1
    export SWIFT_BUILD_USE_SANDBOX=0
    ARGS+=("-IDEPackageSupportDisableManifestSandbox=1")
    ARGS+=("-IDEPackageSupportDisablePackageSandbox=1")
    # shellcheck disable=SC2016 # Expressions don't expand in single quotes # that is intentional
    ARGS+=('OTHER_SWIFT_FLAGS=$(inherited) -disable-sandbox')
fi

xcodebuild \
    build \
    "${ARGS[@]}" \
    ...
```


### Fix the security popup

![macOS security keychain login dialog](https://webcoyote.github.io/images/shared/sandvault/security-keychain.jpg)

If you see a security popup above, it may be because files in the shared sandvault directory don't have the correct ACLs, which occurs when another user's files are copied into the sandvault shared directory. This can be corrected by running the repair command (`sv2 repair PATH`).


## Running GUI Applications

TL;DR: Sorry, macOS security limitations prevent this from working.

It would be great to be able to run GUI applications (e.g. browsers, Claude Desktop) in the sandbox account to limit their access. The issue seems to be that an application cannot be run inside a WindowServer that's owned by a different user.

Internet posts suggest it's possible using `sudo su`, `sudo launchctl asuser`, and `sudo launchctl bsexec`, but those answers are from long ago and Apple improvements to macOS security have closed those doors.


## Why SandVault?

After exploring Docker containers, Podman, sandbox-exec, and virtualization, I needed something that:

- Works natively on macOS without virtualization overhead
- Provides meaningful isolation without too much complexity
- Runs AI agents with `--dangerously-skip-permissions` or `--yolo`
- Supports sandboxed web browsers for web testing via Chrome DevTools Protocol
- Supports iOS simulator for app testing via `xcrun simctl`
- Maintains a clean separation between trusted and untrusted code

SandVault uses macOS's Unix heritage and user account system to create a simple but effective sandbox, coupled with Apple's Seatbelt ("sandbox-exec"), the technology used by applications like Google Chrome to lock down permissions.


# Alternatives

- [ClodPod](https://github.com/webcoyote/clodpod) runs Claude Code inside a macOS virtual machine.
- [Chamber](https://github.com/cirruslabs/chamber) is a proof-of-concept app for running Claude Code inside a macOS virtual machine.
- [Claude Code Sandbox](https://github.com/textcortex/claude-code-sandbox) runs Claude Code in a Docker container (Linux)


# License

Apache License, Version 2.0

SandVault Copyright © 2026 Patrick Wyatt

See [LICENSE.md](LICENSE.md) for details.


# Contributors

We welcome contributions and bug reports.

See [CONTRIBUTORS.md](CONTRIBUTORS.md) for the list of contributors to this project.


# Thanks to

This project builds on the great works of other open-source authors:

- [Claude](https://www.anthropic.com/claude) - AI coding assistant
- [Codex](https://openai.com/codex/) - AI coding assistant
- [CMux](https://github.com/manaflow-ai/cmux) - an awesome terminal
- [Ghostty](https://ghostty.org) - an awesome terminal & terminal library
- [Homebrew](https://brew.sh): 🍺 The missing package manager for macOS (or Linux)
- [Shellcheck](https://www.shellcheck.net): finds bugs in your shell scripts
- [uv](https://docs.astral.sh/uv/): An extremely fast Python package and project manager, written in Rust

... as well as GNU, BSD, Linux, curl, Git, Sqlite, Node, Python, netcat, jq, and more. "We stand upon the shoulders of giants."

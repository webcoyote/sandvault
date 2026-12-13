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

- **AI integration** - Claude, Codex, Gemini, OpenCode, Pi, Muse, Antigravity, and [Herdr](https://herdr.dev) agent multiplexer
- **Web automation** - sandboxed Chrome, Lightpanda and Moli browsers
- **iOS simulation** - develop and test iOS apps inside the sandbox
- **Fast context switching** - No VM or container overhead; instant user switching
- **Defense in depth** - Built on macOS limited user account + Apple's `sandbox-exec`


## Quick Links

1. Run [Browser Automation](#a-browser-in-the-sandbox) from within the sandbox that can be used for testing web interactions.
1. Run [iOS Simulator Automation](#an-ios-simulator) from within the sandbox that can be used for iOS app testing.
1. To run `xcodebuild` or `swift` see [Sandboxing xcodebuild and swift](#Sandboxing-xcodebuild-and-swift) for details.
1. It's not possible to run GUI applications from within the sandbox; see [Running GUI Applications](#Running-GUI-Applications) for details.


# Sandvault 2 (`sv2`)

Sandvault 2 (`sv2`) is a rewrite of sandvault (`sv`), and supports many new features.

> [!NOTE]
> `sv` is still installed alongside `sv2` (see [README-SV1.md](README-SV1.md)), but new sandboxes should use `sv2`, and `sv2 migrate` moves an existing `sv` sandbox over.

New `sv2` capabilities:

- **Profiles** Keep work, personal and experimental projects separate in their own sandboxes: each profile is its own macOS account, home directory and workspace (`sv2 profile add`).
- **Policies** Each profile may have a different policy that defines its
  file, device, and network permissions and restrictions. Start from the built-in policy and add what you need (`sv2 policy new`).
- **Add new AI agents** An agent is a small definition file, so you can add your own agents without changing any code (`sv2 agent new`).
- **Sandboxed browsers** `sv2` supports four sandboxed browser configurations, and you can add your own with no code changes (`sv2 browser new`).
- **Configuration doctor** Find sandbox problems and how to fix them (`sv2 doctor`).
- **Supports non-administrative users** You can grant the ability to create sandboxes to users who don't have `sudo`.
- **Migration to/from `sv`** Migrate your existing `sv` sandbox to `sv2` (`sv2 migrate`). Moving back to `sv` is also supported.

## Install

You need a Mac with Apple silicon (arm64).

```bash
brew install sandvault      # installs sv and sv2
sv2 install                 # asks for your password, once
```


## Quick start

```bash
# Run claude AI agent. Also: codex, agy, pi, muse, herdr, opencode, gemini
sv2 claude

# Pass arguments to the agent
sv2 claude --model Fable

# Pipe stdin to the agent
SOME-COMMAND | sv2 claude

# Run a shell
sv2 shell                   # create a shell in the default sandbox
sv2 shell ls -la            # one command, then back
echo pwd | sv2 shell        # send commands via stdin

# Run with sandboxed browser
sv2 --browser=chrome claude
sv2 -b=lightpanda claude

# Run with a sandboxed iOS simulator
sv2 --ios claude
```

Read the [documentation](https://sandvault.codeofhonor.com/docs) for additional capabilities and features.

## Policies: what a profile's sandbox allows

Each profile has a policy: the rules its sandbox is given. A new profile
has `sv2/default`, which is what every sandbox had before policies: it
reads every file but other homes, `/Volumes` and the keychains in
`/Library/Keychains`; it writes its home, its workspace and the temporary
directories; and it has the network, but not this Mac's SSH port.

A policy is built of components, and a component is a piece of a policy,
not one by itself: `sv2/default` includes `sv2/component/core`,
`sv2/component/basic-read`, `sv2/component/network` and others. Each name
says whose it is and what it is:

| | Policy | Component |
|---|---|---|
| sv2's | `sv2/NAME` | `sv2/component/NAME` |
| Yours | `NAME` | `component/NAME` |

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
sv2 policy rename OLD NEW               # yours only, and not while in use
sv2 policy remove REF                   # yours only, not while in use; written in full
```

For example, to let a sandbox read a directory of yours:

```scheme
;; ~/.config/sandvault2/policies/reference.sb
(include "sv2/default")
(include "component/papers")

;; ~/.config/sandvault2/components/papers.sb
(allow file-read* (subpath "/Users/you/reference"))
```

- **A file holds three forms**: `(include "REF")`, `(allow ...)` and
  `(deny ...)`, with `;` comments. Later rules win over earlier ones of
  the same operation. The filters are `literal`, `subpath`, `prefix`,
  `global-name`, `global-name-prefix`, `remote` and `local`. A path is
  absolute, or starts with `$HOME` or `$WORKSPACE`, the sandbox's own.
  Anything else of the `sandbox-exec` language is refused (why, and the
  full rules: [Policies](docs/sv2/policies.md)).
- **`sv2 policy new NAME` asks** on a terminal, a section a screen (Esc
  goes back): network, Chromium, Chrome and the iOS simulator (a
  checklist), folders of yours to read, and to read and write; then a
  review before anything is written. The file it writes lists
  `sv2/default`'s components with your answers applied, and records the
  answers at its top; `sv2 policy new NAME --again` writes it again from
  the `sv2/default` of a newer sv2. Edit the answers in the file, or answer
  again; once you edit the rules by hand, `--again` refuses, and the file
  is yours to keep up to date. Without a terminal, `new` writes a template.
- **A profile cannot have a component.** `profile set` refuses one: by
  itself it could not even start a program.
- **Some denies no policy can undo**: this Mac's SSH ports, the keychains
  in `/Library/Keychains`, raw disks and packet-capture devices (`/dev/bpf*`),
  and four services that mount disks or drive the Finder. For that reason an allow may not name an operation
  narrower than those (`file-read-data`: write `file-read*`).
- **A rule that does nothing is refused.** Some rules parse and load and do
  not do what they seem to: a deny written before the include that allows
  what it denies never applies (the last rule that matches wins), and
  `(deny network*)` after `sv2/default` does not close the network (the
  narrower `network-outbound` it allows wins; leave out
  `sv2/component/network` instead). `sv2 policy check`, `policy edit` and
  `profile set` name the rule, its file and line, and what to do. To keep
  such a rule as it is, write `;; sv2-accept: never-applies` (or
  `does-not-undo`) on the line above it. A rule of yours that overrides one
  of sv2's is said as a note, and nothing is refused.
- **A policy applies when it is set, not when its file is saved.** After
  `sv2 policy edit`, run the `sv2 profile set` command it prints. `sv2 run`
  and `sv2 doctor` say when a profile's policy file has changed since.
- **Only sessions started afterwards** have a new policy. A process that is
  running keeps the rules it started with, and a tmux server outlives its
  session: `sv2 profile set` lists what still runs and offers to end it.
- **sv2's follow sv2.** A profile on `sv2/default` gets the new one at each
  `sv2 install`. `sv2 policy new NAME --from sv2/default` writes
  `(include "sv2/default")`, not a copy of its rules, so yours follows
  too. sv2's cannot be edited.
- **`--ios`** needs a policy that includes `sv2/component/ios`;
  `sv2/default` does.


## Your configuration in the sandbox

Put the files you want in every sandbox home (`.zshrc`, `.gitconfig`,
a `bin` directory) into:

```
~/.config/sandvault2/home/
```

They are copied into a profile's sandbox home when you next run `sv2` in
that profile, and again whenever the directory has changed. `sv2` says so
when it copies, and `sv2 doctor` shows which profiles are up to date.

- Symbolic links are followed: a link to a file kept elsewhere arrives as
  the file.
- A file of the same name in the sandbox home is replaced. Nothing is ever
  deleted there: a file you take out of the directory stays in the sandbox
  homes it was copied to.
- A change made inside the sandbox to a copied file lasts until your own
  copy changes.
- **Do not put secrets there.** Every sandbox of yours gets what is in it.
- Paths in those files that point into your own home will not work in the
  sandbox, which cannot read it. A `.gitconfig` that names a hooks
  directory is one example: keep the hooks in the directory too, and name
  them by their place in the sandbox home.
- `sv2` puts `~/.local/bin`, `~/bin` and Homebrew ahead of the system's
  directories in `PATH` after your startup files have run, so a `.zprofile`
  of yours cannot undo it. `.zprofile` runs once a session, and what it
  exports reaches the agent and the shell. Aliases and functions defined
  in it do not reach an interactive `sv2 shell`, which is not a login shell
  (so that macOS does not reorder `PATH` again): define those in `.zshrc`.


### Files for the workspace

Files you want at the top of every profile's workspace
(`/Users/sandvault/$USER/PROFILE`), such as an `AGENTS.md` or a `.claude`
directory, go into:

```
~/.config/sandvault2/root/
```

They are copied the same way, and under the same rules, as
`~/.config/sandvault2/home`: when `sv2` next runs in a profile and again
whenever the directory has changed, links followed, files of the same name
replaced, nothing deleted. The sandbox account does the copying, so the
copies belong to it, and every sandbox of yours gets what is in it.
`SV_NO_SYNC` turns off both copies.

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
session fail, for those programs. `sv2 herdr` does this always, so herdr's
mouse selections reach your clipboard.

A program in a session can also set your clipboard with the escape sequence
OSC 52, if your terminal allows it; sv2 cannot stop that. Set your terminal
to refuse or ask for OSC 52, and never to allow clipboard reads. See
[The clipboard](sv2/clipboard.md).

## Git and GitHub from a sandbox

A sandbox has none of your credentials. Two commands give it some:

```bash
sv2 deploy-key OWNER/REPO           # a key for one repository, read-only
sv2 deploy-key OWNER/REPO --write   # the same, with push
sv2 gh-token                        # a read-only token for gh
sv2 gh-token url [OWNER/REPO]       # print the form for one repository's token
```

`deploy-key` makes the key inside the sandbox and prints the command that
adds its public half to the repository; you run that yourself. See
[Git and GitHub](docs/sv2/git-and-github.md).

`gh-token url` prints one line, the address of GitHub's form for a
read-only token, and does nothing else: it needs no profile and no sudo, so
an agent can run it in a session and hand you the link. With no repository
it uses the one the current directory was cloned from. Open the link on the
host, choose **Only select repositories**, pick the repository it names,
and generate the token; then `sv2 gh-token` installs it. GitHub lets you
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

```bash
sv2 -b=lightpanda claude    # Lightpanda
sv2 -b=moli claude          # Moli
sv2 -b=moli-lite claude     # Moli without layout: no screenshots
sv2 -b=chrome claude        # Chrome, headless
```

The browser runs inside the sandbox, as the sandbox account, for as long as
the session does. A page it loads reaches what the agent reaches and nothing
else. The session finds it at `$SV_BROWSER_ENDPOINT`
(`http://127.0.0.1:PORT`), which Playwright's `connectOverCDP` and
Puppeteer's `connect` take. It has a temporary directory of the session's
own for its profile, cookies and caches, which is removed when the session
ends.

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
- `[install.guest]`: a script run in the sandbox before every session with
  the browser, which returns at once when there is nothing to do (Moli's
  curl, Chrome's headless shell).
- `[run]`: `start`, a script that runs in the sandbox and `exec`s the
  browser, listening on 127.0.0.1 on a port of its choosing, with `TMPDIR`
  the session's own; `ready`, what the browser writes to its log when it
  listens, `{port}` standing for the port; and `told`, a line for the
  agent.

Both scripts get the program of the host's install, or nothing, as `$1`.
`sv2` refuses a definition kept where a sandbox could change it.


## An iOS simulator

```bash
sv2 --ios claude
```

The session gets an iOS simulator of its own, running **inside the
sandbox account**, without a window. The agent drives it with
`xcrun simctl` and `iosef`, like any other tool. Nothing of it runs as you.

`sv2` creates the simulator when the session starts (the newest iPhone of
the newest iOS runtime), names it in `$SV_IOS_SIMULATOR_UDID`, and shuts it
down and deletes it when the session ends. It boots while the session is
already running, in 30 to 90 seconds.

### What `--ios` grants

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
- **Only a session started with `--ios`.** Without the option the
  simulator's services are closed to a session, and `xcrun simctl` fails.
- An iOS app in a simulator is not confined the way it is on a phone: it is
  an ordinary process of whoever runs the simulator. That is why the
  simulator runs in the sandbox account and not in yours.

### Using it

You need Xcode with an iOS simulator runtime. `iosef`, which taps and reads
the screen, is installed in the sandbox home with `uv tool install iosef`
the first time (`uv` comes from Homebrew, and `sv2` installs it when it is
missing).

An agent whose definition has a `system_prompt` (claude, pi, muse) is told
how to use the simulator. For the others, and for you in `sv2 --ios shell`:

```bash
xcrun simctl bootstatus "$SV_IOS_SIMULATOR_UDID" -b        # wait for the boot
xcrun simctl install "$SV_IOS_SIMULATOR_UDID" build/My.app
xcrun simctl launch "$SV_IOS_SIMULATOR_UDID" com.example.my
iosef describe --device "$SV_IOS_SIMULATOR_UDID"           # what is on the screen
iosef tap --device "$SV_IOS_SIMULATOR_UDID" --name "Sign In"
xcrun simctl io "$SV_IOS_SIMULATOR_UDID" screenshot screen.png
```

- There is no window to watch. A screenshot saved in the workspace is how
  you see the screen.
- A simulator takes about 2 GB in the sandbox home while it exists, and a
  few hundred processes while it runs.
- `iosef view` does not work without a window; `simctl io ... screenshot`
  does.
- If a session is killed before its simulator is deleted, the next
  `sv2 --ios` in that profile deletes it.


## Your own agent

```bash
sv2 agent list                      # every agent: built-in, yours or a dev copy, and what it is
sv2 agent describe claude           # what it is, and its homepage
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


## Migrating from `sv` to `sv2` (and back)

`sv2 migrate` moves a sandvault 1 (`sv`) workspace into an `sv2` profile. It's also straightforward to migrate back from `sv2` to `sv`; see [Migrating from `sv`](docs/sv2/migrating-from-sv.md) for details for both.


## Troubleshooting

### Discover what's wrong

```bash
sv2 doctor
```

### Repair file permissions

```bash
sv2 repair PATH
```

## Uninstall

```bash
# Remove sandbox profiles one by one:
sv2 profile list            # get a list of the sandbox profiles by name
sv2 profile remove NAME     # remove "NAME" profile but keep its files

# Or remove them all at once
sv2 uninstall --all-profiles

# Remove sandvault application
sv2 uninstall               # Uninstall sandvault applications
brew uninstall sandvault    # Remove applications from your computer
```

## Security Model

SandVault has limited access to your computer:

- Cannot access your home directory
- Runs with standard user privileges
- Cannot modify system files
- Has no access to mounted drives

```
- writable:  /Users/sandvault/$USER/PROFILE -- the profile's workspace; only you & sv2-$USER-PROFILE
- writable:  /Users/sv2-$USER-PROFILE       -- the sandbox account's home directory
- readable:  /usr, /bin, /etc, /opt         -- system directories
- no access: /Users/*                       -- other user directories

- writable:  /tmp, /var/folders, /dev       -- temporary directories and devices
- no access: /Volumes/*                     -- mounted/remote/network drives (the main disk stays readable)
- no access: /dev/disk*, /dev/bpf*          -- raw disks and packet capture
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

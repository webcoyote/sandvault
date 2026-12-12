# sandvault2 (`sv2`)

`sv2` runs AI agents in a separate, sandboxed macOS user account. It is the
rewrite of sandvault (`sv`, described in [README.md](README.md)) in Rust.

**Status: pre-release.** `sv2` ships in the `sandvault` Homebrew package
next to `sv`, for trying out; expect changes, including ones that need
`sv2 install` again. `sv` remains the released tool. `sv` and `sv2` can be
installed side by side; they share nothing. The design, and what is and is
not finished, is in [docs/SANDVAULT2.md](docs/SANDVAULT2.md).


## What is different from `sv`

- **No password after the install.** `sudo` is needed to install, to
  uninstall, and to allow or deny a user. Creating, entering and removing
  sandboxes needs none, and works for users who are not administrators.
- **Profiles.** Each profile is a sandbox of its own: its own macOS account,
  home directory and workspace.
- **`sv2` does not perform work inside the sandbox's directories.** Neither `sv2`
  nor its root helper reads, writes or runs tools in a workspace or a sandbox
  home; the sandbox account does that itself. Most of the ways out of the
  `sv` sandbox that were found and fixed were of that kind.
- **The sandbox-exec ("seatbelt-exec") configuration is "default deny" to
  minimize attack surface.
- **Agents are definitions, not code.** An AI agent is added with a small file,
  without changing `sv2`.
- **Removed:** SSH mode, `sv-clone` and the `/sv` skill, the agentsview
  setup, nested `sv`, and `SANDVAULT_ARGS`. See "Features removed" in the
  design document for what replaces each.


## Install

You need a Mac with Apple silicon.

```bash
brew install sandvault            # installs sv and sv2
sv2 install                       # asks for your password, once
```

`install` copies the helper to `/Library/PrivilegedHelperTools`, writes a
sudoers file that lets members of the `sv2-users` group call it, adds you to
that group, and keeps sandbox accounts from logging in over SSH.

To let another user of the Mac have sandboxes: `sv2 user allow USER`.

### Upgrade

```bash
brew upgrade sandvault
```

Most upgrades need nothing more. When one changes the helper or a file it
installed, `sv2` refuses to start a session, names what is out of date, and
says to run `sv2 install` again, which brings everything up to date
(including each profile's sandbox file) and asks for your password.

### Tab completion

`sv2 completions zsh|bash|fish` prints a script that completes commands,
agents, browsers, profiles and policies. Install it once; it asks `sv2` at
each TAB, so it keeps up with new profiles, policies and upgrades.

```bash
source <(sv2 completions zsh)     # zsh: in ~/.zshrc, after compinit
eval "$(sv2 completions bash)"    # bash: in ~/.bashrc
sv2 completions fish > ~/.config/fish/completions/sv2.fish
```

Nothing is completed after the agent's name: those words are the agent's.

### Build from source

You need Rust ([rustup.rs](https://rustup.rs); `scripts/setup` installs it).

```bash
scripts/build                     # builds sv2/target/release/sv2 and sv2-helper
sv2/target/release/sv2 install    # asks for your password
```

Run `install` again after you build a newer `sv2` when it says the installed
helper is out of date.

A build from a checkout does not find the agent and browser definitions on
its own if the checkout is somewhere a sandbox can write (such as
`/Users/Shared`). `scripts/sv2-dev-copy-definitions add` copies them to
`~/.config/sandvault2/agents` and `.../browsers`, and
`scripts/sv2-dev-copy-definitions remove` takes them out again.


## Use

```bash
sv2 shell                         # a shell in the default sandbox
sv2 claude                        # an agent; installed with Homebrew if missing
sv2 --native claude               # the agent's own install, in the sandbox home
sv2 -p work claude                # in the profile "work"
sv2 -b=lightpanda claude          # with a headless browser in the sandbox
sv2 --ios claude                  # with an iOS simulator in the sandbox
sv2 shell ls -la                  # one command, then back
sv2 agy                           # Google's Antigravity CLI (Gemini 4 Neon)
sv2 herdr                         # many agents in one terminal; reattaches
```

herdr's server, and every pane in it, outlives the `sv2` that started it,
inside the sandbox. So it refuses a browser (`-b`) and `--ios`: the
browser and the simulator stop with the session, and the panes would keep
their names.

`sv2 --help` shows how to run an agent and the commands used most.
`sv2 help all` lists every command and option, `sv2 help examples` shows
examples, and `sv2 help COMMAND` (or `sv2 COMMAND --help`) explains one
command. Names can be shortened: `sv2 s` is `sv2 shell`, and
`sv2 help ex` is `sv2 help examples`.

- The first run creates the `default` profile. Others are made with
  `sv2 profile add NAME`, listed with `sv2 profile list`, and removed with
  `sv2 profile remove NAME`. Each has a policy, the rules of its sandbox:
  see "Policies" below.
- A session starts in the profile's workspace,
  `/Users/sandvault/YOU/PROFILE`, or in your current directory if that is
  inside it. You and the sandbox can both read and write everything there.
  It is the place to put what the agent should work on.
- The sandbox account is `sv2-YOU-PROFILE`, with its home in `/Users`.
- Options (`-p`, `--native`, `-b`, `--ios`) come before
  the agent's name. Everything after it goes to the agent unchanged, so
  `sv2 claude --help` is Claude Code's help; `sv2 help claude` is sv2's.
  `-p=work` and `-p work` are the same.
- Input piped into `sv2` reaches the agent: `git diff | sv2 claude -p "review"`,
  or `sv2 shell < setup.sh` to run a host script in the sandbox.
- Color is used on a terminal only. `--color=always`, `--color=never` or
  `--color=auto` before the command changes that; so do `NO_COLOR=1`
  (no color) and `CLICOLOR_FORCE=1` (color in a pipe too) in the environment.


## What a sandbox can and cannot do

- It can write in its workspace, its own home and the temporary
  directories, and nowhere else.
- It cannot read your home directory.
- It has the network, unrestricted but for this Mac's own SSH port: 22, and
  another one if `/etc/services` or sshd's configuration names it. An agent
  that is talked into it can send anything it can read to anywhere.
- It can connect to every other port of this Mac, because its own servers
  are there. A service of yours that listens on this Mac and asks for no
  password is open to it.
- It cannot connect to this Mac's SSH port, and sshd refuses a login as a
  sandbox account from anywhere. It cannot use your pasteboard.
- It runs on a terminal of its own, so it cannot type into yours.

The sandbox is a separate account under a `sandbox-exec` profile. It is not
a virtual machine. One way around the profile is known and not yet closed:
see open item 7, "launchd as a route around the profile", in the design
document.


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
  full rules: [docs/SANDVAULT2-POLICIES.md](docs/SANDVAULT2-POLICIES.md)).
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

`sv` sets the same four, and keeps `SHARED_WORKSPACE` beside
`SV_WORKSPACE`.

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
[docs/SANDVAULT2-CLIPBOARD.md](docs/SANDVAULT2-CLIPBOARD.md).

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
[docs/DEPLOY-KEYS.md](docs/DEPLOY-KEYS.md).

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

`-b=NAME` and `--browser=NAME` are the same. The name always follows `=`
(`-b chrome` is an error), so that a bare `-b` can one day mean a default
browser.
`sv2 browser list` and `sv2 help all` list the browsers there are.

The browser runs inside the sandbox, as the sandbox account, for as long as
the session does. A page it loads reaches what the agent reaches and nothing
else. The session finds it at `$SV_BROWSER_ENDPOINT`
(`http://127.0.0.1:PORT`), which Playwright's `connectOverCDP` and
Puppeteer's `connect` take. It has a temporary directory of the session's
own for its profile, cookies and caches, which is removed when the session
ends.

An agent whose definition has a `system_prompt` (claude, pi, muse) is told
in its system prompt that the browser is there and how to attach to it.
Others are not; `sv2` says which when the session starts.

Lightpanda is installed with Homebrew when it is missing
(`lightpanda-io/browser/lightpanda`, Apple silicon only).

[Moli](https://github.com/lexmount/moli) is not in Homebrew, and nothing of
it is installed on your Mac. The first `-b=moli` in a profile installs it in
the sandbox home, as the sandbox account, with its makers' installer
(`curl -fsSL https://github.com/lexmount/moli/releases/latest/download/moli-installer.sh | sh`,
into `~/.local/bin/moli`). Later sessions use what is there; to update it,
run that command again in a session.

`-b=moli` starts Moli with `--layout`, which screenshots and real element
geometry need. `-b=moli-lite` is the same program without it: less work
per page, and a screenshot fails with "renderer layout is disabled". Both
use the one install in the sandbox home.

`-b=chrome` starts one of two programs:

- **Playwright's headless shell** of Chromium. The first `-b=chrome` in a
  profile installs it in the sandbox home with
  `npx playwright install --only-shell chromium` (about ten seconds). `npx` comes with node, which `sv2` installs with
  Homebrew when it is missing. Later sessions use what is there.

- **Google Chrome** from `/Applications`, when that install is not possible
  or fails. It has a limit in a sandbox: **it ends when one of its windows closes.** It opens real windows
  even when headless, and a sandbox account has no screen. Opening pages,
  navigating, and closing a tab of the first window are fine. Closing the
  last page of a browser context, or the context, ends the browser for the
  rest of the session. `sv2` says so when it starts this one.

Also:

- **Attach, do not launch.** A tool that starts Google Chrome itself
  (Playwright's `launch` with `channel: 'chrome'`, and its MCP server by
  default) loses it at the first page. Give it the endpoint, or have it use
  Playwright's own `chromium`, which is the headless shell when headless.
- Chrome runs with `--no-sandbox`: it cannot set up its own sandbox inside
  this one. A page that breaks out of Chrome has the sandbox account's
  access, which is what the agent has already.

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


## Moving from sv

`sv2 migrate` moves a sandvault 1 workspace into an sv2 profile. Your
files are renamed into `/Users/sandvault/YOU/PROFILE`, on the same disk, and
never copied. sandvault 1 stays installed and is not changed.

1. Quit your sandvault 1 sessions. If any of its processes are still
   running, `sv2 migrate` asks to stop them (with sudo) before it moves
   anything.
2. Make the files yours: `sv --fix-permissions` (for a profile,
   `sv --profile P --fix-permissions`). An `sv` older than this release
   leaves directories its sandbox made as they are; `sv2 migrate` then
   stops before moving anything and prints the command that makes them
   yours.
3. Look first: `sv2 migrate --dry-run` lists what would move and what
   stays.
4. Move: `sv2 migrate` for sandvault 1's default workspace
   (`/Users/Shared/sv-YOU`, into the sv2 profile `default`), and
   `sv2 migrate P` for each profile P (`/Users/Shared/sv-YOU-P`). A
   sandvault 1 profile that was itself named `default` needs a name of
   its own: `sv2 migrate NAME --from /Users/Shared/sv-YOU-default`.
   `--from PATH` names a workspace somewhere else; it has to hold
   `_sandvault` or `SANDVAULT-README.md`, as every sandvault 1 workspace
   does, so that a wrong path moves nothing.
5. For each repository that used a sandvault 1 deploy key, make a new one
   with the command `sv2 migrate` prints: `sv2 deploy-key OWNER/REPO`
   (with `--write` if it should push).

What `sv2 migrate` does:

- It prints one line for each step (move, repair, fix the repositories,
  copy settings) with what it did, shows progress while it works, and ends
  with a numbered list of anything that needs you, each with an example
  and the command to run. Every detail (each entry moved, skipped,
  repaired or copied) goes to a log it names last:
  `~/.local/state/sandvault2/logs/migrate-PROFILE-DATE-TIME.log`.
  `--dry-run` prints what a real run would do, and what to deal with first.
- It creates the sv2 profile when there is none.
- It moves each entry at the top of the workspace. A name the sv2
  workspace already has is skipped and listed, never replaced. Run it
  again after a stop halfway and it goes on; after a run that finished it
  moves nothing.
- It gives what it moved the access `sv2 repair` gives, and lists what it
  could not repair with what to do. What sandvault 1's sandbox account
  still owns (sandvault 1 never handed over files with a second name) is
  made yours too: sandvault 1's ACL lets you take it, with no sudo.
- A file with a second hard link (cargo's `target/` and pnpm's
  `node_modules/` are full of them) cannot be repaired: its other name may
  be outside the workspace. In a session the sandbox gives each such name a
  file of its own, an APFS clone, which takes no extra space. A file the
  sandbox cannot read is left, and listed.
- In a session of the profile, the sandbox repairs the paths that linked
  git worktrees record (`git worktree repair`), and removes a
  `core.sshCommand` that `sv-clone` set to a key in `_sandvault`.
- It copies sandvault 1's `user/` into `~/.config/sandvault2/home`, for
  the default workspace only: sv2 has one such directory for every
  profile. For another profile it lists how that profile's `user/` differs,
  and copies nothing. It copies only files and directories: no symbolic
  links, no file with a second hard link, and no `.git` (which would make
  every sandbox home a work tree of that repository). It replaces nothing
  that is there already. sandvault 1's sandbox could write `user/`, so look
  over what was copied before your next session: every profile gets it.

What does not carry over:

- **Agent logins.** They are in the Keychain of sandvault 1's account.
  Log in again in a session.
- **Deploy keys.** sandvault 1's stay in `_sandvault`; make new ones (step 5).
- **The sandvault 1 sandbox home** (`/Users/sandvault-YOU`), with the
  agents' settings and memory in it.
- **What stays in the sandvault 1 workspace:** `_sandvault`,
  `SANDVAULT-README.md`, `user`, `_tests`, and directories named like
  `tmp.AbCdE12345`.
- **Other absolute paths.** Anything else that recorded the old path
  breaks: Python virtual environments (make them again), direnv's list of
  allowed `.envrc` files (`direnv allow` again), and the project memory of
  agents, which some keep by path.

### And back

1. `sv2 profile remove P`. It keeps a workspace with files in it, and makes
   them yours.
2. Move the entries back: `mv /Users/sandvault/YOU/P/* /Users/Shared/sv-YOU-P/`
   (`/Users/Shared/sv-YOU` for sv2's `default`), and the same for names
   that start with a dot.
3. `sv --fix-permissions` (or `sv --profile P --fix-permissions`) gives
   them sandvault 1's owner and access again.
4. Worktree paths are wrong again: run `git worktree repair` in each
   repository with linked worktrees, in an `sv` session. Repositories that
   need a deploy key need one from `sv-clone` again.


## When something is wrong

```bash
sv2 doctor
```

It changes nothing and needs no password. Each line starts with `✓` (fine),
`·` (worth knowing) or `✗` (a problem), and a problem says what to run. A
note or a problem has a blank line after it. Where `✓` cannot show, the
marks are `+`, `-` and `x`. Color follows `--color` and `NO_COLOR`.

A line from `sv2` that starts with `Error:` is why a command stopped; one
that starts with `Warning:` is a problem it went on after. Other lines
start with `sv2:` and only inform.

**"would like to administer your computer".** When `sv2` removes a profile,
macOS may ask whether your terminal may administer your computer. Answer
"Allow". If nobody answers within a minute, `sv2` gives up and says so; run
the command again. If it was refused once, macOS does not ask again until
you run:

```bash
tccutil reset SystemPolicySysAdminFiles
```

**Files in the workspace that you or the sandbox cannot use.** Files moved
into a workspace from elsewhere lack the permissions that files created
there get, and so do files an agent moves in from its own home.
`sv2 repair PATH` puts them right. It prints how many entries it checked
and repaired. When it has to skip some, it lists the reasons, each with how
many, where most of them are, an example and what to do, and lists every
one in a log that it names:
`~/.local/state/sandvault2/logs/repair-PROFILE-DATE-TIME.log`. A file with
a second hard link is never changed (its other name may be outside the
workspace); one that you and the sandbox can both read already is only
counted and logged, as builds and package managers make many of them.

**An error message ends in two odd words in brackets**, such as
`(loitering pelican)`. They identify the place in the code that raised the
error. Include them in a bug report.


## Troubleshooting

### git cannot reach a repository after `sv2 deploy-key`

See [docs/DEPLOY-KEYS.md](docs/DEPLOY-KEYS.md): how a deploy key is chosen for
each repository in an sv2 sandbox, what is stored where, and a table of
symptoms and causes.


## Uninstall

```bash
sv2 profile remove NAME           # for each profile; keeps a workspace with files in it
sv2 uninstall                     # asks for your password
brew uninstall sandvault          # if installed with Homebrew
```

Run `sv2 uninstall` before `brew uninstall`: the helper, the sudoers file
and the accounts are outside the Homebrew prefix, and removing them needs
`sv2`.

`sv2 uninstall` refuses while profiles exist and names them.
`sv2 uninstall --all-profiles` removes every profile of every user as well.
Workspaces with files in them stay in `/Users/sandvault`, and `uninstall`
names them; empty ones are removed. While any stays, so does the hidden
account `sandvault` that `install` creates: it keeps anybody else from being
given that folder as a home folder. Empty the workspaces and run
`sv2 uninstall` again to remove both.


## Not there yet

A narrower reading of files (`sv2/component/read-system`), and the
built-in policies `sv2/strict` and `sv2/offline` that use it and leave out
the network. The list, with what has
and has not been verified, is under "Remaining work" in
[docs/SANDVAULT2.md](docs/SANDVAULT2.md).

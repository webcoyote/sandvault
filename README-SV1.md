<a href="https://sandvault.codeofhonor.com"><img src="https://www.codeofhonor.com/images/projects/sandvault.webp" alt="SandVault" height="120" align="left"></a>

<h3 align="center">Sandvault: native macOS sandbox for AI agents without a VM</h3>
<p align="center">Let AI agents work without permission prompts, while your files, keys, and passwords stay out of reach.</p>

<p align="center">
  <a href="https://sandvault.codeofhonor.com">Website</a>
  ·
  <a href="https://sandvault.codeofhonor.com/docs/sv">Documentation</a>
  ·
  <a href="https://sandvault.codeofhonor.com/security">Security</a>
</p>

<br clear="left">

> [!IMPORTANT]
> This documents `sv` (sandvault 1), which gets security fixes. On a Mac with Apple silicon, use Sandvault 2 (`sv2`) instead; see [README.md](README.md). `sv2 profile migrate` moves an `sv` sandbox to `sv2`. On an Intel Mac, keep using `sv`.

- **AI integrations** - Claude, Codex, Gemini, OpenCode, Pi, Muse, and [Herdr](https://herdr.dev) agent multiplexer
- **Web automation** - sandboxed Chrome and Lightpanda browsers
- **iOS simulation** - develop and test iOS apps inside the sandbox
- **Fast context switching** - No VM or container overhead; instant user switching
- **Defense in depth** - Built on macOS limited user account + Apple's `sandbox-exec`


## Quick Links

1. Run [Browser Automation](#Browser-Automation) from within the sandbox that can be used for testing web interactions.
1. Run [iOS Simulator Automation](#iOS-Simulator-Automation) from within the sandbox that can be used for iOS app testing.
1. To run `xcodebuild` or `swift` see [Sandboxing xcodebuild and swift](#Sandboxing-xcodebuild-and-swift) for details.
1. To run other sandboxed applications inside sandvault, use the `-x` option. See [Sandboxing other apps](#Sandboxing-other-apps) for details.
1. It's not possible to run GUI applications from within the sandbox; see [Running GUI Applications](#Running-GUI-Applications) for details.


## Security Model

SandVault has limited access to your computer:

- Cannot access your home directory
- Runs with standard user privileges
- Cannot modify system files
- Has no access to mounted drives

```
- writable:  /Users/Shared/sv-$USER         -- only accessible by you & sandvault-$USER
- writable:  /Users/sandvault-$USER         -- sandvault's home directory
- readable:  /usr, /bin, /etc, /opt         -- system directories
- no access: /Users/*                       -- other user directories

- writable:  /tmp, /var/folders, /dev       -- temporary directories and devices
- no access: /Volumes/*                     -- mounted/remote/network drives (the main disk stays readable)
- no access: /dev/disk*, /dev/bpf*          -- raw disks and packet capture
- no access: /Library/Keychains            -- system keychains, except System.keychain
```


## Installation

Install via Homebrew:

```bash
brew install sandvault
```

The package also has `sv2`, sandvault 2 (a rewrite in Rust) for Apple
silicon Macs. It is separate from `sv`; see [README.md](README.md).

Install via git:

```bash
# Clone the repository
  git clone https://github.com/webcoyote/sandvault

# Option 1: add the sandvault directory to your path
  export PATH="$PATH:/path/to/where/you/cloned/sandvault"

# Option 2: add to your shell configuration for easy access
  echo >> ~/.zshrc  'alias sv="/path/to/where/you/cloned/sandvault/sv"'
  echo >> ~/.bashrc 'alias sv="/path/to/where/you/cloned/sandvault/sv"'
```


## Quick Start

```bash
# Run Claude Code in the sandbox
# shortcut: sv cl
  sv claude

# Run OpenAI Codex in the sandbox
# shortcut: sv co
  sv codex

# Run OpenCode in the sandbox
# shortcut: sv o
  sv opencode

# Run Google Gemini in the sandbox
# shortcut: sv g
  sv gemini

# Run pi in the sandbox
# shortcut: sv p
  sv pi

# Run Muse Code in the sandbox
# shortcut: sv m
  sv muse

# Run herdr (many agents, one terminal) in the sandbox
# shortcut: sv hd
  sv herdr

# Run command shell in the sandbox
# shortcut: sv s
  sv shell
```


## Connect via SSH

The default mode for sandvault runs commands as a limited user (basically `sudo launchctl asuser <uid> sudo -u sandvault-$USER COMMAND`, so the session runs in the sandbox user's own macOS login context, not yours). Sandvault also configures the limited sandvault account so that you can run commands via SSH (`ssh sandvault-$USER@127.0.0.1`), and everything works the same. Use the `-s` or `--ssh` option to use SSH mode with `sv`, or use `tmux` or `screen` for users so inclined.

```bash
# Run using impersonation
# sv COMMAND
  sv gemini

# Run using ssh
# sv -s/--ssh COMMAND
  sv --ssh gemini
```

To let other keys SSH into the sandvault user, drop each public key into its own file in `~/.config/codeofhonor/sandvault/authorized_keys.d/`, then run any `sv` command to apply it:

```bash
cp ~/.ssh/id_ed25519_laptop.pub ~/.config/codeofhonor/sandvault/authorized_keys.d/laptop
sv build
```

Those files are the source of truth: sandvault regenerates the sandvault user's `authorized_keys` from them plus its own key on every run, so deleting a file revokes that key on the next run. Files that are not SSH public keys are ignored with a warning, and a private key left there stops the build rather than being copied into the sandbox.


## Advanced Commands

```bash
# Run AI agent with optional arguments
# Usage:
#   sv <agent> [PATH] [-- AGENT_ARGUMENTS]
# Example:
  sv gemini -- --continue


# Run shell command in sandvault and exit
# Usage:
#  sv shell [PATH] -- [SHELL_COMMAND]
# Example:
  sv shell /Users -- pwd      # output: /Users


# Send input via stdin
# Usage:
#   <producer> | sv shell [PATH] [-- SHELL_COMMAND]
# Examples:
  echo "pwd ; exit" | sv shell /Users       # output: /Users

  echo ABC | sv shell -- tr 'A-Z' 'a-z'     # output: abc

  cat PROMPT.md | sv gemini


# Clone local/remote Git repository into /Users/Shared/sv-$USER/repos/<git-repository> and open there
# Usage:
#   sv-clone [OPTIONS] URL_OR_LOCAL_PATH [-- SV_ARGS]
# Examples:
  sv-clone https://github.com/webcoyote/sandvault.git -- codex
  sv-clone ~/src/my-app -- codex
  sv-clone https://github.com/webcoyote/sandvault.git -- shell
  sv-clone ../my-app -- shell
```

Use a full or relative path with a directory name for local clones. Everything
after `--` is passed to `sv`, so `sv-clone ~/src/my-app -- claude -- --model opus`
clones the repository and starts Claude Code there. Run `sv-clone --help` for the
full list of options, including `-k`/`-w` to provision a per-repository deploy key.

For local Git repositories, sandvault also wires remotes:

- Your local Git repository gets/updates remote `sandvault` -> `/Users/Shared/sv-$USER/repos/<git-repository>`
- **Security note:** do not run `git fetch sandvault` from the host directly.
  The sandvault remote points into the sandbox-writable workspace, so its
  config (hooks, fsmonitor, etc.) is untrusted. Instead, have the sandbox
  produce a bundle and fetch from a host-owned copy of it:
  ```bash
  # Inside sandvault:
  git bundle create /Users/Shared/sv-$USER/tmp/changes.bundle HEAD
  # On the host:
  git fetch /Users/Shared/sv-$USER/tmp/changes.bundle
  ```


## Clipboard

For security reasons, the sandbox must not be allowed direct access to the clipboard, so it cannot copy secret information it might contain, and cannot paste dangerous command prompts.

Consequently, sandvault has its own implementation of `pbcopy` and `pbpaste` which cannot read or write your clipboard.

To move text between the sandbox and your clipboard, run these on the host:

```bash
sv clipboard copy                # copy the sandbox clipboard into yours
sv clipboard paste               # copy yours into the sandbox clipboard
sv clipboard --profile work copy # copy from alternate sandvault profile
```

You can also copy from a session by selecting text in your terminal using the mouse.

Some programs copy through `pbcopy` and fall back to the terminal escape sequence OSC 52 only when `pbcopy` fails; the terminal then puts the copy on your clipboard. `sv -D` (`--pbcopy=decline`) makes `pbcopy` in the session fail, for those programs. `sv herdr` does this always, so herdr's mouse selections reach your clipboard. Any program in a session can write OSC 52 itself, with or without `-D`: whether that reaches your clipboard is your terminal's setting.

## GitHub API access (issues, PRs, CI logs)

`sv-gh-token` gives the sandbox's `gh` CLI read-only GitHub API access, so an
agent can read issues, pull requests, review comments, and failed CI logs:

```bash
sv-gh-token                 # create a token and install it in the sandbox
sv-gh-token status          # show the sandbox's gh auth status
sv-gh-token logout          # remove it (revoke it on GitHub too)
sv-gh-token --profile work  # install into a profile's sandbox
```

It opens GitHub's fine-grained token form pre-filled with read-only `issues`,
`pull_requests`, `contents`, `actions`, `statuses`, and
`vulnerability_alerts` (Dependabot alerts) permissions (90-day expiry;
`--days N` to change). You choose which repositories the token can reach. Paste the token at the hidden prompt, or pipe it in
(`pbpaste | sv-gh-token`). Classic tokens are refused: their `repo` scope
grants write access to every repository you can reach.

The token is stored by the sandbox user's own `gh`
(`~/.config/gh/hosts.yml` in the sandbox home). Git keeps using the SSH
deploy keys from `sv-clone -k`. Issue and PR text is untrusted input to the
agent, so anything the token can read, a prompt-injected agent can send
elsewhere. Prefer "Only select repositories", and never grant write
permissions.

From a sandbox or a host tool, print a 30-day PAT request for a repository:

```bash
sv-gh-token --days 30 url Homebrew/brew
```

This prints one URL and exits without prompting. Open it on the host,
choose **Only select repositories**, select the named repository and
generate the token. GitHub prefills the owner, expiry and read permissions.
The description names the intended repository. GitHub lets you edit the
grant, so the URL cannot verify the settings of a resulting PAT.
All agents using a profile share any credential installed with `login`.


## Profiles

Profiles let you run separate sandboxes with isolated credentials, SSH keys, and workspaces. Each profile gets its own macOS user account.

```bash
# Run Claude Code in the "work" profile
sv --profile work claude

# List all profiles owned by this user
sv profiles list

# Clone a repo into a profile's workspace
sv-clone --profile work https://github.com/org/repo.git

# Remove a specific profile
sv --profile work uninstall

# Remove all profiles and sweep orphan files
sv uninstall --all
```

You can also set a default profile via the `SV_PROFILE` environment variable. The `--profile` flag overrides it.

Profile names must match `[a-z0-9]{1,16}`. With no profile selected, behavior is exactly as before. `default` names the default profile, as in sv2: `sv --profile default` is plain `sv`.

Inside a session, `SV_PROFILE` is always set: the profile's name, or `default` for the default profile. `SV_HOST_USER`, `SV_WORKSPACE` (the same as `SHARED_WORKSPACE`) and `SV_SESSION_ID` are set too, under the same names sv2 uses.


## Native Install

By default, SandVault installs AI tools via Homebrew on the host side. With `--native-install` (`-N`), tools are instead installed inside the sandbox using their own installers:

- **Claude Code** — installed via `curl -fsSL https://claude.ai/install.sh | bash`
- **Codex** — installed via `npm install -g @openai/codex`
- **OpenCode** — installed via `curl -fsSL https://opencode.ai/install | bash`
- **Gemini** — installed via `npm install -g @google/gemini-cli`
- **pi** — installed via `npm install -g @earendil-works/pi-coding-agent`
- **Muse Code** — installed via `curl -fsSL https://dev.meta.ai/install.sh | bash`
- **herdr** — installed via `curl -fsSL https://herdr.dev/install.sh | sh`

Tools are installed on first run and reused on subsequent runs.

```bash
# Install and run Claude Code natively
sv --native-install claude
sv -N claude

# Works with all AI agents
sv -N codex
sv -N opencode
sv -N gemini
sv -N pi
sv -N muse
sv -N herdr
```

To make native install the default, set `SANDVAULT_ARGS`:

```bash
# Add to your shell profile (~/.zshrc, ~/.bashrc, etc.)
export SANDVAULT_ARGS="--native-install"

# Now 'sv claude' uses native install automatically
sv claude
```


## Environment Variables

Set `SANDVAULT_ARGS` to supply default arguments that are prepended to the command line:

```bash
# Add to your shell profile (~/.zshrc, ~/.bashrc, etc.)
export SANDVAULT_ARGS="--verbose --ssh"

# Now these are equivalent:
sv claude
sv --verbose --ssh claude
```

Shell quoting is supported, so arguments with spaces work:

```bash
export SANDVAULT_ARGS='shell "/Users/me/my project"'
```

Explicit command-line arguments are appended after `SANDVAULT_ARGS`, so they are processed afterwards.

On a Mac with Apple silicon, `sv` says once a month, in a terminal, that `sv2` replaces it. To hide that notice:

```bash
export SV_NO_SV2_NOTICE=1
```


## Maintenance Commands

```bash
# Build sandvault but do not run a command
  sv build
  sv b


# Rebuild sandvault, including updating all file permissions and ACLs in the shared volume
  sv build --rebuild
  sv b -r

# Fix permissions when using a restrictive umask (e.g. 077)
  sv --fix-permissions
  sv --fix-permissions build

# Uninstall sandvault (does not delete files in the shared volume)
  sv uninstall


# Misc commands
  sv --version
  sv --help
```

## Running sandvault from a non-admin user account

Setting up sandvault requires administrative permission to create a new user account, shared directories, a sudoers file, and more, so a standard user account without the ability to run sudo cannot configure sandvault.

It is possible for an administrative user to setup sandvault on behalf of a standard user account (here, `somebody`) by temporarily giving that person administrative rights, then revoking permission afterwards:

```
# assumes sandvault is already installed via `brew install sandvault`
echo 'somebody ALL=(ALL) NOPASSWD: ALL' | sudo tee /etc/sudoers.d/tmp-somebody
sudo -u somebody -i sv build
sudo rm /etc/sudoers.d/tmp-somebody
```


## `agentsview` Integration

[`agentsview`](https://www.agentsview.io) is a dashboard for AI coding agents that shows session history, search, and cost tracking. If you have agentsview installed on the host, `sv-agentsview-setup` mirrors sandbox session data so that it appears next to your host-side sessions.

```bash
# Detect agentsview, prompt to opt in, and configure
sv-agentsview-setup
```

You are prompted once, on the first run. After that, `sv-agentsview-setup` re-syncs on every run. It installs the mirror symlinks and adds the missing scan paths to `~/.agentsview/config.toml`. New agents that sandvault adds in a later release appear the next time you run the command. When a new scan path is added, the command shows a diff and asks for confirmation. If you decline, that agent is skipped permanently. Remove its key from `~/.config/codeofhonor/sandvault/agentsview-declined.keys` to enable it again.

Then run `agentsview serve`. You will see your sandvault AI sessions in the `agentsview` dashboard.


## Running many agents with herdr

[herdr](https://herdr.dev) is a terminal multiplexer for coding agents: run several agents as panes in one session, with a sidebar showing which are working, blocked or done.

```bash
sv herdr                          # start, or reattach to, herdr in the sandbox
sv herdr -- --session experiments # arguments after -- go to herdr (separate server)
```

Detach with `ctrl+b q`; the panes keep running and the next `sv herdr` reattaches.

herdr runs a background server that **outlives the `sv` command**, and every pane is a child of that server. So panes keep the sandbox and environment of the session that first started the server, not of the session that later attaches:

- `--no-sandbox` is refused with herdr: an unsandboxed first launch would leave every later pane unsandboxed too. Running `herdr` from inside `sv -x shell` is refused for the same reason.
- Browser options (`--browser`, `--lightpanda`, `--chrome`) and `--ios` are refused with herdr. Their endpoints are torn down when you detach, but the server's panes would keep the stale `SV_BROWSER_ENDPOINT` / `SV_IOS_SIMULATOR_ENDPOINT`. Run `sv --browser claude` (or another agent) in its own window instead.
- The starting directory and `-N` setting are also fixed when the server starts. Use `-- --session NAME` for a separate server.

herdr can install state-reporting hooks into other agents (`herdr integration install claude`). This is not done automatically because it edits those agents' config files; run each agent once first so its config folder exists.


## Nested sandboxes

In addition to running in a different macOS user account, sandvault also runs applications using macOS `sandbox-exec`, which further limits what resources are accessible.

Some applications, like `swift`, already run inside a sandbox. Because macOS does not support nested (i.e. recursive) sandboxes, these applications fail to run.

Read on for solutions.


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


### Sandboxing other apps

If the app you intend to run does not support disabling the use of sandbox-exec like `xcodebuild` and `swift` you can run sandvault without `sandbox-exec`:

```bash
# Disable use of sandbox-exec (app still runs as sandvault user) using -x / --no-sandbox
  sv -x           claude
  sv --no-sandbox codex
  sv --no-sandbox shell $HOME/projects/my-app -- xcodebuild ...
```

Disabling `sandbox-exec` has the following security implications:

- No protection against reading/writing removable drives (`/Volumes/...`)
- No protection against writing files with `o+w` (`0002`) file permissions

```bash
# To find all files on your computer that are "world writable" (perms: `o+w` / 0002)
# run this command from your account (not in sandvault):
  find / \
       -path "/Users/sandvault-$USER" -prune \
    -o -path "/Users/Shared/sv-$USER" -prune \
    -o -perm -o=w -print 2>/dev/null
```


## Troubleshooting

If your sandbox is misbehaving you can fix it with a rebuild or uninstall/reinstall. They're both safe and will not delete files in the shared sandbox folder.

```bash
# Force rebuild
sv --rebuild build


# Uninstall then reinstall
sv uninstall
sv build
```


### Fix the security popup

![macOS security keychain login dialog](https://webcoyote.github.io/images/shared/sandvault/security-keychain.jpg)

If you see a security popup above, it may be because files in the shared sandvault directory don't have the correct ACLs, which occurs when another user's files are copied into the sandvault shared directory (`/Users/Shared/sv-$USER`). This can be corrected by running the rebuild command `sv --rebuild build`, or adding the rebuild flag to any command, e.g. `sv -r shell`. This only needs to be done once.


### Fix permission errors from restrictive umask

If you see "Permission denied" errors when running `sv`, your shell may have a restrictive `umask` (e.g., `077` instead of the default `022`). Check with:

```bash
umask
```

SandVault detects this and warns you. To fix it for the current session, add `--fix-permissions`:

```bash
# Fix permissions (standalone or with build)
sv --fix-permissions
sv --fix-permissions build
```

If you previously installed Homebrew under a restrictive umask, you may also need to fix its directory permissions:

```bash
sudo chmod -R o+rX /opt/homebrew
```


## Custom Shell Configuration

If you're using `sandvault`, you're probably the type of person who also sets custom shell configuration files, and you'd be disappointed if you had to use default zsh while running `sv shell`. Here's how to configure your custom configuration for sandvault:

1. Ensure sandvault has been installed by running a command like `sv build`, `sv shell`, `sv claude`, etc.
2. Copy your desired configuration files (e.g. `.zshrc`, `.zprofile`, etc.) to `/Users/Shared/sv-${USER}/user/`.

Next time you run sandvault, your files will be copied to the sandvault user home directory, except the zsh startup files, which the sandbox's own zsh files source from `user/` in place:

    .zshenv → .zprofile → .zshrc
    NOTE: .zlogin and .zlogout not supported

> **Note:** Earlier versions of sandvault supported configuration files in `guest/home/user/`, which didn't work for Homebrew installations. Consequently, this is no longer supported, and you'll get an error message asking you to move `guest/home/user` to `/Users/Shared/sv-${USER}/user/`.


## Browser Automation

SandVault supports a headless browser for automation from within the sandbox. The browser runs inside the sandbox as the sandvault user, so it can only read and write the same files the sandbox can, and agents connect to it via the Chrome DevTools Protocol (CDP) over localhost. Two backends are supported: **Lightpanda** (default) and **Chrome**.

> **Chrome:** macOS does not let Chrome apply its own internal sandbox inside the
> sandvault sandbox, so Chrome is launched with `--no-sandbox`. A malicious web page
> that exploits a Chrome bug would get the sandvault user's access, the same access
> the agent already has, rather than Chrome's tighter per-page sandbox.

> **Muse Code:** `sv --browser muse` starts the browser, but muse is not told the
> endpoint exists — it is the one agent with no way to inject a system prompt. The
> `SV_BROWSER_ENDPOINT` variable below is still set in its environment, so mention
> it in your prompt or the project's `AGENTS.md` to make muse aware of it.

### Usage

```bash
# Launch with browser support (Lightpanda by default)
sv --browser claude
sv --browser shell

# Explicit backend selection
sv --lightpanda claude   # same as --browser
sv --chrome claude       # use Chrome instead of Lightpanda
```

Inside the sandbox, the `SV_BROWSER_ENDPOINT` environment variable contains the CDP endpoint URL (e.g. `http://127.0.0.1:52858`).

```javascript
// Playwright
const browser = await chromium.connectOverCDP(process.env.SV_BROWSER_ENDPOINT);

// Puppeteer
const browser = await puppeteer.connect({ browserURL: process.env.SV_BROWSER_ENDPOINT });
```

See also [`./tests/sv1/chrome/*.js`](./tests/sv1/chrome) for examples of using Playwright and Puppeteer. See [`guest/home/bin/prompts/browser.md`](./guest/home/bin/prompts/browser.md) for prompt.

### How it works

- The browser is launched headless inside the sandbox (one per sandvault session), and agents connect via `localhost`.


## iOS Simulator Automation

SandVault can expose the iOS Simulator to sandboxed AI agents for iOS app testing. The simulator runs on the host (it is a GUI app and cannot run inside the sandbox), and an HTTP bridge on localhost translates sandbox-side requests into `xcrun simctl` and [`iosef`](https://github.com/riwsky/iosef) invocations.

> **Muse Code:** `sv --ios muse` boots the simulator, but muse is not told the
> bridge exists — it is the one agent with no way to inject a system prompt. The
> `SV_IOS_SIMULATOR_ENDPOINT` variable below is still set in its environment, so
> mention it in your prompt or the project's `AGENTS.md`.

### Usage

```bash
# Launch with iOS Simulator support
sv --ios claude
sv --ios shell
```

Add `--ios-gui` to also show the Simulator.app window — useful when debugging interactively or watching an agent's actions:

```bash
sv --ios-gui shell
```

Simulator.app is left running on session exit so that other simulators (yours or other tools') aren't disrupted.

Inside the sandbox, the `SV_IOS_SIMULATOR_ENDPOINT` environment variable points at the HTTP bridge (e.g. `http://127.0.0.1:52861`). Every request must carry the session's token from `SV_IOS_BRIDGE_TOKEN`, as `Authorization: Bearer $SV_IOS_BRIDGE_TOKEN` or `?token=$SV_IOS_BRIDGE_TOKEN`; without it the bridge answers 403.

```bash
AUTH="Authorization: Bearer $SV_IOS_BRIDGE_TOKEN"

# Check if simulator is ready
curl -H "$AUTH" $SV_IOS_SIMULATOR_ENDPOINT/ready

# Read the accessibility tree
curl -H "$AUTH" $SV_IOS_SIMULATOR_ENDPOINT/describe

# Tap a button by accessibility name
curl -X POST -H "$AUTH" -H 'Content-Type: application/json' \
  -d '{"name":"Sign In"}' \
  $SV_IOS_SIMULATOR_ENDPOINT/tap

# Launch an app by bundle id
curl -X POST -H "$AUTH" -H 'Content-Type: application/json' \
  -d '{"bundle_id":"com.apple.Preferences"}' \
  $SV_IOS_SIMULATOR_ENDPOINT/launch

# Take a screenshot; the reply is the path of the saved image
curl -H "$AUTH" $SV_IOS_SIMULATOR_ENDPOINT/view          # point resolution
curl -H "$AUTH" $SV_IOS_SIMULATOR_ENDPOINT/view_pixels   # pixel resolution, PNG
```

See [`guest/home/bin/prompts/ios-simulator.md`](./guest/home/bin/prompts/ios-simulator.md) for the full list of endpoints. This file is automatically included in your AI agent prompt when using --ios/--ios-gui. See [`tests/sv1/ios-simulator/scripts/tests`](./tests/sv1/ios-simulator/scripts/tests) for a runnable example. The iOS simulator tests do not gate pull requests (a simulator on a CI runner is too slow and unsteady); they run nightly ([`ios-nightly.yml`](./.github/workflows/ios-nightly.yml)), and by hand with `scripts/tests-sv1-ios` (sv) and `scripts/tests-sv2-ios` (sv2). A failed nightly run uploads what the simulator showed (screenshots, accessibility tree, session log) as a workflow artifact; set `SV_TESTS_ARTIFACTS=DIR` to collect the same locally.

### How it works

- A fresh scratch simulator (named `sandvault-<session-id>`) is created and booted on the host for each `--ios` session, and deleted on exit.
- A Python HTTP bridge (`helpers/sv-ios-bridge`) listens on a dynamic localhost port and fronts a whitelisted set of `iosef` and `xcrun simctl` subcommands.
- `.app` bundles passed to `/install` must live in the profile's shared folder (`/Users/Shared/sv-$USER`, or `/Users/Shared/sv-$USER-<profile>`); the bridge rejects paths outside it.
- All subprocess calls use explicit argv lists, not shells.

### Requirements

- Xcode with at least one iOS runtime installed (Xcode → Settings → Platforms).
- Homebrew (used to install `uv`, which installs `iosef`). sandvault installs both automatically on first use.


## Running GUI Applications

TL;DR: Sorry, macOS security limitations prevent this from working.

It would be great to be able to run GUI applications (e.g. browsers, Claude Desktop) in the sandbox account to limit their access to main account resources.

The issue seems to be that an application cannot report to a WindowServer that's owned by a different user.

Internet posts suggest it's possible using `sudo su`, `sudo launchctl asuser`, and `sudo launchctl bsexec`, but those answers are from long ago and it seems likely that Apple improvements to macOS security have closed those doors.

In the event you do find a solution, send a PR please :)


## Why SandVault?

After exploring Docker containers, Podman, sandbox-exec, and virtualization, I needed something that:

- Works natively on macOS without virtualization overhead
- Provides meaningful isolation without too much complexity
- Runs Claude Code with `--dangerously-skip-permissions`
- Runs OpenAI Codex with `--dangerously-bypass-approvals-and-sandbox`
- Runs OpenCode with `OPENCODE_PERMISSION='{"*":"allow"}'`
- Runs Google Gemini with `--yolo`
- Runs pi with `--approve` to trust project-local files (pi needs no permission bypass)
- Runs Muse Code with `--yolo`, which disables both its approval prompts and its own sandbox — sandvault is already the sandbox, and muse's nested one defaults to proxy-only network and workspace-only writes
- Runs herdr unmodified (it is a multiplexer, not an agent) and refuses to run it without the sandbox or with `--browser` / `--ios`, because its server outlives the session
- Automates Chrome for web testing (via Chrome DevTools Protocol)
- Automated iOS Simulator for app testing (via `xcrun simctl`, and `iosef`)
- Maintains a clean separation between trusted and untrusted code

SandVault uses macOS's Unix heritage and user account system to create a simple but effective sandbox.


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
- [Claude Code Hooks Mastery](https://github.com/disler/claude-code-hooks-mastery): Quickly master how to use Claude Code hooks to add deterministic (or non-deterministic) control over Claude Code's behavior
- [StatusLine](https://gist.github.com/dhkts1/55709b1925b94aec55083dd1da9d8f39): project status information for Claude Code

... as well as GNU, BSD, Linux, curl, Git, Sqlite, Node, Python, netcat, jq, and more. "We stand upon the shoulders of giants."

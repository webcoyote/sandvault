+++
title = "Troubleshooting"
description = "Diagnose sv2 problems with sv2 doctor, see what a sandbox refused with sv2 audit, fix workspace permissions with sv2 profile repair, and handle common errors."
weight = 120
+++

## Start with sv2 doctor

```bash
sv2 doctor
```

`sv2 doctor` checks your install and every profile. It changes nothing and doesn't need your password. Its lines are grouped by what they check (`helper:`, `profiles:`, `ports:` and so on), each starting with `✓` (fine), `·` (worth knowing) or `✗` (a problem), and every problem comes with the command that fixes it. The last line says how many problems there are to put right. Where those marks can't show, it uses `+`, `-` and `x`.

It also shows which profiles have an up-to-date copy of `~/.config/sandvault2/home`, and whether a profile's policy file has changed since the policy was set.

When `sv2 host install` or the creation of a profile (`sv2 profile add`, or the first `sv2 run`) stops partway, its error ends with `to find what is wrong, run: sv2 doctor`. Errors that already say what to do, such as a name sv2 needs being taken, don't.

It also checks that `sv2 audit` can read the system log: it makes one refusal under a test sandbox, with sv2's tag, and looks for it in the log. If that fails, it says `sv2 audit`'s self-test failed and why, such as that the log format is not understood.

## A command fails in a sandbox: see what was refused

When a command fails in a session and you suspect the sandbox, run this on your Mac, not in the sandbox:

```bash
sv2 audit
```

It needs no setup before the failure and no password. macOS writes each refusal to the system log, and sv2 tags it with the session and the rule that refused it (see [Refusals in the system log](@/docs/sv2/policies.md#refusals-in-the-system-log)). `sv2 audit` reads the log as you, and lists your recent sessions, newest first, with the command, profile, terminal, start time, whether it's still running, and how many distinct refusals it had. The sessions of the terminal you run it in come first, marked `*`. It lists 20 and says how many more there are.

```bash
sv2 audit --session 0A1B2C3D          # one session; the start of its ID is enough
sv2 audit -p work --last 2h           # every session of profile work in the last 2 hours
sv2 audit watch                       # each new refusal as it happens, until ^C
sv2 audit suggest --session 0A1B2C3D  # rules a policy could have for them
sv2 audit --session 0A1B2C3D --save ~/refused.json  # its refusals, to replay after an edit
```

Each refusal is shown once: the operation and what it was refused (a file, a Mach service, a socket), up to five of the processes that met it, how many times, and the rule that refused it:

- **unlisted**: no rule allowed it. A rule in the profile's policy can.
- **a deny of a built-in** (`sv2/component/...`), on purpose, with the line and the rule.
- **a deny of your policy**, with the file and line where you wrote it.
- **one of sv2's fixed denies**: no policy can undo this, by design.

If the policy or the profile has changed since the session, `sv2 audit` says so and quotes no rule by line, because the line may be another rule's now. Where sv2 knows what to do about a refusal, such as `ps` needing `sv2/default-ps`, it prints a remedy beside it. Refusals that happen in nearly every command and break nothing, such as a look at the free disk space, are hidden but counted; `--all` shows them. A line of the log it can't read exactly is counted as not understood and never shown: the log holds paths and names a session chose.

`sv2 audit watch` follows the log as refusals happen, until ^C. By default it shows the sessions of the terminal you run it in and the sessions started after it, and says so as it starts: other sessions running at the time, such as a test suite's, don't fill the screen. `-p work` shows every session of profile `work`, `--session 0A1B2C3D` one session, and `--every-session` all of yours. A refusal is shown once a profile, the first time a session of that profile meets it, not again for each new session; known noise is left out unless you give `--all`. For one of sv2's fixed denies it names the rule as `sv2 audit --session` does, such as the rule that closes this Mac's SSH ports; it quotes a rule's text the first time it shows that rule, and after that names it by its line, such as `required: last part, line 50`. Refusals of one process, operation and rule that arrive within about a second are one line: the first target, how many more, and what they are. A program that tries to open each disk device in `/dev` in turn shows as one line, such as `file-read-data /dev/disk0 and 33 more in /dev (disk*, rdisk*)  by NAME`: a session may look at the disk and packet-filter devices (zsh does, as it starts on a terminal and looks for the terminal's name in `/dev`), but not read or write them. A running `log stream`, which `sv2 audit watch` is, makes each new session reach for a diagnostic service it is refused; that refusal is known noise.

`sv2 audit` changes no policy. To allow something, edit your policy (see [Policies](@/docs/sv2/policies.md)). `sv2 audit suggest` prints rules you could copy into one, and says which refusals should stay (see [Rules from what a session was refused](@/docs/sv2/policies.md#rules-from-what-a-session-was-refused)). After you edit a policy, `sv2 policy check NAME --replay FILE` says which of the refusals `--save` wrote to FILE it allows now (see [From a refusal to a rule that fixes it](@/docs/sv2/policies.md#from-a-refusal-to-a-rule-that-fixes-it)).

Some things to know:

- **Old refusals.** macOS drops old log entries; how long it keeps them varies. A refusal it has dropped is gone, unless `sv2 audit` read it before: it saves what it reads in `~/.local/state/sandvault2/audit/logs`, readable by you alone, for 30 days. Session records older than 30 days are removed too.
- **Sessions from before tags.** A session started before the `sv2 host install` that added tags logs its refusals without one, so `sv2 audit` can't find them and says so. Start the session again.
- **Searching the log yourself.** The log can't be searched by the refused process: the kernel writes those lines, and a predicate on the process matches nothing. Search for sv2's tag instead, as `sv2 audit` does: `log show --last 1h --predicate 'sender == "Sandbox" AND eventMessage CONTAINS "sv2:"'`.

## Reading sv2's messages

A line from `sv2` that starts with `Error:` is why a command stopped. One that starts with `Warning:` is a problem it went on after. Other lines start with `sv2:` and only inform.

## sv2 asks you to run sv2 host install again

Some upgrades change the helper or a file it installed. When that happens, `sv2` won't start a session until you run `sv2 host install` again, and it tells you what's out of date. Run it; it asks for your password. See [Upgrade](@/docs/sv2/install.md#upgrade).

## sv2 says it was started outside the workspace

With `--write-scope=project`, on the command line or kept by the profile, a session writes the project it starts in, so it must start in the profile's workspace, the folder you and the sandbox share. (A session that writes the whole workspace, the default, starts at the top of the workspace instead.) The error says whether the project scope comes from the command line or the profile, and gives the `cd` command that goes to the workspace, `/Users/sandvault/$USER/PROFILE`: run it, or `cd` into a project in it, and run `sv2` again. Or run `sv2` with `--write-scope=workspace`, which writes the whole workspace and starts anywhere. See [What a session writes](@/docs/sv2/usage.md#what-a-session-writes).

## The sandbox can't write a file in the workspace

With `--write-scope=project`, on the command line or kept by the profile, a session writes only the git repository it starts in, or, outside a repository, the directory it starts in and below. Start it in a directory above both, add the other directory with `--write-dir PATH` or its repository with `--write-repo PATH`, or use `--write-scope=workspace`. See [What a session writes](@/docs/sv2/usage.md#what-a-session-writes). If the directory is the one the session starts in, the file's permissions may be the cause: see the next sections.

## macOS asks whether your terminal may administer your computer

When `sv2` removes a profile, macOS may ask whether your terminal may administer your computer. Choose **Allow**.

If nobody answers within a minute, `sv2` gives up and says so; run the command again. If you chose **Don't Allow** once, macOS won't ask again until you reset the answer:

```bash
tccutil reset SystemPolicySysAdminFiles
```

While macOS is asking, other `sv2` commands that use profiles, such as starting a session or listing profiles, wait until the prompt is answered or `sv2` gives up. That holds for other users' commands too.

The integration suite (`scripts/tests-sv2`) removes profiles too. Run unattended, it can meet the prompt with nobody there to answer. It then stops and reports the suite as skipped, saying macOS asked and nobody answered, rather than as failed (with `SV_TESTS_FAIL_ON_SKIP=1`, as on CI, a skip is a failure). Profiles it could not remove are left, and it names the command to remove each one.

## You or the sandbox can't open files in the workspace

Files you move into a workspace from somewhere else don't get the permissions that files created there get. The same goes for files an agent moves in from its own home. Fix them with:

```bash
sv2 profile repair PATH
```

It prints how many entries it checked and repaired. If it has to skip some, it groups them by reason and, for each reason, says how many there are, where most of them are, gives an example and says what to do. Every skipped entry is listed in a log file, which it names: `~/.local/state/sandvault2/logs/repair-PROFILE-DATE-TIME.log`.

A file with a second hard link is never changed, because its other name may be outside the workspace. A file that you and the sandbox can both read already is only counted and logged; builds and package managers make many of them.

## A policy change has no effect

A policy takes effect when you set it with `sv2 profile set`, not when you save its file, and only for sessions you start afterwards. See [Policies](@/docs/sv2/policies.md#when-a-policy-applies).

## ps, pgrep or pkill fails in a sandbox

`ps` says `Operation not permitted`, and `pgrep` and `pkill` say `Cannot get process list`. The default policy refuses them, because they show the command lines of every user's processes. To allow them for a profile, see [Process list](@/docs/sv2/process-list.md).

## brew fails in a sandbox with Operation not permitted

Commands that look up a formula or cask in Homebrew's package data fail in a sandbox, such as `brew info`, `brew outdated`, `brew bundle check` and `brew list --cask NAME`. They download that data first, which needs a lock file in Homebrew's folder:

```text
Error: Operation not permitted @ rb_sysopen - /opt/homebrew/var/homebrew/locks/...download.lock
```

`HOMEBREW_NO_AUTO_UPDATE=1` changes nothing, and with `HOMEBREW_NO_INSTALL_FROM_API=1` brew fails because it can't write the Cellar.

This is by design. Homebrew's folder is yours, and the sandbox can't write it: a sandbox that could would be able to replace programs you run. Install and upgrade with `brew` on your Mac, outside the sandbox.

Commands that only read what's installed still work, such as `brew list`, `brew list --versions FORMULA` and `brew --prefix FORMULA`. To check for a formula or a cask without `brew`, look for its folder:

```bash
test -d "$(brew --prefix)/opt/FORMULA"      # the formula is installed
test -d "$(brew --prefix)/Caskroom/CASK"    # the cask is installed
```

## Without Homebrew

`sv2` looks for Homebrew at `/opt/homebrew` and `/usr/local` (a `bin/brew` in either). It never installs Homebrew. When it finds neither, `sv2 doctor` says so (`Homebrew was not found; agents can still be installed with --native`), and:

What works:

- Sandboxes, profiles, policies and sessions, `sv2 shell`, and everything `sv2 host install` sets up.
- An agent run with [`--native`](@/docs/sv2/usage.md#homebrew-or-native-install), which installs it with its own installer in the sandbox home. `gemini` always does. The installers of `codex`, `gemini` and `pi` use `npm`: they need Node.js installed on your Mac some other way, in `/usr/local/bin` (as the installer from nodejs.org does).
- The browsers `moli` and `moli-lite`, which install themselves in the sandbox home.
- The browser `chrome`, with a warning when it's given to a profile or a session starts: without Homebrew's node it can't install Playwright's headless shell, so it uses Google Chrome from `/Applications`, if it's there.
- The iOS simulator, with a warning as each session starts: see below.
- A session's `PATH`: it has your sandbox's own folders, `/usr/local/bin` and the system's, and no Homebrew folders.

What fails:

- An agent run without `--native` that isn't installed yet: `NAME is not installed and Homebrew was not found. Install Homebrew (https://brew.sh), or use its own install in the sandbox: sv2 run --native NAME`.
- The browser `lightpanda`: `sv2 profile set PROFILE --browser=lightpanda` fails, because Lightpanda is installed with Homebrew.
- `iosef`, which taps and reads the simulator's screen: it's installed in the sandbox home with `uv`, which comes from Homebrew. A session of a profile with the simulator still starts, with the warning `uv, with which a session installs iosef, is installed with Homebrew, which is not installed`. `simctl`, `xcodebuild` and `sv-simulator` still work.

What to do: [install Homebrew](https://brew.sh), then run `sv2` again; it installs what is missing. Or, to do without it, run agents with `--native` and pick a browser other than `lightpanda`.

## The iOS simulator fails with OSLogErrorDomain Code=6

Inside the simulator, logging fails with `OSLogErrorDomain Code=6` (`_OSLogErrorPOSIXErrno=13`) and simulator services break. Directories in `/private/var/tmp` that belong to an `sv` sandbox account, or to an account that no longer exists, are in the sandbox's way. Run `sv2 doctor`: it counts them and prints the command that removes them.

## git can't reach a repository after sv2 github key

The usual causes:

- A session was already running when you made your first key. Start a new session.
- The repository's address starts with `https://`. Use `git@github.com:OWNER/REPO.git` instead.
- You didn't run the `gh repo deploy-key add ...` command that `sv2 github key` printed.
- Git LFS files fail with `batch request: ... Permission denied (publickey)`. Git LFS uses the repository's key too, but a sandbox whose keys were all made by an older `sv2` has a key-choosing program that doesn't know LFS. Update `sv2` and run `sv2 github key OWNER/REPO` again. That keeps the key and updates the program in the sandbox that picks it, so you don't add the key to GitHub again. A key made without `--write` can download LFS files but not upload them.

To see what's happening, run these inside the sandbox:

```bash
echo "$GIT_SSH_COMMAND"                  # should name .../sv2-deploy-keys/ssh
ls ~/.ssh/sv2-deploy-keys                # the key for owner--repo, in lower case
GIT_TRACE=1 git ls-remote git@github.com:OWNER/REPO.git
GIT_TRACE=1 git lfs pull                 # for LFS files
```

See also [Git and GitHub](@/docs/sv2/git-and-github.md).

## An error message ends in two odd words

An error message may end in two odd words in brackets, such as `(loitering pelican)`. They identify the place in the code that raised the error. Include them when you report a bug on [GitHub](https://github.com/webcoyote/sandvault/issues).

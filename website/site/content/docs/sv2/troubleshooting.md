+++
title = "Troubleshooting"
description = "Diagnose sv2 problems with sv2 doctor, fix workspace permissions with sv2 profile repair, and handle common errors."
weight = 120
+++

## Start with sv2 doctor

```bash
sv2 doctor
```

`sv2 doctor` checks your install and every profile. It changes nothing and doesn't need your password. Its lines are grouped by what they check (`helper:`, `profiles:`, `ports:` and so on), each starting with `✓` (fine), `·` (worth knowing) or `✗` (a problem), and every problem comes with the command that fixes it. The last line says how many problems there are to put right. Where those marks can't show, it uses `+`, `-` and `x`.

It also shows which profiles have an up-to-date copy of `~/.config/sandvault2/home`, and whether a profile's policy file has changed since the policy was set.

When `sv2 host install` or the creation of a profile (`sv2 profile add`, or the first `sv2 run`) stops partway, its error ends with `to find what is wrong, run: sv2 doctor`. Errors that already say what to do, such as a name sv2 needs being taken, don't.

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

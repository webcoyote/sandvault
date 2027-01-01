+++
title = "Troubleshooting"
description = "Diagnose sv2 problems with sv2 doctor, see what a sandbox refused with sv2 audit, fix workspace permissions with sv2 repair, and handle common errors."
weight = 120
+++

## Start with sv2 doctor

```bash
sv2 doctor
```

This checks your install and every profile. It changes nothing and doesn't need your password.

| Mark | Meaning |
|---|---|
| `✓` | Fine |
| `·` | Worth knowing |
| `✗` | A problem, with the command that fixes it |

If `sv2` itself stops with an error, read the line that starts with `Error:`. It says why. A line that starts with `Warning:` is a problem that didn't stop the command.

## A command fails in a sandbox: see what was refused

If a command says `Operation not permitted`, or fails only in a sandbox, the sandbox may be blocking it. Run this on your Mac, not in the sandbox:

```bash
sv2 audit
```

It lists your recent sessions, with those from this terminal first. Then look at one:

```bash
sv2 audit --session F24AA680     # the start of its ID is enough
```

```text
F24AA680 · default · 07:51:59 (ended) · ttys004 · sv2/default
sh /bin/zsh -c 'cat /Library/Keychains/apsd.keychain; ls /Users/Shared; …'

Refused on purpose by a built-in (1)
       2  file-read-metadata /Users/Shared                                ls
          └ basic-read:20  (deny file-read* (subpath "/Users"))

Can't be undone by any policy, by design (1)
       1  file-read-data     /Library/Keychains/apsd.keychain             cat
          └ last:50  (deny file-read* (subpath "/Library/Keychains"))
```

Each line shows how many times something was refused, what the program tried to do, to what, and the program's name. The heading tells you what you can do:

| Heading | What to do |
|---|---|
| Could be allowed by a rule in your policy | [Add a rule](@/docs/sv2/policies.md#from-a-denial-to-a-rule-that-fixes-it) if the program needs it. |
| Best left denied | Leave it. Allowing it would be dangerous, such as access to `~/.ssh`. |
| Refused on purpose by a built-in, or by your policy | Decide whether you want to change that protection. `sv2` names a policy that allows it, if it knows one. |
| Can't be undone by any policy | Find another way to do the task. |

You need an administrator's account, because macOS lets only administrators read its system log.

### Other ways to look

```bash
sv2 audit -p work --last 2h     # a profile's sessions in the last 2 hours
sv2 audit watch                 # show refusals as they happen; ctrl+c stops it
sv2 audit --all                 # include older sessions and ones with no refusals
```

`sv2 audit watch` shows sessions from this terminal and any you start afterwards. Add `-p work` to follow a profile, or `--every-session` to follow all of yours. In its output, `+` means a rule could allow it, `~` means it was refused on purpose, `!` means it's best left denied, and `×` means no policy can allow it.

### If nothing is listed

- The sandbox may not be the cause. Check the command's own error and the file's permissions.
- Look further back with `--last 7d`, up to `30d`.
- If `sv2` says recording stopped, or that the session wasn't recorded, some refusals are missing. Run the command in a new session.

### Use the results in a script

`--json` prints the same information as JSON. It works with `sv2 audit`, `--session`, `-p` and `watch`. With `watch`, each line is one JSON object. See [Audit JSON format](@/docs/sv2/audit-json.md) for every key.

Treat the text in it as untrusted. An agent chooses the paths and names that appear there.

### What sv2 records about your sessions

> **Warning:** `sv2` saves the full command line of each session, with any password or token you typed in it. Only your account can read the record, but don't put secrets in a command.

`sv2` keeps the command line, policy and times of each session, and what the sandbox refused, for 30 days in `~/.local/state/sandvault2/audit`. Removing a profile deletes its records, and uninstalling `sv2` deletes all of yours.

To stop recording what a profile's sessions are refused:

```bash
sv2 profile set NAME --audit-recorder=off    # --audit-recorder=on undoes it
```

Sessions then start about 30 ms faster, but on some Macs `sv2 audit` will have nothing to show for them. The command line is still saved.

## sv2 asks you to run sv2 install again

Some upgrades need it. Run `sv2 install`, which asks for your password.

## You or the sandbox can't open files in the workspace

Files that you or an agent move into the workspace keep their old permissions. Fix them with:

```bash
sv2 repair PATH
```

If it skips some files, it says why and what to do, and lists them in a log. It never changes a file that has another hard link, because the other name could be outside the workspace.

## The sandbox can't write a file in the workspace

The session may be limited to one project with `--write-scope=project`, set on the command line or [kept by the profile](@/docs/sv2/usage.md#options-a-profile-keeps). Do one of these:

- start the session in a folder that contains everything it needs;
- add the other folder with `--write-dir PATH`, or its repository with `--write-repo PATH`;
- use `--write-scope=workspace`.

Otherwise, the file's permissions may be wrong. See the section above.

## sv2 says it was started outside the workspace

With `--write-scope=project`, you must start in the profile's workspace. Run the `cd` command in the error, or use `--write-scope=workspace`.

## A policy change has no effect

Run `sv2 profile set NAME --policy POLICY` again, then start a new session. Saving the policy's file isn't enough. See [When a policy applies](@/docs/sv2/policies.md#when-a-policy-applies).

## git can't reach a repository after sv2 github key

Check these first:

- You ran the `gh repo deploy-key add ...` command that `sv2 github key` printed.
- The repository's address starts with `git@github.com:`, not `https://`.
- You started a new session after making the profile's first key.

**If only Git LFS files fail,** with `Permission denied (publickey)`, the key may come from an older `sv2`. Upgrade, then run `sv2 github key OWNER/REPO` again. You don't need to add the key to GitHub again. To upload LFS files, the key needs `--write`.

If it still fails, run these in the sandbox to see what git does:

```bash
echo "$GIT_SSH_COMMAND"                  # should name .../sv2-deploy-keys/ssh
ls ~/.ssh/sv2-deploy-keys                # should list owner--repo, in lower case
GIT_TRACE=1 git ls-remote git@github.com:OWNER/REPO.git
GIT_TRACE=1 git lfs pull                 # for LFS files
```

See also [Git and GitHub](@/docs/sv2/git-and-github.md).

## brew fails in a sandbox with Operation not permitted

Run `brew install` and `brew upgrade` on your Mac, outside the sandbox. If an agent could change Homebrew's folder, it could replace programs that you run.

Commands that download package information also fail, such as `brew info`, `brew outdated` and `brew bundle check`. Commands that only read what's installed work, such as `brew list` and `brew --prefix FORMULA`.

In a script, check whether something is installed by looking for its folder:

```bash
test -d "$(brew --prefix)/opt/FORMULA"      # a formula
test -d "$(brew --prefix)/Caskroom/CASK"    # a cask
```

## ps, pgrep or pkill fails in a sandbox

They're blocked by default, because they would show the agent every user's command lines. See [Process list](@/docs/sv2/process-list.md) for other ways to do the same job, or to allow them.

## macOS asks whether your terminal may administer your computer

macOS can ask this when `sv2` removes a profile. Choose **Allow**.

If you don't answer within a minute, `sv2` gives up. Run the command again. Other `sv2` commands may wait until you answer.

If you chose **Don't Allow** before, macOS won't ask again until you reset it:

```bash
tccutil reset SystemPolicySysAdminFiles
```

## The iOS simulator fails with OSLogErrorDomain Code=6

Folders left by an old sandbox are blocking it. Run `sv2 doctor`, which prints the command that removes them.

## Without Homebrew

You can use `sv2` without Homebrew, but some things need it:

| | Without Homebrew |
|---|---|
| `sv2 shell`, profiles, policies | Work. |
| Agents | Run them with [`--native`](@/docs/sv2/usage.md#homebrew-or-native-install). `codex`, `gemini` and `pi` also need Node.js in `/usr/local/bin`, where the installer from nodejs.org puts it. |
| `moli` and `moli-lite` browsers | Work. |
| `chrome` browser | Uses Google Chrome from `/Applications`, if it's there. |
| `lightpanda` browser | Doesn't work. |
| iOS simulator | `simctl`, `xcodebuild` and `sv-simulator` work. `iosef`, which taps and reads the screen, doesn't. |

If you [install Homebrew](https://brew.sh) later, `sv2` installs what's missing the next time you run it.

## Report a bug

Open an issue on [GitHub](https://github.com/webcoyote/sandvault/issues). Some errors end in two odd words in brackets, such as `(loitering pelican)`. Include them, because they show where the error happened.

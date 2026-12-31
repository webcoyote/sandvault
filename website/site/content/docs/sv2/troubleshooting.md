+++
title = "Troubleshooting"
description = "Diagnose sv2 problems with sv2 doctor, see what a sandbox refused with sv2 audit, fix workspace permissions with sv2 repair, and handle common errors."
weight = 120
+++

## Start with sv2 doctor

```bash
sv2 doctor
```

`sv2 doctor` checks your install and every profile. It changes nothing and doesn't need your password. Its lines are grouped by what they check (`helper:`, `profiles:`, `ports:` and so on), each starting with `✓` (fine), `·` (worth knowing) or `✗` (a problem), and every problem comes with the command that fixes it. The last line says how many problems there are to put right. Where those marks can't show, it uses `+`, `-` and `x`.

It checks that git can find `git-remote-sv2`, which `git fetch sandbox` needs in [your own clone](@/docs/sv2/git-copies.md), and that your git config doesn't refuse it.

It also shows which profiles have an up-to-date copy of `~/.config/sandvault2/home`, and whether a profile's policy file has changed since the policy was set.

When `sv2 install` or the creation of a profile (`sv2 profile add`, or the first `sv2 run`) stops partway, its error ends with `to find what is wrong, run: sv2 doctor`. Errors that already say what to do, such as a name sv2 needs being taken, don't.

It also checks that `sv2 audit` can read the system log: it makes one denial under a test sandbox, with sv2's tag, and watches for it with `log stream`, as each session's recorder does (below). If that fails, it says `sv2 audit`'s self-test failed and why, such as that the log format is not understood. Then it says whether macOS keeps denials in its log, where `log show` finds them afterwards: some Macs don't, and there `sv2 audit` knows only what each session recorded. For a user who is not an administrator it makes no test, and says in a note that sessions are not recorded: macOS lets only administrators read the system log.

## A command fails in a sandbox: see what was refused

When a command fails in a session and you suspect the sandbox, run this on your Mac, not in the sandbox:

```bash
sv2 audit
```

It needs no setup before the failure and no password, but it needs an administrator's account: macOS lets only administrators read the system log (`log stream` says "Must be admin" to anyone else). For a user who is not one, sessions start no recorder, quietly, and `sv2 audit` and `sv2 audit watch` say they need an administrator. Run in a sandbox, it says to run it on your Mac. macOS writes each denial to the system log, and sv2 tags it with the session and the rule that refused it (see [Denials in the system log](@/docs/sv2/policies.md#denials-in-the-system-log)).

Each session records its own denials. Just before `sv2 shell` or `sv2 run` (an agent too) starts the session, sv2 starts a recorder that follows the system log with `log stream` for that session's tag alone, and saves what it reads in `~/.local/state/sandvault2/audit/logs`, readable by you alone. The session starts once the recorder follows the log, so its first denials are kept; the recorder runs apart from the session and the terminal (^C and ^Z don't reach it), and stops by itself a few seconds after the session ends. This is how `sv2 audit` knows a session's denials afterwards on a Mac that shows denials in `log stream` as they happen but doesn't keep them for `log show`. If the recorder can't start, the session starts anyway, and sv2 says so once. Where macOS does keep denials, `sv2 audit` also reads the log; a denial it finds both ways counts once.

A session never looks recorded whole when it was not. If its saved log reaches its limit (32 MiB), if `log stream` stops while the session runs, if the recorder cannot save what it reads, or if it is stopped (SIGTERM, SIGHUP, SIGINT; it stops its `log stream` with it), the recorder writes when and why recording stopped; a recorder that is gone without saying it finished is found by `sv2 audit`, which marks its session the same way. `sv2 audit --session` then says `! recording stopped at TIME (why): later denials are missing` (in JSON, `"recording-stopped": {"at": …, "why": "full"}`, with `lost`, `signal`, `unsaved` or `unfinished` for the others), and the list marks the session's count with `!`. Session records and lines of saved logs that it cannot read (written by a newer sv2, say) are counted and said, never dropped in silence.

The recorder costs about 30 ms at the start of each session, one `log stream` process while it runs, and one test denial in the log. To do without it, run `sv2 run --audit-recorder=off` (or `sv2 --audit-recorder=off shell`) for one session, or `sv2 profile set NAME --audit-recorder=off` for every session of a profile; `sv2 profile set NAME --audit-recorder=on` turns it back on. Such a session's record says it had no recorder, and `sv2 audit --session` says `! not recorded (audit-recorder=off): this is only what macOS kept of the session` (in JSON, `"recorder": "off"`; `"not-admin"` for a session of a user who was not an administrator then): on a Mac that doesn't keep denials, that is nothing.

`sv2 audit` reads what was saved and the log as you, and lists your recent sessions, newest first, with the start time, profile, terminal, how many distinct denials each had, and the command you ran in it (cut to the width of the terminal). The sessions of the terminal you run it in come first, in bold, and the line under the list says so when there are any. It looks at the 20 most recent; sessions with no denials are counted on one line, not listed, and so are older ones; `--all` lists every session. In a narrow terminal the list leaves out the terminal, then the command, then the start time: at 40 columns it is the session, start, profile and denials.

sv2 also starts short sessions of its own in a profile: to copy your files into the sandbox home and the workspace before a session, to prune the workspace before a profile is removed, for `sv2 clipboard`, `sv2 github key` and `sv2 github token`, the hand-back of `sv2 repair` and the fixes of `sv2 profile migrate`. Their denials are tagged like any other's, but these sessions get no recorder, which would make each of them slower to start: `sv2 audit` finds their denials where macOS keeps them, or `sv2 audit watch` shows them as they happen. `sv2 audit` lists one only when it was refused something, with `sv2 itself: unpack home` (what it was for) in place of the command, dimmed; otherwise it leaves them out and does not count them. `--all` lists them too. `sv2 audit --session` says the same on the line above the command, and in JSON they have `"sv2-itself"`.

```text
SESSION   STARTED      PROFILE   TTY       DENIALS  COMMAND
F24AA680  today 07:51  default   ttys004         6  sh /bin/zsh -c 'cat /Library/Keychains/apsd.key…
AB437A99  today 07:09  work      -               5  --profile work shell /usr/bin/true
          … 1,014 older sessions; 12 with no denials are not listed (--all lists them)
          ▸ this terminal's sessions come first; sv2 audit --session ID for one
```

```bash
sv2 audit --session 0A1B2C3D          # one session; the start of its ID is enough
sv2 audit -p work --last 2h           # every session of profile work in the last 2 hours
sv2 audit watch                       # each new denial as it happens, until ^C
sv2 audit suggest --session 0A1B2C3D  # rules a policy could have for them
sv2 audit --session 0A1B2C3D --save ~/refused.json  # its denials, to replay after an edit
sv2 audit --session 0A1B2C3D --save ~/refused.json --force  # the same, over the file
sv2 audit --session 0A1B2C3D --json   # the same as JSON
```

`sv2 audit -p work` with no denials in the time says so, and how to look further back (`--last 7d`, then `30d`). Of a profile that doesn't exist and that sv2 has no record of, it says there is no such profile; `sv2 audit watch -p` of a profile that doesn't exist says so and stops, rather than wait. `sv2 profile remove` deletes what sv2 recorded of a profile, but its denials may still be in the system log: `sv2 audit -p` then shows them, and says the profile was removed.

`sv2 audit --session` starts with the session: its ID, profile, start time, whether it is running, its terminal and its policy, then the command. Its denials follow, grouped by what you can do about them, each shown once: how many times, the operation, what it was refused (a file, a Mach service, a socket), and up to five of the processes that met it; under it, the rule that refused it:

```text
F24AA680 · default · 07:51:59 (ended) · ttys004 · sv2/default
sh /bin/zsh -c 'cat /Library/Keychains/apsd.keychain; ls /Users/Shared; …'

Could be allowed by a rule in your policy (1)   sv2 audit suggest
       1  file-write-create  /opt/homebrew/x                              touch
          └ Homebrew's folder is yours, and no session may write it, by design: run brew on your Mac, outside the sandbox

Refused on purpose by a built-in (1)
       2  file-read-metadata /Users/Shared                                ls
          └ basic-read:20  (deny file-read* (subpath "/Users"))

Can't be undone by any policy, by design (3)
       2  file-read-data     /dev/rdisk0, /dev/bpf0                       head
          └ last:36  (deny file-read-data file-read-xattr file-write* (regex #"^/dev/r?disk") …)
       1  file-read-data     /Library/Keychains/apsd.keychain             cat
          └ last:50  (deny file-read* (subpath "/Library/Keychains"))
       2  network-outbound   remote:*:22                                  ssh
          └ the rule that closes this Mac's SSH ports

47 reports · 5 known-noise denials hidden (--all shows them)
```

- **Could be allowed by a rule in your policy** (green on a terminal): no rule allowed it (`unlisted`). A rule in the profile's policy can; `sv2 audit suggest` prints candidates.
- **Best left denied: on sv2's danger list** (yellow): no rule allowed it, but its target is one sv2 says to leave denied, such as `~/.ssh` or a keychain, with why. A rule could allow it; `sv2 audit suggest` writes none, and these are not counted with the green group. In JSON, `"allowable": false` and `"danger"` says why; in `sv2 audit watch` its mark is `!`.
- **Refused on purpose by a built-in** (yellow): a deny of a built-in such as `sv2/component/basic-read`, named by its short name and line (`basic-read:20`), with the rule. **Refused on purpose by your policy** (yellow) is a deny of your own policy (`policy:LINE`), with the file and line where you wrote it.
- **Can't be undone by any policy, by design** (red): one of sv2's fixed denies, in the last part of every profile (`last:50`).

Within a group, the denials of one operation are together, the most frequent first. Denials of one rule, process and operation that came within about a second of each other share a line, such as `/dev/rdisk0, /dev/bpf0` (never those no rule allowed: each of them is one a rule could allow). If the policy or the profile has changed since the session, `sv2 audit` says so in yellow and names each rule without its line or text (`basic-read`, `last`), because the line may be another rule's now; if the profile was removed since, it says that instead. Where sv2 knows what to do about a denial, such as `ps` needing `sv2/default-ps`, it prints a remedy under it, in yellow. Denials that happen in nearly every command and break nothing, such as a look at the free disk space, are hidden but counted; `--all` shows them. A line of the log it can't read exactly is counted as not understood and never shown: the log holds paths and names a session chose.

`sv2 audit watch` follows the log as denials happen, until ^C. By default it shows the sessions of the terminal you run it in and the sessions started after it, and says so as it starts: other sessions running at the time, such as a test suite's, don't fill the screen. `-p work` shows every session of profile `work`, `--session 0A1B2C3D` one session, and `--every-session` all of yours. A denial is shown once a profile, the first time a session of that profile meets it, not again for each new session; known noise is left out unless you give `--all`. Each line has the time, the session, a mark, the operation, what was refused, the process and the rule by its short name; the mark and the rule are green, yellow or red as the groups of `sv2 audit --session` are: `+` a rule in your policy can allow it, `~` refused on purpose, `×` no policy can undo it. It quotes a rule's text on the line under it the first time it shows that rule, and after that names it only, such as `last:50`; the rule that closes this Mac's SSH ports is named so. Denials of one process, operation and rule that arrive within about a second are one line: the first target, how many more, and what they are. A program that tries to open each disk device in `/dev` in turn shows as one line, such as `file-read-data /dev/disk0 +33 (disk*, rdisk*)  NAME  last:36`:

```text
watching this terminal's sessions and new ones, each new denial once a profile, ^C to stop
(-p PROFILE or --every-session for others)
07:51:59 F24AA680 × file-read-data     /Library/Keychains/apsd.keychain         cat    last:50
                     └ (deny file-read* (subpath "/Library/Keychains"))
07:51:59 F24AA680 ~ file-read-metadata /Users/Shared                            ls     basic-read:20
                     └ (deny file-read* (subpath "/Users"))
07:51:59 F24AA680 × network-outbound   remote:*:22                              ssh    closes this Mac's SSH ports
07:51:59 F24AA680 + file-write-create  /opt/homebrew/x                          touch  unlisted
                     └ Homebrew's folder is yours, and no session may write it, by design: run brew on your Mac, outside the sandbox
07:51:59 F24AA680 × file-read-data     /dev/rdisk0 +1 (bpf*, rdisk*)            head   last:36
                     └ (deny file-read-data file-read-xattr file-write* (regex #"^/dev/r?disk") …)
^C: 5 new denials from 1 session; sv2 audit --session F24AA680 for the summary
```

^C, or SIGTERM, stops it, and it says how many new denials it showed, of how many sessions. A session may look at the disk and packet-filter devices (zsh does, as it starts on a terminal and looks for the terminal's name in `/dev`), but not read or write them. A running `log stream`, which `sv2 audit watch` is, makes each new session reach for a diagnostic service it is refused; that denial is known noise.

Color is used on a terminal, and not in a pipe, with `NO_COLOR`, or with `TERM=dumb`; `CLICOLOR_FORCE` turns it on in a pipe. `--color=always` and `--color=never` win over all of these. They are options of `sv2` itself, so they go before the command: `sv2 --color=always audit`, not `sv2 audit --color=always`, which is refused. Without color the layout is the same.

### As JSON

`--json` prints what `sv2 audit` shows as JSON, for a script:

- `sv2 audit --session ID --json` prints the session's denials as version 2 of the file `--save` writes (see [From a denial to a rule that fixes it](@/docs/sv2/policies.md#from-a-denial-to-a-rule-that-fixes-it)). Each denial is its own entry, never folded with others.
- `sv2 audit -p work --json` prints `{"sv2-recent": 1, …, "sessions": [...]}`, one such document for each session of the time.
- `sv2 audit --json` prints the list: `{"sv2-sessions": 1, "host-user": …, "sessions": [{"session", "profile", "started", "state", "terminal", "this-terminal", "command", "sv2-itself", "denials", "reports"}, …], "more": N}`, where `more` is how many sessions are not listed and `sv2-itself` is what one of sv2's own sessions was for, or null.
- `sv2 audit watch --json` prints JSON Lines, one object a line as each happens: first `{"sv2-watch": 1, "watching": "this-terminal-and-new", "started": …}`, then for each new denial `time`, `session`, `profile`, `operation`, `target`, `process`, `source` (the rule, as the tag names it), `allowable`, and `remedy` when there is one. A burst is one line, its other targets in `also`. It leaves out rule text: `--session --json` has it.

Times are local, with their offset (`2026-12-24T07:51:59.204-08:00`). Strings are escaped as JSON requires, control characters too: a path or a name a session chose may hold anything. `sv2 audit suggest` prints policy text and takes no `--json`.

`sv2 audit` changes no policy. To allow something, edit your policy (see [Policies](@/docs/sv2/policies.md)). `sv2 audit suggest` prints rules you could copy into one, and says which denials should stay (see [Rules from what a session was refused](@/docs/sv2/policies.md#rules-from-what-a-session-was-refused)). After you edit a policy, `sv2 policy check NAME --replay FILE` says which of the denials `--save` wrote to FILE it allows now (see [From a denial to a rule that fixes it](@/docs/sv2/policies.md#from-a-denial-to-a-rule-that-fixes-it)).

Some things to know:

- **Old denials.** What a session's recorder, `sv2 audit` and `sv2 audit watch` read is kept in `~/.local/state/sandvault2/audit/logs` for 30 days, whatever macOS drops from its log. Session records older than 30 days are removed too, by the recorders (at most once a day) and by `sv2 audit`.
- **What is kept, and removing it.** `~/.local/state/sandvault2/audit` is readable by you alone. `sessions/` has a record of each session: its profile, what it was for, its terminal, its full command line (with whatever you typed in it), its policy and the directories it could write. `logs/` has the denials each session met: the paths, services and addresses refused, and the names of the processes that met them. `sv2 profile remove NAME` deletes the records and saved logs of that profile's sessions, after stopping their recorders; `sv2 uninstall` deletes all of them and the folder. Each removes only yours: another user of the Mac removes their own with `rm -r ~/.local/state/sandvault2/audit`.
- **Sessions from before tags.** A session started before the `sv2 install` that added tags logs its denials without one, so `sv2 audit` can't find them and says so. Start the session again.
- **Searching the log yourself.** The log can't be searched by the refused process: the kernel writes those lines, and a predicate on the process matches nothing. Search for sv2's tag instead, as `sv2 audit` does: `log show --last 1h --predicate 'sender == "Sandbox" AND eventMessage CONTAINS "sv2:"'`. Where macOS keeps no denials, only `log stream` with the same predicate shows them, as they happen.

## Reading sv2's messages

A line from `sv2` that starts with `Error:` is why a command stopped. One that starts with `Warning:` is a problem it went on after. Other lines start with `sv2:` and only inform.

## sv2 asks you to run sv2 install again

Some upgrades change the helper or a file it installed. When that happens, `sv2` won't start a session until you run `sv2 install` again, and it tells you what's out of date. Run it; it asks for your password. See [Upgrade](@/docs/sv2/install.md#upgrade).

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
sv2 repair PATH
```

It prints how many entries it checked and repaired. If it has to skip some, it groups them by reason and, for each reason, says how many there are, where most of them are, gives an example and says what to do. Every skipped entry is listed in a log file, which it names: `~/.local/state/sandvault2/logs/repair-PROFILE-DATE-TIME.log`.

A file with a second hard link is never changed, because its other name may be outside the workspace. A file that you and the sandbox can both read already is only counted and logged; builds and package managers make many of them.

## A policy change has no effect

A policy takes effect when you set it with `sv2 profile set`, not when you save its file, and only for sessions you start afterwards. See [Policies](@/docs/sv2/policies.md#when-a-policy-applies).

## ps, pgrep or pkill fails in a sandbox

`ps` says `Operation not permitted`, and `pgrep` and `pkill` say `Cannot get process list`. As whenever a command in a sandbox says `Operation not permitted`, run `sv2 audit` on your Mac first: it shows what the sandbox denied and the rule that denied it (see [above](#a-command-fails-in-a-sandbox-see-what-was-refused)), and here it names the policy that allows them.

The default policy refuses them, because they show the command lines of every user's processes. To allow them for a profile, see [Process list](@/docs/sv2/process-list.md).

## brew fails in a sandbox with Operation not permitted

Commands that look up a formula or cask in Homebrew's package data fail in a sandbox, such as `brew info`, `brew outdated`, `brew bundle check` and `brew list --cask NAME`. They download that data first, which needs a lock file in Homebrew's folder:

```text
Error: Operation not permitted @ rb_sysopen - /opt/homebrew/var/homebrew/locks/...download.lock
```

`sv2 audit` on your Mac shows the denied write of the lock file, with a note that Homebrew's folder is yours (see [above](#a-command-fails-in-a-sandbox-see-what-was-refused)), as for any command that fails in a sandbox.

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

- Sandboxes, profiles, policies and sessions, `sv2 shell`, and everything `sv2 install` sets up.
- An agent run with [`--native`](@/docs/sv2/usage.md#homebrew-or-native-install), which installs it with its own installer in the sandbox home. `gemini` and `freehand` always do. The installers of `codex`, `gemini` and `pi` use `npm`: they need Node.js installed on your Mac some other way, in `/usr/local/bin` (as the installer from nodejs.org does).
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

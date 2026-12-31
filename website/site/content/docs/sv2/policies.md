+++
title = "Policies"
description = "Choose, write and check the rules a profile's sv2 sandbox is given."
weight = 30
+++

Each profile has a **policy**: the rules its sandbox is given. A policy is built from **components**, each a piece of a policy rather than a policy by itself.

## Common tasks

### Turn off the internet for a profile

```bash
sv2 profile set work --policy sv2/no-internet
```

Under `sv2/no-internet` a sandbox reaches servers on this Mac and no other host. Agents that call their provider's API on the internet can't reach it. See [No internet](@/docs/sv2/no-internet.md).

To leave out IP networking altogether, this Mac's addresses included, write a policy with `sv2 policy new offline` and answer "no" to both Internet and This Mac. See [Writing a policy with questions](#writing-a-policy-with-questions).

### Let a sandbox read a folder of yours

`sv2 policy new NAME` also asks which of your folders the sandbox may read, and which it may read and write. To write the rules by hand instead, see [the example below](#example-let-a-sandbox-read-a-folder-of-yours).

### Change a policy

```bash
sv2 policy edit NAME                     # edit it; a copy that doesn't check isn't saved
sv2 profile set work --policy NAME       # apply it, as policy edit tells you
```

A policy takes effect when it's set, and only for sessions started afterwards. See [When a policy applies](#when-a-policy-applies).

### Try a policy edit while other sessions keep running

```bash
sv2 policy edit NAME                     # change a rule
sv2 profile set work --policy NAME       # answer N to "End every process"
sv2 -p work shell COMMAND                # try the command under the new rules
```

`sv2 profile set` asks only when the profile has processes running. Answering N leaves the profile's running sessions alone, under the policy they started with. Each new session, such as the one-command shell, gets the new rules. Repeat until the command does what you want.

### Check a policy, or see which one a profile uses

```bash
sv2 policy check NAME    # find mistakes, including rules that do nothing
sv2 profile list         # each profile, with its policy
```

### Fix what a session was refused

See [From a denial to a rule that fixes it](#from-a-denial-to-a-rule-that-fixes-it): save the session's denials, edit the policy, and replay them against it before you start another session.

## The default policy

A new profile has the policy `sv2/default`. Under it, a sandbox:

- reads every file except other homes, `/Volumes` and the keychains in `/Library/Keychains` (it can read `System.keychain`, which holds only public CA certificates);
- writes its home, its temporary directories, and in its workspace the git repository a session starts in, or else the directory and below ([What a session writes](@/docs/sv2/usage.md#what-a-session-writes));
- has the network, except this Mac's SSH port. It includes `sv2/component/network`, every host, and `sv2/component/localhost`, this Mac's own addresses, which the network already covers. The policy `sv2/no-internet` is `sv2/default` without `sv2/component/network`: this Mac's own addresses and no other host. See [No internet](@/docs/sv2/no-internet.md);
- can't run `ps`, `pgrep` or `pkill`, which show every user's command lines. The policy `sv2/default-ps` is `sv2/default` with those allowed: see [Process list](@/docs/sv2/process-list.md);
- can't connect to this Mac's SSH port, and sshd refuses a login as its account. The policies `sv2/default-ssh-to-self` and `sv2/default-ssh-remote` are `sv2/default` with both lifted, from this Mac only or from anywhere, for a shell outside `sandbox-exec`: see [SSH to self](@/docs/sv2/ssh-to-self.md);
- can't reach the iOS simulator or run `xcodebuild test`. The policy `sv2/default-ios` is `sv2/default` with `sv2/component/simulator`, which gives every session of the profile the simulator, whose apps run outside the sandbox profile, and `sv2/component/xcode-tests`, which lets `xcodebuild test` run against it: a session can then keep the Mac awake, connect to launchd's socket directories in `/private/var/tmp` and reach Xcode's service hub. See [iOS simulator](@/docs/sv2/ios-simulator.md).

`sv2/default` includes `sv2/component/core`, `sv2/component/basic-read`, `sv2/component/network` and others. Use `sv2 policy list` to see them all.

## Naming

Each name says whose it is and what it is:

| | Policy | Component |
|---|---|---|
| sv2's | `sv2/NAME` | `sv2/component/NAME` |
| Yours | `NAME` | `component/NAME` |
| A definition's | | `agent/NAME`, `browser/NAME` |

Yours are files:

```text
~/.config/sandvault2/policies/NAME.sb
~/.config/sandvault2/components/NAME.sb
```

`agent/NAME` and `browser/NAME` are the sandbox rules that an agent's or a browser's definition brings, if it has any: see [Custom agents](@/docs/sv2/custom-agents.md#sandbox-rules).

A name of yours never means one of sv2's, even one sv2 adds later, and policies you copy from someone else cannot be mistaken for sv2's.

## Commands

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

`list` is the default of both: plain `sv2 profile` and `sv2 policy` list too.

- `policy show --expanded` prints the sandbox file the policy makes: every include of sv2's in full, with its comments, and your components' rules where they are included. Each run of rules from one of your components, however deeply included, starts with a `;; from component/NAME` line; your components' comments are left out. The labels are only in what is shown; the sandbox gets the same rules without them.
- `policy check` loads a component inside `sv2/default`, as a profile uses it; alone a component allows too little for `sandbox-exec` to run anything. The rules that do nothing are looked for in the component alone.
- `policy edit` works like `visudo`: your editor gets a copy, the copy is checked, and only a copy that passes replaces the file. sv2's own policies cannot be edited; copy one with `sv2 policy new NAME --from sv2/NAME`.
- `policy remove` and `policy rename` refuse a policy that is in use, and name what uses it.
- `policy remove` must be typed in full, not shortened.
- `profile add` and `profile set` print the [caveats](#caveats) of the policy they give, and `policy show` lists them.

## Example: let a sandbox read a folder of yours

```scheme
;; ~/.config/sandvault2/policies/reference.sb
(include "sv2/default")
(include "component/papers")

;; ~/.config/sandvault2/components/papers.sb
(allow file-read* (subpath "/Users/you/reference"))
```

Then give a profile the policy:

```bash
sv2 profile set work --policy reference
```

The folder's own file permissions still apply.

To let a sandbox write a folder outside its workspace too, allow `file-read* file-write*` the same way. `--write-dir` can't: it only picks parts of the workspace. Read [Writing outside the workspace](@/docs/sv2/usage.md#writing-outside-the-workspace) first, for why `sv2` doesn't do this on its own, and what to keep in mind with `/Users/Shared`.

## Writing a policy with questions

On a terminal, `sv2 policy new NAME` asks, one section a screen (Esc goes back):

1. What the sandbox may use, as a checklist: Internet (other hosts and DNS), Chromium and Chrome. When Internet is no, a second question asks about This Mac (servers on localhost, `sv-browser`, local models); when it is yes, This Mac is yes too, as the internet covers it. The two answers make one of three policies:

   | Internet | This Mac | The policy has |
   |---|---|---|
   | yes | (not asked) | `sv2/component/network` and `sv2/component/localhost`, as `sv2/default` |
   | no | yes | `sv2/component/localhost` only, as `sv2/no-internet` |
   | no | no | neither: no IP networking, this Mac's addresses included |

   A file made before This Mac was asked records only the network. `--again` reads its missing answer as the network's: no for a policy made without the network, so it is not widened, and yes for one made with it.

   (The iOS simulator is not asked: include `sv2/component/simulator` by hand, or use `sv2/default-ios`. A file made when it was asked still reads back, and `--again` drops the answer.)
2. Folders of yours to read, and folders to read and write.
3. A review of every answer, before anything is written.

The file it writes lists `sv2/default`'s components with your answers applied, and records your answers at its top. To change it, edit the answers in the file, or answer again. `sv2 policy new NAME --again` writes it again from the `sv2/default` of a newer sv2.

Once you edit the rules by hand, `--again` refuses, and the file is yours to keep up to date. Without a terminal, `new` writes a template instead.

## Rules

- **A file holds three forms:** `(include "REF")`, `(allow ...)` and `(deny ...)`, with `;` comments.
- **Later rules win** over earlier ones of the same operation.
- **Filters:** `literal`, `subpath`, `prefix`, `global-name`, `global-name-prefix`, `remote` and `local`.
- **Paths** are absolute, or start with `$HOME` or `$WORKSPACE`, which mean the sandbox's own. `$UID` anywhere in a path is the user ID of the sandbox's account.
- **Nothing else** of the `sandbox-exec` language is accepted: no variables, conditions, patterns or imports.
- **A profile cannot have a component.** `profile set` refuses one: by itself it could not even start a program.
- **Some denies no policy can undo:** this Mac's SSH ports (except by including `sv2/component/ssh-to-self` or `sv2/component/ssh-remote`, which also let sshd take a login as the account: see [SSH to self](@/docs/sv2/ssh-to-self.md)), the keychains in `/Library/Keychains`, reading or writing raw disks and packet-capture devices (`/dev/bpf*`; looking at them with `stat` is allowed), and four services that mount disks or drive the Finder. For that reason an `allow` may not name an operation narrower than those; for example, write `file-read*`, not `file-read-data`.
- **The network can be narrowed by port and to this Mac, not to a site.** There is no "GitHub only" policy.

## Caveats

A policy or component can warn of what it gives, with a comment line of its own:

```scheme
;; sv2-caveat: Sessions can read the team's shared drive, secrets included.
(allow file-read* (subpath "/Volumes/Team"))
```

A policy has the caveats of its own file and of everything it includes, sv2's components among them; one said twice is listed once. When `sv2 profile add` or `sv2 profile set` gives a profile a policy with caveats, it prints them after what it did, each with the policy or component that says it:

```text
sv2: Caveats of policy mine (--no-policy-warnings leaves these out)
  caveat:      Sessions can read the team's shared drive, secrets included.
               (from component/team)
```

`--no-policy-warnings` leaves them out. It goes before the command, as in `sv2 --no-policy-warnings profile set work --policy mine`, or anywhere in `sv2 profile`; it isn't saved anywhere. `sv2 policy show NAME` lists a policy's caveats whether or not it's given.

Each caveat is one line, up to 600 bytes. A `;; sv2-caveat:` with nothing after it is a mistake that `policy check` and `policy edit` report with its line, as they do any other.

sv2's own caveats are on `sv2/component/ssh-to-self` and `sv2/component/ssh-remote`: see [SSH to self](@/docs/sv2/ssh-to-self.md).

## Rules that do nothing

Some rules parse and load but do not do what they seem to. `sv2` refuses them:

- **A deny before the include that allows what it denies** never applies, because the last rule that matches wins. Put the deny after the include.
- **`(deny network*)` after `sv2/default` does not close the network**, because the narrower `network-outbound` it allows wins. Leave out `sv2/component/network` instead, and `sv2/component/localhost` too to close this Mac's addresses.

For example, this makes a directory of the workspace read-only:

```scheme
(include "sv2/default")
(deny file-write* (subpath "$WORKSPACE/vendor"))
```

Written before the include, the same deny would do nothing.

`sv2 policy check`, `policy edit` and `profile set` name the rule, its file and line, and what to do. To keep such a rule as it is, write a comment on the line above it:

```scheme
;; sv2-accept: never-applies
(deny file-write* (subpath "$HOME/.ssh"))
(include "sv2/default")
```

The accepted words are `never-applies` and `does-not-undo`.

A rule of yours that overrides one of sv2's is reported as a note, and nothing is refused: that is what a policy is for.

## When a policy applies

After modifying a policy with `sv2 policy edit`, run the `sv2 profile set` command to use it with a sandbox profile. `sv2 run` and `sv2 doctor` tell you when a profile's policy file has changed since it was set.

## Denials in the system log

Each time a sandbox refuses something, macOS writes a line to the system log. sv2 ends that line with a tag that says whose session was refused and which rule refused it:

```text
Sandbox: cat(4242) deny(1) file-read-data /Users/Shared/notes.txt
sv2:pat-work-0A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D/builtin:basic-read:20
```

The tag is `sv2:USER-PROFILE-SESSION/SOURCE`: your user name on the Mac, the profile, the session's `SV_SESSION_ID`, and where the rule that refused is:

| SOURCE | The denial came from |
|---|---|
| `unlisted` | No rule allowed it. A rule in a policy can. |
| `builtin:COMPONENT:LINE` | A deny in one of sv2's components, at that line of it (`sv2 policy show sv2/component/COMPONENT`). |
| `policy:LINE` | A deny in the profile's policy. LINE counts the rules and includes of the policy as it was set, one a line, with the includes of your own policies put in their place. |
| `required:LINE` | A deny no policy can undo, such as `/Library/Keychains`, or this Mac's SSH ports, which only [SSH to self](@/docs/sv2/ssh-to-self.md) opens. |

Every deny of a profile's sandbox file carries the tag; a session that started before the `sv2 install` that added tags logs denials without one. The tag is always the last line of the message: a file name can hold a line break, so a line before it that looks like a tag can be part of a path. A session cannot write a Sandbox line with another session's tag; a sandbox cannot start another.

To see a session's denials, run `sv2 audit` on the Mac, not in a sandbox: it groups them by session and names the rule that refused each (see [Troubleshooting](@/docs/sv2/troubleshooting.md#a-command-fails-in-a-sandbox-see-what-was-refused)). The raw lines are there too:

```bash
log show --last 1h --predicate 'sender == "Sandbox" AND eventMessage CONTAINS "sv2:"'
log stream --predicate 'sender == "Sandbox" AND eventMessage CONTAINS "sv2:"'   # as they happen
```

Some Macs show denials in `log stream` but don't keep them, so `log show` finds none there. That is why each session records its own: a recorder follows `log stream` for the session's tag while it runs and saves what it reads for `sv2 audit` (see [Troubleshooting](@/docs/sv2/troubleshooting.md#a-command-fails-in-a-sandbox-see-what-was-refused)).

**Who can read it.** The system log is readable by every administrator of this Mac, so they can see your user name, your profile names, the session IDs, and what each session was refused, paths included, as they could already see the denials themselves.

**The session record.** Before each session starts, sv2 writes down what it knows of it in `~/.local/state/sandvault2/audit/sessions/SESSION.session`, readable by you alone: the session ID, the profile, what the session was for and the command you gave sv2, when it started, the terminal it was started in and that terminal's session leader, sv2's process ID, the policy and its fingerprint, the version of the profile's sandbox file, and, for a session run with `--audit-recorder=off`, that it had no recorder. With it, a tag's session ID tells which of your sessions it was, and the fingerprint tells whether the policy has changed since, which would make a tag's line number out of date. Records older than 30 days are removed when `sv2 audit` runs.

## Rules from what a session was refused

`sv2 audit suggest` prints, from a session's denials, rules you could copy into a policy of your own. Run it on your Mac, not in a sandbox; it takes the sessions as `sv2 audit` does:

```bash
sv2 audit suggest --session 0A1B2C3D   # one session
sv2 audit suggest -p work --last 2h    # every session of profile work in the last 2 hours
sv2 audit suggest                      # every session of the last hour
```

Every line it prints is a comment or a rule, so it reads as a policy. Each distinct denial gets what was seen (the operation, what it was refused, how often, by which processes) and then one of these, by tier:

| Tier | What it prints |
|---|---|
| `unlisted`, of `file-read*`, `file-write*`, `mach-lookup` or `network-outbound` | A rule, and a comment saying what else it lets through. A file or socket is named by its exact path (`literal`), from `$HOME` or `$WORKSPACE` when it is in the profile's; a Mach service by its name; an IP connection by its port, for every host, as the log does not name the host. |
| `unlisted`, of any other operation | No rule: a policy can allow `iokit-open`, `sysctl-write`, `network-bind` and the like only for everything, not for one target. |
| A deny of a built-in or of your policy | No rule text, only the deny and what allowing it would expose. It was refused on purpose; if you mean to undo that, write the rule yourself. |
| A fixed deny (`required`) | No rule: no policy can undo this, by design. |
| A dangerous target, whatever the tier | A warning with its reason, and no rule. |

The dangerous targets are a short list reviewed in sv2: `.ssh` and `.gnupg` folders of any account, keychains of any account (`Library/Keychains`), writes under `/opt/homebrew` and `/usr/local`, `LaunchAgents` and `LaunchDaemons`, usbmuxd (`/var/run/usbmuxd`, `com.apple.usbmuxd`), and the Mach services of the keychains, Launch Services, the window server and the privacy grants (`tccd`).

How often a denial was seen never changes its tier. A count shows that something happens, not that allowing it is safe: an agent someone else steers can ask for `~/.ssh` forty times.

A path or name a session chose can hold characters a policy's strings cannot: a `"`, a `\`, a control character, a `$`. Such a denial gets no rule and a line saying why; in comments, control characters and those that hide or turn text around are written as escapes.

`sv2 audit suggest` prints and nothing else: it writes no policy and nothing under `~/.config/sandvault2/`. Copy the rules you agree with into a policy of your own (`sv2 policy new NAME --from sv2/default`, or `sv2 policy edit NAME`), then `sv2 policy check NAME` and `sv2 profile set PROFILE --policy NAME`. Run the command again: a program often asks for the next thing only once the first is allowed.

## From a denial to a rule that fixes it

Each denial of a session can be a test of the rule you write for it. On your Mac, not in a sandbox:

```bash
sv2 audit --session 0A1B2C3D                                 # 1. what the session was refused
sv2 audit --session 0A1B2C3D --save ~/refused.json           #    saved, as JSON
sv2 audit suggest --session 0A1B2C3D                         # 2. rules that could allow them
sv2 policy edit NAME                                         # 3. write the ones you agree with
sv2 policy check NAME --replay ~/refused.json                # 4. which it allows now
sv2 profile set PROFILE --policy NAME                        # 5. use it, and run the command again
```

`--save FILE` writes the session's distinct denials, as `sv2 audit --session` shows them, as JSON: what `sv2 audit --session ID --json` prints. Known noise is left out; `--all` keeps it, each entry of it with `"noise": true`. The file is yours alone (mode 0600); save it in a folder of yours, not in a workspace, where a sandbox could change it. It does not replace a file that is there, or follow a link there, and says so; `--force` replaces it, and says it did.

The file is version 2 of the format (`"sv2-denials": 2`):

```json
{
  "sv2-denials": 2,
  "session": "F24AA680-A96B-49F7-9C34-13BEB1A570E0",
  "host-user": "pat",
  "profile": "default",
  "policy": "sv2/default",
  "policy-changed": false,
  "started": "2026-12-24T07:51:58-08:00",
  "state": "ended",
  "ended": "2026-12-24T07:52:02-08:00",
  "terminal": "ttys004",
  "command": ["sh", "/bin/zsh", "-c", "cat /Library/Keychains/apsd.keychain"],
  "reports": 11,
  "hidden-noise": 4,
  "not-understood": 0,
  "denials": [
    {
      "operation": "file-read-data",
      "target": "/Library/Keychains/apsd.keychain",
      "source": "required:50",
      "count": 1,
      "processes": ["cat"],
      "first-seen": "2026-12-24T07:51:59.204-08:00",
      "last-seen": "2026-12-24T07:51:59.204-08:00",
      "allowable": false,
      "rule": {"kind": "required", "part": "last", "line": 50,
               "text": "(deny file-read* (subpath \"/Library/Keychains\"))"}
    }
  ]
}
```

For each denial, `operation`, `target`, `source` (the rule, as the tag names it: `unlisted`, `builtin:NAME:LINE`, `policy:LINE` or `required:LINE`) and `count` are version 1's keys, which sv2 wrote before. Version 2 adds the processes that met it, when it was first and last seen, whether a rule in your policy could allow it (`allowable`), the rule (`kind`, and `part` or `component`, `line`, `text` when the rules are as they were in the session, and `note`), and `remedy` when sv2 knows one. At the top it adds whether the policy has changed since the session, when it started and ended, its terminal, the command, how many reports there were, how many known-noise denials were left out, and how many lines of the log were not understood; and, for one of the sessions sv2 runs for itself, `sv2-itself`, what it was for (such as `unpack home`); and, for a session run with `--audit-recorder=off`, `"recorder": "off"` (`"not-admin"` for one of a user who was not an administrator); `recording-stopped` (`at` and `why`) when its recording stopped before it ended; `unreadable-lines` when lines of its saved log could not be read; and `write-dirs`, the directories of the workspace the session could write (the whole workspace being one), from its record. A denial whose target is on sv2's danger list has `"allowable": false` and `danger`, why. `started` is when the session started and `ended` when `sv2 audit` first saw it ended.

`sv2 policy check NAME --replay FILE` reads version 1 and version 2 files alike: it uses version 1's keys, and `write-dirs` when the file has it. A session started with `--write-scope=project`, `--write-dir` or `--write-repo` could write only some directories of the workspace, so replay gives the sandbox those (as `SV_WRITE_N`), and a write refused only because it was outside them is still refused. A file without `write-dirs` (saved by an older sv2, or of a session whose record has none) does not say, so replay lists a write in the workspace as one it cannot tell, never as allowed. It reads the file strictly, as it is a session's paths and names: exactly the keys of its version, each once and of its type, within size limits, and it refuses a version it does not know. It checks the policy as `sv2 policy check NAME` does, then loads it as the profile in FILE would have it, under `sandbox-exec` as you, and asks the sandbox about each denial without doing it. It needs no session and no password. It prints how many are allowed now and how many still refused, lists each one still refused with the rule that refused it when it was recorded, counts those refused by one of sv2's fixed denies, which no policy can undo, and lists those it cannot tell.

What replay cannot tell you:

- **What comes next.** A program that was refused stopped there; once allowed, it may ask for something else. A fix often takes a few rounds of steps 1 to 5.
- **Operations it cannot ask about.** Replay answers for these operations, which the sandbox answers reliably without doing them:

  | Operation | Answered for |
  | --- | --- |
  | `mach-lookup` | any service |
  | `file-read-data`, `file-write-data` | a path that exists |
  | `file-read-metadata` | a path that exists; a symbolic link is asked about itself, as the denial names it |
  | `file-write-create` | a path that exists now (made since the session, for example) |
  | `network-outbound` | a unix socket that exists |

  Any other operation, such as `file-write-unlink` or `process-exec`, and a connection to an address, is listed as one it cannot tell.
- **Paths it cannot reach.** The sandbox says "refused" for a path that does not exist, or that you cannot reach (a folder you cannot open, such as one in the sandbox's home), whatever the policy says. Such a denial is listed as one it cannot tell, never as still refused. So is a file the session would have created and that still does not exist: asked about its folder instead, the sandbox can answer wrongly, since a rule can name the file alone.
- **The rule that still refuses.** The sandbox says whether, not which rule; the rule shown is the one that refused it when it was recorded, by its line then.

The saved file holds paths and names a session chose, so `--replay` reads it strictly: a file that is not exactly what `--save` writes, larger than 4 MiB or with more than 10,000 denials, is refused whole, with what is wrong with it. Nothing in it is run or opened; its paths are only given to the sandbox and looked up, to see whether they exist.

## Not there yet

- A narrower reading of files, `sv2/component/read-system`.
- The built-in policy `sv2/strict`, which uses `read-system`.

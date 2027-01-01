+++
title = "Policies"
description = "Choose, write and check the rules a profile's sv2 sandbox is given."
weight = 30
+++

A policy sets what a sandbox may read, write and connect to. Each profile has one.

> **Warning:** Every rule you add to a policy is something a misled agent can use against you. A folder it can write, it can damage. A file it can read, it can send out, unless the policy also blocks the network. Allow as little as you can.

## Choose a built-in policy

```bash
sv2 profile set work --policy sv2/no-internet   # change a profile
sv2 profile add web --policy sv2/default        # or choose when you make one
sv2 profile list                                # see which one each profile uses
```

| Policy | What it does |
|---|---|
| `sv2/default` | The [default](#the-default-policy). Internet access, but none to your files. |
| `sv2/no-internet` | Blocks other computers. Most agents need the internet and won't work. See [No internet](@/docs/sv2/no-internet.md). |
| `sv2/default-ios` | Adds the iOS simulator. **Apps in the simulator escape the sandbox rules.** See [iOS simulator](@/docs/sv2/ios-simulator.md). |
| `sv2/default-ps` | Adds `ps`, `pgrep` and `pkill`. **The agent can read every user's command lines.** See [Process list](@/docs/sv2/process-list.md). |
| `sv2/default-ssh-to-self` | Adds SSH logins from this Mac. **The agent can leave the sandbox rules.** See [SSH to self](@/docs/sv2/ssh-to-self.md). |
| `sv2/default-ssh-remote` | The same, and allows logins from other computers. |

### When a policy applies

A policy takes effect when you run `sv2 profile set`, for sessions you start afterwards. Editing a policy's file changes nothing until you set it again.

If the profile has programs running, `sv2 profile set` asks whether to end them. Answer no to leave them running under the old policy.

## The default policy

Under `sv2/default`, a sandbox can:

- read system files, applications and its workspace;
- write its home folder, temporary folders and its [whole workspace](@/docs/sv2/usage.md#what-a-session-writes);
- connect to the internet and to programs on this Mac.

It can't read your home folder, other users' homes, external disks or keychains. It can't use this Mac's SSH port, `ps`, `pgrep`, `pkill` or the iOS simulator.

## Write your own policy

### Writing a policy with questions

```bash
sv2 policy new mine
```

`sv2` asks what the sandbox may use, and shows your answers before it writes anything:

1. **The network.** Say whether it may use the internet. If not, say whether it may connect to this Mac (for development servers, the browser and local models). Answer no to both to turn off IP networking.
2. **Chromium and Chrome.**
3. **Your folders.** List any it may read, and any it may read and write.

Then give the policy to a profile:

```bash
sv2 profile set work --policy mine
```

After you upgrade `sv2`, run `sv2 policy new mine --again` to rebuild the policy from the new defaults with the same answers. This works until you edit the rules by hand.

### Example: let a sandbox read a folder of yours

Policies are text files. This one is the default policy with one more rule:

```scheme
;; ~/.config/sandvault2/policies/reference.sb
(include "sv2/default")
(allow file-read* (subpath "/Users/Shared/reference"))
```

```bash
sv2 policy check reference
sv2 profile set work --policy reference
```

To let it write the folder too, use `(allow file-read* file-write* ...)`. Read [Writing outside the workspace](@/docs/sv2/usage.md#writing-outside-the-workspace) first.

The folder's own permissions still apply. A folder inside your home folder usually isn't readable by the sandbox's account, so a rule alone won't open it.

### Change a policy

```bash
sv2 policy edit mine                 # opens your editor
sv2 profile set work --policy mine   # apply it
```

`sv2 policy edit` saves your changes only if the policy has no mistakes. Built-in policies can't be edited. Copy one instead:

```bash
sv2 policy new mine --from sv2/default
```

### Commands

```bash
sv2 policy list                   # every policy and component
sv2 policy show NAME              # read one
sv2 policy show NAME --expanded   # the full rules it produces
sv2 policy new NAME               # write one
sv2 policy edit NAME              # change one
sv2 policy check NAME             # find mistakes, including rules that do nothing
sv2 policy rename OLD NEW
sv2 policy remove NAME            # can't be shortened
```

You can't rename or remove a policy that's in use.

## Rules

A policy contains only three kinds of line, and comments that start with `;`:

| Line | What it does |
|---|---|
| `(include "NAME")` | Adds the rules of another policy or component. |
| `(allow OPERATION ... FILTER)` | Allows something. |
| `(deny OPERATION ... FILTER)` | Blocks something. |

- **The last matching rule wins.** Put your own rules after the `include`.
- **Operations** you're likely to need are `file-read*`, `file-write*`, `network-outbound` and `mach-lookup` (which connects to a macOS service).
- **Filters** say what the rule applies to: `literal` (one exact path), `subpath` (a folder and everything in it), `prefix`, `global-name`, `global-name-prefix`, `remote` and `local`.
- **Paths** must be absolute, or start with `$HOME` or `$WORKSPACE`. These mean the sandbox's home folder and workspace, not yours. `$UID` is the user ID of the sandbox's account.

If you know Apple's `sandbox-exec` language, its other features aren't supported: no variables, conditions, patterns or imports.

### What a policy can't do

- **Limit the network to certain sites.** You can allow or block all other computers, this Mac, or a port. There's no way to allow only GitHub, for example.
- **Open certain things.** The keychains in `/Library/Keychains`, raw disks, packet capture and a few macOS services that mount disks or control the Finder are always blocked. This Mac's SSH port opens only with [SSH to self](@/docs/sv2/ssh-to-self.md).

A rule must use the broad form of an operation where one exists, such as `file-read*` and not `file-read-data`.

### Rules that do nothing

A rule in the wrong place can look like protection and have no effect. `sv2` checks for two common cases and refuses them:

- **A deny before the include that allows the same thing.** Put the deny after it. For example, to make a folder of the workspace read-only:

  ```scheme
  (include "sv2/default")
  (deny file-write* (subpath "$WORKSPACE/vendor"))
  ```

- **`(deny network*)` after `sv2/default`.** This doesn't close the network. Use `sv2/no-internet`, or answer no to the network questions in `sv2 policy new`.

If you're sure you want to keep such a rule, put `;; sv2-accept: never-applies` or `;; sv2-accept: does-not-undo` on the line above it. `sv2 policy check` tells you which.

### Reuse rules with components

A component is a file of rules that several policies can include. Yours go in `~/.config/sandvault2/components/NAME.sb`:

```bash
sv2 policy new component/papers
```

```scheme
(include "sv2/default")
(include "component/papers")
```

A profile needs a policy. You can't give it a component directly.

| Name | What it is |
|---|---|
| `sv2/NAME` | A built-in policy |
| `sv2/component/NAME` | A built-in component |
| `NAME` | A policy of yours |
| `component/NAME` | A component of yours |
| `agent/NAME`, `browser/NAME` | Rules that come with an [agent](@/docs/sv2/custom-agents.md#sandbox-rules) or a [browser](@/docs/sv2/custom-browsers.md#sandbox-rules) |

### Caveats

You can add a warning for anyone who uses your policy or component. `sv2` prints it when a profile is given the policy:

```scheme
;; sv2-caveat: Sessions can read the team's shared drive, secrets included.
(allow file-read* (subpath "/Volumes/Team"))
```

Keep it to one line, up to 600 bytes. To leave warnings out, add `--no-policy-warnings` to `sv2 profile set`. `sv2 policy show NAME` always lists them.

## From a denial to a rule that fixes it

When a sandbox blocks something an agent needs, you can find out what it was and write a rule for it. Run these on your Mac, not in the sandbox:

```bash
sv2 audit                                        # 1. find the session's ID
sv2 audit --session ID --save ~/refused.json     # 2. save what it was refused
sv2 audit suggest --session ID                   # 3. see rules that could allow it
sv2 policy edit mine                             # 4. add the ones you agree with
sv2 policy check mine --replay ~/refused.json    # 5. test them
sv2 profile set work --policy mine               # 6. apply the policy
```

Then run the command again. A program that gets past one refusal may meet another, so you may need to repeat this.

To try changes without stopping other sessions, answer no when `sv2 profile set` asks to end every process.

### Rules from what a session was refused

> **Warning:** Don't copy a suggested rule only because something was refused many times. A misled agent can ask for your SSH keys over and over. Ask whether the program really needs it.

`sv2 audit suggest` only prints rules. It doesn't change a policy. A comment with each rule says what else the rule would let through.

For some refusals it prints no rule, and says why:

- it's dangerous to allow, such as SSH keys, keychains, Homebrew's folder or programs that start at login;
- a policy blocks it on purpose;
- no policy can allow it;
- it could be allowed only for everything, not for the one thing that was refused.

To see suggestions for more than one session, use `sv2 audit suggest -p work --last 2h`.

### What the replay can't tell you

`sv2 policy check --replay` tests your policy against the saved refusals without running the command. It lists each as allowed now, still refused, or one it can't tell. It can't tell about:

- files that don't exist, or that your account can't open, such as those in the sandbox's home folder;
- connections to network addresses;
- deleting files and running programs.

For those, apply the policy and run the command again.

Save the file in a folder of yours, not in a workspace, where a sandbox could change it. `--save` doesn't replace an existing file unless you add `--force`. See [Audit JSON format](@/docs/sv2/audit-json.md) for what the file contains.

## Denials in the system log

`sv2 audit` is the easiest way to see what was refused. macOS also writes each refusal to its system log, where `sv2` adds your username, the profile, the session's ID and the rule.

**Every administrator of this Mac can read that log,** including the paths a session was refused.

To search it yourself:

```bash
log show --last 1h --predicate 'sender == "Sandbox" AND eventMessage CONTAINS "sv2:"'
log stream --predicate 'sender == "Sandbox" AND eventMessage CONTAINS "sv2:"'   # as they happen
```

Some Macs don't keep refusals, so `log show` may find nothing.

Each entry ends with a tag, `sv2:USER-PROFILE-SESSION/SOURCE`. `SOURCE` says what refused it:

| Source | What refused it |
|---|---|
| `unlisted` | No rule allows it. You can add one. |
| `builtin:COMPONENT:LINE` | A rule of `sv2`'s. Read it with `sv2 policy show sv2/component/COMPONENT`. |
| `policy:LINE` | A rule of your policy. |
| `required:LINE` | A limit no policy can remove. |

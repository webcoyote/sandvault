+++
title = "Process list"
description = "Why ps, pgrep and pkill are refused in an sv2 sandbox by default, what they would show an agent, and how to allow them for a profile."
weight = 35
+++

Under the default policy, a sandbox can't run `ps`, `pgrep` or `pkill`. On macOS these show the full command line of every process of every user, and command lines often hold secrets.

## What the process list shows

On macOS, `ps` and `pgrep` show any user:

- every process on the Mac, yours and root's included;
- each one's whole command line: the program and all its arguments.

A password, token or key given to a program as an argument is in that list for as long as the program runs:

```bash
curl -H "Authorization: Bearer ghp_..." https://api.github.com/user
mysql --password=hunter2
```

An agent in a sandbox that can run `ps` can read those while you run them in your own terminal, and the sandbox has the network to send them anywhere. So `sv2/default` leaves `ps`, `pgrep` and `pkill` out.

## What a sandbox can still do

- **Start, stop and signal its own processes.** `kill PID`, `kill %1`, `jobs`, `wait` and `$!` work as usual. Use them where a script would use `pgrep` or `pkill`.
- **See that other processes exist.** A program can still ask macOS for the PID, name and program path of every process. sv2's policies don't close that. It can't get the arguments of another user's processes that way: macOS gives a program the arguments of its own user's processes only.

## What stops working

Tools and scripts that call `ps`, `pgrep` or `pkill` fail in a sandbox:

- `ps` fails with `Operation not permitted`.
- `pgrep` and `pkill` print `sysmon request failed with error: sysmond service not found` and `Cannot get process list`, and exit with status 3.

A script that finds a process's children with `pgrep -P` and then ends them will end only the parent.

## Allow the process list for a profile

If a profile's tools need the process list, and you accept that its sandbox can read every command line on this Mac, give it the policy `sv2/default-ps`:

```bash
sv2 profile set work --policy sv2/default-ps
```

`sv2/default-ps` is `sv2/default` with one more component, `sv2/component/process-list`. To allow it in a policy of your own, include the component:

```scheme
;; ~/.config/sandvault2/policies/mine.sb
(include "sv2/default")
(include "sv2/component/process-list")
```

The change applies to sessions you start afterwards. See [Policies](@/docs/sv2/policies.md).

## Limits

- **Keep secrets out of command lines anyway.** Any user of your Mac, and any program you run, can read them. Pass a secret in an environment variable, a file or standard input.
- **Profiles with the iOS simulator.** Code that runs in the simulator isn't held by the sandbox profile, so it can run `ps` whatever the policy says. See [iOS simulator](@/docs/sv2/ios-simulator.md#what-the-simulator-policy-grants).
- **Names and paths stay visible.** A sandbox can tell which programs you run, though not with which arguments.
- **A sandbox's own command lines.** Sessions of the same profile run as one account and can read each other's arguments.

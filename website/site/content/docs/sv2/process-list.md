+++
title = "Process list"
description = "Why ps, pgrep and pkill are refused in an sv2 sandbox by default, what they would show an agent, and how to allow them for a profile."
weight = 35
+++

On macOS, `ps` shows the full command line of every program that every user is running. Those often contain secrets:

```bash
curl -H "Authorization: Bearer ghp_..." https://api.github.com/user
mysql --password=hunter2
```

If an agent could run `ps` while you run one of these in your own terminal, it could read the password or token and send it to someone. So by default a sandbox can't run `ps`, `pgrep` or `pkill`.

## Allow the process list for a profile

If a profile's tools need these commands, and you accept that its agent can read every command line on this Mac:

```bash
sv2 profile set work --policy sv2/default-ps
```

It applies to sessions you start afterwards.

To allow it in a [policy](@/docs/sv2/policies.md) of your own, add one line:

```scheme
(include "sv2/default")
(include "sv2/component/process-list")
```

## If a tool fails without it

- `ps` says `Operation not permitted`.
- `pgrep` and `pkill` say `Cannot get process list`, and exit with status 3.

You may not need the process list. A session can always start and stop its own processes, so scripts can use `kill PID`, `kill %1`, `jobs`, `wait` and `$!` instead.

Watch for cleanup scripts that use `pgrep -P` to find child processes. They stop the parent but leave the children running.

## What a sandbox can still see

- **The names of your programs.** A sandbox can always list running programs and their paths, though not their arguments.
- **Command lines in its own profile.** Sessions of one profile can read each other's.
- **Everything, if the profile has the iOS simulator.** Apps in the [simulator](@/docs/sv2/ios-simulator.md#what-the-simulator-policy-grants) can run `ps` whatever the policy says.

Other users of your Mac can read your command lines too. Pass secrets to programs in a file, an environment variable or standard input.

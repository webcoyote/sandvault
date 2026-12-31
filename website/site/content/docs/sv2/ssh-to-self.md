+++
title = "SSH to self"
description = "Let an sv2 sandbox log in to its own account over SSH, outside sandbox-exec: what it opens, the two policies that do it, and their caveats."
weight = 37
+++

Under every other policy a sandbox can't connect to this Mac's SSH port, and sshd refuses a login as a sandbox account from anywhere. The policies on this page lift both for one profile, so that its sessions can `ssh localhost` and get a shell as their own account.

That shell is **not under `sandbox-exec`**. None of the policy's rules apply to it, and `sv2 audit` doesn't see what it does. What's left between it and the rest of your Mac is the account: it can read and write what macOS file permissions let any other account of this Mac read and write. Use this for a tool that can't run under `sandbox-exec`, when the account's own isolation is enough for it.

## The two policies

| Policy | sshd takes a login as the account |
|---|---|
| `sv2/default-ssh-to-self` | from this Mac only: `127.0.0.1` and `::1` |
| `sv2/default-ssh-remote` | from any address, as for any other account of this Mac |

Each is `sv2/default` with one component more: `sv2/component/ssh-to-self` or `sv2/component/ssh-remote`. These components have no rules. The helper reads them as marks: a profile whose policy includes one gets no deny of this Mac's SSH ports in its sandbox file, and its account leaves the group sshd refuses.

```bash
sv2 profile set work --policy sv2/default-ssh-to-self
```

To open SSH in a policy of your own, include the component:

```scheme
;; ~/.config/sandvault2/policies/mine.sb
(include "sv2/default")
(include "sv2/component/ssh-to-self")
```

With both components in one policy, `ssh-remote` decides, and only the caveats that are true of it are printed.

## Caveats

When a profile is given one of these policies, `sv2 profile add` and `sv2 profile set` print its caveats after what they did:

```text
sv2: Caveats of policy sv2/default-ssh-to-self (--no-policy-warnings leaves these out)
  caveat:      This policy gives the agent a way out of the sandbox. The agent
               can ssh to localhost and get an ordinary shell without
               sandbox-exec and without auditing by sv2. ...
               (from sv2/component/ssh-to-self)
```

Two of them are easy to miss:

- **"From this Mac only" is not a wall against the network.** sshd refuses other hosts, but a session can listen on the network and proxy connections to sshd, which then sees a login from `127.0.0.1`. An agent that wants to let someone in can. The limit stops logins nobody in the sandbox helps with.
- **A session can reach sshd as any account, yours included.** It can guess at your password, and use any key it holds. Have a strong password, or turn off password logins for every account of this Mac. Before you do, make sure any account you log in to over SSH has a key:

  ```bash
  printf 'PasswordAuthentication no\nKbdInteractiveAuthentication no\n' |
    sudo tee /etc/ssh/sshd_config.d/010-no-passwords.conf
  ```

  Both lines are needed: macOS can ask for a password by either way. There's nothing to restart, as sshd reads the file at each connection. `sv2 doctor` gives this command too, for as long as sshd takes a password for your account and one of your profiles can reach it.

`sv2/default-ssh-remote` has more to say. The agent can write the account's `~/.ssh/authorized_keys`, so it can let in whoever it gives a key, from wherever this Mac's sshd can be reached, for as long as the profile has the policy. Keep sshd out of reach of networks you don't trust: use the firewall, or the network itself. Remote Login's "Allow access for" setting doesn't do this: it limits which accounts can log in, not where from.

`sv2 policy show POLICY` lists a policy's caveats every time. To leave them out when a policy is set, give `--no-policy-warnings`, before the command or anywhere in `sv2 profile`:

```bash
sv2 --no-policy-warnings profile set work --policy sv2/default-ssh-to-self
sv2 profile set work --policy sv2/default-ssh-to-self --no-policy-warnings
```

A policy or component of your own can have caveats too. See [Caveats](@/docs/sv2/policies.md#caveats).

## Logging in

1. Turn on Remote Login: System Settings > General > Sharing. If it allows only some users, add the profile's account (`sv2-USER-PROFILE`), or macOS closes the connection without saying why:

   ```bash
   sudo dseditgroup -o edit -a sv2-USER-PROFILE -t user com.apple.access_ssh
   ```

   `sv2 profile remove` takes it off that list again.
2. In a session, give the account a key it accepts, and log in:

   ```bash
   ssh-keygen -t ed25519 -N '' -f ~/.ssh/id_ed25519
   cat ~/.ssh/id_ed25519.pub >> ~/.ssh/authorized_keys
   ssh localhost
   ```

Under `sv2/default-ssh-to-self`, a login to any other address of this Mac, such as its address on your network, is refused: sshd sees it come from that address, not from `127.0.0.1`.

`sv2 doctor` says which profiles sshd takes a login as, and from where, whether that's what their policies say, and whether Remote Login's list of users leaves one out.

## Turning it off

Set another policy:

```bash
sv2 profile set work --policy sv2/default
```

sshd refuses the account again, and new sessions can't reach the SSH port. Shells that are already logged in keep running: answer yes when `sv2 profile set` offers to end every process of the profile.

## Limits

- **Whoever has the account has the shell.** Every session of the profile, and under `sv2/default-ssh-remote` anyone the agent gives a key, gets the account's unsandboxed shell.
- **The shell isn't audited.** `sv2 audit` sees what sessions do, not what the shell does.
- **The account's own limits still hold.** It isn't in `staff` or the admin group, and it has no password.

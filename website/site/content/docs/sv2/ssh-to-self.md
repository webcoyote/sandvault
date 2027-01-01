+++
title = "SSH to self"
description = "Let an sv2 sandbox log in to its own account over SSH, outside sandbox-exec: what it opens, the two policies that do it, and their caveats."
weight = 37
+++

> **Warning:** This gives an agent a way out of the sandbox rules. It can open a shell that no policy limits and `sv2 audit` can't see. Only the separate macOS account still protects you. Use it only for a tool that can't run any other way.

By default, a sandbox can't connect to this Mac's SSH port, and nobody can log in to its account over SSH. The policies on this page remove both limits for one profile, so that a session can run `ssh localhost` and get an ordinary shell.

## What an agent could do with it

- **Read and write what any other user of this Mac can,** including shared folders and external disks. Your home folder stays closed.
- **Try to log in as you.** The agent can guess at your password, or use any key it has. Use a strong password, or [turn off password logins](#turn-off-password-logins).
- **Let someone else in.** With `sv2/default-ssh-remote`, the agent can add anyone's key, and they can log in from anywhere that can reach your Mac. With `sv2/default-ssh-to-self`, direct logins from other computers are refused, but an agent can still pass someone's connection through.

## Turn it on

| Policy | Who can log in to the sandbox's account |
|---|---|
| `sv2/default-ssh-to-self` | This Mac only, through `127.0.0.1` or `::1` |
| `sv2/default-ssh-remote` | Any computer that can reach this Mac |

Use `sv2/default-ssh-to-self` unless you need to log in from another computer.

1. Set the policy on a profile:

   ```bash
   sv2 profile set work --policy sv2/default-ssh-to-self
   ```

   `sv2` prints the policy's risks. Add `--no-policy-warnings` to leave them out.

2. Turn on Remote Login in System Settings > General > Sharing. If it allows only some users, add the sandbox's account:

   ```bash
   sudo dseditgroup -o edit -a sv2-USER-PROFILE -t user com.apple.access_ssh
   ```

   If you skip this, macOS closes the connection without saying why.

3. In a session, make a key and log in:

   ```bash
   ssh-keygen -t ed25519 -N '' -f ~/.ssh/id_ed25519
   cat ~/.ssh/id_ed25519.pub >> ~/.ssh/authorized_keys
   ssh localhost
   ```

Under `sv2/default-ssh-to-self`, use `localhost`. Your Mac's network address is refused.

If a login fails, run `sv2 doctor`. It shows which profiles can log in, and from where.

## Protect your Mac

### Turn off password logins

This stops an agent, or anyone else, from guessing passwords over SSH. It applies to **every account on this Mac**, so first make sure that any account you log in to over SSH has a key.

```bash
printf 'PasswordAuthentication no\nKbdInteractiveAuthentication no\n' |
  sudo tee /etc/ssh/sshd_config.d/010-no-passwords.conf
```

It takes effect at the next connection.

### Keep other networks out

If you use `sv2/default-ssh-remote`, use a firewall to keep networks you don't trust away from your Mac's SSH port. Remote Login's "Allow access for" setting doesn't do this. It limits which accounts can log in, not where from.

## Turn it off

```bash
sv2 profile set work --policy sv2/default
```

Answer **yes** when `sv2` offers to end every process of the profile. Otherwise, shells that are already logged in keep running.

## In a policy of your own

```scheme
;; ~/.config/sandvault2/policies/mine.sb
(include "sv2/default")
(include "sv2/component/ssh-to-self")
```

Use `sv2/component/ssh-remote` instead to allow logins from other computers. If a policy includes both, `ssh-remote` applies.

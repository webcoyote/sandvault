# Policy caveats, and SSH to self

What this change does, the decisions behind it, and what was and was not
verified. User-facing pages: `website/site/content/docs/sv2/ssh-to-self.md`
and the "Caveats" section of `website/site/content/docs/sv2/policies.md`.

## Why

sv2 keeps a session from logging in to its own account over SSH: a login
would give a shell outside `sandbox-exec`. Some users want that shell anyway,
for tools that cannot run under `sandbox-exec`, and accept that only the
account's own isolation is left. It should be possible, and the people who
turn it on should be told plainly what they turn on.

## Scope

1. **Caveats, for every policy.** A comment line `;; sv2-caveat: TEXT` in a
   policy or component. A policy has the caveats of its own text and of
   everything it includes, at any depth, built-ins and the user's own alike;
   a caveat said twice is listed once, where it is first said. Users may
   write them in their own policies and components.
2. **Printed when a profile is given a policy**: by `sv2 profile add
   --policy` and `sv2 profile set --policy`, after the block that says what
   was done (and, for `set`, before the question about processes still
   running under the old policy). Printed only, never asked.
3. **`--no-policy-warnings`**, a global flag that is never saved. It is
   taken out before the command (or after `run`), as `--color` is, and
   anywhere in `sv2 profile`, never from an agent's arguments
   (`args::take_policy_warnings`).
4. **`sv2 policy show`** lists a policy's caveats every time, flag or not:
   they were asked for.
5. **Two marks and two policies** that open SSH:

   | Component | Policy | sshd takes a login as the account |
   |---|---|---|
   | `sv2/component/ssh-to-self` | `sv2/default-ssh-to-self` | from 127.0.0.1 and ::1 only |
   | `sv2/component/ssh-remote` | `sv2/default-ssh-remote` | from any address |

   Each policy is `sv2/default` and its mark. Both marks carry caveats;
   `ssh-remote`'s say that the agent controls `authorized_keys`, so it can
   let anyone in from wherever sshd is reachable. With both in one policy,
   `ssh-remote` decides, and what only `ssh-to-self` says is left out of
   the caveats: it is not true of that policy.

"From this Mac only" is what sshd does, not a wall: a session can listen on
the network and relay to sshd, which sees 127.0.0.1 (measured). A session can
also reach sshd as any other account, the user's own included. Both are
caveats; neither is prevented.

Out of scope: overriding the policy for one `sv2 run` (decided: profile-only
for now). When that comes, it prints the policy's caveats the same way.

## Design

### Caveats (`sv2_common::policy`)

- `caveats_in(text)`: the caveats of one text with their lines. A key with
  nothing after it, more than 600 bytes, or control characters is an error at
  its line. `expand_one` calls it, so `policy check` and `policy edit` report
  a bad caveat as they report any other mistake, and a policy with one cannot
  be set.
- `caveats(name, read)`: the walk over includes. Built-ins are read from
  sv2's own text; the user's through `read`, as for `expand_placed`.
- The helper never sees caveats. They are `sv2`'s to print, from the files
  as they are when the policy is set.

### The marks

The components have no rules. The helper decides from the kept policy, with
`Kept::ssh_login()` (`Refused`, `FromThisMac`, `FromAnywhere`), which reads
the built-ins it includes, so it survives the expansion of the user's
includes and cannot be faked by a caveat or a comment.

Two things follow from a mark, and both are needed: without the second, a
session reaches sshd and is refused.

1. **The sandbox file**: `policy::parts` writes no SSH port rules, and in
   their place a line `;; sv2-ssh-open: NAME (sshd: login ...)`. `launch`
   skips `check_ssh_ports_closed` for such a profile.
2. **sshd**: the drop-in is still the same file for every account. What
   changes is which group the account is in:

   | `SshLogin` | `sv2-sandboxes` | `sv2-sshself` |
   |---|---|---|
   | `Refused` | member | not |
   | `FromThisMac` | not | member |
   | `FromAnywhere` | not | not |

   The drop-in (version 2) adds, after the existing block:

   ```text
   Match Group sv2-sshself Address *,!127.0.0.1,!::1
       DenyGroups sv2-sshself
       (the same refusals as the sv2-sandboxes block)
   ```

   `DenyGroups sv2-sandboxes` is global and cumulative, so no `Match` block
   can exempt one member; leaving the group is the only way out. The new
   group's name has one dash, so it can never be an account's name, as with
   `sv2-sandboxes`.

`set_ssh_groups` joins the new group before it leaves the old one, so on the
way the account is never refused less than by both. `write_with_ssh_groups`
orders the two steps so that a profile is never more open than either state:
closing changes the groups before the file, opening writes the file first.
After a change it runs `dscacheutil -flushcache`. sshd saw every change at
the next login without it (6 of 6, macOS 27.2); it is kept as harmless.

`install` creates `sv2-sshself` (ID from the registry's allocator, as for
`sv2-sandboxes`), puts every account in `sv2-sandboxes` as before, then moves
each to the groups its kept policy says once its file is rendered; a policy
that no longer renders leaves its account refused. `profile remove` purges
the account from both groups; `uninstall` deletes both groups. Removal also
takes the account off Remote Login's list of users (`com.apple.access_ssh`,
or `-disabled` while every user is allowed), where the user may have put it:
entries are by name, and a later profile of the name would have had it.

### `sv2 doctor`

It asks `sshd -T` about each account twice, with `addr=192.0.2.1` and with
`addr=127.0.0.1`: a `Match` block with `Address` applies only when an address
is given (without one, sshd skipped the block, measured). Each account is
judged against its own policy (`judge_sshd`): refused everywhere, refused off
loopback, or taken from anywhere. A mismatch says to set the policy again.
When Remote Login allows only some users and the account is not one, doctor
says so and how to add it: PAM ends that login, which `sshd -T` cannot show.
When a policy lets a session reach sshd and sshd takes a password for the
caller's account, doctor notes it with the command that turns passwords off
(`judge_own_login`). sv2 does not do it: it is for every account of the Mac,
and can lock out a user who has no key.
The port check notes, instead of failing, a profile whose policy opens the
ports.

### Elsewhere

- `sv2 audit` no longer says "no policy can undo this" of the SSH port deny;
  it names the two marks.
- `policy show --expanded` says whether the helper closes the SSH ports or
  leaves them open, and lists the caveats.
- Version bumps: `HELPER_VERSION` 27, `SSHD_DROPIN_VERSION` 2, so installed
  machines are told to run `sv2 install`. `SANDBOX_PROFILE_VERSION` is
  unchanged: no existing policy renders differently.
- `sv2/default`'s description is shorter, so that `sv2 policy list` fits 80
  columns with the longer names.

## Verified

- `sshd -T` (OpenSSH 10.6, macOS) with the drop-in's text: for a member of
  the self group, logins from `127.0.0.1` and `::1` get the settings of any
  other account, and those from `10.0.0.5`, `192.168.1.20`, `fe80::1`,
  `::ffff:127.0.0.1` and `127.0.0.2` get every refusal and
  `DenyGroups sv2-sshself`. `Deny*` keywords are accepted inside `Match`.
  Kept as the helper's unit test `sshd_refuses_the_ssh_self_group_off_loopback`.
- Unit tests: caveat parsing, inheritance and de-duplication; the marks and
  `ssh_login`; render with and without a mark; the built-in policies are
  `sv2/default` and a mark; the drop-in's text; doctor's judgement per
  policy; flag parsing; the caveat block's text and width; completions.
- `sv2 policy show` and `policy list` output, run from this build.
- The website builds and `scripts/validate` passes.

- On a macOS 27.2 VM with Remote Login on: an upgrade from helper 26 with a
  profile; the groups after `install`, `profile add`, `set`, `remove` and
  `uninstall`; `ssh` from a session and from the host to 127.0.0.1, ::1 and
  this Mac's network address under each policy; the integration suite,
  `tests/root-checks` and the profile probes.

## Not verified

- A login from a second machine: "another address" above was this Mac's own
  network address.
- Removal from `com.apple.access_ssh-disabled` (Remote Login set to allow
  every user).

---
id: TASK-0028
title: 'sv2: Unix sockets of system daemons are open to a session'
status: Done
assignee:
  - '@claude'
created_date: '2026-11-28T05:30:09Z'
updated_date: '2026-11-28T21:08:11Z'
labels:
  - sandbox-hardening
  - sv2
dependencies: []
references:
  - sv2/crates/helper/src/base.sb
  - sv2/crates/common/src/lib.rs
  - >-
    https://github.com/eugene1g/agent-safehouse/blob/490d8d4bdc090029cad647a4057fe4a35115bf28/profiles/20-network.sb
priority: medium
type: enhancement
ordinal: 35000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`base.sb` has `(allow network*)`, which covers connecting to a Unix socket at any path; only the socket's own permissions decide. Several daemons leave theirs open to everyone. Measured on 2026-11-27 (macOS 26.7.3, as the current user under the rendered `base.sb`): a session connects to `/var/run/cupsd` (printing; `lpstat -r` answers), `/var/run/usbmuxd` (devices attached by USB) and `/private/tmp/warp_service` (a VPN client). agent-safehouse allows the network by address family and names the one socket a session needs, `/private/var/run/mDNSResponder`. With `(allow network*)` replaced by: outbound to `(remote ip)`, bind and inbound on `(local ip)`, mDNSResponder, and Unix sockets under the home, the workspace, `/private/tmp` and `/private/var/folders`, all 51 probes pass and `logger` works; cupsd and usbmuxd are refused. A socket another user leaves in `/private/tmp` still connects (the VPN client's does). One thing must change with it: the rule that closes this Mac's SSH port is written `(deny network* ...)`, and a rule that names an operation (`network-outbound`) beats a rule on `network*` wherever it stands, so with the narrower allows port 22 connected until the deny named `network-outbound` too (see the note of 2026-11-27 on TASK-0005). Not measured: a real session, with its tmux server, the account's own launchd sockets, and the browsers of `--chrome` and `--lightpanda`. TASK-0005 cuts `base.sb` into small policies, of which `network` is one; this belongs in that one. Found by TASK-0002.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 In a session, connecting to `/var/run/cupsd` and to `/var/run/usbmuxd` is refused by the sandbox, and a probe that fails if either connects is kept as a test
- [x] #2 This Mac's SSH port is still refused at every address with the narrower rules, and the helper still reads its port rules back before a session
- [x] #3 Each Unix socket path that stays allowed names the probe that fails without it, measured as the sandbox user in a real session
- [x] #4 What is decided about sockets of other users in `/private/tmp` is recorded with the reason
- [x] #5 The integration suite passes, with tmux, `--chrome` and `--lightpanda`
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. base.sb: replace (allow network*) with network-outbound (remote ip), network-bind/network-inbound (local ip); the SSH port denies right after (they already name network-outbound); then Unix sockets: connect to /private/var/run/mDNSResponder, bind and connect under the home, the workspace, /private/tmp, /private/var/folders.
2. Probes in tests/profile-probes.sh: denied cupsd and usbmuxd (skipped where no socket); allowed Unix socket in the home, in the workspace, tmux with its default socket (/private/tmp/tmux-UID).
3. Unit test: no network* rule, the Unix paths exactly these. Profile version 11 to 12, fingerprint updated.
4. Record the Unix socket decision, including other users' sockets in /private/tmp, in docs/SANDVAULT2.md under Sandbox profile.
5. Measure: profile_probes as the current user, with each Unix path taken out in turn; the integration suite with tmux, --chrome, --lightpanda. Cannot be done in this session: it runs inside a v1 sandbox, where sandbox-exec fails with sandbox_apply: Operation not permitted.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
2026-11-28. Written, not measured. This session is a v1 sandbox account inside sandbox-exec, so nested sandbox-exec is refused; three helper unit tests that call it fail here exactly as on HEAD, and profile_probes cannot run. cargo test (46 helper, 12 common pass), fmt and clippy are clean; shellcheck on profile-probes.sh is clean; the new Unix socket probe works outside a sandbox, and cupsd answers a connect from this v1 session, so the cupsd probe is not vacuous. Rules follow Apple's app sandbox form for a container: (allow network-bind network-outbound (subpath ...)). The SSH port deny already named network-outbound (since TASK-0005's note), so nothing changed there but the comment. Decision on other users' sockets in /private/tmp recorded in docs/SANDVAULT2.md (they stay reachable), pending Pat's agreement.

2026-11-28. Pat ran the verification: cargo test passes, the integration suite passes including tmux, --chrome and --lightpanda, and every other check. Pat agreed that other users' sockets in /private/tmp stay reachable, as recorded in docs/SANDVAULT2.md.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
base.sb allowed network*, which let a session connect to any Unix socket that its owner left open; cupsd and usbmuxd were reachable. IP networking is now allowed by name (outbound to remote ip, bind and inbound on local ip), with the SSH port denies after it (they already named network-outbound). Unix sockets: connect to mDNSResponder, and bind and connect under the home, the workspace, /private/tmp and /private/var/folders. Probes added: cupsd and usbmuxd refused; Unix sockets in the home and workspace; tmux with its default socket. A unit test pins the Unix socket paths and that no rule names network*. Profile version 11 to 12. Decided with Pat and recorded in docs/SANDVAULT2.md: a socket another user leaves open in /private/tmp stays reachable, since tmux's default socket is there, a rule cannot name an owner, and such a socket is open to every account anyway. Verified by Pat: cargo test and the integration suite with tmux, --chrome and --lightpanda. Commit bc24623.
<!-- SECTION:FINAL_SUMMARY:END -->

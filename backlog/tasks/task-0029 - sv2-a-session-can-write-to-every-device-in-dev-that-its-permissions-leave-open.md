---
id: TASK-0029
title: >-
  sv2: a session can write to every device in /dev that its permissions leave
  open
status: Done
assignee:
  - '@claude'
created_date: '2026-11-28T05:30:09Z'
updated_date: '2026-11-30T01:27:49Z'
labels:
  - sandbox-hardening
  - sv2
dependencies: []
references:
  - sv2/crates/helper/src/base.sb
  - >-
    https://github.com/eugene1g/agent-safehouse/blob/490d8d4bdc090029cad647a4057fe4a35115bf28/profiles/10-system-runtime.sb
priority: low
type: enhancement
ordinal: 36000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`base.sb` allows `file-write*` and `file-ioctl` on all of `/dev`, apart from raw disks and `bpf`, and leaves the rest to the permissions of each device. Measured on 2026-11-27 (macOS 26.7.3, as the current user under the rendered `base.sb`): `/dev/console`, `/dev/cu.debug-console`, `/dev/aes_0`, `/dev/nfsclnt` and `/dev/autofs_nowait` open for writing; all are writable by everyone (`/dev/console` has mode `--w--w-` for group and others). agent-safehouse names the devices a session writes to: `/dev/fd`, `stdout`, `stderr`, `null`, `tty`, `ptmx`, `dtracehelper`, and the names starting `/dev/tty` and `/dev/pty`; ioctl only on the terminal ones. With both rules of `base.sb` narrowed to that list, all 51 probes pass and the five devices above are refused. Not measured: a terminal in a real session (raw mode, window size, tmux, `script`), where the session has a terminal of its own; the probes run without one. The list uses a pattern (`regex`), which the built-in policies may use and a policy of the user may not (docs/SANDVAULT2-POLICIES.md). Found by TASK-0002.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 In a session, opening `/dev/console` and `/dev/cu.debug-console` for writing is refused by the sandbox, and a probe that fails if either opens is kept as a test
- [x] #2 Each device that stays writable, and each that stays open to ioctl, names the probe that fails without it, measured as the sandbox user in a real session
- [x] #3 An agent that puts the terminal in raw mode, tmux, and a change of window size work in a real session
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. Replace (subpath "/dev") in the file-write* and file-ioctl rules of base.sb with named devices: /dev/null, /dev/tty, /dev/ptmx, /dev/fd, /dev/stdout, /dev/stderr, and ^/dev/ttys[0-9]+$ (not ^/dev/tty, which also matches /dev/tty.debug-console and /dev/tty.Bluetooth-*).
2. Add a denied probe: writing /dev/console or /dev/cu.debug-console (and tty.debug-console).
3. Remove each listed device in turn, run profile_probes, keep only those a probe needs; add probes where a real need has none.
4. Add a raw-mode check to the terminal section of tests/integration (window size and tmux attach are already there).
5. Run profile_probes, and tests/integration if root is available.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Implemented (uncommitted, not yet measured):
- base.sb: file-write* on /dev narrowed to /dev/null, /dev/stdout, /dev/stderr, /dev/fd, /dev/tty, /dev/ptmx, ^/dev/ttys[0-9]; file-ioctl to /dev/tty, /dev/ptmx, ^/dev/ttys[0-9]. No $ anchor: fills_every_placeholder forbids $ in the profile. ^/dev/tty (agent-safehouse) was not used: it also matches /dev/tty.debug-console and /dev/tty.Bluetooth-Incoming-Port.
- Probes: "console devices refused for writing" (EPERM only; /dev/console, cu./tty.debug-console, aes_0, nfsclnt, autofs_nowait), "/dev/stdout, /dev/stderr, /dev/fd", "terminal: raw mode and window size (pty)", "write to the controlling terminal (/dev/tty)".
- Integration: raw mode, setting the window size, and a resize during the session.
- Unit test devices_only_where_named; profile version 12 -> 13, pin updated; docs/SANDVAULT2.md decision.
- Not measured: this session runs inside sandvault v1, where sandbox-exec cannot nest (sandbox_apply: Operation not permitted). profile_probes, the per-entry removal and tests/integration must run on the host.

2026-11-29: in a real sv2 session (sv2-pat-default) writing /dev/console, cu./tty.debug-console, aes_0, nfsclnt, autofs_nowait is refused (operation not permitted); /dev/null and /dev/stdout open. Integration suite (233 passed) runs profile-probes.sh in a real session. User checked by hand in a real terminal: tty is /dev/ttysNNN, writing /dev/tty, stty size across a resize, vim/less raw mode and redraw, tmux new/detach/attach, an agent's keys, Ctrl-C and resize: all work. Still to do for #2: remove each /dev entry of base.sb in turn and record which probe fails.

2026-11-29: added sv2/tests/dev-rule-checks for AC #2: on the host, takes each /dev entry of the allow file-ioctl/file-write* rules out of a copy of base.sb in turn, runs profile_probes, and reports which probes fail (exit 1 if an entry is needed by none). Parsing and the edit checked here on the real base.sb (10 entries found and neutralised); the probe runs themselves need the host. Shellchecked via scripts/tests-sv2.

2026-11-29 dev-rule-checks on the host (macOS 26.7.3): needed: ioctl /dev/ptmx, ioctl ^/dev/ttys[0-9], write /dev/null, /dev/fd, /dev/tty, /dev/ptmx, ^/dev/ttys[0-9]. Not needed by any probe: ioctl /dev/tty, write /dev/stdout, write /dev/stderr. Removed all three: /dev/stdout and /dev/stderr are links to fd/1, fd/2 and the rule is checked against the target (covered by subpath /dev/fd); opening /dev/tty yields the controlling /dev/ttysNNN, which the ttys pattern covers for ioctl. The /dev/tty probe was extended (tcsetattr echo off/on, TIOCGWINSZ, as ssh and editors do) so the ioctl conclusion rests on real use; it passes in a session under profile 15. Profile version 15 -> 16; devices_only_where_named updated; docs/SANDVAULT2.md decision updated. Not compiled here (no cargo in the session); dev-rule-checks to be rerun on the host to confirm, then AC #2.

2026-11-29 correction: the extended /dev/tty probe (tcsetattr echo off/on, TIOCGWINSZ) fails without ioctl on /dev/tty (Operation not permitted, profile_probes on the host): tcgetattr alone passed, which is why dev-rule-checks first reported the entry unneeded. ioctl /dev/tty restored; only write /dev/stdout and /dev/stderr stay removed. Pins updated (profile 16, fingerprint computed with FNV-1a over the rendered text, the method checked against both fingerprints the host printed).

2026-11-29 final: scripts/tests-sv2 on the host passed (unit tests, profile_probes, integration 233 passed) with profile 16. dev-rule-checks (macOS 26.7.3): all 8 entries needed, each by the probe its base.sb comment names (ioctl /dev/tty, /dev/ptmx, ttys; write /dev/null, /dev/fd, /dev/tty, /dev/ptmx, ttys). A first baseline failed once on the network probe 'Go program verifies TLS (gh)' and passed on rerun. Known cosmetic flaw: dev-rule-checks cuts a probe name at its first colon ('terminal: raw mode...' shows as 'terminal').
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
base.sb no longer allows writing or ioctl on all of /dev: writes only to /dev/null, /dev/fd, /dev/tty, /dev/ptmx and ^/dev/ttys[0-9]; ioctl only on /dev/tty, /dev/ptmx and ^/dev/ttys[0-9]. /dev/console, the debug consoles, aes_0, nfsclnt and autofs_nowait are refused (probe kept; seen refused in a real session). /dev/stdout and /dev/stderr were dropped as entries: they are links into /dev/fd. New sv2/tests/dev-rule-checks takes each entry out in turn and names the probes that then fail; all 8 are needed. The /dev/tty probe now changes terminal modes (as ssh does), which showed ioctl on /dev/tty is needed. Profile version 16. Verified on the host: scripts/tests-sv2 (integration 233 passed), dev-rule-checks, and by hand in a real terminal (raw mode, resize, tmux, an agent).
<!-- SECTION:FINAL_SUMMARY:END -->

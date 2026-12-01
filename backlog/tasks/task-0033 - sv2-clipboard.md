---
id: TASK-0033
title: 'sv2: clipboard'
status: Done
assignee:
  - '@claude'
created_date: '2026-12-01T17:02:08Z'
updated_date: '2026-12-01T18:57:51Z'
labels:
  - sv2
dependencies: []
references:
  - https://github.com/webcoyote/sandvault/issues/413
documentation:
  - docs/SANDVAULT2-CLIPBOARD.md
priority: medium
type: feature
ordinal: 47000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
In a session, `pbcopy` and `pbpaste` exit 1 (#413): the profile denies the pasteboard service, and a sandbox account has no pasteboard server of its own. Agent TUIs that copy through `pbcopy` (Claude Code copy-on-select, `/copy`) fail. A shared pasteboard is not the fix: reading it hands the agent whatever was last copied, writing it lets the sandbox plant a command the user pastes into a host terminal. Decided 2026-12-01 with the user: copy and paste within the sandbox always; transfers between the sandbox and the host clipboard only when the user starts them on the host; no always-on bridge on the host; OSC 52 written up as the route the sandbox already has.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Subtasks .01-.03 are Done
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Sandbox-only pbcopy/pbpaste in every session (.01), the OSC 52 and no-bridge write-up (.02), and user-started sv2 clipboard copy|paste (.03). No host bridge; no policy question, since OSC 52 cannot be stopped by sv2. Known limit: Apple Passwords items are not marked concealed, so paste does not refuse them.
<!-- SECTION:FINAL_SUMMARY:END -->

---
id: TASK-0031
title: 'sv2: migrate a profile from sv (v1) to sv2'
status: In Progress
assignee:
  - '@claude'
created_date: '2026-11-28T20:54:44Z'
updated_date: '2026-11-28T21:25:05Z'
labels:
  - sv2
dependencies: []
documentation:
  - docs/SANDVAULT2.md
  - README-SV2.md
priority: high
type: feature
ordinal: 38000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Users of sv (v1) need an easy way to move a profile to sv2. Their work lives in the v1 workspace `/Users/Shared/sv-$USER[-PROFILE]`; sv2 workspaces are `/Users/sv2/$USER/PROFILE`, and v1 profile `default` maps to sv2 `default`, profile P to P. A real v1 workspace holds about a million files, about 5% owned by the v1 sandbox account, so files must be renamed in place on the same volume, never copied. Decided with the user on 2026-11-28: v1 is prepared with `sv --fix-permissions` (v1 stays installed, so going back stays possible); the git identity is seeded automatically as v1 did; v1 `user/` is copied into `~/.config/sandvault2/home/` automatically (with safety filters); agent state in the v1 home (`/Users/sandvault-$USER`) is left for later. Agent logins cannot move (they are in each account's Keychain). v1 deploy keys are not migrated; the user makes new ones with `sv2 deploy-key`. Everything sv2 does must keep the rule at the top of docs/SANDVAULT2.md: host code never works inside a workspace or sandbox home, except `sv2 repair`; fixes inside the workspace run in a session as the sandbox account. The work is done through the subtasks.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 A v1 user can follow one documented sequence (README-SV2.md) to move each v1 profile to sv2, and the sequence back from sv2 to v1 is documented
- [ ] #2 After migration, git works in migrated repositories and worktrees inside an sv2 session
- [ ] #3 No step has host or root code read or write inside a workspace or sandbox home beyond what the design rule allows
<!-- AC:END -->

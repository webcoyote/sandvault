---
id: TASK-0012
title: 'sv2: Homebrew packaging, and upgrades when sv2 and the installed helper differ'
status: In Progress
assignee:
  - '@claude'
created_date: '2026-11-27T17:59:06Z'
updated_date: '2026-12-01T06:37:24Z'
labels:
  - sv2
dependencies: []
documentation:
  - docs/SANDVAULT2.md
priority: low
type: feature
ordinal: 12000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
sv2 can only be run from a source build. Built-in agent definitions are meant to live in `<prefix>/share/sandvault2/agents/`, a directory that does not exist until sv2 is packaged, so that lookup has never run under a real Homebrew prefix. The helper is installed outside the prefix by `sv2 install`, so after `brew upgrade` the new `sv2` meets an older helper and older root-owned artifacts; `sv2` and the helper compare artifact versions, and what the user is told and has to do in that case is not settled. Put off on 2026-11-26 until asked for.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 `brew install` gives a working `sv2` whose built-in agents are found under the prefix `share/` directory
- [ ] #2 After an upgrade that changes an artifact version, `sv2` says what is out of date and which command brings it up to date, and refuses to run a session against a helper it cannot work with
- [ ] #3 After an upgrade that changes no artifact version, sessions run with no extra step
- [ ] #4 README-SV2.md documents install and upgrade
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. Formula (../homebrew-core, new branch): rust build dep, fetch phase (cargo fetch, keeps deny_network_access!), cargo install sv2 to bin and sv2-helper to libexec, agents to share/sandvault2, arm64 only, caveats (pre-release; sv2 install after install/upgrade; sv2 uninstall before brew uninstall), test both --version.
2. sandvault-tap.sh: tarball from git archive (what GitHub ships, no target/), back up and restore the formula instead of git checkout, brew style.
3. sv2: the version-mismatch message names which artifacts differ (helper side), one clear line from sv2; verify a session is refused and an unchanged-artifact upgrade needs no step.
4. Versions stay independent (user): sv2 version bumped on its own; formula test checks each binary.
5. Docs: README-SV2 (pre-release, brew install/upgrade/uninstall), README.md mention, docs/SANDVAULT2.md packaging.
6. scripts/validate; host-side brew validation is the user's (sandbox has no sudo/brew).
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Done in sandvault: helper mismatch line names each differing artifact (install_version_differences, unit test); HELPER_VERSION 12->13; sv2 0.2.0 (versions independent per user); README-SV2 pre-release + brew install/upgrade/uninstall; README.md mention; SANDVAULT2.md Homebrew paragraph.
Done in ../homebrew-core (branch sandvault-add-sv2, uncommitted): formula with rust build dep, fetch phase, arm64, sv2/helper/agents, caveats, test; sandvault-tap.sh uses git archive, restores formula from a backup, derives REPO, runs brew style.
Verified in sandbox: formula cargo steps offline on a git-archive tarball; agents found via share/ through a symlinked bin (and test fails without share/). Not verified: brew install/test/audit, sv2 install from Cellar, a real upgrade (sandbox has no sudo/brew). 7 unit tests fail in the sandbox before and after the change (agent ownership, nested sandbox-exec).

Formula no longer arm64-only for the whole package (user, 2026-11-30): sv still installs on Intel. rust build dep is in on_arm; fetch, the sv2/helper/agents install, and the sv2 test steps run only when Hardware::CPU.arm?; on Intel the test checks bin/sv2 is absent. Caveats say Intel Macs get sv only. No stub sv2 on Intel. ruby -c passes; brew style could not run in the sandbox (no write access to the Homebrew prefix). The 'all' bottle line will become per-arch bottles when BrewTestBot rebuilds.
<!-- SECTION:NOTES:END -->

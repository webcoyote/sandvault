---
id: TASK-0026
title: fix gh-token naming
status: Done
assignee:
  - '@claude'
created_date: '2026-11-28T04:53:46Z'
updated_date: '2026-11-28T20:25:49Z'
labels: []
dependencies: []
ordinal: 37000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
sv2-sv2-pat-default: yuck
<!-- SECTION:DESCRIPTION:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. Name the token <account>-<YYYYMMDD> (e.g. sv2-pat-default-20261128) instead of sv2-<account>; the date keeps names unique (GitHub refuses duplicates), as v1 does.
2. Keep within GitHub's 40-char limit by trimming the account, not the date.
3. Unit-test the name; update the token_url test fixture.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Also reworded gh-token login step 2 to match v1's sv-gh-token: 'Only select repositories' is recommended as safest, with the reason (issue/PR text is untrusted input; a prompt-injected agent can leak what the token reads). Updated docs/SANDVAULT2.md.

Token prompt now echoes * per character (raw mode, Backspace/Ctrl-U erase, Ctrl-C restores the terminal and exits 130) instead of showing nothing; masked_key unit-tested.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
sv2 gh-token now pre-fills the GitHub token name as <account>-<YYYYMMDD> (e.g. sv2-pat-default-20261128) instead of sv2-<account> (sv2-sv2-pat-default). The local date keeps the name unique on GitHub, which refuses duplicate names even for expired tokens, matching v1's sv-gh-token. Past 40 characters the account part is cut and the date is kept. The token prompt now shows a * per character (Backspace/Ctrl-U erase, Ctrl-C restores the terminal), and login step 2 recommends 'Only select repositories' with the reason. Unit tests token_name and masked_key; token_url fixture updated; cargo test -p sv2 and clippy pass. Committed as 4d4e1ad. Follow-up to consider: deploy-key titles have the same doubling ('sv2 sv2-pat-default').
<!-- SECTION:FINAL_SUMMARY:END -->

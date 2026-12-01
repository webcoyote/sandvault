---
id: TASK-0005
title: >-
  sv2: policies: per-profile rules chosen by the host user, and a narrower rule
  for reading files
status: Done
assignee:
  - '@claude'
created_date: '2026-11-27T17:59:06Z'
updated_date: '2026-12-01T06:15:42Z'
labels:
  - sv2
  - deferred
dependencies: []
documentation:
  - docs/SANDVAULT2.md
  - docs/SANDVAULT2-POLICIES.md
priority: high
type: feature
ordinal: 33000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Each sandvault profile already has its own root-owned `sandbox-exec` file so that profiles can be given different rules by the host user, but there is no way to state them: every profile gets the same rules. Open item 8 of the design doc asked for the input format, and the same deferred entry asked for a narrower rule for reading files than the profile has today. Decided on 2026-11-27 (docs/SANDVAULT2-POLICIES.md): a profile has one policy, a named list of rules written in a rules-only format that the helper can parse and check; not a fixed menu of named capabilities, and not the whole `sandbox-exec` language. Root never opens a host-owned file, so `sv2` sends the policy to the helper on stdin. The work is done through the subtasks; this task is finished when they are and its own criteria hold.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The policy format is decided and recorded in the design doc with the reason
- [x] #2 The host user can give two profiles different policies, and each rendered file reflects only its own
- [x] #3 The helper rejects policy text it does not recognise, and never reads a host-owned file to get it
- [x] #4 The sandbox user cannot change its own policy
- [x] #5 Unit tests cover parsing and rendering; the integration suite covers one rule on and off
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
Done through the subtasks, in dependency order: TASK-0005.01 (parser and built-in policies), .02 (helper renders from a policy), .03 (setting the policy of a profile), .04 (the policy commands), .05 (the wizard), .06 (narrower reads, strict and offline). .06 needs only .02 and can run beside .03 to .05.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
2026-11-27: open item 8 decided with Pat. Not the fixed menu of named capabilities and not raw SBPL: policies written as rules only (allow, deny, include). Measured as the current user on macOS 26.7.3 (25G342) under sandbox-exec: a file that redefines deny loads and a later deny then denies nothing; (allow default) after (deny default) loads; a relative path loads; an unknown operation or filter does not load; a host name in a remote filter is refused; prefix, two operations in one rule, and (param) inside subpath load. Recorded in docs/SANDVAULT2.md. Nothing is built. The acceptance criteria still say "capability"; they read correctly with "policy" in its place and were left as written.

2026-11-27: at Pat's request the design is in its own file, docs/SANDVAULT2-POLICIES.md; docs/SANDVAULT2.md keeps a pointer under "Sandbox profile" and in open item 8.

2026-11-27: at the request of Pat the build order and the unmeasured items were taken out of the design doc and are tracked here: six subtasks. The title, description and criteria were reworded from "capability" to "policy" to match the decision; what each criterion asks is unchanged.

2026-11-27, from TASK-0002: "the last matching rule wins" holds only between rules of the same operation name. Measured as the current user under sandbox-exec, macOS 26.7.3 (25G342): after `(allow file-read-data (subpath "/Library"))`, a later `(deny file-read* (subpath "/Library/Keychains"))` does not stop a keychain being read (stat is refused, the data is read); after `(allow network-outbound (remote ip))`, a later `(deny network* (remote tcp "localhost:22"))` does not stop a connection to port 22. The reverse holds too: `(deny file-read-data ...)` followed by `(allow file-read* ...)` stays denied. A deny that names the same operation as the allow does win when it is later. So the denies the helper writes last ("the denies no policy may undo" in docs/SANDVAULT2-POLICIES.md) can be undone by a policy that names one operation where the deny has a wildcard, and the sections "What the helper writes around every policy" and "Order" say otherwise. Not changed here: the design doc and TASK-0005.02 need a decision, for example writing each last deny once for the wildcard and once for every operation under it, or refusing operation names more specific than those the last denies use.

2026-11-28: deferred by Pat, with all six subtasks (label `deferred`). First a strong default policy in base.sb (TASK-0027, TASK-0028, TASK-0029); creating and choosing other policies comes later.

2026-11-30: decided with Pat for TASK-0005.02: the last denies are protected by restricting the format, not by expanding the denies: the parser refuses an operation name more specific than the one a last deny uses, on the operations those denies cover. Work is being done inside a sandbox session (no sandbox-exec, no sudo): code and unit tests here; criteria that need sandbox-exec, the probes, sudo or the integration suite are verified by Pat on the host.

2026-11-30, with Pat: the built-in pieces of default (core, read-all, home-and-workspace, network, tls, keychain, file-watching, chromium, chrome, ios-simulator, and read-system to come) are components, not policies: a policy includes them, a profile cannot have one alone. sv2_common::policy::Kind and check_settable; sv2 profile add/set, policy check and policy new --from refuse a component, and so does the helper; policy list shows policies, then components apart. Recorded in docs/SANDVAULT2-POLICIES.md ("Words", "Built-in policies and components").

2026-11-30, at Pat's request: the component home-and-workspace is renamed workspace (policies/workspace.sb). policy list's column WHAT IT IS is DESCRIPTION, and each built-in's description is its whole first line, at most 60 characters (a unit test holds them to it).

2026-11-30, decided with Pat: references. Built-ins are sv2/NAME (policy) and sv2/component/NAME; the user's are NAME and component/NAME, files in ~/.config/sandvault2/policies/ and .../components/. A name of the user's has no / and is not sv2 or component, so it never means a built-in, including one added later; the CLI takes names exactly and suggests sv2/NAME when the user has none. A built-in's kind is its directory (src/policies/, src/components/; a test checks the table against them). sv2 policy check, edit and profile set warn of two traps that parse and load (sv2_common::policy::warnings): a wildcard deny after a narrower allow, and workspace before read-all. SV2_POLICIES_DIR is replaced by SV2_POLICY_ROOT. Not yet released, so kept files in the old form exist only on development machines: sv2 install re-renders those as before only if their names parse; set them again if launch refuses.

2026-11-30, verified by Pat on the host (helper 18, profile 21 installed): scripts/tests-sv2 ran to its end, so cargo test (including the sandbox-exec tests) and profile_probes passed, and the integration suite passed 263 of 263. TASK-0005 AC5 (narrower reads) waits on TASK-0005.06.

2026-11-30, decided by Pat: TASK-0005.06 (narrower reads, and the strict and offline policies) is archived, and with it the criterion 'File reads are narrower than today, with each remaining allow justified by a failing probe kept as a test', removed here. default stays as wide as today (read-all), as decided with Pat on 2026-11-30. Narrower reads are not planned for now; restore TASK-0005.06 to take them up.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Each profile now has a policy chosen by the host user: a named list of rules (allow, deny, include) written in a rules-only format that the helper parses and checks (docs/SANDVAULT2-POLICIES.md). Built-in policies are sv2/NAME and components sv2/component/NAME; the user's are files in ~/.config/sandvault2/policies/. sv2 sends a policy to the helper on stdin, so root never opens a file of the host user's. The helper keeps the policy and renders it between fixed parts that no policy can undo. The subtasks are done: .01 parser and built-ins, .02 helper rendering, .03 profile add/set --policy, .04 the policy commands, .05 the wizard. .06 (narrower reads, strict and offline) was archived by Pat and its criterion removed; default reads as widely as before. Verified: unit tests, the profile probes and the integration suite (263/263) on the host, and manual runs of every command by Pat.
<!-- SECTION:FINAL_SUMMARY:END -->

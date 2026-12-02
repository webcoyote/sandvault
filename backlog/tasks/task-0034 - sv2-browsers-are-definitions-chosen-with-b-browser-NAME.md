---
id: TASK-0034
title: 'sv2: browsers are definitions, chosen with -b/--browser NAME'
status: In Progress
assignee:
  - '@claude'
created_date: '2026-12-02T06:39:21Z'
updated_date: '2026-12-02T07:13:35Z'
labels:
  - sv2
  - browser
dependencies: []
ordinal: 51000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Browsers were hard-coded in sv2 (--chrome, --lightpanda, --moli: an enum in shell.rs, per-browser code in main.rs and the launcher). More browsers are likely, and sv2 is not released, so this is a breaking change: browsers become definitions found like agent definitions (user dir, then built-ins), and one option picks one. Decided with the user 2026-12-01: per-browser settings are made by copying a definition (SV2_MOLI_NO_LAYOUT is dropped); -b/--browser always takes a name; Chrome keeps its host install of node as an optional prerequisite.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 sv2 -b=NAME and --browser=NAME start the browser NAME; -b NAME and --browser NAME are errors naming the = form (a bare -b stays free for a future default); --chrome, --lightpanda and --moli are gone
- [ ] #2 An unknown browser name is an error that lists the known browsers, before any profile is made
- [ ] #3 Browser definitions are read from ~/.config/sandvault2/browsers/NAME, then the built-ins, with the same sandbox-writable refusal as agent definitions
- [x] #4 chrome, lightpanda and moli ship as built-in definitions and behave as before (except SV2_MOLI_NO_LAYOUT)
- [ ] #5 sv2 browser new NAME [--from BROWSER] creates a user definition
- [x] #6 The launcher has no per-browser code; every browser gets a TMPDIR that is removed with the session
- [ ] #7 Unit tests, integration suite and docs updated
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. agent::Sources gets a kind (agents | browsers): directory, file name (agent.toml | browser.toml), template, and messages. Built-ins in sv2/browsers, installed as <prefix>/share/sandvault2/browsers.
2. browser.rs: browser.toml schema 1 = [install.host] brew + binary + optional (host installs with Homebrew; optional failure is said, not fatal; skipped under SV2_NO_BROWSER_INSTALL when optional); [install.guest] script (runs in the sandbox every session, must return quickly once done; skipped under SV2_NO_BROWSER_INSTALL); [run] start (script that execs the browser on 127.0.0.1, port of its choosing, with TMPDIR private), ready (literal log text with one {port}), told (line for the agent).
3. Launcher: browser NAME READY_SED INSTALL START KIND; generic: install, start with TMPDIR=$dir/tmp, wait for port, watcher, cleanup. No per-browser code.
4. Built-ins: chrome (node optional on host; install.sh installs headless shell; start.sh picks newest headless shell else Google Chrome), lightpanda (brew), moli (install.sh curl; start.sh --layout, NO_COLOR).
5. args: -b NAME, -b=NAME, --browser NAME, --browser=NAME; one browser; drop --chrome/--lightpanda/--moli. sv2 browser new NAME [--from B].
6. main: load the definition before the profile; unknown name lists known browsers. doctor checks browser definitions. scripts/sv2-dev-agents copies browsers too.
7. Tests (unit, integration), docs (README-SV2, SANDVAULT2), herdr message.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Implemented 2026-12-01 (uncommitted on sv2-moli):
- browser.rs (schema 1, ready -> sed via bre_literal, launch_words), agent::Sources gets DefKind {Agent, Browser}; Opened/read_script shared; Guarded::BROWSER.
- Built-ins sv2/browsers/{chrome,lightpanda,moli}; template browser-template.toml + browser-template-start.sh.
- Launcher generic (20 KB; tripwire back to 24 KB). Port checked ^[0-9]{1,5}$ since READY comes from a definition.
- args: -b/--browser in 4 forms, one browser; sv2 browser new. main: browser_ready (host install, optional), unknown browser lists names; help lists Browsers (cap 27 -> 29 lines). doctor checks browsers. sv2-dev-agents copies browsers. herdr message, wizard text.
Verified in a sandboxed session: fmt/clippy clean; cargo test 191 pass (4 agent:: + 4 sv2-helper sandbox:: fail only for environment, as on main); bre_literal mutation caught; real launcher with each built-in definition and a fresh HOME passed tests/lightpanda Playwright/Puppeteer/HTTPS for moli (curl install), chrome (npx headless shell) and lightpanda, leaving nothing in the browser dir.
Not run: sv2 -b through the installed helper; integration suite; agent::Sources unit tests (need a non-sandbox-writable dir). Packaging (TASK-0012) must also install share/sandvault2/browsers.

Per user: only the = forms (-b=NAME, --browser=NAME), so a bare -b can later mean a default browser. scripts/sv2-dev-agents renamed scripts/sv2-dev-copy-definitions; its marker keeps the name .copied-by-sv2-dev-agents so earlier copies are still recognised.

Added built-in moli-lite (same install.sh as moli, start.sh without --layout, told says screenshots fail). Unit test checks both start lines; integration suite runs -b=moli-lite after -b=moli. Real launcher run: curl install, endpoint up, screenshot refused as intended.
<!-- SECTION:NOTES:END -->

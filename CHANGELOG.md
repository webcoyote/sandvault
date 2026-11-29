# Changelog

All notable user-facing changes to SandVault are documented in this file.

## [Unreleased]

### Fixed

- sv2: a session could reach this Mac's SSH port when sshd listens on some ports other than 22: for some port numbers, macOS ignored the rule closing the port, because of where it was in the sandbox profile. The rules are now last in the profile (profile version 14; an admin must run `sv2 install`)

### Added

- sv2: `sv2 migrate [PROFILE]` moves a sandvault 1 workspace (`/Users/Shared/sv-$USER[-PROFILE]`) into an sv2 profile. It renames entries in place and never copies them, repairs their access, has the sandbox fix worktree paths and remove `core.sshCommand` values that used a sandvault 1 deploy key, and copies the default profile's `user/` into `~/.config/sandvault2/home`. When sandvault 1's sandbox is still running, it asks to stop it (with sudo) first. It shows a line for each step, progress, and a numbered list of what needs you with the commands to run, and writes every detail to a log in `~/.local/state/sandvault2/logs`; `--dry-run` shows what a real run would do. Files with a second hard link, which the repair cannot fix, get files of their own as APFS clones, which take no extra space. What sandvault 1's sandbox account still owns is made yours, without sudo. See "Moving from sv" in README-SV2.md
- sv2: a new sandbox home gets your global git `user.name` and `user.email`, as sandvault 1 did
- sv2: git in a session works in repositories of the workspace whose files are yours (`safe.directory`)

### Changed

- sv2: `sv2 repair`, and the repair of `sv2 migrate`, give every entry your primary group; files moved from sandvault 1 had its group, `sandvault-$USER`. Access still comes from the ACLs alone
- sv2: the repair clears the set-user-ID and set-group-ID bits of every file it gives the sandbox, so the sandbox can never write a program that runs with your rights
- sv2: `sv2 repair` and the repair after `sv2 profile add` no longer print one line for each entry they skip: they list each reason with how many, where most of them are, an example and what to do, list every one in a log in `~/.local/state/sandvault2/logs`, and show progress on a terminal
- sv2: the launcher puts Homebrew and `~/.local/bin` first in `PATH` itself, after your startup files, and no longer writes `~/.zprofile`. A `.zprofile` of yours no longer changes that order

## [1.43.0] - 2026-11-27

### Fixed

- A sandboxed process can no longer test the password of any account on the Mac, or read its directory record, through `dscl` ([#403](https://github.com/webcoyote/sandvault/pull/403))
- Lightpanda now loads HTTPS sites that it previously rejected with `PeerFailedVerification`, such as example.com ([#400](https://github.com/webcoyote/sandvault/pull/400))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.42.0] - 2026-11-26

### Changed

- `sv` refuses to run from a checkout that the sandbox can write to (under `/Users/Shared/sv-*`, `/Users/sandvault-*`, or owned by a sandvault group). Set `SV_ALLOW_WORKSPACE_INSTALL=1` to override ([#392](https://github.com/webcoyote/sandvault/pull/392))
- `sv-clone -k`/`-w` refuses to add a deploy key when the local source repository is inside the sandbox workspace; pass the repository URL instead ([#392](https://github.com/webcoyote/sandvault/pull/392))
- `sv-clone` rejects repository names that contain anything other than letters, digits, `.`, `_`, and `-` ([#392](https://github.com/webcoyote/sandvault/pull/392))
- The iOS simulator bridge requires a per-session auth token and only installs apps from the current profile's workspace ([#392](https://github.com/webcoyote/sandvault/pull/392))
- The sandbox user is in the SSH access group only when you use `--ssh`. A rebuild without `--ssh` removes it ([#392](https://github.com/webcoyote/sandvault/pull/392))
- agentsview opt-in and decline choices are stored in host-only config (`~/.config/codeofhonor/sandvault/`). Existing choices are migrated automatically ([#392](https://github.com/webcoyote/sandvault/pull/392))
- `sv uninstall --all` no longer deletes unrecognized session directories ([#392](https://github.com/webcoyote/sandvault/pull/392))
- The sandbox profile is updated, so the next `sv` run rebuilds it and asks for `sudo` once ([#395](https://github.com/webcoyote/sandvault/pull/395))

### Fixed

- Playwright's Chromium builds can now load pages inside the sandbox ([#395](https://github.com/webcoyote/sandvault/pull/395)) — thanks @adimoldovan!
- Fixed several security issues where a sandboxed process could redirect host-side file writes, clones, or permission changes outside the workspace through symlinks or hard links ([#392](https://github.com/webcoyote/sandvault/pull/392))
- A sandboxed process can no longer block builds by creating the build lock file first ([#392](https://github.com/webcoyote/sandvault/pull/392))
- `sv-clone` no longer acts on the wrong repository when run from a git hook or another context that sets `GIT_DIR` ([#392](https://github.com/webcoyote/sandvault/pull/392))
- The `/sv` skill's terminal launcher now works with the Bash version that ships with macOS ([#392](https://github.com/webcoyote/sandvault/pull/392))

### Thanks to 2 contributors!

- [@adimoldovan](https://github.com/adimoldovan)
- [@webcoyote](https://github.com/webcoyote)

## [1.41.0] - 2026-11-24

### Added
- Read-only GitHub API token (`sv-gh-token`) available inside the sandbox ([#389](https://github.com/webcoyote/sandvault/pull/389))
- Workspace README is now rendered from a template file ([#378](https://github.com/webcoyote/sandvault/pull/378))

### Fixed
- Run sudo sessions in the sandbox user's own launchd domain ([#390](https://github.com/webcoyote/sandvault/pull/390))
- Fix TLS certificate verification for Go programs inside the sandbox ([#389](https://github.com/webcoyote/sandvault/pull/389))
- Allow FSEvents mach-lookup so file watchers work in the sandbox ([#388](https://github.com/webcoyote/sandvault/pull/388))
- Prevent deploy-key installation from following planted symlinks ([#386](https://github.com/webcoyote/sandvault/pull/386))
- Keep iOS bridge state host-only and run it in a host-only working directory ([#385](https://github.com/webcoyote/sandvault/pull/385))
- Allow Chrome/Chromium mach-lookup for multi-process IPC in the sandbox ([#384](https://github.com/webcoyote/sandvault/pull/384))
- Deny per-user mach lookups except an explicit allowlist ([#381](https://github.com/webcoyote/sandvault/pull/381))
- Auto-rewrite stale sandbox profiles when the version changes ([#381](https://github.com/webcoyote/sandvault/pull/381))
- Write the workspace README atomically to prevent symlink-redirect attacks ([#378](https://github.com/webcoyote/sandvault/pull/378))

### Thanks to 2 contributors!

- [@jesserobbins](https://github.com/jesserobbins)
- [@webcoyote](https://github.com/webcoyote)

## [1.40.0] - 2026-11-23

### Added

- Add profiles: `sv --profile NAME` (or `SV_PROFILE`) runs the agent in a separate sandbox with its own home, Keychain, shared workspace, and SSH keys, and profiles cannot read each other's files. Without a profile, `sv` works as before. `sv profiles list` shows every sandbox you own, `sv uninstall --all` removes all of them and cleans up leftover files, and `sv-clone --profile NAME` clones into that profile's workspace ([#366](https://github.com/webcoyote/sandvault/pull/366))

### Fixed

- Fix a security issue where code inside the sandbox could tamper with a cloned repo's git config so that re-running `sv-clone` sent the deploy key to a different repository or ran commands on the host. Fetches now run inside the sandbox, and the repo URL comes from the host ([#365](https://github.com/webcoyote/sandvault/pull/365))
- Fix agent subcommands such as `pi update`, `gemini mcp list`, and `opencode mcp list` failing or being treated as chat prompts when run inside the sandbox. pi only gets `--approve` on commands that accept it, so `pi mcp` and `pi auth` work again, and its startup banner now matches the flags it actually passes ([#360](https://github.com/webcoyote/sandvault/pull/360)) — thanks @jesserobbins!

### Thanks to 2 contributors!

- [@jesserobbins](https://github.com/jesserobbins)
- [@webcoyote](https://github.com/webcoyote)

### Added

- **Profiles**: `sv --profile work cl` runs the agent in a separate sandbox (`sandvault-$USER-work`) with its own home, Keychain, shared workspace, and SSH keys. Profiles cannot read each other's files. ([#328](https://github.com/webcoyote/sandvault/issues/328))
  - `--profile NAME` flag (or `SV_PROFILE` env var) selects a profile; without it, behavior is unchanged
  - `sv profiles list` shows all sandboxes owned by the current user
  - `sv uninstall --all` removes every owned sandbox and sweeps orphan files
  - `sv-clone --profile NAME` clones into the profile's workspace
  - `scripts/kill-sandvault --profile NAME` kills a specific profile's processes

## [1.39.0] - 2026-11-11

### Fixed

- Fix "Permission denied" errors when a user other than the one who installed sandvault (e.g. a shared Homebrew install) runs `sv`, and stop multiple host users sharing one install from overwriting each other's SSH authorized keys. ([#352](https://github.com/webcoyote/sandvault/pull/352))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.38.0] - 2026-11-08

### Added

- Add `sv herdr` (alias `sv hd`) to run the [herdr](https://herdr.dev) agent multiplexer inside the sandbox, so you can manage many coding agents as panes in one terminal session. herdr installs on demand, `--no-sandbox` is refused, and `--browser`/`--ios` print a warning ([#316](https://github.com/webcoyote/sandvault/pull/316)) — thanks @tallpsmith!

### Thanks to 2 contributors!

- [@tallpsmith](https://github.com/tallpsmith)
- [@webcoyote](https://github.com/webcoyote)

## [1.37.0] - 2026-10-30

### Fixed

- Headless Chrome no longer moves its renderer into the background, which could make browser automation input (such as typing into a page) stall on Macs with no display
- Errors from copying the shared workspace's `user` files into the sandbox home directory are now shown instead of hidden

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.36.0] - 2026-10-29

### Changed
- Chrome now runs inside the sandbox, so it can no longer reach host files via `file://` URLs ([#318](https://github.com/webcoyote/sandvault/pull/318))
- Lightpanda is now the default browser because it uses fewer resources ([#318](https://github.com/webcoyote/sandvault/pull/318))

### Fixed
- Browser processes are now shut down properly instead of being left running ([#318](https://github.com/webcoyote/sandvault/pull/318))
- iOS simulator creation now picks an iPhone model that the chosen iOS runtime supports, falling back to an older runtime if needed, instead of failing with "Incompatible device" ([#314](https://github.com/webcoyote/sandvault/pull/314))
- When the iOS simulator can't be created, the error now includes the underlying `simctl` message ([#314](https://github.com/webcoyote/sandvault/pull/314))

### Removed
- The `--endpoint` command-line option is removed ([#318](https://github.com/webcoyote/sandvault/pull/318))

### Thanks to 1 contributor!
- [@webcoyote](https://github.com/webcoyote)

## [1.35.0] - 2026-10-17

### Fixed

- Locale environment variables (such as `LANG` and `LC_*`) now pass through to the sandbox, so programs inside it use your locale settings ([#291](https://github.com/webcoyote/sandvault/pull/291))

### Thanks to 2 contributors!

- [@jeffbowen](https://github.com/jeffbowen)
- [@webcoyote](https://github.com/webcoyote)

## [1.34.0] - 2026-10-15

### Fixed

- Copies home-directory files into the sandbox as the sandvault user instead of root, so symlinks or hard links in the host-writable source can no longer expose root-only files inside the sandbox. Copied files now get the correct owner and follow the sandvault user's umask, and `.ssh` permissions are tightened explicitly afterward.

### Thanks to 2 contributors!

- [@hs-matt](https://github.com/hs-matt)
- [@webcoyote](https://github.com/webcoyote)

## [1.33.0] - 2026-10-14

### Fixed

- Passwordless sudo now works for usernames that contain dots ([#302](https://github.com/webcoyote/sandvault/pull/302)) — thanks @liudonggalaxy!

### Thanks to 1 contributor!

- [@liudonggalaxy](https://github.com/liudonggalaxy)

## [1.32.0] - 2026-10-03

### Fixed

- Sessions now clean up after themselves when they exit. Previously every `sv --browser` session leaked its headless Chrome process and `chrome-data-<id>` profile, and every `sv --ios` session leaked a booted simulator and its cloned device, because starting the session with `exec` discarded the cleanup handler. Sessions now run as a supervised child that forwards the exit status and relays HUP/TERM, so closing a terminal window also tears the session down. ([#272](https://github.com/webcoyote/sandvault/pull/272))
- Piped and non-interactive invocations work again: `echo cmd | sv s` and `sv s -- tr A-Z a-z` no longer exit immediately with no output, because the session supervisor now passes your stdin through instead of reading EOF from `/dev/null`. ([#272](https://github.com/webcoyote/sandvault/pull/272))
- `sv -N opencode` no longer loops re-running the installer and then falsely reporting that opencode is "not installed". The wrapper now targets `~/.opencode/bin/opencode`, leaves your shell config alone with `--no-modify-path`, and blocks recursion. An existing opencode in `~/.local/bin` is still reused rather than re-downloaded, and a failed install now shows the "not installed" guidance instead of a bare error-trap line. ([#239](https://github.com/webcoyote/sandvault/pull/239)) — thanks @jeffbowen!
- Running `scripts/tests` from a checkout created by `sv-clone` no longer deletes that checkout and any uncommitted work in it. The clone tests now get a unique per-run workspace instead of hardcoding the path where `sv-clone` puts a contributor's own checkout. ([#256](https://github.com/webcoyote/sandvault/pull/256))
- Installing on a machine without Claude Code no longer creates stray directories or prints misleading output about the `/sv` skill. ([#255](https://github.com/webcoyote/sandvault/pull/255))
- Browser and iOS simulator teardown now runs reliably on every session exit, rather than being gated behind a check meant for the user-wide cleanup that only `uninstall` performs. ([#274](https://github.com/webcoyote/sandvault/pull/274))

### Thanks to 2 contributors!

- [@jeffbowen](https://github.com/jeffbowen)
- [@webcoyote](https://github.com/webcoyote)

## [1.31.0] - 2026-09-08

### Added

- Muse Code is now a first-class agent: run it with `sv muse` (shortcut `sv m`), and pass arguments through with `--`. It is installed automatically on first run via the `muse-code` Homebrew cask, or with the upstream installer under `--native-install`. Muse runs with `--yolo`, which disables both its approval prompts and its own nested sandbox, since sandvault already provides the sandbox. Two current limitations: the `agentsview` dashboard does not yet cover muse sessions, and `sv --browser muse` / `sv --ios muse` start the browser and simulator but cannot announce the endpoints to muse — read `SV_BROWSER_ENDPOINT` and `SV_IOS_SIMULATOR_ENDPOINT` from its environment, or mention them in your prompt or `AGENTS.md`. ([#238](https://github.com/webcoyote/sandvault/pull/238)) — thanks @jeffbowen!

### Changed

- The sandbox account can no longer mount or unmount disks, including via `diskutil`, `hdiutil`, network shares (`smb://`), and Finder automation. ([#233](https://github.com/webcoyote/sandvault/pull/233))

### Fixed

- Starting the iOS simulator without full Xcode installed now explains the actual problem and how to fix it, instead of failing with a confusing error or a Python traceback. The Command Line Tools alone do not include `simctl`, so the message points to the Mac App Store and the follow-up `xcode-select -s` step. ([#233](https://github.com/webcoyote/sandvault/pull/233))

### Thanks to 2 contributors!

- [@jeffbowen](https://github.com/jeffbowen)
- [@webcoyote](https://github.com/webcoyote)

## [1.30.0] - 2026-08-29

### Changed

- LightPanda now runs inside the sandbox rather than on the host, so browser automation is subject to the same isolation as the rest of the sandboxed environment ([#230](https://github.com/webcoyote/sandvault/pull/230))

### Fixed

- iOS device commands no longer hang indefinitely: `iosef` calls now time out, and device description polling is bounded by wall-clock time ([#231](https://github.com/webcoyote/sandvault/pull/231))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.29.0] - 2026-08-23

### Added

- `sv-agentsview-setup` now re-syncs on every run once enabled, so an agent added after you opt in gets its mirror symlink and config scan path automatically instead of staying invisible in agentsview until you reset the opt-in state. ([#225](https://github.com/webcoyote/sandvault/pull/225)) — thanks @jesserobbins!
- Extra SSH keys can be placed in an `authorized_keys.d` directory, letting other machines reach the sandvault user without hand-editing a generated file that upgrades overwrite. `authorized_keys` is regenerated in full each run, so deleting a file revokes that key, and private keys are rejected outright. ([#224](https://github.com/webcoyote/sandvault/pull/224)) — thanks @MikeMcQuaid!

### Fixed

- Declining a newly detected agent is now remembered permanently instead of re-prompting on every run. Remove the entry from the decline list to re-enable it. ([#225](https://github.com/webcoyote/sandvault/pull/225)) — thanks @jesserobbins!
- A hand-written scalar value for a managed key in `config.toml` is no longer silently split into individual characters and rewritten; the setup now fails with a clear error instead. ([#225](https://github.com/webcoyote/sandvault/pull/225)) — thanks @jesserobbins!
- A hand-edited `config.toml` no longer triggers a confirmation prompt on every run. Comment and formatting differences introduced by the config writer are ignored, and only genuinely missing scan paths prompt. ([#225](https://github.com/webcoyote/sandvault/pull/225)) — thanks @jesserobbins!
- Configuration errors during agentsview setup are now surfaced rather than being swallowed, and error messages name the script that failed. ([#225](https://github.com/webcoyote/sandvault/pull/225)) — thanks @jesserobbins!

### Thanks to 4 contributors!

- [@gamepoet](https://github.com/gamepoet)
- [@jesserobbins](https://github.com/jesserobbins)
- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@webcoyote](https://github.com/webcoyote)

## [Unreleased]

### Added

- Extra SSH public keys can now reach the sandvault user: drop one key per file into `~/.config/codeofhonor/sandvault/authorized_keys.d/` and run `sv build`. The sandvault user's `authorized_keys` is regenerated from that directory on every run, so deleting a file revokes the key. Files that are not public keys are ignored with a warning, and a private key left there stops the build instead of being copied into the sandbox.

## [1.28.0] - 2026-08-19

### Fixed

- Sandvault now uses a dedicated keychain instead of the macOS-managed login keychain, so the security prompt no longer appears when starting an agent after a reboot on macOS 26.6 and later. Existing Claude Code credentials are migrated automatically; when migration isn't possible, the old keychain is preserved and recovery instructions are provided. Keychain setup failures are also no longer fatal, so a keychain problem can't break the rest of the session. ([#208](https://github.com/webcoyote/sandvault/pull/208)) — thanks @MikeMcQuaid! — thanks @remonh87 for the report!

### Thanks to 3 contributors!

- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@remonh87](https://github.com/remonh87)
- [@webcoyote](https://github.com/webcoyote)

## [1.27.0] - 2026-08-04

### Added

- `pi` is now a first-class agent: run it with `sv pi` (or `sv p`), alongside the other supported agents. Installs via Homebrew by default, or from npm with `sv -N pi`, and is covered by `--fix-permissions`. Sessions are exported to agentsview, with pi's credential directory kept private. ([#182](https://github.com/webcoyote/sandvault/pull/182)) — thanks @jesserobbins!

### Thanks to 1 contributor!

- [@jesserobbins](https://github.com/jesserobbins)

## [1.26.0] - 2026-07-30

### Fixed

- Support login keychains on macOS 27 ([#191](https://github.com/webcoyote/sandvault/pull/191)) — thanks @MikeMcQuaid!

### Thanks to 1 contributor!

- [@MikeMcQuaid](https://github.com/MikeMcQuaid)

## [1.25.0] - 2026-07-26

### Added

- Add `sv-visible-browser` script to launch a visible Chrome browser session ([#187](https://github.com/webcoyote/sandvault/pull/187))

### Changed

- Connect SSH mode to the loopback interface instead of `$HOSTNAME` for more reliable local connections ([#189](https://github.com/webcoyote/sandvault/pull/189))
- Make deploy keys opt-in via the `-k`/`-w` flags in `sv-clone` ([#186](https://github.com/webcoyote/sandvault/pull/186)) — thanks @jesserobbins!

### Fixed

- Fix deploy-key origin rewrite on machines configured with git `insteadOf` ([#186](https://github.com/webcoyote/sandvault/pull/186))
- Fix deploy-key read-only detection in `sv-clone` ([#186](https://github.com/webcoyote/sandvault/pull/186))

### Removed

- Remove `--no-sandbox` flag for the Chrome browser so it now runs sandboxed ([#187](https://github.com/webcoyote/sandvault/pull/187))

### Thanks to 2 contributors!

- [@jesserobbins](https://github.com/jesserobbins)
- [@webcoyote](https://github.com/webcoyote)

## [1.24.0] - 2026-07-12

### Fixed

- Trust shared Sandvault repos so Git stays usable in shared-workspace worktrees owned by the host user ([#179](https://github.com/webcoyote/sandvault/pull/179)) — thanks @MikeMcQuaid!
- Warm up the Codex host helper so it works even when Homebrew leaves it quarantined ([#183](https://github.com/webcoyote/sandvault/pull/183)) - thanks @MikeMcQuaid!

### Thanks to 1 contributor!

- [@MikeMcQuaid](https://github.com/MikeMcQuaid)

## [1.23.0] - 2026-06-27

### Fixed

- Neutralize guest-controlled git configuration during host-side git operations, closing a sandbox-escape vector ([#177](https://github.com/webcoyote/sandvault/pull/177))
- Prevent symlink-following during the buildhome ownership change, closing a root privilege-escalation vector ([#176](https://github.com/webcoyote/sandvault/pull/176))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.22.0] - 2026-06-10

### Fixed

- Detect and warn when a legacy `~/node_modules` directory from older native-install wrappers is present, with manual cleanup steps. The stale directory disables Bun auto-install across the sandbox home, and updating wrappers alone doesn't remove it. ([#169](https://github.com/webcoyote/sandvault/pull/169))
- Switch the `codex` and `gemini` native-install wrappers to use `$HOME/.local` as the npm prefix instead of `$HOME/node_modules`, so installs land in `~/.local/bin` and `~/.local/lib/node_modules` and no longer trip Bun's ancestor-`node_modules` heuristic that silently disabled auto-install across `$HOME`. — thanks @nichenke!

### Thanks to 2 contributors!

- [@nichenke](https://github.com/nichenke)
- [@webcoyote](https://github.com/webcoyote)

## [1.21.0] - 2026-06-10

### Changed

- `sv-clone` now uses a read-only token instead of a read-write token, reducing the blast radius of a rogue agent. ([#170](https://github.com/webcoyote/sandvault/pull/170)) — thanks @MikeMcQuaid!

### Thanks to 1 contributor!

- [@MikeMcQuaid](https://github.com/MikeMcQuaid)

## [1.20.0] - 2026-05-11

### Changed
- Harden sandbox-exec profile: block raw disk and packet-capture devices, default-deny reads under `/Users` (re-allowing only sandvault paths), and deny `/Library/Keychains` ([#164](https://github.com/webcoyote/sandvault/pull/164))

### Fixed
- Preserve unicode characters in agent arguments, fix unbound variable expansion in bash 3.2, and simplify shell-variable expansion ([#167](https://github.com/webcoyote/sandvault/pull/167)) — thanks @MikeMcQuaid!
- Error trap handler now writes to stderr instead of stdout ([#165](https://github.com/webcoyote/sandvault/pull/165))

### Thanks to 2 contributors!
- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@webcoyote](https://github.com/webcoyote)

## [1.19.0] - 2026-05-09

### Added

- Support for the lightpanda browser ([#161](https://github.com/webcoyote/sandvault/pull/161))

### Fixed

- Translate quoted `~` in `INITIAL_DIR` to the sandvault user's `HOME` ([#159](https://github.com/webcoyote/sandvault/pull/159)) — thanks @vre!

### Thanks to 2 contributors!

- [@vre](https://github.com/vre)
- [@webcoyote](https://github.com/webcoyote)

## [1.18.0] - 2026-05-04

### Fixed
- Fix Homebrew path resolution when sandvault is installed under `libexec` instead of `Cellar`

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.17.0] - 2026-05-04

### Added
- Export agentsview from sandbox sessions using `sv-agentsview-setup` script.

### Changed
- Consolidate sandvault-managed paths under `_sandvault/`.

### Fixed
- File ACLs avoid creating files with the `execute` ACL.

### Thanks to 2 contributors!

- [@jesserobbins](https://github.com/jesserobbins) — thanks @jesserobbins!
- [@webcoyote](https://github.com/webcoyote)

## [1.16.0] - 2026-05-01

### Fixed

- Fix race condition and collisions in UID/GID allocation.
- Fix TOCTOU vulnerability in shared-folder ACL removal.

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.15.0] - 2026-04-29

### Fixed

- Fix stdin processing so piped input works with `sv claude` and `sv claude -- -p` (e.g. `echo "who are you" | sv claude`) ([#150](https://github.com/webcoyote/sandvault/pull/150))

### Removed

- Remove `.zlogin`/`.zlogout` handling in the guest shell ([#150](https://github.com/webcoyote/sandvault/pull/150))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.14.0] - 2026-04-28

### Added
- New `/sv` Claude Code skill for handing tasks off to sandvault directly from Claude Code
- Automatically symlink `/sv` skill into `~/.claude/skills/` during `sv build`

### Fixed
- Fix skill link path and improve terminal compatibility for the `/sv` skill

### Thanks to 2 contributors!

- [@jesserobbins](https://github.com/jesserobbins)
- [@webcoyote](https://github.com/webcoyote)

## [1.13.0] - 2026-04-26

### Changed
- Increase Chrome and iOS simulator startup timeouts from 5s to 15s for better reliability under load ([#146](https://github.com/webcoyote/sandvault/pull/146))
- Pass `VERBOSE` environment variable through to sandboxed processes

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.12.0] - 2026-04-25

### Added
- Per-repo SSH deploy keys for cloned repositories ([#139](https://github.com/webcoyote/sandvault/pull/139)) — thanks @jesserobbins!
- Standalone `sv-clone` command, replacing the previous `sv --clone` flag ([#133](https://github.com/webcoyote/sandvault/pull/133))

### Fixed
- File permissions no longer set the execute bit on regular files in the vault ([#141](https://github.com/webcoyote/sandvault/pull/141))

### Thanks to 2 contributors!

- [@jesserobbins](https://github.com/jesserobbins)
- [@webcoyote](https://github.com/webcoyote)

## [1.11.0] - 2026-04-20

### Fixed
- Fix sandvault user not being added to the sandvault group ([#131](https://github.com/webcoyote/sandvault/pull/131))

### Changed
- Forward `COLORTERM` environment variable from host to guest for proper terminal color support ([#131](https://github.com/webcoyote/sandvault/pull/131))

### Thanks to 2 contributors!

- [@jesserobbins](https://github.com/jesserobbins)
- [@webcoyote](https://github.com/webcoyote)

## [1.10.0] - 2026-04-18

### Added
- Add iOS simulator sandbox bridge for testing mobile apps in the sandbox ([#118](https://github.com/webcoyote/sandvault/pull/118))
- Make AI agents aware of browser endpoint via `SV_BROWSER_ENDPOINT` ([#116](https://github.com/webcoyote/sandvault/pull/116))

### Changed
- Move session files to shared workspace so users can manage them directly ([#117](https://github.com/webcoyote/sandvault/pull/117))

### Fixed
- Suppress noisy process-kill notifications when closing iOS simulator or browser sessions ([#118](https://github.com/webcoyote/sandvault/pull/118))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.9.0] - 2026-04-15

### Fixed
- Fix Ensure AI agent scripts write header to stderr ([#114](https://github.com/webcoyote/sandvault/pull/114)) — thanks @nichenke!

### Thanks to 2 contributors!

- [@nichenke](https://github.com/nichenke)
- [@webcoyote](https://github.com/webcoyote)

## [1.8.0] - 2026-04-14

### Fixed
- Fix OpenCode permission bypass so sandbox restrictions are properly enforced ([#111](https://github.com/webcoyote/sandvault/pull/111)) — thanks @MikeMcQuaid!

### Thanks to 2 contributors!

- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@webcoyote](https://github.com/webcoyote)

## [1.7.0] - 2026-04-13

### Fixed
- Preserve user customizations to `.gitconfig` and `.claude.json` across sandbox sessions instead of overwriting them on each launch ([#109](https://github.com/webcoyote/sandvault/pull/109))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.6.0] - 2026-04-13

### Added
- Add OpenCode agent support ([#107](https://github.com/webcoyote/sandvault/pull/107)) — thanks @MikeMcQuaid!

### Thanks to 2 contributors!

- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@webcoyote](https://github.com/webcoyote)

## [1.5.0] - 2026-04-12

### Fixed
- Fix native install for Codex and Gemini agents when nvm is in use — `.npmrc` prefix setting was breaking nvm

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.4.0] - 2026-04-12

### Fixed
- Prevent keychain login dialog from popping up during sandbox sessions ([#104](https://github.com/webcoyote/sandvault/pull/104))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.3.0] - 2026-04-11

### Added
- Native install option for AI agents (Claude, Codex, Gemini) — run agents directly on the host with sandboxed access to the current project
- `SANDVAULT_ARGS` environment variable for setting default `sv` arguments

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.2.5] - 2026-04-10

_No user-facing changes. This release includes internal CI fixes._

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.2.4] - 2026-04-10

_No user-facing changes. This release includes internal release tooling fixes._

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.2.3] - 2026-04-10

_No user-facing changes. This release includes internal CI and release tooling improvements._

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.2.2] - 2026-04-10

_No user-facing changes. This release includes internal CI and release tooling improvements._

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.2.1] - 2026-04-10

### Fixed

- Fix version number not being updated in `sv` binary during 1.2.0 release ([#94](https://github.com/webcoyote/sandvault/pull/94))

### Thanks to 1 contributor!

- [@webcoyote](https://github.com/webcoyote)

## [1.1.34] - 2026-04-09

### Added

- Add browser automation and testing support

### Fixed

- Fix xargs error when no files synced with rsync

## [1.1.33] - 2026-04-03

### Fixed

- Fix session-exit cleanup scope bug — thanks @MikeMcQuaid!
- Warm up quarantined Homebrew tools to prevent first-run delays — thanks @MikeMcQuaid!

### Thanks to 2 contributors!

- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@webcoyote](https://github.com/webcoyote)

## [1.1.32] - 2026-04-01

### Fixed

- Fix WORKSPACE path to use Homebrew opt/ symlink instead of Cellar

## [1.1.31] - 2026-03-31

### Fixed

- Fix SSH mode when Remote Login is set to "All users" — thanks @jesserobbins!

### Thanks to 2 contributors!

- [@jesserobbins](https://github.com/jesserobbins)
- [@webcoyote](https://github.com/webcoyote)

## [1.1.30] - 2026-03-31

### Added

- Add `--fix-permissions` flag, umask detection, and permission hardening — thanks @jesserobbins!

### Thanks to 2 contributors!

- [@jesserobbins](https://github.com/jesserobbins)
- [@webcoyote](https://github.com/webcoyote)

## [1.1.29] - 2026-03-29

### Changed

- Move custom configuration to `$SHARED_WORKSPACE/user`

## [1.1.28] - 2026-03-16

### Fixed

- Fix zprofile PATH bootstrapping — thanks @MikeMcQuaid!

### Thanks to 2 contributors!

- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@webcoyote](https://github.com/webcoyote)

## [1.1.27] - 2026-03-08

### Fixed

- Fix install detection for AI agents

## [1.1.26] - 2026-03-03

### Fixed

- Fix initial directory when not cloning
- Handle user directory being a symlink — thanks @MikeMcQuaid!

### Thanks to 2 contributors!

- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@webcoyote](https://github.com/webcoyote)

## [1.1.25] - 2026-02-28

### Changed

- Speed up `--clone` for sandvault user accessible repositories — thanks @MikeMcQuaid!

### Thanks to 2 contributors!

- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@webcoyote](https://github.com/webcoyote)

## [1.1.24] - 2026-02-27

### Fixed

- Fix permissions errors when cloning repositories

### Changed

- Remove sandvault user from staff group for better isolation

## [1.1.23] - 2026-02-26

### Added

- Add `sv --clone` to clone repositories into the sandbox — thanks @MikeMcQuaid!

### Fixed

- Allow "." and ".." as repo names by resolving paths fully

### Thanks to 2 contributors!

- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@webcoyote](https://github.com/webcoyote)

## [1.1.22] - 2026-02-24

### Fixed

- Search for Claude at native install location

## [1.1.21] - 2026-02-12

### Added

- Enable running sandvault inside sandvault (nested sandboxes)

## [1.1.20] - 2026-02-10

### Changed

- Use Bash 3.2 for all scripts to ensure macOS compatibility
- Rename `VERBOSE` env-var to `SV_VERBOSE`

### Fixed

- Fix scripts to trap on error for better reliability

## [1.1.19] - 2026-02-07

### Added

- Add strict sandbox disk write rules for tighter security

### Changed

- Allow running `/bin/ps` in sandbox

## [1.1.18] - 2026-02-03

### Added

- Add `--no-sandbox` option to disable use of sandbox-exec

## [1.1.17] - 2026-02-03

### Fixed

- Fix ACL traversal for sandvault shared workspace

## [1.1.16] - 2026-02-03

### Fixed

- Fix PATH ordering: `/opt/homebrew/bin` before `/bin`

## [1.1.15] - 2026-02-03

### Fixed

- Clean up sandvault-configure sentinel files

## [1.1.14] - 2026-01-30

### Fixed

- Fix file ownership ordering for sandvault files

## [1.1.13] - 2026-01-29

### Fixed

- Fix quoting and stdin-piping for SSH mode
- Fix sudoers: move validated file to sudoers.d to avoid writing corrupted data
- Reduce sudoers privileges for better security

## [1.1.12] - 2026-01-29

### Fixed

- Revert sudoers fix (hotfix release)

## [1.1.11] - 2026-01-29

### Fixed

- Fix workspace resolution for Homebrew installations
- Remove overly permissive sudoers rule

## [1.1.10] - 2026-01-27

### Changed

- Reduce Homebrew dependencies — thanks @MikeMcQuaid!
- Improve rsync file ownership handling
- Improve SSH connectivity check
- Improve environment setup in sandbox execution

### Thanks to 2 contributors!

- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@webcoyote](https://github.com/webcoyote)

## [1.1.9] - 2026-01-24

### Added

- Add shell command argument passing support

### Fixed

- Propagate exit codes from sandbox commands

## [1.1.8] - 2026-01-23

### Added

- Show AI agent is running as sandvault user

## [1.1.7] - 2026-01-22

### Fixed

- Fix zsh profile files for non-interactive use

## [1.1.6] - 2026-01-21

### Fixed

- Fix race condition in multi-instance session cleanup

## [1.1.5] - 2026-01-21

### Fixed

- Fix TMPDIR ownership by creating it as sandvault user

## [1.1.4] - 2026-01-21

### Added

- Block access to external drives using sandbox-exec

## [1.1.3] - 2026-01-21

### Fixed

- Check SSH group membership before adding user
- Set unique TMPDIR to avoid conflicts between users

## [1.1.2] - 2026-01-20

### Changed

- Avoid unnecessary brew install commands
- Continue running when Remote Login is disabled (unless mode=SSH)

## [1.1.1] - 2026-01-19

### Added

- Add `--yolo` flag for Gemini to match Claude/Codex

## [1.1.0] - 2026-01-18

### Added

- Add support for Google Gemini
- Add support for OpenAI Codex
- Add pass-through arguments to claude/codex/shell commands
- Shorten shared directory name to `sv-$USER`
- ACL-based permissions with per-user sandboxes

### Fixed

- Fix reversed comparison that prevented sandvault shutdown
- Fix npm install location for claude & codex
- Fix missing arguments failure — thanks @MikeMcQuaid!
- Fix symlink resolution for script directory — thanks @AlessandroW!
- Fix Homebrew bootstrapping in sandbox — thanks @AlessandroW!
- Use less opinionated zshrc defaults — thanks @MikeMcQuaid!

### Changed

- Resync sandvault `$HOME` every run without password prompt
- Improve shared workspace permission management

### Removed

- Remove git-lfs dependency — thanks @MikeMcQuaid!

### Thanks to 7 contributors!

- [@AlessandroW](https://github.com/AlessandroW)
- [@MikeMcQuaid](https://github.com/MikeMcQuaid)
- [@KingMob](https://github.com/KingMob)
- [@redLocomotive](https://github.com/redLocomotive)
- [@jdaln](https://github.com/jdaln)
- [@jesserobbins](https://github.com/jesserobbins)
- [@webcoyote](https://github.com/webcoyote)

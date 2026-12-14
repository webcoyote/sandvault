# Sandvault v2 issues — ready to paste into https://github.com/webcoyote/sandvault/issues/new

Drafted 2026-12-12 and 13 from a Homebrew-based iOS dev workspace rebuild. Sanitised: no project
names, usernames or paths. Five separate issues, each with a title line and a body.
Environment for all: sandvault 1.48.0, `sv2`, profile `default`, macOS 27, Xcode 27.2.

---

## Issue 1

**Title:** sv2: `/opt/homebrew/bin` is last on PATH, so `#!/usr/bin/env bash` finds bash 3.2

**Body:**

Inside an sv2 session, `PATH` ends with `/opt/homebrew/bin:/opt/homebrew/sbin`, after `/usr/bin`:

```
PATH=/usr/local/bin:/System/Cryptexes/App/usr/bin:/usr/bin:/bin:...:/opt/homebrew/bin:/opt/homebrew/sbin
```

So `#!/usr/bin/env bash` resolves to macOS's `/bin/bash` 3.2, not Homebrew's bash 5. Scripts using
bash 4+ features (`exec {fd}>`, `mapfile`, `declare -A`) fail. We hit `exec: {fd}: not found`,
exit 127. Projects commonly assume Homebrew precedes `/usr/bin` (the default `brew shellenv` order).

We see this order in a `herdr` pane, whose shell is a login zsh: `/etc/zprofile` runs `path_helper`, which
moves the system directories to the front. A session started from a plain terminal found Homebrew's bash,
so the order there differs.

Our workaround: prepend `/opt/homebrew/bin:/opt/homebrew/sbin` in the sandbox user's `~/.zshenv` **and**
`~/.zprofile`. `.zshenv` alone is not enough, because `path_helper` runs after it in a login shell.

Is the order deliberate? If so, could sv2 offer a profile/policy setting to put Homebrew first,
rather than every project editing the sandbox user's `~/.zshenv`? The migrate notes mention carrying
over "PATH order", so it may already be configurable. If so, where is that documented?

---

## Issue 2

**Title:** sv2: `brew bundle check` cannot run in the sandbox (needs write access to the prefix)

**Body:**

A check-only `brew bundle check --file Brewfile` fails inside the sandbox:

```
Error: Operation not permitted @ rb_sysopen - /opt/homebrew/var/homebrew/locks/packages.arm64_golden_gate.jws.json.download.lock
```

brew refreshes its API metadata first, which needs a lock file under the host-owned prefix.
What we tried:

- `HOMEBREW_NO_AUTO_UPDATE=1`: no effect.
- `HOMEBREW_API_AUTO_UPDATE_SECS=99999999`: no effect (the sandbox user has no cached API data).
- `HOMEBREW_NO_INSTALL_FROM_API=1`: brew tries to tap `homebrew/core` into
  `/opt/homebrew/Library/Taps`, also denied.

We are **not** asking for write access to the prefix: a sandboxed agent could then replace
binaries the host user runs. Our workaround is to check `/opt/homebrew/opt/<formula>` and
`Caskroom/<cask>` directly. A note in the docs that brew subcommands which refresh metadata fail
by design, and that checking kegs on disk is the supported approach, would help.

---

## Issue 3

**Title:** sv2: `--ios` is refused under `herdr`, leaving no way to run Xcode builds from a herdr pane

**Body:**

`sv2 --ios` provides the iOS Simulator; without it CoreSimulatorService cannot start in the sandbox:

```
Cannot talk to the service used to manage runtime disk images (simdiskimaged) because its launchd job is not registered or was unloaded
Unable to discover any Simulator runtimes.
xcodebuild: error: Unable to find a device matching the provided destination specifier
```

The README says `--ios` is refused with `herdr` (the herdr server outlives the session, so panes would
keep a stale `SV_IOS_SIMULATOR_ENDPOINT`). That is a sound reason, but the consequence is that anyone
who uses herdr as their main terminal workspace cannot build or test iOS apps in its panes.

Observations:

- A session running inside a herdr pane has `HERDR_*` set but no `SV_IOS_SIMULATOR_ENDPOINT`, and nothing
  says the simulator is unavailable *because* of herdr. The failure surfaces much later as an
  Xcode destination error.
- The workaround (run `sv2 --ios claude` in a separate window) works but splits the workflow.

Possible directions: (a) let panes resolve the simulator endpoint lazily, e.g. a `sv2 ios endpoint`
command that starts or finds the bridge and prints the current endpoint/token, so nothing stale is
baked into the pane environment; (b) a hint when `xcodebuild`-style failures occur in a session without `--ios`;
(c) document the herdr + iOS combination explicitly in the iOS Simulator section, not only the herdr section.

---

## Issue 4

**Title:** docs: v1 -> v2 environment differences (SHARED_WORKSPACE, workspace path, credentials)

**Body:**

Scripts written for sandvault v1 break on v2 in small ways that took time to find:

- `SHARED_WORKSPACE` is unset in v2; `SV_WORKSPACE` is set instead.
- The workspace is not under `/Users/Shared/sv-$USER/...`, and the sandbox user and home directory
  names differ (`sv2-<host>-<profile>`).
- `gh` in the sandbox holds a fine-grained PAT, so `gh auth refresh -s <scope>` cannot add scopes; the
  device flow just blocks until it times out. A PAT cannot create issues or PRs on repositories outside
  its selection (`Resource not accessible by personal access token`).
- `sv2 deploy-key OWNER/REPO [--write]` and `sv2 gh-token` exist but are only described in the
  changelog.

A short "v1 -> v2 environment differences" table in the README (variables, paths, PATH order, what
`--ios` provides, which credentials are available and what each can do) would save people time.
Would a docs PR for that be welcome?

---

## Issue 5

**Title:** sv2: running `xcodebuild test` against the iOS simulator needs rules the built-in policies do not have

### Summary

sv2's simulator support is measured for `simctl` and `iosef` (SANDVAULT2.md, "iOS simulator"). `xcodebuild
test-without-building` against a simulator does not work in a session with `sv2/default` plus the `ios` rule:
the test runner never connects and gives up after about six minutes. With the rules below it works; a suite
of about 9,900 unit tests and 52 UI test classes passes, in the same wall time as under sv1.

Measured on macOS 27.2.1, Xcode 27.2, sandvault 1.48.0 (sv2 0.7.0).

### What fails, and the rule each failure needs

1. **Sleep assertion.** `xcodebuild: error: Failed to prevent system sleep during UI testing. Error code: -536870199`
   Needs `mach-lookup` of `com.apple.PowerManagement.control`. Probe without Xcode: `caffeinate -i -t 1 true`.

2. **testmanagerd's socket.** `Failed to connect to unix domain socket at path
   /private/var/tmp/com.apple.launchd.<random>/com.apple.testmanagerd.unix-domain.socket: 1 Operation not permitted`
   Needs `(allow network-outbound (prefix "/private/var/tmp/com.apple.launchd."))`.

3. **The host-side service hub.** This is the six-minute one, and it reports nothing useful:
   `DTServiceHubClient failed to bless service hub for simulator …` /
   `'localDeviceConnectionWithError:' failed but didn't provide an error.` /
   `(The test runner hung before establishing connection.)`
   xcodebuild spawns `DVTInstrumentsFoundation.framework/Resources/DTServiceHub` as a child, so inside the
   profile. That child must reach two XPC services bundled with the framework. Needs `mach-lookup` of
   `com.apple.dt.instruments.dtarbiter.xpc` and `com.apple.dt.instruments.dtsecurity.xpc`.
   Probe without a simulator, about 3 s: `xcrun xctrace record --template 'Time Profiler' --time-limit 2s
   --launch -- /bin/sleep 1` prints `Error connecting to DTServiceHub` without them.

4. **Process listing.** `pgrep: Cannot get process list` / `sysmond request failed with error: sysmond service
   not found`. Not Xcode itself, but test scripts that check whether children survived an interrupt use `pgrep`.
   Needs `mach-lookup` of `com.apple.sysmond`. Probe: `pgrep zsh` prints PIDs with the rule and the sysmond error without it.

5. (Not required by tests, useful for diagnosis.) `mach-lookup` of `com.apple.logd`, so that os_log lines from
   xcodebuild reach the host's log. Reading stays closed (`logd.admin`).

### Requests

1. **A built-in policy for this**, e.g. `sv2/xcode-tests`, with a probe per rule as the other policies have.
   The three quick probes above need no project.

2. **A way to match one path segment.** The testmanagerd socket sits in a directory with a random name, so
   without regex the narrowest rule available is the prefix above, which also admits the other sockets launchd
   puts there (`com.apple.testmanagerd.remote-automation.uds`, `com.apple.webinspectord_sim.socket`). A
   single-segment wildcard, or a restricted regex, would let a policy name the one socket.

3. **A denial probe.** SANDVAULT2.md already notes that denials of a session's processes do not appear in
   `log show`, even as root. That made this slow to find: five failed runs were read as "the sandbox denies
   nothing", because the log was empty. Asking the sandbox directly works from inside a session:
   `sandbox_check(getpid(), "mach-lookup", SANDBOX_FILTER_GLOBAL_NAME | SANDBOX_CHECK_NO_REPORT, name)` and a
   real `bootstrap_look_up` (1100 = refused, 1102 = unknown name) agreed on about 1,900 names. An `sv2 probe`
   subcommand that does this for mach names and socket paths would turn hours into minutes. I can contribute
   the C source.

4. **A migration note for sv1 users.** Simulator services started by launchd get no TMPDIR and fall back to
   `/var/tmp/com.apple.<service>/`. After moving to a new sv2 account, the directories the old sv1 account
   created there (mode 700) are still present and the new account cannot write to them. Symptom inside the
   simulator: `OSLogStore` fails with `OSLogErrorDomain Code=6 … _OSLogErrorPOSIXErrno=13`. Fix: remove the old
   account's `/private/var/tmp/com.apple.*` service directories with sudo. `sv2 migrate` or `sv2 doctor` could
   check for entries in `/private/var/tmp` owned by a retired sandvault account.

### Smaller notes

- `sv2 policy show <name> --expanded` for a policy made with `sv2 policy new --from=` shows only the user's
  own rules for the includes, which looks like a nearly empty profile.
- `sv2 profile set` followed by `sv2 shell <cmd>`, answering N to "End every process", is a good loop for
  testing a policy edit without ending running sessions. Worth a line in the policies doc.

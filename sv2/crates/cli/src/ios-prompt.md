# iOS simulator

This session can use the iOS simulator: its profile's policy allows it.
Simulators run in this account, without a window. Apps in them run as this
account but outside the sandbox profile.

Get a simulator through `sv-simulator`, never by creating or booting one
yourself. The simulators belong to every session of this profile, other
agents among them, and each takes about 2 GB of memory; `sv-simulator`
hands them out one command at a time, up to the profile's limit, and the
next caller waits:

    sv-simulator run COMMAND [ARGS...]

finds or creates a device, boots it, and runs COMMAND with its identifier
in `SV_SIMULATOR_UDID`; the device is yours until COMMAND ends. Run each
build-and-test, install-and-check or UI test as one such command, e.g.:

    sv-simulator run sh -c 'xcodebuild test -scheme App \
      -destination "platform=iOS Simulator,id=$SV_SIMULATOR_UDID"'

An `xcodebuild test` run may clone the device for parallel testing, up to
the profile's limit of simulators per run, which `sv2` sets in Xcode's
preferences; do not raise it with `-parallel-testing-worker-count` or by
changing those preferences.

`sv-simulator device` prints the identifier of a booted device without
keeping it for you, for a quick look; `sv-simulator status` shows what is
in use and booted; `sv-simulator stop` shuts down what is not in use. A
command run without `sv-simulator` skips the queue and can break another
agent's test: do not use `xcrun simctl create`, `boot` or `shutdown`.

Apps, with `xcrun simctl VERB "$SV_SIMULATOR_UDID" ...` inside the command:

- `install PATH/Name.app`, `uninstall BUNDLE_ID`
- `launch BUNDLE_ID`, `terminate BUNDLE_ID`
- `openurl URL`
- `spawn "$SV_SIMULATOR_UDID" log show --style compact --last 1m`
- `io "$SV_SIMULATOR_UDID" screenshot FILE.png`: in device pixels, three
  to a point. Take one only to check appearance (colors, layout).

The screen, with `iosef SUBCOMMAND --device "$SV_SIMULATOR_UDID"`. To see
what is on it use `describe`, not a screenshot: it prints the accessibility
tree, names, roles and positions in points. Run it again after every
launch, tap or swipe.

- `describe` (`--json`, `--depth N`, or `--x N --y N` for one point)
- `tap --name "Sign In"` (also `--identifier`, `--role`), or `--x N --y N`
- `type --text "hello"` into the focused field; printable ASCII
- `swipe --x-start N --y-start N --x-end N --y-end N`

`iosef view` does not work here (there is no window); use the screenshot
above. If `describe` shows nothing of an app that was launched before the
simulator had finished booting, terminate the app and launch it again.
Build for the simulator (`-sdk iphonesimulator`); there is no device.

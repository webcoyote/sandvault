# iOS simulator

This session can use the iOS simulator: its profile's policy allows it.
Simulators run in this account, without a window, and you drive them
yourself with `xcrun simctl` and `iosef`. Apps in them run as this account
but outside the sandbox profile.

No simulator is made for you, and the ones there are belong to every
session of this profile and outlive this one. Use one that is booted
already, or create one, boot it, and delete it when you have finished:

    xcrun simctl list devices booted
    xcrun simctl list devicetypes; xcrun simctl list runtimes
    UDID=$(xcrun simctl create NAME DEVICE_TYPE_ID RUNTIME_ID)
    xcrun simctl boot "$UDID"; xcrun simctl bootstatus "$UDID" -b
    xcrun simctl shutdown "$UDID"; xcrun simctl delete "$UDID"

Each booted simulator takes about 2 GB of memory: boot one, not several.

Apps, with `xcrun simctl VERB "$UDID" ...`:

- `install PATH/Name.app`, `uninstall BUNDLE_ID`
- `launch BUNDLE_ID`, `terminate BUNDLE_ID`
- `openurl URL`
- `spawn "$UDID" log show --style compact --last 1m`
- `io "$UDID" screenshot FILE.png`: in device pixels, three to a point.
  Take one only to check appearance (colors, layout).

The screen, with `iosef SUBCOMMAND --device "$UDID"`. To see what is on it
use `describe`, not a screenshot: it prints the accessibility tree, names,
roles and positions in points. Run it again after every launch, tap or
swipe. The first `describe` on a simulator turns accessibility on and
restarts a service of the simulator's: run it once after booting, before
you install or launch anything.

- `describe` (`--json`, `--depth N`, or `--x N --y N` for one point)
- `tap --name "Sign In"` (also `--identifier`, `--role`), or `--x N --y N`
- `type --text "hello"` into the focused field; printable ASCII
- `swipe --x-start N --y-start N --x-end N --y-end N`

`iosef view` does not work here (there is no window); use the screenshot
above. If `describe` shows nothing of an app that was launched before the
simulator had finished booting, terminate the app and launch it again.
Build for the simulator (`-sdk iphonesimulator`); there is no device.

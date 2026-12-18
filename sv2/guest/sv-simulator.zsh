#!/bin/zsh -f
# sv-simulator: the iOS simulator for an sv2 session, shared by the
# sessions of a profile.
#
#   sv-simulator run COMMAND [ARGS...]
#   sv-simulator device
#   sv-simulator status
#   sv-simulator stop
#
# A profile's sessions share its account's simulators, and a simulator
# serves one user at a time: a UI test taps through the app on the device's
# one screen. So the profile has a number of slots (SV_SIMULATORS, from
# "sv2 profile set NAME --simulators=N", 1 unless set), each with a device
# of its own, named sv-simulator-SLOT-RUNTIME. "run" takes a free slot,
# waiting while every slot is taken, makes and boots the slot's device if
# need be, and runs COMMAND with its identifier in SV_SIMULATOR_UDID. The
# slot is free again when COMMAND ends.
#
# The lock of a slot is held by this process, with zsh's zsystem flock
# (fcntl): macOS has no flock command. The kernel lets go of it when the
# process ends, however it ends, so a killed run leaves nothing to clean
# up. It is advisory: a command run without this helper takes no slot. It
# bounds memory, and is not a security control.
#
# sv2 gives every session the text of this file, in SV_SIMULATOR_HELPER,
# and the launcher (guest/launch.sh) writes it onto PATH, as it does pbcopy:
# so it is also there in a pane of herdr or tmux. Devices are kept and
# reused, not deleted. It runs as the sandbox user, under the sandbox
# profile, and needs nothing more than zsh and Xcode's simctl.
emulate -R zsh
setopt err_exit no_unset pipe_fail

ME=sv-simulator
# For tests: a stand-in for xcrun, and a state directory of their own.
XCRUN="${SV_SIMULATOR_XCRUN:-/usr/bin/xcrun}"
STATE="${SV_SIMULATOR_STATE:-$HOME/.local/state/sandvault2/simulators}"
# And how often a run that waits for a slot looks again: a second, unless a
# test sets a shorter time.
POLL="${SV_SIMULATOR_POLL_SECONDS:-1}"
[[ "$POLL" == <->(.<->|) ]] || POLL=1
# Devices of this helper's: sv-simulator-SLOT-RUNTIME, the runtime as in its
# identifier (iOS-27-2), so that a newer runtime gets a device of its own.
PREFIX=sv-simulator-

# An error says what went wrong, then its obelus (docs/OBELUS.md); lines
# after the first follow it.
fail() {
    print -ru2 -- "Error: $1 ($2)"
    shift 2
    local line
    for line in "$@"; do
        print -ru2 -- "$line"
    done
    exit 1
}
say() {
    print -ru2 -- "$ME: $*"
}
usage() {
    print -r -- "usage: $ME run COMMAND [ARGS...]   run COMMAND with a simulator of its own
       $ME device                  boot a simulator and print its identifier
       $ME status                  the slots, their devices, and what is booted
       $ME stop                    shut down every booted simulator not in use"
}

zmodload zsh/system 2>/dev/null \
    || fail "this zsh has no zsh/system module, which holds the locks" "quizzical skillet"

###############################################################################
# Access and the limit
###############################################################################
# SV_SIMULATORS is set by sv2 in the sessions of a profile whose policy has
# the simulator's rule, and only there: a session without it cannot reach
# CoreSimulatorService, so simctl would fail with "Connection refused".
LIMIT=0
check_access() {
    local value="${SV_SIMULATORS:-}" profile="${SV_PROFILE:-}"
    if [[ -z "$value" ]]; then
        if [[ -z "$profile" ]]; then
            fail "the iOS simulator is not available here: this is not a session of sv2" "wandering kazoo" \
                "On the host, give a profile the simulator: sv2 profile set NAME --policy sv2/default-ios"
        fi
        fail "the iOS simulator is not available in this session: the policy of profile '$profile' does not include sv2/component/simulator, or did not when the session started" "forlorn teaspoon" \
            "To give every session of the profile the simulator, run on the host: sv2 profile set $profile --policy sv2/default-ios" \
            "and then start a new session."
    fi
    if [[ "$value" != <1-99> ]]; then
        fail "SV_SIMULATORS is '$value', not a number of simulators from 1 to 99" "lopsided gazebo"
    fi
    LIMIT=$((value))
}

simctl() {
    "$XCRUN" simctl "$@"
}

# Fails with a message that names Xcode when simctl is not there.
check_simctl() {
    if ! "$XCRUN" --find simctl >/dev/null 2>&1; then
        fail "simctl was not found: the iOS simulator needs Xcode, not only the Command Line Tools" "befuddled sextant" \
            "On the host: install Xcode, then: sudo xcode-select -s /Applications/Xcode.app"
    fi
}

state_dir() {
    /bin/mkdir -p -m 700 "$STATE" \
        || fail "cannot make $STATE, where the slots' locks are" "drowsy flugelhorn"
}

# lock_file NAME: the path of a lock, created if need be. Created before it
# is locked, never after: closing any descriptor of a file lets go of this
# process's fcntl locks on it.
lock_file() {
    local file="$STATE/$1"
    [[ -f "$file" ]] || : >> "$file" \
        || fail "cannot create the lock $file" "tipsy ottoman"
    REPLY="$file"
}

###############################################################################
# Devices
###############################################################################
# DEVICES: the lines of "simctl list devices", as NAME UDID STATE, with the
# name last-but-two so that it can have spaces: "UDID|STATE|NAME".
DEVICES=()
list_devices() {
    local out line
    out="$(simctl list devices)" \
        || fail "xcrun simctl list devices failed" "grumpy turnstile"
    DEVICES=()
    for line in "${(@f)out}"; do
        if [[ "$line" =~ '^ +(.+) \(([0-9A-F-]{36})\) \(([A-Za-z ]+)\)' ]]; then
            DEVICES+=("$match[2]|$match[3]|$match[1]")
        fi
    done
}

# The identifier of the newest iOS runtime that is available, in RUNTIME.
# Runtimes made for one device (iOS-27-2-iPhone19-4) are left out.
RUNTIME=""
newest_runtime() {
    local out line best=-1 v
    out="$(simctl list runtimes)" \
        || fail "xcrun simctl list runtimes failed" "grumpy almanac"
    RUNTIME=""
    for line in "${(@f)out}"; do
        if [[ "$line" =~ '^iOS ([0-9]+)\.([0-9]+)[.0-9]* .* - (com\.apple\.CoreSimulator\.SimRuntime\.iOS-[0-9-]+)$' ]]; then
            v=$((match[1] * 1000 + match[2]))
            if ((v > best)); then
                best=$v
                RUNTIME="$match[3]"
            fi
        fi
    done
    if [[ -z "$RUNTIME" ]]; then
        fail "no iOS simulator runtime is installed" "hollow marimba" \
            "On the host: install one in Xcode (Settings, Components), or: xcodebuild -downloadPlatform iOS"
    fi
}

# Devices named sv2-ios-PID, made by "sv2 --ios" of sv2 0.x for one session
# and deleted when it ended; a session that was killed left its device.
# Deleted unless the session is still running. kill -0 says "operation not
# permitted" for a process the sandbox may not signal: that one is kept.
remove_old_devices() {
    local d udid st name pid why
    for d in "${DEVICES[@]}"; do
        udid="${d%%|*}"
        st="${${d#*|}%%|*}"
        name="${d#*|*|}"
        [[ "$name" =~ '^sv2-ios-([0-9]+)$' ]] || continue
        pid="$match[1]"
        why="$(kill -0 "$pid" 2>&1)" && continue
        [[ "$why" == *"no such process"* ]] || continue
        if [[ "$st" != Shutdown ]]; then
            simctl shutdown "$udid" >/dev/null 2>&1 || true
        fi
        if simctl delete "$udid" >&2; then
            say "deleted $name ($udid), left by a session of sv2 --ios that ended"
        fi
    done
}

# Accessibility on, in the device's own settings, before its first boot.
# iosef otherwise turns it on at the first describe and restarts a service
# of the simulator's to do so; an install or a launch made at that moment
# fails ("server died"), and apps already running need a relaunch. The file
# is written, not set with defaults: that goes through cfprefsd, which
# writes when it likes, and not at all in some places.
accessibility_on() {
    local prefs="$HOME/Library/Developer/CoreSimulator/Devices/$1/data/Library/Preferences"
    local file="$prefs/com.apple.Accessibility.plist" key ok=1
    /bin/mkdir -p "$prefs" 2>/dev/null || ok=0
    if ((ok)) && [[ ! -e "$file" ]]; then
        print -r -- '<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>AccessibilityEnabled</key>
	<true/>
	<key>ApplicationAccessibilityEnabled</key>
	<true/>
</dict>
</plist>' > "$file" || ok=0
    elif ((ok)); then
        for key in AccessibilityEnabled ApplicationAccessibilityEnabled; do
            /usr/bin/plutil -replace "$key" -bool YES "$file" || ok=0
        done
    fi
    ((ok)) || say "could not turn on accessibility in $1; the first iosef describe will restart a service of the simulator"
}

# create NAME: a device of the newest iPhone that RUNTIME takes, in UDID.
create_device() {
    local name="$1" out line kind
    local -a kinds
    out="$(simctl list devicetypes)" \
        || fail "xcrun simctl list devicetypes failed" "grumpy dovecote"
    for line in "${(@f)out}"; do
        if [[ "$line" =~ '^iPhone ([0-9]+)[^(]* \((com\.apple\.CoreSimulator\.SimDeviceType\.[A-Za-z0-9-]+)\)$' ]]; then
            kinds+=("$match[1] $match[2]")
        fi
    done
    UDID=""
    for line in ${(f)"$(print -l -- "${kinds[@]}" | /usr/bin/sort -k1,1nr -k2,2r)"}; do
        kind="${line#* }"
        UDID="$(simctl create "$name" "$kind" "$RUNTIME" 2>/dev/null)" && break
        UDID=""
    done
    if [[ ! "$UDID" =~ '^[0-9A-F-]{36}$' ]]; then
        fail "could not create a simulator of any iPhone for $RUNTIME" "sheepish ukulele"
    fi
    accessibility_on "$UDID"
    say "created $name ($UDID)"
}

# prepare SLOT: the slot's device on the newest runtime, found or made, and
# booted, in UDID. The caller holds the slot: two sessions that ask at once
# make one device, not two.
UDID=""
prepare() {
    local slot="$1" d udid st name want state=""
    newest_runtime
    list_devices
    remove_old_devices
    want="$PREFIX$slot-${RUNTIME#com.apple.CoreSimulator.SimRuntime.}"
    UDID=""
    for d in "${DEVICES[@]}"; do
        udid="${d%%|*}"
        st="${${d#*|}%%|*}"
        name="${d#*|*|}"
        if [[ "$name" == "$want" && -z "$UDID" ]]; then
            UDID="$udid"
            state="$st"
        elif [[ "$name" == "$PREFIX$slot-"* && "$st" == Shutdown ]]; then
            # The slot's device on an older runtime, or a second one.
            simctl delete "$udid" >&2 && say "deleted $name ($udid), which a newer one replaces"
        fi
    done
    if [[ -z "$UDID" ]]; then
        create_device "$want"
        state=Shutdown
    fi
    if [[ "$state" != Booted ]]; then
        say "booting $want ($UDID); the first boot takes a minute or more"
        # It boots the device if need be, and waits until it has.
        if ! simctl bootstatus "$UDID" -b >/dev/null; then
            fail "the simulator $want ($UDID) did not boot" "wobbly gondola"
        fi
    fi
}

###############################################################################
# Slots
###############################################################################
# Take the first free slot, waiting while every one is taken: SLOT, held
# until this process ends.
SLOT=0
take_slot() {
    local i fd said=0
    while :; do
        for ((i = 1; i <= LIMIT; i++)); do
            lock_file "slot-$i.lock"
            if zsystem flock -t 0 -f fd "$REPLY" 2>/dev/null; then
                SLOT=$i
                return 0
            fi
        done
        if ((!said)); then
            if ((LIMIT == 1)); then
                say "the simulator is in use; waiting for it"
            else
                say "all $LIMIT simulators are in use; waiting for one"
            fi
            said=1
        fi
        /bin/sleep "$POLL"
    done
}

# Whether SLOT can be taken now: then nothing uses it, and this process
# holds it until release_free.
FREE_FD=""
slot_free() {
    local fd
    lock_file "slot-$1.lock"
    zsystem flock -t 0 -f fd "$REPLY" 2>/dev/null || return 1
    FREE_FD="$fd"
}
release_free() {
    [[ -z "$FREE_FD" ]] || zsystem flock -u "$FREE_FD"
    FREE_FD=""
}

###############################################################################
# Commands
###############################################################################
cmd_run() {
    if (($# == 0)); then
        fail "run needs a command: $ME run COMMAND [ARGS...]" "barefoot metronome"
    fi
    check_access
    check_simctl
    state_dir
    take_slot
    prepare "$SLOT"
    export SV_SIMULATOR_UDID="$UDID" SV_SIMULATOR_SLOT="$SLOT"
    say "slot $SLOT of $LIMIT: simulator $UDID, in SV_SIMULATOR_UDID"
    # A child, not exec: this process holds the slot until it ends.
    local st
    "$@" && st=0 || st=$?
    exit "$st"
}

cmd_device() {
    check_access
    check_simctl
    state_dir
    take_slot
    prepare "$SLOT"
    print -r -- "$UDID"
}

cmd_status() {
    local i d udid st name booted=0 found use
    check_access
    check_simctl
    state_dir
    list_devices
    for ((i = 1; i <= LIMIT; i++)); do
        found=0
        if slot_free "$i"; then
            release_free
            use=free
        else
            use="in use"
        fi
        for d in "${DEVICES[@]}"; do
            udid="${d%%|*}"
            st="${${d#*|}%%|*}"
            name="${d#*|*|}"
            if [[ "$name" == "$PREFIX$i-"* ]]; then
                print -r -- "slot $i ($use): $name $udid $st"
                found=1
            fi
        done
        ((found)) || print -r -- "slot $i ($use): no device yet"
    done
    for d in "${DEVICES[@]}"; do
        st="${${d#*|}%%|*}"
        [[ "$st" != Booted ]] || booted=$((booted + 1))
    done
    print -r -- "booted: $booted simulator$( ((booted == 1)) || print -n s) of this account (each takes about 2 GB of memory)"
}

cmd_stop() {
    local d udid st name slot stopped=0 busy=0
    check_access
    check_simctl
    state_dir
    list_devices
    remove_old_devices
    for d in "${DEVICES[@]}"; do
        udid="${d%%|*}"
        st="${${d#*|}%%|*}"
        name="${d#*|*|}"
        [[ "$st" == Booted ]] || continue
        if [[ "$name" =~ "^${PREFIX}([0-9]+)-" ]]; then
            slot="$match[1]"
            if ! slot_free "$slot"; then
                say "left $name ($udid) running: slot $slot is in use"
                busy=$((busy + 1))
                continue
            fi
        fi
        if simctl shutdown "$udid" >&2; then
            stopped=$((stopped + 1))
        else
            say "could not shut down $name ($udid)"
            busy=$((busy + 1))
        fi
        release_free
    done
    print -r -- "stopped $stopped simulator$( ((stopped == 1)) || print -n s); still booted: $busy"
}

case "${1:-}" in
    run) shift; cmd_run "$@" ;;
    device) cmd_device ;;
    status) cmd_status ;;
    stop) cmd_stop ;;
    help | -h | --help) usage ;;
    "")
        usage >&2
        exit 2
        ;;
    *)
        print -ru2 -- "Error: unknown command '$1' (crooked bandstand)"
        usage >&2
        exit 2
        ;;
esac

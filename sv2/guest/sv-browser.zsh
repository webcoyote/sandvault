#!/bin/zsh -f
# sv-browser: a headless browser for one command of an sv2 session.
#
#   sv-browser run COMMAND [ARGS...]
#
# "run" starts the browser of the session's profile ("sv2 profile set NAME
# --browser=BROWSER") for COMMAND alone: a process of its own, with a
# directory of its own (its TMPDIR, where it keeps its profile, cookies and
# storage), listening on a port of its own choosing. COMMAND runs with
# where it listens in SV_BROWSER_ENDPOINT. When COMMAND ends, or this
# process is sent INT, TERM or HUP, the browser is stopped and its
# directory removed. So two commands never share cookies, tabs or logins,
# and nothing is left running. A watcher does the same if this process is
# killed outright.
#
# sv2 gives every session the text of this file, in SV_BROWSER_HELPER, and
# the launcher (guest/launch.sh) writes it onto PATH, as it does
# sv-simulator: so it is also there in a pane of herdr or tmux. The
# browser's definition comes in the session's environment, from sv2:
#
#   SV_BROWSER           its name; unset when the profile has none
#   SV_BROWSER_PROGRAM   the program of its install on the Mac, or empty
#   SV_BROWSER_READY     a sed expression that prints the port from its log
#   SV_BROWSER_INSTALL   the text of its install script, or empty
#   SV_BROWSER_START     the text of its start script, which execs it
#
# The install script runs first, once at a time (a lock), unless
# SV_NO_BROWSER_INSTALL is set; it returns at once when there is nothing to
# do. Both scripts get SV_BROWSER_PROGRAM as $1. It all runs as the sandbox
# user, under the sandbox profile, so a page the browser loads reaches what
# the session reaches.
emulate -R zsh
setopt err_exit no_unset pipe_fail

ME=sv-browser
# For tests: a state directory of their own.
STATE="${SV_BROWSER_STATE:-$HOME/.local/state/sandvault2/browsers}"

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
    print -r -- "usage: $ME run COMMAND [ARGS...]   run COMMAND with a browser of its own, at \$SV_BROWSER_ENDPOINT"
}

###############################################################################
# The profile's browser
###############################################################################
NAME=""
check_browser() {
    local profile="${SV_PROFILE:-}"
    NAME="${SV_BROWSER:-}"
    if [[ -z "$NAME" ]]; then
        if [[ -z "$profile" ]]; then
            fail "there is no browser here: this is not a session of sv2" "browserless gazebo" \
                "On the host, give a profile a browser: sv2 profile set NAME --browser=BROWSER (sv2 browser list names them)"
        fi
        fail "profile '$profile' has no browser, or had none when this session started" "unbrowsed marmot" \
            "To give every session of the profile one, run on the host: sv2 profile set $profile --browser=BROWSER" \
            "(sv2 browser list names them), and then start a new session."
    fi
    if [[ -z "${SV_BROWSER_START:-}" || -z "${SV_BROWSER_READY:-}" ]]; then
        fail "the session has the browser $NAME, but not its start script: start a new session" "halfhearted periscope"
    fi
}

# The install script, one at a time: two first runs at once would install
# twice into the same place. The lock (zsystem flock, fcntl) goes when
# this process ends, however it ends.
install_browser() {
    local install="${SV_BROWSER_INSTALL:-}" file fd
    [[ -n "$install" && -z "${SV_NO_BROWSER_INSTALL:-}" ]] || return 0
    zmodload zsh/system 2>/dev/null \
        || fail "this zsh has no zsh/system module, which holds the lock of the install" "quizzical colander"
    /bin/mkdir -p -m 700 "$STATE" \
        || fail "cannot make $STATE, where the lock of the install is" "drowsy bassoon"
    file="$STATE/install-$NAME.lock"
    [[ -f "$file" ]] || : >> "$file" \
        || fail "cannot create the lock $file" "tipsy hatstand"
    zsystem flock -f fd "$file" \
        || fail "cannot lock $file" "stubborn hatstand"
    /bin/bash -c "$install" "sv2-$NAME-install" "${SV_BROWSER_PROGRAM:-}" < /dev/null >&2 \
        || say "the install script of the browser $NAME failed"
    zsystem flock -u "$fd"
}

###############################################################################
# The browser of this run
###############################################################################
DIR=""
BPID=""
PORT=""
# Start it in a directory of its own, and wait up to 15 seconds for it to
# say where it listens.
start_browser() {
    local log tries=0
    DIR="$(/usr/bin/mktemp -d "${TMPDIR:-/tmp}/sv2-browser.XXXXXX")" \
        || fail "cannot make a directory for the browser in ${TMPDIR:-/tmp}" "homeless bagpipe"
    log="$DIR/log"
    /bin/mkdir "$DIR/tmp"
    TMPDIR="$DIR/tmp/" /bin/bash -c "$SV_BROWSER_START" "sv2-$NAME-start" "${SV_BROWSER_PROGRAM:-}" \
        > "$log" 2>&1 < /dev/null &
    BPID=$!
    watch_over
    while ((tries < 150)); do
        PORT="$(/usr/bin/sed -n "$SV_BROWSER_READY" "$log" 2>/dev/null | /usr/bin/head -1)" || PORT=""
        if [[ -n "$PORT" ]] || ! kill -0 "$BPID" 2>/dev/null; then
            break
        fi
        /bin/sleep 0.1
        tries=$((tries + 1))
    done
    if [[ ! "$PORT" =~ '^[0-9]{1,5}$' ]]; then
        local said=""
        [[ ! -s "$log" ]] || said="$(/usr/bin/tail -5 "$log" 2>/dev/null)" || said=""
        stop_browser
        if [[ -n "$said" ]]; then
            fail "the browser $NAME did not start; the last it said:" "stagestruck walrus" "$said"
        fi
        fail "the browser $NAME did not start, and said nothing" "tongueless walrus"
    fi
}

# Stop the browser and remove its directory. A browser writes to its
# directory as it stops (Chrome, its profile), so the directory goes once
# it has stopped. Safe to call twice.
stop_browser() {
    local tries=0
    if [[ -n "$BPID" ]]; then
        kill "$BPID" 2>/dev/null || true
        while kill -0 "$BPID" 2>/dev/null && ((tries < 100)); do
            /bin/sleep 0.1
            tries=$((tries + 1))
        done
        kill -9 "$BPID" 2>/dev/null || true
        wait "$BPID" 2>/dev/null || true
        BPID=""
    fi
    if [[ -n "$DIR" ]]; then
        /bin/rm -rf "$DIR" 2>/dev/null || true
        DIR=""
    fi
}

# When this process is killed with no chance to clean up (kill -9), a
# watcher does it: it looks once a second whether this process is there,
# and then stops the browser and removes its directory, trying again for
# a few seconds in case the browser writes to it as it stops. It holds
# none of this process's output open, so a caller that reads that output
# is not kept waiting for it.
watch_over() {
    local me=$$ pid="$BPID" dir="$DIR"
    (
        trap '' HUP INT TERM
        while kill -0 "$me" 2>/dev/null; do /bin/sleep 1; done
        kill "$pid" 2>/dev/null || true
        local tries=0
        while kill -0 "$pid" 2>/dev/null && ((tries < 100)); do
            /bin/sleep 0.1
            tries=$((tries + 1))
        done
        kill -9 "$pid" 2>/dev/null || true
        for tries in 1 2 3 4 5 6 7 8 9 10; do
            /bin/rm -rf "$dir" 2>/dev/null || true
            /bin/sleep 0.5
            [[ -e "$dir" ]] || break
        done
    ) > /dev/null 2>&1 < /dev/null &!
}

###############################################################################
# Commands
###############################################################################
CHILD=""
# A signal to this process goes on to COMMAND, which then ends as it ends;
# the browser is stopped after it. INT from the terminal reaches COMMAND
# by itself, as it is in the same process group.
on_signal() {
    if [[ -n "$CHILD" && "$1" != INT ]]; then
        kill "-$1" "$CHILD" 2>/dev/null || true
    fi
}

cmd_run() {
    if (($# == 0)); then
        fail "run needs a command: $ME run COMMAND [ARGS...]" "barefoot kettledrum"
    fi
    check_browser
    install_browser
    trap 'stop_browser' EXIT
    trap 'on_signal INT' INT
    trap 'on_signal TERM' TERM
    trap 'on_signal HUP' HUP
    start_browser
    export SV_BROWSER_ENDPOINT="http://127.0.0.1:$PORT"
    say "$NAME listens at $SV_BROWSER_ENDPOINT for $1"
    # A child, not exec: the browser is stopped when it ends. In the
    # background, so that a signal reaches the traps above while it runs
    # (zsh runs no trap until a foreground command ends), and with INT and
    # QUIT as they were: a background command of a script ignores them.
    ( trap - INT QUIT; exec -- "$@" ) <&0 &
    CHILD=$!
    local st=0
    while :; do
        wait "$CHILD" && st=0 || st=$?
        kill -0 "$CHILD" 2>/dev/null || break
    done
    CHILD=""
    stop_browser
    exit "$st"
}

case "${1:-}" in
    run) shift; cmd_run "$@" ;;
    help | -h | --help) usage ;;
    "")
        usage >&2
        exit 2
        ;;
    *)
        print -ru2 -- "Error: unknown command '$1' (crooked bookstand)"
        usage >&2
        exit 2
        ;;
esac

#!/bin/bash
# The sv2 guest launcher: the first thing a session runs.
#
# It runs as the sandbox user, under the sandbox profile, with the fixed
# environment the helper sets plus what sv2 forwards (TERM, locale). sv2
# holds this file's text and passes it on the command line:
#
#   /bin/bash -c "$(this file)" sv2-launch DIR KIND [ARGS...]
#
# Nothing of it is stored in the sandbox home, so there is no copy there to
# go stale or to be changed by one session for the next.
#
#   DIR    where the session starts
#   KIND   shell: a login zsh, or ARGS as a command in a login zsh's
#          environment
#          agent NAME NATIVE SCRIPT WRAPPER N PATH1..PATHN [ARGS...]: the
#          first of the N paths that is a program, with ARGS. When none is
#          and NATIVE is 1, SCRIPT (the text of the agent's installer) is
#          run first. When WRAPPER (the text of the definition's wrapper) is
#          not empty, it runs instead, given the program and ARGS, and is
#          expected to run them.
#          unpack WHERE: the tar archive on standard input, into the home
#          (WHERE is home) or into SV_WORKSPACE (WHERE is workspace). sv2
#          sends the user's own files this way.
#          prune: the tar archive on standard input is the user's own files
#          for the workspace. Delete from SV_WORKSPACE each file that is
#          the same as the one in the archive, and each directory of the
#          archive that is then empty. For "sv2 profile remove".
#          clipboard NAME: the clipboard stand-in (guest/pbcopy.sh), run as
#          NAME, pbcopy or pbpaste, with no login shell. For "sv2 clipboard
#          copy" and "paste".
#          browser NAME PROGRAM READY INSTALL START KIND...: start the
#          browser of the definition NAME in the sandbox (see
#          start_browser), put where it listens in SV_BROWSER_ENDPOINT, and
#          go on as KIND. The browser is stopped, and its directory
#          removed, when the session's process ends.
#          iosef KIND...: the profile's policy includes the iOS
#          simulator's rule (sv2/component/simulator). Install iosef
#          in the sandbox home if it is not there, and go on as KIND. No
#          simulator is made here: the session gets one when it asks
#          sv-simulator (below), within the profile's limit, which sv2
#          gives in SV_SIMULATORS. Also sets or deletes Xcode's limit of
#          simulators per test run (SV_TEST_SIMULATORS; see
#          test_simulators). After browser, when both are given.
#
# It must run on /bin/bash 3.2. ARGS are never parsed as shell text.
set -euo pipefail

warn() {
    echo >&2 "sv2: $*"
}

if [[ $# -lt 2 ]]; then
    warn "launcher: expected DIR KIND [ARGS...]"
    exit 2
fi
DIR="$1"
KIND="$2"
shift 2

###############################################################################
# PATH: the user's own bin directories, then Homebrew, then the system.
#
# The directories that lead it are listed once, here, and used twice:
#
#   PATH       for this script and what it runs with no login zsh: the
#              installers of agents and browsers, a browser's start script.
#   PATH_TEXT  the same order as zsh text, for every login zsh: see "PATH in
#              a login zsh" below.
###############################################################################
BREW=""
for candidate in /opt/homebrew /usr/local; do
    if [[ -x "$candidate/bin/brew" ]]; then
        BREW="$candidate"
        break
    fi
done
# The stand-ins for pbcopy and pbpaste (below) come after the user's own.
SHIM_DIR="$HOME/.local/share/sandvault2/bin"
lead=""
PATH_TEXT=""
for d in .local/bin bin .local/share/sandvault2/bin; do
    lead+="$HOME/$d:"
    PATH_TEXT+=" \"\$HOME/$d\""
done
if [[ -n "$BREW" ]]; then
    lead+="$BREW/bin:$BREW/sbin:"
    PATH_TEXT+=" $BREW/bin $BREW/sbin"
fi
PATH="$lead/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"
export PATH
# Directories already on PATH are moved to the front, not repeated.
PATH_TEXT="path=(${PATH_TEXT# } \$path); typeset -U path; export PATH"
unset lead d

###############################################################################
# Deploy keys: when "sv2 github key" has made any, git uses the ssh that
# picks the right one per repository. Set here, in the environment, and not
# in ~/.gitconfig, which is the user's. (It takes precedence over a
# core.sshCommand set there.)
###############################################################################
if [[ -x "$HOME/.ssh/sv2-deploy-keys/ssh" ]]; then
    GIT_SSH_COMMAND="$HOME/.ssh/sv2-deploy-keys/ssh"
    export GIT_SSH_COMMAND
fi

###############################################################################
# git refuses a repository whose files belong to another account ("detected
# dubious ownership"). In the workspace that is the host user's files: what
# the user puts there, what a removed profile left, what "sv2 profile migrate" moved
# in. This profile's own workspace, and nothing else, is marked safe, in the
# environment for the same reason as above. Only the sandbox's own git reads
# it, and it can already write everything there.
###############################################################################
# After any an agent's definition set: those are kept. (The "/*" form takes
# git 2.46 or later.)
if [[ "${SV_WORKSPACE:-}" == /* ]]; then
    n="${GIT_CONFIG_COUNT:-0}"
    [[ "$n" =~ ^[0-9]{1,3}$ ]] || n=0
    export "GIT_CONFIG_KEY_$n=safe.directory" "GIT_CONFIG_VALUE_$n=$SV_WORKSPACE"
    n=$((n + 1))
    export "GIT_CONFIG_KEY_$n=safe.directory" "GIT_CONFIG_VALUE_$n=$SV_WORKSPACE/*"
    export GIT_CONFIG_COUNT=$((n + 1))
    unset n
fi

###############################################################################
# Shell startup files, written once.
#
# Each file is written only when nothing has that name, and is the user's
# from then on: sv2 never rewrites it, and a later change to the text below
# does not reach a home that already has the file. Not in the session that
# unpacks the user's own configuration, which may bring these files itself.
###############################################################################
# seed NAME: write standard input to ~/NAME unless something is there.
seed() {
    local file="$HOME/$1"
    if [[ -e "$file" || -L "$file" ]]; then
        return 0
    fi
    # noclobber: lose the race to another session rather than overwrite.
    (set -o noclobber && /bin/cat > "$file") 2>/dev/null \
        || warn "could not write $file"
}

# SV_CLIPBOARD_SHIM: the text of guest/pbcopy.sh, which every session is
# given. Written as pbcopy, with pbpaste a link to it, in SHIM_DIR: the
# system's fail in a session (#413), and agents run them by name, so they
# have to be files on PATH. Rewritten when it differs, as it is sv2's and
# not the user's; a session that changes it gains nothing over the next,
# which is the same sandbox.
SHIM="${SV_CLIPBOARD_SHIM:-}"
unset SV_CLIPBOARD_SHIM
write_shim() {
    local file="$SHIM_DIR/pbcopy" tmp=""
    if [[ -f "$file" && ! -L "$file" && -x "$file" \
        && "$(/bin/cat "$file" 2>/dev/null)" == "$(printf '%s' "$SHIM")" \
        && "$(/usr/bin/readlink "$SHIM_DIR/pbpaste" 2>/dev/null)" == pbcopy ]]; then
        return 0
    fi
    # Temp file and rename: a session starting beside this one runs the old
    # text or the new, never half of one.
    if /bin/mkdir -p "$SHIM_DIR" \
        && tmp="$(/usr/bin/mktemp "$SHIM_DIR/.pbcopy.XXXXXX")" \
        && printf '%s' "$SHIM" > "$tmp" \
        && /bin/chmod 755 "$tmp" \
        && /bin/mv -f "$tmp" "$file" \
        && /bin/ln -sfh pbcopy "$SHIM_DIR/pbpaste"; then
        return 0
    fi
    [[ -z "$tmp" ]] || /bin/rm -f "$tmp"
    warn "could not write pbcopy and pbpaste in $SHIM_DIR"
}

# SV_SIMULATOR_HELPER: the text of guest/sv-simulator.zsh, which every
# session is given, written as sv-simulator in SHIM_DIR the same way and for
# the same reasons: so that a pane of herdr or tmux has it too. A session
# whose profile has no simulator gets it as well, to say why.
HELPER="${SV_SIMULATOR_HELPER:-}"
unset SV_SIMULATOR_HELPER
write_helper() {
    local file="$SHIM_DIR/sv-simulator" tmp=""
    if [[ -f "$file" && ! -L "$file" && -x "$file" \
        && "$(/bin/cat "$file" 2>/dev/null)" == "$(printf '%s' "$HELPER")" ]]; then
        return 0
    fi
    if /bin/mkdir -p "$SHIM_DIR" \
        && tmp="$(/usr/bin/mktemp "$SHIM_DIR/.sv-simulator.XXXXXX")" \
        && printf '%s' "$HELPER" > "$tmp" \
        && /bin/chmod 755 "$tmp" \
        && /bin/mv -f "$tmp" "$file"; then
        return 0
    fi
    [[ -z "$tmp" ]] || /bin/rm -f "$tmp"
    warn "could not write sv-simulator in $SHIM_DIR"
}

# SV_SEED_GITCONFIG: the host user's git identity, as a [user] section
# that sv2 has already quoted. Written when this home has no git
# configuration of its own, so that commits made here carry the user's
# name, as they did in sandvault 1. It is not left in the environment.
SEED_GITCONFIG="${SV_SEED_GITCONFIG:-}"
unset SV_SEED_GITCONFIG
if [[ "$KIND" != "unpack" && "$KIND" != "prune" ]]; then
    [[ -z "$SHIM" ]] || write_shim
    [[ -z "$HELPER" ]] || write_helper
    # An empty one is enough to keep zsh from offering to write it.
    seed .zshrc <<'ZSHRC'
ZSHRC
    # Not over ~/.config/git/config either: ~/.gitconfig is read after it,
    # and would win.
    if [[ -n "$SEED_GITCONFIG" && ! -e "$HOME/.config/git/config" \
        && ! -L "$HOME/.config/git/config" ]]; then
        # Not a pipe: when ~/.gitconfig exists, seed reads nothing, printf
        # can die of SIGPIPE, and pipefail with set -e would end the session
        # with 141 (seen in CI, 2026-11-30). A process substitution's status
        # is not this script's.
        seed .gitconfig < <(printf '%s' "$SEED_GITCONFIG")
    fi
fi

# What `brew shellenv` sets beside PATH, for the tools that read it.
if [[ -n "$BREW" ]]; then
    HOMEBREW_PREFIX="$BREW"
    HOMEBREW_CELLAR="$BREW/Cellar"
    if [[ "$BREW" == /usr/local ]]; then
        HOMEBREW_REPOSITORY="$BREW/Homebrew"
    else
        HOMEBREW_REPOSITORY="$BREW"
    fi
    export HOMEBREW_PREFIX HOMEBREW_CELLAR HOMEBREW_REPOSITORY
fi

###############################################################################
# PATH in a login zsh.
#
# A login zsh runs /etc/zprofile, whose path_helper puts the system
# directories first again: in the zsh every session starts in, and in each
# one started later that this script never sees (a pane of herdr or tmux,
# "zsh -l"), where "env bash" then finds the bash 3.2 of macOS (TASK-0067).
# The only files such a shell reads after /etc/zprofile are the user's. So
# PATH_TEXT is kept in PATH_FILE, sv2's own and rewritten when it differs,
# and ~/.zprofile is given PATH_LINE, which reads it: written when there is
# no ~/.zprofile, added at the end of one that does not name PATH_FILE (the
# user's own copy replaces the file, see home.rs; the next session adds the
# line again). This is the one thing that orders PATH in a login zsh, the
# session's first included, so all of them agree.
#
# ~/.zprofile is otherwise the user's. A line that names PATH_FILE is left
# as it is, wherever it is, commented out or not: so the user moves it or
# turns it off, and lines after it can change PATH again.
#
# An interactive shell is a second zsh started from the login one, not a
# login shell, so that path_helper does not run again.
#
# Not for a login bash: a ~/.bash_profile would stop bash reading ~/.profile.
###############################################################################
PATH_FILE="$HOME/.local/share/sandvault2/zprofile"
PATH_MARK='.local/share/sandvault2/zprofile'
# shellcheck disable=SC2016,SC2088 # text for zsh, which expands the tilde
PATH_LINE='[[ ! -r ~/.local/share/sandvault2/zprofile ]] || source ~/.local/share/sandvault2/zprofile # sv2: Move Homebrew ahead of /usr/bin in PATH'
# Succeeds when PATH_FILE holds PATH_TEXT.
write_path_file() {
    local dir="${PATH_FILE%/*}" tmp=""
    if [[ -f "$PATH_FILE" && ! -L "$PATH_FILE" \
        && "$(/bin/cat "$PATH_FILE" 2>/dev/null)" == "$PATH_TEXT" ]]; then
        return 0
    fi
    # Temp file and rename, as for the stand-in.
    if /bin/mkdir -p "$dir" \
        && tmp="$(/usr/bin/mktemp "$dir/.zprofile.XXXXXX")" \
        && printf '%s\n' "$PATH_TEXT" > "$tmp" \
        && /bin/chmod 644 "$tmp" \
        && /bin/mv -f "$tmp" "$PATH_FILE"; then
        return 0
    fi
    [[ -z "$tmp" ]] || /bin/rm -f "$tmp"
    warn "could not write $PATH_FILE; login shells in this session have the system's directories first in PATH"
    return 1
}
add_path_line() {
    local file="$HOME/.zprofile" nl=""
    if [[ ! -e "$file" && ! -L "$file" ]]; then
        # noclobber: a session starting beside this one may write it first,
        # and then it is there, which is all that is wanted.
        (set -o noclobber && printf '%s\n' "$PATH_LINE" > "$file") 2>/dev/null \
            || [[ -f "$file" ]] || warn "could not write $file"
        return 0
    fi
    # A link that points nowhere, or a directory: the user's, left alone.
    [[ -f "$file" ]] || return 0
    if /usr/bin/grep -qF -- "$PATH_MARK" "$file" 2>/dev/null; then
        return 0
    fi
    # After a last line that has no newline, start a new one.
    if [[ -s "$file" && -n "$(/usr/bin/tail -c 1 "$file" 2>/dev/null)" ]]; then
        nl=$'\n'
    fi
    # Appended in place, not renamed over: the file may be a link, and its
    # mode and owner are the user's. Two sessions that start together can
    # each add the line; the second is harmless.
    printf '%s%s\n' "$nl" "$PATH_LINE" >> "$file" 2>/dev/null \
        || warn "could not add sv2's line to $file; login shells in this session have the system's directories first in PATH"
}
# Not in the session that unpacks the user's own files, which may bring a
# ~/.zprofile: the session after it adds the line to that one.
case "$KIND" in
    unpack | prune | clipboard) ;;
    *)
        # shellcheck disable=SC2310 # it warns, and the session goes on
        if write_path_file; then
            add_path_line
        fi
        ;;
esac

###############################################################################
# Agents
###############################################################################
# take_paths N PATH...: move the N paths into PATHS. Sets TAKEN to the number
# of arguments used, for the caller to shift.
PATHS=()
TAKEN=0
take_paths() {
    local n="${1:-}"
    if [[ ! "$n" =~ ^[1-9]$ ]] || [[ $# -le "$n" ]]; then
        warn "launcher: bad list of paths"
        exit 2
    fi
    PATHS=("${@:2:n}")
    TAKEN=$((n + 1))
}

# Set PROGRAM to the first of PATHS that is a program, or to nothing. Paths
# are used as given and never looked up: a name on PATH could be anything.
PROGRAM=""
find_program() {
    local candidate
    PROGRAM=""
    for candidate in "${PATHS[@]}"; do
        if [[ "$candidate" == /* && -f "$candidate" && -x "$candidate" ]]; then
            PROGRAM="$candidate"
            return 0
        fi
    done
}

###############################################################################
# Browser
###############################################################################
# start_browser NAME PROGRAM READY INSTALL START: start the browser of the
# definition NAME and export SV_BROWSER_ENDPOINT. INSTALL, the text of its
# install script (or nothing), runs first unless SV_NO_BROWSER_INSTALL is
# set; what it says goes to the terminal. START, the text of its start
# script, runs in the background with a TMPDIR of its own and its output in
# a log, and execs the browser. READY is a sed expression that prints the
# port from that log. Both scripts get PROGRAM, the host's install (or
# nothing), as $1. It all runs as the sandbox user under the sandbox
# profile, so a page the browser loads reaches what the session reaches.
start_browser() {
    local name="$1" program="$2" ready="$3" install="$4" start="$5"
    local dir log pid port="" tries=0
    if [[ -n "$install" && -z "${SV_NO_BROWSER_INSTALL:-}" ]]; then
        /bin/bash -c "$install" "sv2-$name-install" "$program" < /dev/null >&2 \
            || warn "the install script of the browser $name failed"
    fi
    dir="$(/usr/bin/mktemp -d "${TMPDIR:-/tmp}/sv2-browser.XXXXXX")"
    log="$dir/log"
    /bin/mkdir "$dir/tmp"
    TMPDIR="$dir/tmp/" /bin/bash -c "$start" "sv2-$name-start" "$program" \
        > "$log" 2>&1 < /dev/null &
    pid=$!
    # Not a job of this shell: bash would report its death in its own words.
    disown "$pid"
    # Up to 15 seconds for it to say where it listens.
    while [[ "$tries" -lt 150 ]]; do
        port="$(/usr/bin/sed -n "$ready" "$log" 2>/dev/null | /usr/bin/head -1)"
        if [[ -n "$port" ]] || ! kill -0 "$pid" 2>/dev/null; then
            break
        fi
        /bin/sleep 0.1
        tries=$((tries + 1))
    done
    if [[ ! "$port" =~ ^[0-9]{1,5}$ ]]; then
        kill "$pid" 2>/dev/null || true
        if [[ -s "$log" ]]; then
            warn "the browser $name did not start; the last it said:"
            /usr/bin/tail -5 "$log" >&2 || true
        else
            warn "the browser $name did not start, and said nothing"
        fi
        /bin/rm -rf "$dir"
        exit 1
    fi
    # The session's program replaces this shell and keeps its process ID, so
    # a trap set here would never run. Something else has to see it end.
    # A browser writes to its directory as it stops (Chrome, its profile),
    # so the directory goes once it has stopped, and again if it comes back.
    (
        trap '' HUP
        while kill -0 "$$" 2>/dev/null; do /bin/sleep 1; done
        # set -e holds here too: a browser that has gone already is no
        # reason to keep its directory.
        kill "$pid" 2>/dev/null || true
        tries=0
        while kill -0 "$pid" 2>/dev/null && [[ "$tries" -lt 100 ]]; do
            /bin/sleep 0.1
            tries=$((tries + 1))
        done
        kill -9 "$pid" 2>/dev/null || true
        for tries in 1 2 3 4 5 6 7 8 9 10; do
            /bin/rm -rf "$dir"
            /bin/sleep 0.5
            [[ -e "$dir" ]] || break
        done
    ) > /dev/null 2>&1 < /dev/null &
    SV_BROWSER_ENDPOINT="http://127.0.0.1:$port"
    export SV_BROWSER_ENDPOINT
    warn "$name listens at $SV_BROWSER_ENDPOINT for this session"
}

###############################################################################
# iOS simulator
###############################################################################
# install_iosef: iosef taps and reads the screen. Once for a sandbox home,
# like the headless shell, with uv from Homebrew (sv2 installs it on the
# host side). The simulator, and every app in it, is started by this
# account's launchd and so runs outside the sandbox profile, though inside
# the account. SV_NO_IOSEF_INSTALL: for tests.
install_iosef() {
    if [[ ! -x "$HOME/.local/bin/iosef" && -z "${SV_NO_IOSEF_INSTALL:-}" \
        && -n "$BREW" && -x "$BREW/bin/uv" ]]; then
        warn "installing iosef in the sandbox home (once): uv tool install iosef"
        "$BREW/bin/uv" tool install iosef < /dev/null >&2 \
            || warn "that install failed; without iosef there are no taps and no accessibility tree"
    fi
}

# test_simulators: the most simulators one xcodebuild test run may use,
# from "sv2 profile set NAME --test-simulators=N", which sv2 gives in
# SV_TEST_SIMULATORS. xcodebuild clones its destination for parallel
# testing, up to 5 times on a Mac of 10 or more cores, and reads the limit
# from this account's preference IDEMaxParallelTestingSimulators in
# com.apple.dt.Xcode whatever its command line says, unless that has
# -parallel-testing-worker-count (TASK-0092). 1 is no clones. Without the
# setting the preference is deleted, so Xcode's own number applies again.
# Every session of the profile sets it, so a session that changes it
# changes it until the next session starts: a resource limit, not a
# control. SV_XCODE_DEFAULTS_DOMAIN: for tests, a plist path instead.
test_simulators() {
    local n="${SV_TEST_SIMULATORS:-}" key=IDEMaxParallelTestingSimulators
    local domain="${SV_XCODE_DEFAULTS_DOMAIN:-com.apple.dt.Xcode}"
    unset SV_TEST_SIMULATORS SV_XCODE_DEFAULTS_DOMAIN
    if [[ -n "$n" ]]; then
        if [[ ! "$n" =~ ^[1-9][0-9]?$ ]]; then
            warn "launcher: SV_TEST_SIMULATORS is '$n', not a number of simulators; Xcode's limit is left as it was (fidgety stopwatch)"
        elif ! /usr/bin/defaults write "$domain" "$key" -int "$n" 2>/dev/null; then
            warn "could not set Xcode's $key to $n; xcodebuild test runs may use more simulators (crumpled abacus)"
        fi
    elif /usr/bin/defaults read "$domain" "$key" > /dev/null 2>&1 \
        && ! /usr/bin/defaults delete "$domain" "$key" 2>/dev/null; then
        warn "could not delete Xcode's $key; xcodebuild test runs keep its old limit (wobbly turnstile)"
    fi
}

###############################################################################
# The user's own files, taken out of the workspace again
###############################################################################
# prune_dir OURS THEIRS: delete from the directory THEIRS each file that is
# the same as the file of that name in OURS, and each directory of OURS that
# is empty in THEIRS afterwards. What differs, what has another kind, and
# what is only in THEIRS stays. A link in THEIRS is neither followed nor
# deleted. Counts the files in PRUNED. Needs dotglob and nullglob.
prune_dir() {
    local ours theirs
    for ours in "$1"/*; do
        theirs="$2/${ours##*/}"
        if [[ -L "$ours" || -L "$theirs" ]]; then
            continue
        elif [[ -d "$ours" ]]; then
            if [[ -d "$theirs" ]]; then
                prune_dir "$ours" "$theirs"
                /bin/rmdir -- "$theirs" 2>/dev/null || true
            fi
        elif [[ -f "$ours" && -f "$theirs" ]] && /usr/bin/cmp -s -- "$ours" "$theirs" \
            && /bin/rm -f -- "$theirs"; then
            PRUNED=$((PRUNED + 1))
        fi
    done
}

###############################################################################
# Start
###############################################################################
# The helper has already put the session in the workspace or the home.
cd -- "$DIR" 2>/dev/null || true

if [[ "$KIND" == "browser" ]]; then
    if [[ $# -lt 6 ]]; then
        warn "launcher: browser needs NAME PROGRAM READY INSTALL START KIND"
        exit 2
    fi
    start_browser "$1" "$2" "$3" "$4" "$5"
    KIND="$6"
    shift 6
fi

if [[ "$KIND" == "iosef" ]]; then
    if [[ $# -lt 1 ]]; then
        warn "launcher: iosef needs KIND"
        exit 2
    fi
    install_iosef
    test_simulators
    KIND="$1"
    shift
fi

case "$KIND" in
    shell)
        if [[ $# -eq 0 ]]; then
            # Interactive on a terminal; with piped input it reads commands
            # from the pipe. The login shell reads ~/.zprofile once, and
            # what it exports reaches this one; its aliases and functions
            # do not.
            exec /bin/zsh -lc 'exec /bin/zsh'
        fi
        # The login shell reads the startup files once, for the environment,
        # and becomes the command.
        # shellcheck disable=SC2016 # expanded by the zsh this starts
        exec /bin/zsh -lc 'exec -- "$@"' sv2 "$@"
        ;;
    agent)
        if [[ $# -lt 6 ]]; then
            warn "launcher: agent needs NAME NATIVE SCRIPT WRAPPER N PATH..."
            exit 2
        fi
        NAME="$1"
        NATIVE="$2"
        SCRIPT="$3"
        WRAPPER="$4"
        shift 4
        take_paths "$@"
        shift "$TAKEN"
        find_program
        if [[ -z "$PROGRAM" ]]; then
            if [[ "$NATIVE" != "1" || -z "$SCRIPT" ]]; then
                warn "$NAME is not installed in this sandbox; looked for: ${PATHS[*]}"
                exit 127
            fi
            warn "installing $NAME in the sandbox home, with its own installer"
            # The installer's standard input is the terminal: it may ask.
            /bin/bash -c "$SCRIPT" "sv2-install-$NAME" && st=0 || st=$?
            if [[ "$st" -ne 0 ]]; then
                warn "the installer of $NAME failed (exit status $st)"
                exit "$st"
            fi
            find_program
            if [[ -z "$PROGRAM" ]]; then
                warn "the installer of $NAME finished, but none of these exists: ${PATHS[*]}"
                exit 127
            fi
        fi
        if [[ -n "$WRAPPER" ]]; then
            warn "running $PROGRAM as ${USER:-the sandbox user}, through the wrapper of $NAME"
            # In the login shell's environment, like the program itself.
            # shellcheck disable=SC2016 # expanded by the zsh this starts
            exec /bin/zsh -lc 'exec -- "$@"' sv2 \
                /bin/bash -c "$WRAPPER" "sv2-wrapper-$NAME" "$PROGRAM" "$@"
        fi
        warn "running $PROGRAM as ${USER:-the sandbox user}"
        # shellcheck disable=SC2016 # expanded by the zsh this starts
        exec /bin/zsh -lc 'exec -- "$@"' sv2 "$PROGRAM" "$@"
        ;;
    unpack)
        # No login shell: the startup files may be what is being replaced.
        case "${1:-}" in
            home) into="$HOME" ;;
            workspace) into="${SV_WORKSPACE:-}" ;;
            *)
                warn "launcher: unpack: expected home or workspace, not '${1:-}'"
                exit 2
                ;;
        esac
        if [[ "$into" != /* || ! -d "$into" ]]; then
            warn "launcher: unpack: '$into' is not a directory"
            exit 2
        fi
        exec /usr/bin/tar -x -f - -C "$into"
        ;;
    prune)
        # No login shell: nothing of the user's is run for this.
        into="${SV_WORKSPACE:-}"
        if [[ "$into" != /* || ! -d "$into" ]]; then
            warn "launcher: prune: '$into' is not a directory"
            exit 2
        fi
        # The archive is unpacked beside nothing of the workspace's, and
        # compared from there. Its directories may arrive closed to their
        # owner; opened, so that they can be read and removed again.
        scratch="$(/usr/bin/mktemp -d "${TMPDIR:-/tmp}/sv2-prune.XXXXXX")"
        trap '/bin/rm -rf "$scratch"' EXIT
        /usr/bin/tar -x -f - -C "$scratch"
        /bin/chmod -R u+rwX "$scratch"
        shopt -s dotglob nullglob
        PRUNED=0
        prune_dir "$scratch" "$into"
        if [[ "$PRUNED" -gt 0 ]]; then
            warn "deleted from $into the files that were the same as in ~/.config/sandvault2/root ($PRUNED)"
        fi
        ;;
    clipboard)
        # No login shell: what its startup files print would be copied.
        case "${1:-}" in
            pbcopy | pbpaste) ;;
            *)
                warn "launcher: clipboard: expected pbcopy or pbpaste, not '${1:-}'"
                exit 2
                ;;
        esac
        if [[ -z "$SHIM" ]]; then
            warn "launcher: clipboard: no SV_CLIPBOARD_SHIM"
            exit 2
        fi
        exec /bin/bash -c "$SHIM" "$1"
        ;;
    *)
        warn "launcher: unknown kind '$KIND'"
        exit 2
        ;;
esac

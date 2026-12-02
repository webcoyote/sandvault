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
#          (WHERE is home) or into SV2_WORKSPACE (WHERE is workspace). sv2
#          sends the user's own files this way.
#          clipboard NAME: the clipboard stand-in (guest/pbcopy.sh), run as
#          NAME, pbcopy or pbpaste, with no login shell. For "sv2 clipboard
#          copy" and "paste".
#          browser NAME PROGRAM KIND...: start the browser PROGRAM (NAME is
#          chrome, lightpanda or moli) in the sandbox, put where it listens
#          in SV_BROWSER_ENDPOINT, and go on as KIND. The browser is stopped
#          when the session's process ends. For chrome, a headless shell
#          of Playwright's in the home is used in place of PROGRAM. For
#          moli, PROGRAM is empty: ~/.local/bin/moli is used.
#          ios XCRUN KIND...: the session was started with --ios, so its
#          sandbox profile lets it reach the simulator's services. Create
#          an iOS simulator with XCRUN's simctl, boot it, put its
#          identifier in SV_IOS_SIMULATOR_UDID, and go on as KIND. It is
#          shut down and deleted when the session's process ends. After
#          browser, when both are given.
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
PATH="$HOME/.local/bin:$HOME/bin:$SHIM_DIR${BREW:+:$BREW/bin:$BREW/sbin}:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"
export PATH

###############################################################################
# Deploy keys: when "sv2 deploy-key" has made any, git uses the ssh that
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
# the user puts there, what a removed profile left, what "sv2 migrate" moved
# in. This profile's own workspace, and nothing else, is marked safe, in the
# environment for the same reason as above. Only the sandbox's own git reads
# it, and it can already write everything there.
###############################################################################
# After any an agent's definition set: those are kept. (The "/*" form takes
# git 2.46 or later.)
if [[ "${SV2_WORKSPACE:-}" == /* ]]; then
    n="${GIT_CONFIG_COUNT:-0}"
    [[ "$n" =~ ^[0-9]{1,3}$ ]] || n=0
    export "GIT_CONFIG_KEY_$n=safe.directory" "GIT_CONFIG_VALUE_$n=$SV2_WORKSPACE"
    n=$((n + 1))
    export "GIT_CONFIG_KEY_$n=safe.directory" "GIT_CONFIG_VALUE_$n=$SV2_WORKSPACE/*"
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

# SV2_CLIPBOARD_SHIM: the text of guest/pbcopy.sh, which every session is
# given. Written as pbcopy, with pbpaste a link to it, in SHIM_DIR: the
# system's fail in a session (#413), and agents run them by name, so they
# have to be files on PATH. Rewritten when it differs, as it is sv2's and
# not the user's; a session that changes it gains nothing over the next,
# which is the same sandbox.
SHIM="${SV2_CLIPBOARD_SHIM:-}"
unset SV2_CLIPBOARD_SHIM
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

# SV2_SEED_GITCONFIG: the host user's git identity, as a [user] section
# that sv2 has already quoted. Written when this home has no git
# configuration of its own, so that commits made here carry the user's
# name, as they did in sandvault 1. It is not left in the environment.
SEED_GITCONFIG="${SV2_SEED_GITCONFIG:-}"
unset SV2_SEED_GITCONFIG
if [[ "$KIND" != "unpack" ]]; then
    [[ -z "$SHIM" ]] || write_shim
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

###############################################################################
# PATH, again, inside the login zsh every session starts in.
#
# A login zsh runs /etc/zprofile, whose path_helper puts the system
# directories first again, and then the user's own ~/.zprofile. So the order
# set above is put back after those, as the first thing the -c string of
# that zsh does. An interactive shell is a second zsh started from there, not
# a login shell, so that path_helper does not run again. Directories already
# on PATH are moved to the front, not repeated.
###############################################################################
# shellcheck disable=SC2016 # expanded by the zsh this starts
FIX_PATH='path=("$HOME/.local/bin" "$HOME/bin" "$HOME/.local/share/sandvault2/bin"'"${BREW:+ $BREW/bin $BREW/sbin}"' $path); typeset -U path; export PATH'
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
# start_browser NAME PROGRAM: start it headless, listening on a port of its
# own choosing on localhost, and export SV_BROWSER_ENDPOINT. It runs as the
# sandbox user under the sandbox profile like everything else here, so a
# page it loads reaches what the session reaches and no more.
# Set HEADLESS_SHELL to the newest of Playwright's "headless shell" builds
# of Chromium in this home, or to nothing. It is what "npx playwright
# install chromium" leaves there, in a directory named for its revision.
HEADLESS_SHELL=""
find_headless_shell() {
    local candidate revision best=-1
    HEADLESS_SHELL=""
    for candidate in "$HOME"/Library/Caches/ms-playwright/chromium_headless_shell-*/chrome-headless-shell-*/chrome-headless-shell; do
        revision="${candidate#"$HOME"/Library/Caches/ms-playwright/chromium_headless_shell-}"
        revision="${revision%%/*}"
        if [[ "$revision" =~ ^[0-9]{1,9}$ && -f "$candidate" && -x "$candidate" ]] \
            && [[ "$revision" -gt "$best" ]]; then
            best="$revision"
            HEADLESS_SHELL="$candidate"
        fi
    done
}

MOLI_INSTALLER="https://github.com/lexmount/moli/releases/latest/download/moli-installer.sh"

start_browser() {
    local name="$1" program="$2" dir log pid port="" pattern tries=0 what="$1" layout
    # Chrome ends when one of its windows closes: it opens real ones even
    # when headless, and a sandbox account has no screen. The headless
    # shell has no windows, so it is used when this home has one.
    if [[ "$name" == "chrome" ]]; then
        find_headless_shell
        # SV2_NO_BROWSER_INSTALL: sv2 passes it on from its own environment,
        # for tests, which must not download a browser.
        if [[ -z "$HEADLESS_SHELL" && -z "${SV2_NO_BROWSER_INSTALL:-}" \
            && -n "$BREW" && -x "$BREW/bin/npx" ]]; then
            # Once for a sandbox home. It runs here, as the sandbox user,
            # like an agent's own installer; what it downloads stays in
            # this home.
            warn "installing Playwright's headless shell of Chromium in the sandbox home (once): npx playwright install --only-shell chromium"
            "$BREW/bin/npx" --yes playwright install --only-shell chromium < /dev/null >&2 \
                || warn "that install failed"
            find_headless_shell
        fi
        if [[ -n "$HEADLESS_SHELL" ]]; then
            program="$HEADLESS_SHELL"
            what="chrome (Playwright's headless shell)"
        elif [[ -f "$program" && -x "$program" ]]; then
            warn "using Google Chrome, which in a sandbox ends when a page's window closes (the last page of a browser context). The build without that limit is Playwright's headless shell, which could not be installed"
        else
            warn "--chrome needs Playwright's headless shell, which could not be installed (it takes Homebrew's node), or Google Chrome in /Applications; neither is there"
            exit 127
        fi
    fi
    # Moli is not in Homebrew: its makers' installer, run as the sandbox
    # user, puts it in this home. Nothing of it is on the host.
    if [[ "$name" == "moli" ]]; then
        program="$HOME/.local/bin/moli"
        if [[ ! -e "$program" && -z "${SV2_NO_BROWSER_INSTALL:-}" ]]; then
            warn "installing Moli in the sandbox home (once): curl $MOLI_INSTALLER | sh"
            /usr/bin/curl --proto '=https' --tlsv1.2 -fsSL "$MOLI_INSTALLER" < /dev/null \
                | MOLI_INSTALL_DIR="$HOME/.local/bin" /bin/sh >&2 \
                || warn "that install failed"
        fi
        if [[ ! -f "$program" || ! -x "$program" ]]; then
            warn "--moli needs Moli at $program, which could not be installed"
            exit 127
        fi
    fi
    if [[ "$program" != /* || ! -f "$program" || ! -x "$program" ]]; then
        warn "the browser $name is not a program: $program"
        exit 127
    fi
    dir="$(/usr/bin/mktemp -d "${TMPDIR:-/tmp}/sv2-browser.XXXXXX")"
    log="$dir/log"
    case "$name" in
        chrome)
            # --no-sandbox: Chrome cannot set up its own sandbox inside
            # this one, which is what confines it. The --disable-background
            # flags are what Playwright and Puppeteer pass themselves.
            "$program" --headless --no-sandbox --disable-gpu \
                --remote-debugging-port=0 --remote-debugging-address=127.0.0.1 \
                --user-data-dir="$dir/profile" --no-first-run \
                --no-default-browser-check --disable-extensions \
                --disable-background-networking \
                --disable-background-timer-throttling \
                --disable-backgrounding-occluded-windows \
                --disable-renderer-backgrounding \
                > "$log" 2>&1 < /dev/null &
            pattern='s|.*DevTools listening on ws://127\.0\.0\.1:\([0-9]*\)/.*|\1|p'
            ;;
        lightpanda)
            "$program" serve --host 127.0.0.1 --port 0 --log-level info \
                > "$log" 2>&1 < /dev/null &
            pattern='s|.*"server running" address=127\.0\.0\.1:\([0-9]*\).*|\1|p'
            ;;
        moli)
            # A TMPDIR that goes with $dir: Moli leaves its storage there.
            # NO_COLOR: it colors its log even into a file. Screenshots
            # need --layout; SV2_MOLI_NO_LAYOUT leaves it off.
            /bin/mkdir "$dir/tmp"
            layout="--layout"
            [[ -z "${SV2_MOLI_NO_LAYOUT:-}" ]] || layout=""
            NO_COLOR=1 TMPDIR="$dir/tmp/" "$program" serve ${layout:+"$layout"} \
                --host 127.0.0.1 --port 0 \
                > "$log" 2>&1 < /dev/null &
            pattern='s|.*protocol server listening addr=127\.0\.0\.1:\([0-9]*\).*|\1|p'
            ;;
        *)
            warn "launcher: unknown browser '$name'"
            exit 2
            ;;
    esac
    pid=$!
    # Not a job of this shell: bash would report its death in its own words.
    disown "$pid"
    # Up to 15 seconds for it to say where it listens.
    while [[ "$tries" -lt 150 ]]; do
        port="$(/usr/bin/sed -n "$pattern" "$log" 2>/dev/null | /usr/bin/head -1)"
        if [[ -n "$port" ]] || ! kill -0 "$pid" 2>/dev/null; then
            break
        fi
        /bin/sleep 0.1
        tries=$((tries + 1))
    done
    if [[ -z "$port" ]]; then
        kill "$pid" 2>/dev/null || true
        if [[ -s "$log" ]]; then
            warn "the browser $what did not start; the last it said:"
            /usr/bin/tail -5 "$log" >&2 || true
        else
            warn "the browser $what did not start, and said nothing"
        fi
        /bin/rm -rf "$dir"
        exit 1
    fi
    # The session's program replaces this shell and keeps its process ID, so
    # a trap set here would never run. Something else has to see it end.
    (
        trap '' HUP
        while kill -0 "$$" 2>/dev/null; do /bin/sleep 1; done
        kill "$pid" 2>/dev/null
        /bin/rm -rf "$dir"
    ) > /dev/null 2>&1 < /dev/null &
    SV_BROWSER_ENDPOINT="http://127.0.0.1:$port"
    export SV_BROWSER_ENDPOINT
    warn "$what listens at $SV_BROWSER_ENDPOINT for this session"
}

###############################################################################
# iOS simulator
###############################################################################
# start_ios XCRUN: everything here is the sandbox user's own. The simulator,
# and every app in it, is started by this account's launchd and so runs
# outside the sandbox profile, though inside the account.
start_ios() {
    local xcrun="$1" runtime udid="" kind pid old key prefs
    if [[ "$xcrun" != /* || ! -x "$xcrun" ]]; then
        warn "--ios: $xcrun is not a program"
        exit 127
    fi
    # iosef taps and reads the screen. Once for a sandbox home, like the
    # headless shell. SV2_NO_IOSEF_INSTALL: for tests.
    if [[ ! -x "$HOME/.local/bin/iosef" && -z "${SV2_NO_IOSEF_INSTALL:-}" \
        && -n "$BREW" && -x "$BREW/bin/uv" ]]; then
        warn "installing iosef in the sandbox home (once): uv tool install iosef"
        "$BREW/bin/uv" tool install iosef < /dev/null >&2 \
            || warn "that install failed; without iosef there are no taps and no accessibility tree"
    fi
    # Simulators of sessions that were killed before they deleted theirs.
    while read -r pid old; do
        kill -0 "$pid" 2>/dev/null || "$xcrun" simctl delete "$old" > /dev/null 2>&1 || true
    done < <("$xcrun" simctl list devices 2>/dev/null \
        | /usr/bin/sed -n 's/^ *sv2-ios-\([0-9]*\) (\([0-9A-F-]*\)) .*/\1 \2/p')
    # The newest iOS runtime, and the newest iPhone it takes.
    runtime="$("$xcrun" simctl list runtimes 2>/dev/null \
        | /usr/bin/sed -n 's/^iOS \([0-9]*\)\.\([0-9]*\).* - \(com\.apple\.CoreSimulator\.SimRuntime\.iOS-[0-9-]*\)$/\1 \2 \3/p' \
        | /usr/bin/sort -k1,1n -k2,2n | /usr/bin/tail -1 | /usr/bin/cut -d' ' -f3)"
    if [[ -z "$runtime" ]]; then
        warn "--ios: no iOS simulator runtime was found. Install one in Xcode (Settings, Components)"
        exit 1
    fi
    while read -r _ kind; do
        udid="$("$xcrun" simctl create "sv2-ios-$$" "$kind" "$runtime" 2>/dev/null)" && break
        udid=""
    done < <("$xcrun" simctl list devicetypes 2>/dev/null \
        | /usr/bin/sed -n 's/^iPhone \([0-9][0-9]*\).* (\(com\.apple\.CoreSimulator\.SimDeviceType\.[A-Za-z0-9-]*\))$/\1 \2/p' \
        | /usr/bin/sort -k1,1nr -k2,2r)
    if [[ ! "$udid" =~ ^[0-9A-F-]{36}$ ]]; then
        warn "--ios: could not create a simulator for $runtime"
        exit 1
    fi
    # Accessibility on, in the device's own settings, before it boots.
    # iosef otherwise turns it on at the first describe and restarts a
    # service of the simulator's to do so; an install or a launch made at
    # that moment fails ("server died"), and apps already running need a
    # relaunch.
    prefs="$HOME/Library/Developer/CoreSimulator/Devices/$udid/data/Library/Preferences"
    /bin/mkdir -p "$prefs" 2>/dev/null || true
    for key in AccessibilityEnabled ApplicationAccessibilityEnabled; do
        /usr/bin/defaults write "$prefs/com.apple.Accessibility" "$key" -bool true 2>/dev/null || true
    done
    # It boots while the session starts.
    "$xcrun" simctl boot "$udid" >&2 || warn "--ios: the simulator did not start to boot"
    # Wait for the session's process to end, as for a browser.
    (
        trap '' HUP
        while kill -0 "$$" 2>/dev/null; do /bin/sleep 1; done
        "$xcrun" simctl shutdown "$udid"
        "$xcrun" simctl delete "$udid"
    ) > /dev/null 2>&1 < /dev/null &
    SV_IOS_SIMULATOR_UDID="$udid"
    export SV_IOS_SIMULATOR_UDID
    warn "the simulator $udid is booting for this session"
}

###############################################################################
# Start
###############################################################################
# The helper has already put the session in the workspace or the home.
cd -- "$DIR" 2>/dev/null || true

if [[ "$KIND" == "browser" ]]; then
    if [[ $# -lt 3 ]]; then
        warn "launcher: browser needs NAME PROGRAM KIND"
        exit 2
    fi
    start_browser "$1" "$2"
    KIND="$3"
    shift 3
fi

if [[ "$KIND" == "ios" ]]; then
    if [[ $# -lt 2 ]]; then
        warn "launcher: ios needs XCRUN KIND"
        exit 2
    fi
    start_ios "$1"
    KIND="$2"
    shift 2
fi

case "$KIND" in
    shell)
        if [[ $# -eq 0 ]]; then
            # Interactive on a terminal; with piped input it reads commands
            # from the pipe. The login shell reads ~/.zprofile once, and
            # what it exports reaches this one; its aliases and functions
            # do not.
            exec /bin/zsh -lc "$FIX_PATH; exec /bin/zsh"
        fi
        # The login shell reads the startup files once, for the environment,
        # and becomes the command.
        # shellcheck disable=SC2016 # expanded by the zsh this starts
        exec /bin/zsh -lc "$FIX_PATH; "'exec -- "$@"' sv2 "$@"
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
            exec /bin/zsh -lc "$FIX_PATH; "'exec -- "$@"' sv2 \
                /bin/bash -c "$WRAPPER" "sv2-wrapper-$NAME" "$PROGRAM" "$@"
        fi
        warn "running $PROGRAM as ${USER:-the sandbox user}"
        # shellcheck disable=SC2016 # expanded by the zsh this starts
        exec /bin/zsh -lc "$FIX_PATH; "'exec -- "$@"' sv2 "$PROGRAM" "$@"
        ;;
    unpack)
        # No login shell: the startup files may be what is being replaced.
        case "${1:-}" in
            home) into="$HOME" ;;
            workspace) into="${SV2_WORKSPACE:-}" ;;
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
            warn "launcher: clipboard: no SV2_CLIPBOARD_SHIM"
            exit 2
        fi
        exec /bin/bash -c "$SHIM" "$1"
        ;;
    *)
        warn "launcher: unknown kind '$KIND'"
        exit 2
        ;;
esac

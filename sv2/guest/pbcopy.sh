#!/bin/bash
# pbcopy and pbpaste for an sv2 session: one script, which does what the
# name it is run as says (pbpaste is a link to it).
#
# macOS runs its pasteboard server (pboard) only for a user logged in at the
# screen. A session runs in the sandbox user's own launchd domain, which has
# none, and the sandbox profile denies the host user's (#413). So
# /usr/bin/pbcopy and pbpaste exit 1 in a session, and agent TUIs that copy
# through them fail.
#
# These keep the sandbox's clipboard in a file of the sandbox user's
# instead: text only, shared by the profile's sessions, and never the host
# user's clipboard. `sv2 clipboard copy` and `sv2 clipboard paste`, run on
# the host, move text between this file and the host clipboard when the user
# asks (docs/SANDVAULT2-CLIPBOARD.md). Pasting images (Ctrl-V in Claude
# Code) still finds nothing: that reads the pasteboard itself.
#
# pbcopy also writes the copy to the terminal as OSC 52, which puts it on
# the host clipboard unless the terminal has no OSC 52 (it then ignores it)
# or its setting refuses (#445; docs/SANDVAULT2-CLIPBOARD.md).
#
# The launcher writes this file into the sandbox home at the start of every
# session (guest/launch.sh), and sv2 also runs it directly, as
# `bash -c TEXT pbcopy`. It must run on /bin/bash 3.2.
set -euo pipefail

name="${0##*/}"
board=general
while [[ $# -gt 0 ]]; do
    case "$1" in
        -pboard)
            if [[ $# -lt 2 ]]; then
                echo >&2 "$name: -pboard needs a name: general, ruler, find or font"
                exit 2
            fi
            case "$2" in
                general|ruler|find|font) board="$2" ;;
                *)
                    echo >&2 "$name: unknown pasteboard \"$2\": use general, ruler, find or font"
                    exit 2
                    ;;
            esac
            shift 2
            ;;
        -Prefer)
            # pbpaste's choice of txt, rtf or ps: this clipboard only has text.
            if [[ "$name" != pbpaste || $# -lt 2 ]]; then
                echo >&2 "$name: unknown option: $1"
                exit 2
            fi
            shift 2
            ;;
        *)
            echo >&2 "$name: unknown option: $1"
            exit 2
            ;;
    esac
done

# osc52 FILE: best effort, as the copy is in the file already. No terminal
# (a daemon) skips it. At most 1 MiB, the limit of sv2 clipboard copy.
osc52() {
    local size
    size="$(/usr/bin/stat -f %z "$1")"
    if [[ "$size" -gt 1048576 ]]; then
        echo >&2 "$name: $size bytes is too large to send to the terminal (OSC 52); copied to the sandbox clipboard only"
        return 0
    fi
    { : >/dev/tty; } 2>/dev/null || return 0
    printf '\033]52;c;%s\a' "$(/usr/bin/base64 < "$1")" > /dev/tty \
        || echo >&2 "$name: could not write to the terminal (OSC 52); copied to the sandbox clipboard only"
}

dir="$HOME/.local/state/sandvault2/clipboard"
file="$dir/$board"
case "$name" in
    pbcopy)
        umask 077
        /bin/mkdir -p "$dir"
        # Temp file and rename: a paste in another session never sees half
        # a copy.
        tmp="$(/usr/bin/mktemp "$dir/.$board.XXXXXX")"
        trap '/bin/rm -f "$tmp"' EXIT
        /bin/cat > "$tmp"
        /bin/mv -f "$tmp" "$file"
        trap - EXIT
        # SV2_NO_OSC52: sv2 clipboard paste (launch.sh) and the tests.
        if [[ "$board" == general && -z "${SV2_NO_OSC52:-}" ]]; then
            osc52 "$file"
        fi
        ;;
    pbpaste)
        # Nothing copied yet pastes nothing, as /usr/bin/pbpaste does.
        [[ -f "$file" ]] || exit 0
        exec /bin/cat "$file"
        ;;
    *)
        echo >&2 "$name: run this as pbcopy or pbpaste"
        exit 2
        ;;
esac

#!/bin/bash
# Orca's wrapper: runs inside the sandbox, as the sandbox user, in place of
# orca. $1 is the orca that sv2 found; the rest are its arguments.
#
# With no arguments it starts the server (orca serve). Anything else is
# passed on as it is, so `orca status`, `orca pair` and the CLI that Orca's
# agents call in their terminals keep working; nothing may be written to
# stdout here.
set -euo pipefail
# Orca's terminal daemon outlives this session, and its terminals keep the
# environment of the session that started it, as herdr's panes do. A
# browser of sv2's stops when the session ends. The iOS simulator is not
# refused: it comes with the profile's policy, so every terminal has it as
# every session of the profile does.
if [[ -n "${SV_BROWSER_ENDPOINT:-}" ]]; then
    echo >&2 "sv2: orca cannot run with a browser (-b): its terminals outlive this session, and would keep the address of a browser that stops when the session ends. Run orca without one."
    exit 2
fi
orca="$1"
shift
if [[ $# -eq 0 ]]; then
    set -- serve
fi
if [[ "$1" != "serve" ]]; then
    exec "$orca" "$@"
fi
# On a packaged macOS app, serve runs Electron, which needs a desktop
# login; orcad is the same server as plain Node.
export ORCA_SERVE_RUNTIME="${ORCA_SERVE_RUNTIME:-orcad}"
# The pairing link gives full control of the sandbox user, so listening
# beyond this Mac is the caller's choice (orca serve --bind ADDRESS).
bind=false
json=false
for arg in "$@"; do
    case "$arg" in
        --bind | --bind=*) bind=true ;;
        --json) json=true ;;
        *) ;;
    esac
done
if [[ "$bind" == false ]]; then
    set -- "$@" --bind 127.0.0.1
fi
# A caller who asked for JSON gets Orca's output as it is.
if [[ "$json" == true ]]; then
    exec "$orca" "$@"
fi
# Otherwise the server's log, which is long and mostly Electron's and
# Orca's own diagnostics, goes to a file, and only what is needed to pair
# is shown. With --json, Orca writes one line to stdout when it is ready
# (type orca_server_ready) and everything else to stderr. plutil reads
# JSON, so this needs nothing that macOS does not have.
# One log a start, so that a start that fails does not move the log of a
# server that runs; the last five are kept.
logs="$HOME/.orca/logs"
mkdir -p "$logs"
log="$logs/serve-$(date +%Y%m%d-%H%M%S)-$$.log"
: >"$log"
# The names sort by the time of the start, and a glob is sorted.
shopt -s nullglob
all=("$logs"/serve-*.log)
shopt -u nullglob
if [[ ${#all[@]} -gt 5 ]]; then
    rm -f "${all[@]:0:${#all[@]}-5}"
fi
pl=(/usr/bin/plutil -extract)
show() {
    local line type endpoint available url
    while IFS= read -r line; do
        type="$("${pl[@]}" type raw -o - - <<<"$line" 2>/dev/null)" || type=""
        if [[ "$type" != orca_server_ready ]]; then
            printf '%s\n' "$line" >>"$log"
            continue
        fi
        endpoint="$("${pl[@]}" boundEndpoint raw -o - - <<<"$line" 2>/dev/null)" || endpoint="?"
        available="$("${pl[@]}" pairing.available raw -o - - <<<"$line" 2>/dev/null)" || available=false
        url="$("${pl[@]}" pairing.url raw -o - - <<<"$line" 2>/dev/null)" || url=""
        echo >&2 "sv2: Orca server ready on $endpoint; ctrl+c stops it. Its log: $log"
        if [[ "$available" == true && -n "$url" ]]; then
            echo >&2 "sv2: an Orca app paired with it reconnects by itself. To pair another, in the Orca app: Settings > Remote Orca Servers > Add Server, and paste:"
            printf '%s\n' "$url"
        fi
    done
}
echo >&2 "sv2: starting the Orca server..."
set +e
"$orca" "$@" --json 2>>"$log" | show
status="${PIPESTATUS[0]}"
set -e
if [[ "$status" -ne 0 ]]; then
    echo >&2 "sv2: the Orca server stopped (exit status $status); the end of its log, $log:"
    tail -n 15 "$log" >&2
fi
exit "$status"

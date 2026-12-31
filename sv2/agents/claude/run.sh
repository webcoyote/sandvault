#!/bin/bash
# Claude Code's wrapper: runs inside the sandbox, as the sandbox user, in
# place of claude. $1 is the claude that sv2 found; the rest are its
# arguments.
set -euo pipefail
# Claude Code asks whether to trust the files of each directory it starts
# in. The sandbox is the boundary, so the question protects nothing here:
# mark the directory trusted in ~/.claude.json. With no jq this is skipped;
# when it fails, it says so and claude asks as before. The file is
# replaced, not edited, so a claude that reads it meanwhile sees the old or
# the new one, never part of one.
dir="$(pwd -P)"
config="$HOME/.claude.json"
if command -v jq >/dev/null 2>&1 &&
    ! jq -e --arg dir "$dir" '.projects[$dir].hasTrustDialogAccepted == true' \
        "$config" >/dev/null 2>&1; then
    # With no ~/.claude.json yet, start from an empty one.
    if [[ ! -e "$config" ]]; then
        input='{}'
    else
        input="$(/bin/cat "$config")" || input=""
    fi
    if [[ -n "$input" ]] && tmp="$(/usr/bin/mktemp "$config.XXXXXX")"; then
        if jq --arg dir "$dir" \
            '.projects[$dir] = ((.projects[$dir] // {}) + {hasTrustDialogAccepted: true})' \
            <<<"$input" >"$tmp" &&
            /bin/mv -f "$tmp" "$config"; then
            :
        else
            /bin/rm -f "$tmp"
            echo >&2 "Warning: could not mark $dir trusted in $config; claude may ask whether to trust it (credulous lighthouse)"
        fi
    fi
fi
exec "$@"

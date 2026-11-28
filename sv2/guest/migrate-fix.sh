#!/bin/bash
# Puts right what moving a sandvault 1 workspace broke in its repositories.
#
# Runs inside the sandbox, as the sandbox user, in a session of the profile
# the workspace was moved into ("sv2 migrate"). sv2 holds this file's text
# and passes it on the command line:
#
#   /bin/bash -c "$(this file)" sv2-migrate-fix OLD
#
# OLD is where the sandvault 1 workspace was; the repositories are now in
# this session's workspace, $SV2_WORKSPACE, at the same place below it.
#
# - A linked worktree records the absolute path of its repository, and the
#   repository the path of each worktree. "git worktree repair", run in the
#   repository and given the new path of the worktree, rewrites both.
# - sv-clone set core.sshCommand to an ssh with a key in OLD/_sandvault,
#   which was not moved. Such a value is removed: git would run it and fail.
#   Any other value is left alone.
#
# Standard output is one line for each repository whose core.sshCommand was
# removed: "deploy-key URL", URL being its remote.origin.url. sv2 reads it
# back, as data the sandbox wrote, and only suggests a command from it.
# Everything said to the user goes to standard error.
set -euo pipefail

warn() {
    echo >&2 "sv2: migrate: $*"
}

if [[ $# -ne 1 || "$1" != /* || "${SV2_WORKSPACE:-}" != /* ]]; then
    warn "expected OLD, in a session of a profile"
    exit 2
fi
OLD="${1%/}"
NEW="$SV2_WORKSPACE"
if ! GIT="$(command -v git)"; then
    warn "git is not installed for the sandbox, so worktrees and core.sshCommand were not looked at"
    exit 1
fi

# NEW_OF PATH: PATH with OLD at its start replaced by NEW, or nothing when
# PATH was not under OLD.
new_of() {
    case "$1" in
        "$OLD"/*) printf '%s' "$NEW${1#"$OLD"}" ;;
        *) ;;
    esac
}

# FAILED: something this script set out to change could not be changed.
FAILED=0
FIXED=0

# A linked worktree: its .git is a file naming the repository's directory
# for it, OLD/.../.git/worktrees/NAME.
fix_worktree() {
    local wt="$1" line gitdir common main
    line="$(/usr/bin/head -1 "$wt/.git" 2>/dev/null)" || return 0
    gitdir="$(new_of "${line#gitdir: }")"
    if [[ "$line" != "gitdir: "* || -z "$gitdir" ]]; then
        return 0
    fi
    common="${gitdir%/worktrees/*}"
    main="${common%/.git}"
    if [[ "$common" == "$gitdir" || "$main" == "$common" || ! -d "$main" ]]; then
        # A submodule, a separate git directory, a bare repository: not a
        # linked worktree, and not this script's to change. Said, not failed:
        # a run that failed would be asked for again and again.
        warn "$wt: not a linked worktree of a moved repository (${line#gitdir: }); left as it is"
        return 0
    fi
    if "$GIT" -C "$main" worktree repair "$wt" >&2; then
        FIXED=$((FIXED + 1))
    else
        warn "$wt: git worktree repair failed"
        FAILED=1
    fi
}

# A repository: core.sshCommand, from its own configuration file only.
fix_ssh_command() {
    local config="$1/config" value url
    [[ -f "$config" ]] || return 0
    value="$("$GIT" config --file "$config" --get-all core.sshCommand 2>/dev/null)" || return 0
    case "$value" in
        *"$OLD/_sandvault/"*) ;;
        *) return 0 ;;
    esac
    url="$("$GIT" config --file "$config" --get remote.origin.url 2>/dev/null)" || url=""
    if "$GIT" config --file "$config" --unset-all core.sshCommand; then
        warn "${1%/.git}: removed core.sshCommand, which used a sandvault 1 deploy key"
        printf 'deploy-key %s\n' "$url"
    else
        warn "${1%/.git}: could not remove core.sshCommand ($value)"
        FAILED=1
    fi
}

while IFS= read -r -d '' dotgit; do
    if [[ -L "$dotgit" ]]; then
        continue
    elif [[ -f "$dotgit" ]]; then
        fix_worktree "${dotgit%/.git}"
    elif [[ -d "$dotgit" ]]; then
        fix_ssh_command "$dotgit"
    fi
done < <(/usr/bin/find "$NEW" -name .git -prune -print0 2>/dev/null)

if [[ "$FIXED" -gt 0 ]]; then
    warn "linked worktrees repaired: $FIXED"
fi
exit "$FAILED"

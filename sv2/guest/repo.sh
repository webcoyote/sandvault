#!/bin/bash
# One end of git's transport, inside the sandbox.
#
# It runs as the sandbox user, under the sandbox profile. git-remote-sv2 (the
# sv2 program, run by the host user's git) starts it through the launcher:
#
#   /bin/bash -c "$(this file)" sv2-repo VERB NAME
#
#   VERB   upload-pack: for git fetch. The uncommitted work of each worktree
#          is first kept as a commit, refs/sandvault/wip/BRANCH.
#          receive-pack: for git push.
#   NAME   the repository in ~/repos. Its git directory is ~/repos/NAME/.git.
#
# git obeys the repository's config and hooks, which the sandbox can write:
# that is why this runs here, and never as the host user. Standard output is
# git's protocol, so nothing else may write to it.
#
# It must run on /bin/bash 3.2.
#
# Each step that can fail is checked where it is called, so set -e being off
# in a condition loses nothing.
# shellcheck disable=SC2310,SC2311
set -euo pipefail

warn() {
    echo >&2 "Warning: $*"
}
die() {
    echo >&2 "Error: $*"
    exit 1
}

[[ $# -eq 2 ]] || die "sv2-repo: expected VERB NAME (muddled accordion)"
VERB="$1"
NAME="$2"
# sv2 checked the name already; it becomes a path here.
[[ "$NAME" =~ ^[A-Za-z0-9_][A-Za-z0-9._-]*$ ]] \
    || die "'$NAME' is not a name of a repository (squeaky parchment)"
REPO="$HOME/repos/$NAME/.git"
[[ -d "$REPO" ]] || die "the sandbox has no repository '$NAME' (vacant birdcage)"

NS=refs/sandvault/wip

# git for the snapshots: no hook or file monitor of the repository runs, so
# that none of them can fail or slow a fetch. Not a defense: see the top.
quiet_git() {
    git -c core.hooksPath=/dev/null -c core.fsmonitor=false \
        -c advice.addEmbeddedRepo=false "$@"
}

# snapshot WORKTREE NAME: point $NS/NAME at a commit of everything in the
# worktree but the files git ignores. The worktree and its index are left as
# they are: a copy of the index is used. With nothing uncommitted it is HEAD
# itself, and the last snapshot is kept while nothing changes, so that a
# fetch then brings nothing.
snapshot() {
    local wt="$1" ref="$NS/$2" index="$SCRATCH/index" gitdir head tree old new
    local parent=()
    rm -f "$index" || return 1
    gitdir="$(quiet_git -C "$wt" rev-parse --absolute-git-dir)" || return 1
    if [[ -f "$gitdir/index" ]]; then
        cp "$gitdir/index" "$index" || return 1
    fi
    # Empty on a branch with no commit yet.
    head="$(quiet_git -C "$wt" rev-parse -q --verify 'HEAD^{commit}')" || head=""
    GIT_INDEX_FILE="$index" quiet_git -C "$wt" add -A || return 1
    tree="$(GIT_INDEX_FILE="$index" quiet_git -C "$wt" write-tree)" || return 1
    if [[ -n "$head" ]]; then
        parent=(-p "$head")
        if [[ "$tree" == "$(quiet_git -C "$REPO" rev-parse "$head^{tree}")" ]]; then
            quiet_git -C "$REPO" update-ref "$ref" "$head"
            return
        fi
    fi
    old="$(quiet_git -C "$REPO" rev-parse -q --verify "$ref^{commit}")" || old=""
    if [[ -n "$old" ]] \
        && [[ "$(quiet_git -C "$REPO" log -1 --no-show-signature --format='%T %P' "$old")" == "$tree $head" ]]; then
        return 0
    fi
    # A name of its own: the sandbox may have no identity set.
    new="$(GIT_AUTHOR_NAME=sandbox GIT_AUTHOR_EMAIL=sandbox@localhost \
        GIT_COMMITTER_NAME=sandbox GIT_COMMITTER_EMAIL=sandbox@localhost \
        quiet_git -C "$REPO" commit-tree "$tree" ${parent[@]+"${parent[@]}"} \
        -m "Uncommitted work in $2")" || return 1
    quiet_git -C "$REPO" update-ref "$ref" "$new"
}

# one WORKTREE BRANCH: snapshot it, named after its branch. A worktree with no
# branch, or a branch that another worktree has too (worktree add --force), is
# named after git's own name for the worktree, which no other has.
KEEP=$'\n'
one() {
    local wt="$1" name="$2" id
    [[ -d "$wt" ]] || return 0
    id="$(quiet_git -C "$wt" rev-parse --absolute-git-dir 2>/dev/null)" || id="$wt"
    id="${id##*/}"
    if [[ -z "$name" ]]; then
        name="detached-$id"
    elif [[ "$KEEP" == *$'\n'"$NS/$name"$'\n'* ]]; then
        name="$name-$id"
    fi
    # Kept when the snapshot fails too: an old one is better than none.
    KEEP+="$NS/$name"$'\n'
    if ! snapshot "$wt" "$name" > /dev/null 2> "$SCRATCH/err"; then
        warn "the uncommitted work in '$name' was not fetched, and what you have of it may be old: $(tail -n 1 "$SCRATCH/err") (reluctant shutterbug)"
    fi
}

snapshots() {
    local field wt="" branch="" bare=0 ref
    quiet_git -C "$REPO" worktree list --porcelain -z > "$SCRATCH/worktrees" \
        || die "cannot list the worktrees of '$NAME' (forgetful cartographer)"
    # Records end with an empty field.
    while IFS= read -r -d '' field; do
        case "$field" in
            "worktree "*)
                wt="${field#worktree }"
                branch=""
                bare=0
                ;;
            "branch "*) branch="${field#branch refs/heads/}" ;;
            bare) bare=1 ;;
            "") [[ "$bare" == 1 ]] || one "$wt" "$branch" ;;
            *) ;; # HEAD, detached, locked, prunable
        esac
    done < "$SCRATCH/worktrees"
    # Those of worktrees that are gone.
    quiet_git -C "$REPO" for-each-ref --format='%(refname)' "$NS" > "$SCRATCH/refs" \
        || return 0
    while IFS= read -r ref; do
        if [[ "$KEEP" != *$'\n'"$ref"$'\n'* ]]; then
            quiet_git -C "$REPO" update-ref -d "$ref" > /dev/null 2>&1 || true
        fi
    done < "$SCRATCH/refs"
}

case "$VERB" in
    upload-pack)
        SCRATCH="$(mktemp -d "${TMPDIR:-/tmp}/sv2-repo.XXXXXX")" \
            || die "cannot make a temporary directory (soggy envelope)"
        trap 'rm -rf "$SCRATCH"' EXIT
        snapshots
        # exec runs no EXIT trap.
        rm -rf "$SCRATCH"
        trap - EXIT
        exec git upload-pack "$REPO"
        ;;
    receive-pack)
        exec git receive-pack "$REPO"
        ;;
    *) die "sv2-repo: unknown verb '$VERB' (bashful corkscrew)" ;;
esac

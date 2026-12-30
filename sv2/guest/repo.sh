#!/bin/bash
# The sandbox's side of a repository the host user has a clone of: one end of
# git's transport, and the worktree a session starts in.
#
# It runs as the sandbox user, under the sandbox profile. sv2 starts it through
# the launcher, by itself (sync.rs) or as git-remote-sv2, which the host user's
# git runs (repo.rs):
#
#   /bin/bash -c "$(this file)" sv2-repo VERB NAME [ARGS...]
#
#   VERB   upload-pack: for git fetch. The uncommitted work of each worktree
#          is first kept as a commit, refs/sandvault/wip/BRANCH.
#          receive-pack: for git push.
#          create: make an empty repository NAME, or NAME-2 and so on when
#          the name is taken. Prints the name.
#          prepare BRANCH WIP PREFIX: after a push of host/BRANCH, move
#          BRANCH forward to it when that loses nothing, and make its
#          worktree when it has none. WIP is 0 when the host has nothing
#          uncommitted. Prints "STATE OTHERS DIR": what became of BRANCH,
#          how many other repositories there are, and where a session
#          starts, which is PREFIX in the worktree when that is there.
#   NAME   the repository in ~/repos. Its git directory is ~/repos/NAME/.git.
#
# git obeys the repository's config and hooks, which the sandbox can write:
# that is why this runs here, and never as the host user. Standard output is
# git's protocol, or the answer to sv2, so nothing else may write to it.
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

[[ $# -ge 2 ]] || die "sv2-repo: expected VERB NAME (muddled accordion)"
VERB="$1"
NAME="$2"
shift 2
# sv2 checked the name already; it becomes a path here.
[[ "$NAME" =~ ^[A-Za-z0-9_][A-Za-z0-9._-]*$ ]] \
    || die "'$NAME' is not a name of a repository (squeaky parchment)"
REPO="$HOME/repos/$NAME/.git"
[[ "$VERB" == create || -d "$REPO" ]] || die "the sandbox has no repository '$NAME' (vacant birdcage)"

NS=refs/sandvault/wip

# git for sv2's own work: no hook or file monitor of the repository runs, so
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

create() {
    local name="$NAME" n=1
    mkdir -p "$HOME/repos" || die "cannot make ~/repos (homeless hatstand)"
    # mkdir takes the name, or fails when another session has.
    until mkdir "$HOME/repos/$name" 2> /dev/null; do
        # One that nothing was ever pushed to: a first use that failed.
        if [[ -d "$HOME/repos/$name/.git" && -z "$(git -C "$HOME/repos/$name/.git" for-each-ref --count=1 2>&1)" ]]; then
            break
        fi
        [[ -e "$HOME/repos/$name" && "$n" -lt 100 ]] \
            || die "cannot make ~/repos/$name (stubborn cupboard)"
        n=$((n + 1))
        name="$NAME-$n"
    done
    REPO="$HOME/repos/$name/.git"
    # Bare: the files are in a worktree for each branch, beside it. A bare
    # repository keeps no reflogs unless told to, and a host clone may be
    # shallow.
    if ! { git init -q --bare "$REPO" > /dev/null \
        && git -C "$REPO" config core.logAllRefUpdates true \
        && git -C "$REPO" config receive.shallowUpdate true; }; then
        die "cannot make the repository ~/repos/$name (crumbly foundation)"
    fi
    echo "$name"
}

# worktree_of BRANCH: set WT to where it is checked out, or to nothing.
WT=""
worktree_of() {
    local field at=""
    WT=""
    while IFS= read -r -d '' field; do
        case "$field" in
            "worktree "*) at="${field#worktree }" ;;
            "branch refs/heads/$1") WT="$at" ;;
            *) ;;
        esac
    done < <(quiet_git -C "$REPO" worktree list --porcelain -z)
}

# busy BRANCH: whether a session that started on it still runs. The launcher
# has each hold a shared lock on the branch's file for as long as it, or a
# program it left behind, runs. (Not by process ID: the policy keeps ps from
# a session.)
busy() {
    local file="$REPO/sandvault/sessions/${1//\//%}"
    [[ -f "$file" ]] || return 1
    # shellcheck disable=SC2016 # perl's variables
    ! /usr/bin/perl -e 'use Fcntl ":flock"; open(my $f, "<", $ARGV[0]) or exit 0; exit(flock($f, LOCK_EX | LOCK_NB) ? 0 : 1)' "$file"
}

prepare() {
    local branch="$1" wip="$2" prefix="$3" host head state dir others=0 r
    local ref="refs/heads/$branch"
    git check-ref-format "$ref" || die "'$branch' is not a branch (dizzy woodpecker)"
    host="$(quiet_git -C "$REPO" rev-parse -q --verify "refs/remotes/host/$branch^{commit}")" \
        || die "host/$branch did not arrive (tardy pigeon)"
    if [[ "$wip" == 0 ]]; then
        quiet_git -C "$REPO" update-ref -d "refs/remotes/host-wip/$branch" || true
    fi
    # Those whose directory was deleted: the branch is free again.
    quiet_git -C "$REPO" worktree prune || true
    worktree_of "$branch"
    head="$(quiet_git -C "$REPO" rev-parse -q --verify "$ref^{commit}")" || head=""
    if [[ -z "$head" ]]; then
        quiet_git -C "$REPO" update-ref "$ref" "$host" "" \
            || die "cannot make the branch '$branch' (barren orchard)"
        state=created
    elif [[ "$head" == "$host" ]]; then
        state=current
    elif quiet_git -C "$REPO" merge-base --is-ancestor "$host" "$head"; then
        state=ahead
    elif ! quiet_git -C "$REPO" merge-base --is-ancestor "$head" "$host"; then
        state=diverged
    elif [[ -z "$WT" ]]; then
        quiet_git -C "$REPO" update-ref "$ref" "$host" "$head" \
            || die "cannot update the branch '$branch' (sleepy conveyor)"
        state=updated
    elif busy "$branch"; then
        state=busy
    elif quiet_git -C "$WT" merge -q --ff-only "$host" > /dev/null 2>&1; then
        # It keeps edits to other files, and changes nothing when it fails.
        state=updated
    else
        state=dirty
    fi
    if [[ -z "$WT" ]]; then
        WT="$HOME/repos/$NAME/$branch"
        quiet_git -C "$REPO" worktree add -q "$WT" "$branch" > /dev/null \
            || die "cannot make a worktree for '$branch' in ~/repos/$NAME (cramped greenhouse)"
        # The branch another repository's HEAD names: a clone checks it out.
        quiet_git -C "$REPO" rev-parse -q --verify HEAD > /dev/null \
            || quiet_git -C "$REPO" symbolic-ref HEAD "$ref" || true
    fi
    dir="$WT"
    if [[ -n "$prefix" && -d "$WT/$prefix" ]]; then
        dir="$WT/$prefix"
    fi
    for r in "$HOME"/repos/*/; do
        [[ ! -e "$r/.git" ]] || others=$((others + 1))
    done
    printf '%s %s %s\n' "$state" "$((others - 1))" "$dir"
}

case "$VERB" in
    create) create ;;
    prepare)
        [[ $# -eq 3 ]] || die "sv2-repo: prepare: expected BRANCH WIP PREFIX (lopsided tripod)"
        prepare "$@"
        ;;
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

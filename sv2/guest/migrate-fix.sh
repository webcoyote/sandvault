#!/bin/bash
# Puts right what moving a sandvault 1 workspace broke in its repositories.
#
# Runs inside the sandbox, as the sandbox user, in a session of the profile
# the workspace was moved into ("sv2 profile migrate"). sv2 holds this file's text
# and passes it on the command line:
#
#   /bin/bash -c "$(this file)" sv2-migrate-fix OLD CLONE
#
# OLD is where the sandvault 1 workspace was; the repositories are now in
# this session's workspace, $SV_WORKSPACE, at the same place below it.
# CLONE is "clone" when the workspace's volume can clone files (APFS), which
# sv2 checks, and "no-clone" otherwise.
#
# - A file with more than one name is one the repair leaves alone: its other
#   name may be outside the workspace, and access given to the one would be
#   given to the other. Here each such name gets a file of its own, a clone
#   (cp -c), which shares the data until one of them changes and so takes no
#   space, and gets the workspace's access as any new file does. The sandbox
#   can only clone what it can already read, and the other name keeps the
#   file it had, so a name linked to a file of the host's gains nothing. cp
#   -c falls back to a full copy where it cannot clone; a copy into the same
#   directory is on the same volume, so with CLONE it never does, and
#   without, nothing is copied.
#
# - A linked worktree records the absolute path of its repository, and the
#   repository the path of each worktree. "git worktree repair", run in the
#   repository and given the new path of the worktree, rewrites both.
# - sv-clone set core.sshCommand to an ssh with a key in OLD/_sandvault,
#   which was not moved. Such a value is removed: git would run it and fail.
#   Any other value is left alone.
#
# Standard output is what sv2 counts and lists, a line for each change:
# "worktree" for a linked worktree repaired, and "deploy-key URL" for a
# repository whose core.sshCommand was removed, URL being its
# remote.origin.url; and once, "cloned N" for the files given names of their
# own. sv2 reads it back, as data the sandbox wrote, and only
# counts it and suggests commands from it. Everything else goes to standard
# error, which sv2 keeps in the log of the run, except progress: a line
# "progress PHASE N DIRS", PHASE being clone or repo, N how many files
# cloned or repositories found so far, and DIRS how many directories the
# walk has passed, so that a long walk that finds little still shows it
# moves. Each phase ends with one, of its totals. sv2 turns it into its own line of progress and does not log it.
set -euo pipefail

warn() {
    echo >&2 "sv2: migrate: $*"
}

# progress PHASE N DIRS: how far a phase has got, for sv2's line of
# progress.
progress() {
    echo >&2 "progress $1 $2 $3"
}

# How many directories a walk passes between two lines of progress.
EVERY=2000

if [[ $# -ne 2 || "$1" != /* || ! "$2" =~ ^(no-)?clone$ || "${SV_WORKSPACE:-}" != /* ]]; then
    warn "expected OLD and clone or no-clone, in a session of a profile"
    exit 2
fi
OLD="${1%/}"
NEW="$SV_WORKSPACE"

# FAILED: something this script set out to change could not be changed.
FAILED=0

# files_in DIR: how many files DIR holds, a name with a newline counted once.
files_in() {
    /usr/bin/find "$1" -mindepth 1 -maxdepth 1 -type f -print0 | /usr/bin/tr -dc '\0' | /usr/bin/wc -c | /usr/bin/tr -d ' '
}

# clone_in DIR: give each file in DIR with more than one name a file of its
# own. All of them are cloned at once into a new directory beside them, then
# renamed back over their names; starting two programs for each of 100,000
# files would take minutes. Prints how many were cloned, and 1 if some could
# not be (it runs in a subshell, so it cannot set FAILED).
clone_in() {
    local dir="$1" tmp n left failed=0
    if ! tmp="$(/usr/bin/mktemp -d "$dir/.sv2-clones.XXXXXX")"; then
        warn "$dir: no files of their own for its hard-linked files"
        printf '0 1'
        return
    fi
    # Paths from find begin with "$dir/", so none is read as an option. A
    # file that cannot be cloned keeps its name and is reported by the
    # repair.
    /usr/bin/find "$dir" -mindepth 1 -maxdepth 1 -type f -links +1 -print0 2>/dev/null \
        | /usr/bin/xargs -0 -J % /bin/cp -c -p % "$tmp/" >&2 || true
    # A count that fails gives up on DIR, and still removes the clones: an
    # early return would leave them beside DIR's files.
    # shellcheck disable=SC2310 # one pipeline: pipefail gives its status
    if ! n="$(set -e; files_in "$tmp")"; then
        warn "$dir: no files of their own for its hard-linked files: the clones could not be counted"
        /bin/rm -rf "$tmp"
        printf '0 1'
        return
    fi
    (cd "$tmp" && /usr/bin/find . -mindepth 1 -maxdepth 1 -type f -print0 \
        | /usr/bin/xargs -0 -J % /bin/mv -f % "$dir/") >&2 || true
    # Whatever could not be renamed back is a clone of the sandbox's own.
    # shellcheck disable=SC2310 # one pipeline: pipefail gives its status
    if ! left="$(set -e; files_in "$tmp")"; then
        warn "$dir: the hard-linked files given files of their own could not be counted"
        /bin/rm -rf "$tmp"
        printf '%s 1' "$n"
        return
    fi
    if [[ "$left" != 0 ]]; then
        n=$((n - left))
        warn "$dir: some hard-linked files could not be replaced by files of their own"
        failed=1
    fi
    /bin/rm -rf "$tmp"
    printf '%s %s' "$n" "$failed"
}

if [[ "$2" == clone ]]; then
    CLONED=0
    DIRS=0
    LAST=""
    progress clone 0 0
    # find lists each directory, for progress, and each file with more than
    # one name. It lists a directory's files together, though a directory
    # below it can come between; one seen again is looked at again, which is
    # cheap.
    while IFS= read -r -d '' entry; do
        if [[ -d "$entry" && ! -L "$entry" ]]; then
            DIRS=$((DIRS + 1))
            if [[ $((DIRS % EVERY)) == 0 ]]; then
                progress clone "$CLONED" "$DIRS"
            fi
            continue
        fi
        dir="${entry%/*}"
        [[ "$dir" == "$LAST" ]] && continue
        LAST="$dir"
        read -r n failed <<<"$(set -e; clone_in "$dir")"
        CLONED=$((CLONED + n))
        [[ "$failed" == 0 ]] || FAILED=1
        if [[ $((CLONED / 1000)) -ne $(((CLONED - n) / 1000)) ]]; then
            progress clone "$CLONED" "$DIRS"
        fi
    done < <(/usr/bin/find -x "$NEW" -name '.sv2-clones.*' -prune \
        -o -type d -print0 -o -type f -links +1 -print0 2>/dev/null)
    progress clone "$CLONED" "$DIRS"
    warn "hard-linked files given files of their own: $CLONED"
    printf 'cloned %s\n' "$CLONED"
fi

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

FIXED=0

# A linked worktree: its .git is a file naming the repository's directory
# for it, OLD/.../.git/worktrees/NAME.
fix_worktree() {
    local wt="$1" line gitdir common main
    line="$(/usr/bin/head -1 "$wt/.git" 2>/dev/null)" || return 0
    gitdir="$(set -e; new_of "${line#gitdir: }")"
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
        printf 'worktree\n'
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

REPOS=0
DIRS=0
progress repo 0 0
# find lists each .git, and each other directory, for progress.
while IFS= read -r -d '' dotgit; do
    if [[ "${dotgit##*/}" != .git ]]; then
        DIRS=$((DIRS + 1))
        if [[ $((DIRS % EVERY)) == 0 ]]; then
            progress repo "$REPOS" "$DIRS"
        fi
        continue
    fi
    REPOS=$((REPOS + 1))
    progress repo "$REPOS" "$DIRS"
    if [[ -L "$dotgit" ]]; then
        continue
    elif [[ -f "$dotgit" ]]; then
        fix_worktree "${dotgit%/.git}"
    elif [[ -d "$dotgit" ]]; then
        fix_ssh_command "$dotgit"
    fi
done < <(/usr/bin/find "$NEW" -name .git -prune -print0 -o -type d -print0 2>/dev/null)
progress repo "$REPOS" "$DIRS"

if [[ "$FIXED" -gt 0 ]]; then
    warn "linked worktrees repaired: $FIXED"
fi
exit "$FAILED"

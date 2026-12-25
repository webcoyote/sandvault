# shellcheck shell=bash
# The harness of the privileged sv2 suites (tests/integration, tests/ios):
# sourced by each, which calls harness_start NAME DIR first and
# harness_finish last.
#
# harness_start checks that DIR's helper is the one installed, picks a
# throwaway profile name (P, ACCOUNT, WS), makes a host-only scratch
# directory, starts the watcher that says where a stalled run is, and sets
# an EXIT trap that removes the throwaway profile, with the session
# records and saved audit logs of its sessions. It defines pass, fail,
# check, section, not_run, refused, sb and the rest, and HELPER, VERSION and
# CALL for asking the helper directly.
#
# No -E and no ERR trap: most commands here are expected to fail inside $(...)
# and are judged by check/refused, so a trap would only add noise.
# shellcheck disable=SC2034,SC2329 # the variables and functions are the suites'
# shellcheck disable=SC2310,SC2312 # failures are handled by the checks

# harness_start NAME DIR: NAME is the suite's, for what it says.
# (The body is not indented, so that its history stays readable.)
harness_start() {

SUITE="$1"
shift
BIN_DIR="${1:?usage: $SUITE DIR}"
# The suite runs in a session of its own, with no terminal. No check reads
# the terminal of whoever runs it: the ones about terminals make their own
# (on_pty). With that terminal, sudo (use_pty) puts it in raw mode for every
# session: Ctrl-C is then a character passed into the session and not an
# interrupt, so the run cannot be stopped, and a run that is killed leaves
# the terminal raw. Taking standard input away is not enough: sudo finds the
# terminal as the controlling one. So the script starts itself again under a
# small parent that stays with the terminal, waits, and on Ctrl-C (or TERM,
# or a hangup) ends everything in the new session; the EXIT trap below then
# removes the throwaway profile. A CI runner has no terminal here either.
if [[ -z "${SV_INTEGRATION_DETACHED:-}" ]]; then
    SV_INTEGRATION_DETACHED=1 exec /usr/bin/perl -e '
        use POSIX qw(setsid);
        my $pid = fork();
        die "sv2 tests: fork: $!\n" unless defined $pid;
        if ($pid == 0) {
            setsid();
            open(STDIN, "<", "/dev/null");
            exec @ARGV or die "sv2 tests: exec $ARGV[0]: $!\n";
        }
        my $stopped = 0;
        $SIG{INT} = $SIG{TERM} = $SIG{HUP} = sub {
            print STDERR "\nsv2 tests: stopping, and removing the throwaway profile\n" unless $stopped++;
            kill "TERM", -$pid;
        };
        1 while waitpid($pid, 0) == -1 && $!{EINTR};
        # Die of the interrupt itself, so that a script that ran this one
        # stops too and does not go on to its next step.
        if ($stopped) { $SIG{INT} = "DEFAULT"; kill "INT", $$; exit 130; }
        exit(($? & 127) ? 128 + ($? & 127) : $? >> 8);
    ' "$0" "$@"
fi
# The sessions here are not given the configuration of whoever runs the
# suite (~/.config/sandvault2/home and .../root): a .gitconfig or a .zshrc of theirs
# would decide what the checks see.
export SV_NO_SYNC=1
# Nor a browser downloaded into it, unless a check allows it: the browser
# chrome is tested with what is already there.
export SV_NO_BROWSER_INSTALL=1
# Absolute: some checks run sv2 from another directory.
BIN_DIR="$(cd "$BIN_DIR" && pwd)"
SV2="$BIN_DIR/sv2"
BUILT_HELPER="$BIN_DIR/sv2-helper"
HELPER="/Library/PrivilegedHelperTools/sv2-helper"
STAT=/usr/bin/stat
TESTS_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

RED='\033[0;31m'; GREEN='\033[0;32m'; ORANGE='\033[38;5;208m'; NC='\033[0m'

# skip WHY [WHAT-TO-DO]: end the suite as skipped, saying why. WHAT-TO-DO is
# what would let it run, by default installing sv2.
skip() {
    echo -e "${ORANGE}sv2 $SUITE tests SKIPPED: $1${NC}"
    echo "    to run them: ${2:-$SV2 host install   (needs sudo)}"
    if [[ "${SV_TESTS_FAIL_ON_SKIP:-0}" == "1" ]]; then
        echo >&2 "SV_TESTS_FAIL_ON_SKIP=1: a skipped suite is a failure"
        exit 1
    fi
    exit 0
}

[[ -x "$SV2" && -x "$BUILT_HELPER" ]] || { echo >&2 "no sv2 build in $BIN_DIR"; exit 1; }
[[ -f "$HELPER" ]] || skip "sv2 is not installed"
# Installed, but another build: a mistake to fix, not a reason to skip.
if ! /usr/bin/cmp -s "$BUILT_HELPER" "$HELPER"; then
    echo >&2 -e "${RED}sv2 $SUITE tests FAILED: the installed helper is not this build${NC}"
    echo >&2 "    ERROR: install this build first: $SV2 host install   (needs sudo)"
    exit 1
fi
# What the helper compares: the artifact versions, not the application's.
VERSION="$("$SV2" --version | /usr/bin/awk '$1 == "install-version" {print $2}')"
APP_VERSION="$("$SV2" --version | /usr/bin/awk 'NR == 1 {print $2}')"
[[ -n "$VERSION" && -n "$APP_VERSION" ]] || { echo >&2 "cannot read versions from $SV2 --version"; exit 1; }
/usr/bin/sudo -n -- "$HELPER" call "$VERSION" profile-list >/dev/null 2>&1 \
    || skip "$(id -un) is not in the sv2-users group"
# The helper, asked directly.
CALL=(/usr/bin/sudo -n -- "$HELPER" call "$VERSION")

HOST_USER="$(id -un)"
HOST_UID="$(id -u)"
P="svt$((RANDOM % 90000 + 10000))"
ACCOUNT="sv2-$HOST_USER-$P"
WS="/Users/sandvault/$HOST_USER/$P"
SB="/Library/Application Support/sandvault2/profiles/$HOST_USER/$P.sb"
SSHD_DROPIN="/etc/ssh/sshd_config.d/000-sandvault2.conf"

PASSED=0
FAILED=0
# Where the run is: the section and the last check that finished. The
# watcher below reads it. Empty until the scratch directory exists.
SECTION="start"
PROGRESS=""
progress() { [[ -z "$PROGRESS" ]] || printf '%s\n%s\n' "$SECTION" "$1" > "$PROGRESS"; }
pass() { PASSED=$((PASSED + 1)); progress "$1"; [[ "${VERBOSE:-0}" == "0" ]] || echo -e "${GREEN}ok${NC}   $1"; }
fail() { FAILED=$((FAILED + 1)); progress "$1"; echo -e "${RED}FAIL${NC} $1"; [[ -z "${2:-}" ]] || echo "     $2"; }
# section NAME: said at every level of VERBOSE, with the time since the
# start, so that a slow part of the suite can be seen while it runs.
section() {
    SECTION="$1"
    progress "(none yet in this section)"
    printf '[%4ss] %s\n' "$SECONDS" "$1"
}
# check NAME EXPECTED GOT
check() { if [[ "$2" == "$3" ]]; then pass "$1"; else fail "$1" "expected [$2] got [$3]"; fi; }
# What sv2 said, on one line: a value it wrapped is whole again, and the
# spaces that align its keys are one.
flat() {
    local t
    t="$(/usr/bin/tr -s ' \n' '  ' <<<"$1")"
    t="${t#" "}"
    printf '%s' "${t%" "}"
}
# said_field KEY TEXT: the value of KEY in what sv2 said (TEXT), on one
# line: the lines it wrapped onto are joined, and those of a key that comes
# more than once too. Empty when there is no such key. A check that asks for
# a field does not depend on where a line wraps or how wide the keys are.
said_field() {
    /usr/bin/awk -v k="$1" '
        /^  [^ ][^:]*:( |$)/ {
            line = substr($0, 3)
            on = (substr(line, 1, index(line, ":") - 1) == k)
            if (on) { sub(/^[^:]*: */, "", line); out = (out == "" ? line : out " " line) }
            next
        }
        on && /^   +[^ ]/ { line = $0; sub(/^ +/, "", line); out = out " " line; next }
        { on = 0 }
        END { print out }' <<<"$2"
}
# not_run WHAT WHY: checks this Mac lacks something for. Said, and a failure
# under SV_TESTS_FAIL_ON_SKIP=1, as a skipped suite is.
not_run() {
    echo "     skip $1: $2"
    [[ "${SV_TESTS_FAIL_ON_SKIP:-0}" != "1" ]] || fail "$1: checks ran" "$2"
}
# repaired ARGS...: what sv2 repair ARGS says it did, from its
# repair: field ("3 repaired, 1 already right"), when it said that and
# nothing more (the header, the path, the repair); otherwise all it said, so
# a warning fails the check. The mark at the start of the field is the
# locale's, so it is not compared. REPAIRED_BY="profile repair" runs the
# command by that name instead.
repaired() {
    local out counts by
    by=(repair)
    [[ -z "${REPAIRED_BY:-}" ]] || read -r -a by <<<"$REPAIRED_BY"
    out="$("$SV2" "${by[@]}" "$@" 2>&1)" || true
    counts="$(set -e; said_field repair "$out")"
    counts="${counts#*checked: }"
    if [[ "$counts" == *" already right" && "$(set -e; said_field path "$out")" != "" \
        && "$(/usr/bin/grep -c -v -e '^sv2: ' -e '^  [a-z]*: ' -e '^    ' <<<"$out")" == 0 ]]; then
        printf '%s' "$counts"
    else
        printf '%s' "$out"
    fi
}
# log_of OUTPUT: the log a run names last, as a path.
log_of() {
    local log
    log="$(/usr/bin/sed -n 's/^Log: //p' <<<"$1" | /usr/bin/tail -1)"
    printf '%s' "${log/#\~/$HOME}"
}
# leads PREFIX TEXT: "yes" when TEXT starts with PREFIX, TEXT otherwise.
leads() { if [[ "$2" == "$1"* ]]; then echo yes; else echo "$2"; fi; }
# quiet CMD...: what CMD says, on either stream, only if it fails.
quiet() { local out rc=0; out="$("$@" 2>&1)" || rc=$?; [[ "$rc" == 0 ]] || printf '%s\n' "$out" >&2; return "$rc"; }
refused() { # NAME CMD...
    local name="$1"; shift
    if "$@" >/dev/null 2>&1; then fail "$name" "command succeeded: $*"; else pass "$name"; fi
}
# Mode, owner, group and ACL of a path, without the parts of a listing that
# change when entries are added (link count, size, time).
security_of() { $STAT -f '%Sp %u %g' "$1"; /bin/ls -lde "$1" | /usr/bin/tail -n +2; }

# Host-only scratch (never the workspace).
SCRATCH="$(/usr/bin/mktemp -d)"
PROGRESS="$SCRATCH/progress"
progress "(none yet)"
# sv2 gives a sandbox home with no git configuration the host user's git
# identity. The suite's sessions get this one, not the identity of whoever
# runs it; the name is one that needs quoting.
export GIT_CONFIG_GLOBAL="$SCRATCH/gitconfig"
/usr/bin/printf '[user]\n\tname = "Test \\"Q\\" \303\234n\303\257 ; #x"\n\temail = sv2-test@example.invalid\n' > "$GIT_CONFIG_GLOBAL"

# The watcher: when no check has finished for STALL_SECONDS, say where the
# run is, and again at every further STALL_SECONDS. A step that hangs is the
# one after the check it names. It stops when this shell is gone.
STALL_SECONDS="${SV_TESTS_STALL_SECONDS:-30}"
[[ "$STALL_SECONDS" =~ ^[1-9][0-9]*$ ]] || STALL_SECONDS=30
(
    seen=""; since=0
    while /bin/sleep 5 && kill -0 $$ 2>/dev/null; do
        now="$(/bin/cat "$PROGRESS" 2>/dev/null)" || exit 0
        if [[ "$now" != "$seen" ]]; then seen="$now"; since=0; continue; fi
        since=$((since + 5))
        if [[ $((since % STALL_SECONDS)) -eq 0 ]]; then
            echo -e "${ORANGE}        ... ${since}s in \"${now%%$'\n'*}\" since the last check finished: ${now#*$'\n'}${NC}"
        fi
    done
) &
WATCHER=$!

# The privacy prompt. Changing an account can make macOS ask whether the app
# the suite runs in may "administer your computer", and dscl waits until it is
# answered. Nobody answers an unattended run, so the helper gives up after a
# minute with its error for that (helper/src/ds.rs, unanswered_message),
# known here by its obelus. It holds the registry lock while it waits
# (decision-0004), and which removal meets the prompt is chance. A removal
# that meets it ends the suite as skipped, with that as the reason, and the
# cleanup then removes nothing more, as each try would wait a minute too.
PROMPT_OBELUS="(patient walrus)"
PROMPT_MET=0
# unanswered FILE: whether FILE, what a command printed on standard error,
# has the helper's error for an unanswered prompt.
unanswered() { /usr/bin/grep -qF -- "$PROMPT_OBELUS" "$1" 2>/dev/null; }
prompt_skip() {
    PROMPT_MET=1
    skip "macOS asked whether this app may \"administer your computer\" while a profile was removed, and nobody answered within a minute" \
        "where somebody can answer \"Allow\" when macOS asks"
}
# removal CMD...: run a command that removes a profile. What it says, its
# standard output then its standard error (where sv2 says its block), goes
# to OUT, its status to RC, and its status is returned; what it says on
# standard error is passed on too. When it met the unanswered prompt, the
# suite ends here as skipped.
removal() {
    local err="$SCRATCH/removal.err"
    RC=0
    OUT="$("$@" 2>"$err")" || RC=$?
    OUT+="${OUT:+$'\n'}$(/bin/cat "$err")"
    /bin/cat "$err" >&2
    [[ "$RC" -eq 0 ]] || ! unanswered "$err" || prompt_skip
    return "$RC"
}

# Remove a throwaway profile and its workspace, whichever check the run
# stopped at. find does not follow links. What the sandbox account owns is
# the host user's only once the removal has handed it over: then, with the
# account gone and nobody else to write there, the workspace is opened up
# and emptied again (chflags -R and chmod -R follow no link either). It is
# no longer anybody's to remove, so the profile is added again, which reuses
# the empty directory, and removed again, which takes it away. Once a removal
# met the unanswered prompt, the profile is left and the cleanup says so.
# shellcheck disable=SC2329 # run by cleanup
discard_profile() {
    local ws="/Users/sandvault/$HOST_USER/$1" err="$SCRATCH/discard.err"
    [[ -d "$ws" && ! -L "$ws" ]] && /usr/bin/find "$ws" -mindepth 1 -delete 2>/dev/null
    if [[ "$PROMPT_MET" -eq 0 ]]; then
        "$SV2" profile remove "$1" >/dev/null 2>"$err" || ! unanswered "$err" || PROMPT_MET=1
    fi
    if [[ "$PROMPT_MET" -ne 0 ]] && "$SV2" profile list 2>/dev/null | /usr/bin/awk -v p="$1" '$1 == p {f=1} END {exit !f}'; then
        echo -e "${ORANGE}cleanup: the profile $1 is left, as nobody answered macOS; remove it with: $SV2 profile remove $1${NC}" >&2
        return 0
    fi
    [[ -d "$ws" && ! -L "$ws" ]] || return 0
    if ! /usr/bin/id "sv2-$HOST_USER-$1" >/dev/null 2>&1; then
        /usr/bin/chflags -R nouchg,nouappnd "$ws" 2>/dev/null
        /bin/chmod -R u+rwx "$ws" 2>/dev/null
        /usr/bin/find "$ws" -mindepth 1 -delete 2>/dev/null
        if [[ "$PROMPT_MET" -eq 0 && -z "$(/bin/ls -A "$ws" 2>/dev/null)" ]]; then
            "$SV2" profile add "$1" >/dev/null 2>&1 && "$SV2" profile remove "$1" >/dev/null 2>&1
        fi
    fi
    [[ ! -e "$ws" ]] || echo -e "${RED}cleanup: $ws is left; remove it with: sudo rm -rf '$ws'${NC}" >&2
}

# Remove the session records sv2 wrote for the sessions of profile $1, and
# the logs sv2 audit saved of them (crates/cli/src/audit.rs, audit/store.rs):
# every launch writes a record, so a run leaves hundreds. A record is
# removed only when it reads as one of this host user's sessions of that
# profile: its first four lines are the format's, its ID (the file's name),
# this host user and the profile, exactly. Its saved log goes with it. A
# saved log with no record (a session the suite launched through the helper
# directly, which sv2 audit saved as one it has no record of) is removed
# only when it reads as a log of that session of that profile: the
# format's first line, and every other line a time (R, E) or a message
# that ends with the tag of this host user, the profile and the file's ID.
# Records and logs of any other profile, and files that are not plain, are
# left. The directories are the host user's alone (0700), and nothing here
# is sandbox-writable.
# wait_recorders PROFILE: until no recorder of a session of PROFILE runs
# (sv2 __record-session SESSION PROFILE PID), bounded: each stops by itself
# some seconds after its session. The path of sv2 may have spaces: the
# words are matched from the end of the line.
recorders() { # PROFILE [SESSION]: the pid of each, one a line
    /bin/ps -axo pid=,command= | /usr/bin/awk -v p="$1" -v s="${2:-[0-9A-F-]+}" \
        '$0 ~ (" __record-session " s " " p " [0-9]+$") {print $1}'
}
# shellcheck disable=SC2329 # run by cleanup
wait_recorders() {
    local deadline=$((SECONDS + 15))
    while [[ -n "$(set -e; recorders "$1")" && "$SECONDS" -lt "$deadline" ]]; do
        /bin/sleep 0.2
    done
}
# shellcheck disable=SC2329 # run by cleanup
discard_records() {
    local state sessions logs f id line1 line2 line3 line4
    local uuid='^[0-9A-F]{8}-[0-9A-F]{4}-[0-9A-F]{4}-[0-9A-F]{4}-[0-9A-F]{12}$'
    state="$(/usr/bin/dscl . -read "/Users/$HOST_USER" NFSHomeDirectory | /usr/bin/awk '{print $2}')/.local/state/sandvault2/audit"
    sessions="$state/sessions"
    logs="$state/logs"
    if [[ -d "$sessions" && ! -L "$sessions" ]]; then
        for f in "$sessions"/*.session; do
            [[ -f "$f" && ! -L "$f" ]] || continue
            id="${f##*/}"
            id="${id%.session}"
            [[ "$id" =~ $uuid ]] || continue
            line1=""; line2=""; line3=""; line4=""
            { IFS= read -r line1; IFS= read -r line2; IFS= read -r line3; IFS= read -r line4; } < "$f" || true
            [[ "$line1" == "sv2-session-record: 1" && "$line2" == "session: $id" \
                && "$line3" == "host-user: $HOST_USER" && "$line4" == "profile: $1" ]] || continue
            /bin/rm -f "$f"
            [[ ! -f "$logs/$id.log" || -L "$logs/$id.log" ]] || /bin/rm -f "$logs/$id.log"
        done
    fi
    [[ -d "$logs" && ! -L "$logs" ]] || return 0
    for f in "$logs"/*.log; do
        [[ -f "$f" && ! -L "$f" ]] || continue
        id="${f##*/}"
        id="${id%.log}"
        [[ "$id" =~ $uuid && ! -e "$sessions/$id.session" ]] || continue
        # The tag through the environment: awk -v would make \n a line break.
        SV_TAG="\\nsv2:$HOST_USER-$1-$id/" /usr/bin/awk '
            BEGIN { tag = ENVIRON["SV_TAG"]; bad = 0; mine = 0 }
            NR == 1 { if ($0 != "sv2-audit-log: 1") { bad = 1; exit } next }
            /^[RE] [0-9]+$/ { next }
            /^[LM] / {
                at = index($0, tag)
                rest = substr($0, at + length(tag))
                if (at == 0 || rest !~ /^[a-z]+(:[A-Za-z0-9_.-]+)*$/) { bad = 1; exit }
                mine++
                next
            }
            { bad = 1; exit }
            END { exit (bad || mine == 0) }' "$f" || continue
        /bin/rm -f "$f"
    done
}

# shellcheck disable=SC2329 # run by the EXIT trap below
cleanup() {
    set +e
    # Out of the workspace, which is removed below.
    cd /
    # wait: so that bash does not report the watcher as "Terminated".
    kill "$WATCHER" 2>/dev/null; wait "$WATCHER" 2>/dev/null
    discard_profile "$P"
    # The recorders of the last sessions write their logs a moment after
    # each ends (sv2 audit recorder.rs): waited for, so that no log is
    # written after the records are discarded.
    wait_recorders "$P"
    # After the removal, whose own session (prune) writes a record too.
    discard_records "$P"
    /bin/rm -rf "$SCRATCH"
    /bin/rm -rf "$HOME/.local/state/sandvault2/deploy-keys/$P"
    /bin/rm -f "$HOME/.local/state/sandvault2/fine-grained-tokens/$P" "$HOME/.local/state/sandvault2/classic-tokens/$P"
    /bin/rm -f "$HOME/.local/state/sandvault2/migrate/$P"
}
trap cleanup EXIT

# Run a command in the throwaway profile's sandbox.
sb() { "$SV2" --profile "$P" shell "$@"; }
account_exists() { /usr/bin/dscl . -read "/Users/$ACCOUNT" UniqueID >/dev/null 2>&1; }
}

# harness_finish: the totals, and the suite's exit status.
harness_finish() {
echo
if [[ "$FAILED" -ne 0 ]]; then
    echo -e "${RED}sv2 $SUITE: $FAILED failed, $PASSED passed in ${SECONDS}s${NC}"
    exit 1
fi
echo -e "${GREEN}sv2 $SUITE: $PASSED passed in ${SECONDS}s${NC}"
}

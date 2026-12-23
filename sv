#!/bin/bash
# Build a sandbox user ("sandvault") for running commands
set -Eeuo pipefail
trap 'echo >&2 "${BASH_SOURCE[0]}: line $LINENO: $BASH_COMMAND: exitcode $?"' ERR

# Used when debugging with bash -x
PS4='+ ${BASH_SOURCE}:${LINENO}: '

# Resolve script location
# perform "readlink -f", which is not supported in macOS system bash
SOURCE="${BASH_SOURCE[0]}"
while [[ -L "$SOURCE" ]]; do
    SOURCE_DIR="$(cd -P "$(dirname "$SOURCE")" && pwd -P)"
    SOURCE="$(readlink "$SOURCE")"
    [[ "$SOURCE" = /* ]] || SOURCE="$SOURCE_DIR/$SOURCE"
done
WORKSPACE="$(cd -P "$(dirname "$SOURCE")" && pwd -P)"

# If running from a Homebrew Cellar (e.g. /opt/homebrew/Cellar/sandvault/1.2.3/libexec),
# use the stable opt/ symlink instead so generated scripts don't break on upgrade.
if [[ "$WORKSPACE" =~ ^(.*)/homebrew/Cellar/([^/]+)/[^/]+(/.+)?$ ]]; then
    WORKSPACE="${BASH_REMATCH[1]}/homebrew/opt/${BASH_REMATCH[2]}${BASH_REMATCH[3]}"
fi
readonly WORKSPACE


###############################################################################
# Functions
###############################################################################
# shellcheck source=helpers/sv-logging.sh
source "$WORKSPACE/helpers/sv-logging.sh"

# heredoc MESSAGE << EOF
#    your favorite text here
# EOF
heredoc(){ IFS=$'\n' read -r -d '' "${1}" || true; }

quote_zsh_args() {
    /bin/zsh -fc 'for arg; do printf "%s " "${(q)arg}"; done' -- "$@"
}

# The profile on disk is root owned and only rewritten on a rebuild, so a policy
# change would never reach an installed machine. Compare the version line this
# sv writes with the one on disk.
profile_needs_rewrite() {
    local want="$1" file="$2" have
    [[ -f "$file" ]] || return 0
    have="$(sed -n 's/^;; sv-profile-version: //p' "$file" 2>/dev/null | head -1)"
    [[ "$have" == "$want" ]] && return 1
    return 0
}

# Same idea for the root owned session launcher. An install that predates the
# launcher has no file at all, so it needs a rewrite too, and the sudoers rule
# that permits it is written alongside.
launcher_needs_rewrite() {
    local want="$1" file="$2" have
    [[ -f "$file" ]] || return 0
    have="$(sed -n 's/^# sv-launcher-version: //p' "$file" 2>/dev/null | head -1)"
    [[ "$have" == "$want" ]] && return 1
    return 0
}

configure_ssh_access() {
    local key_file
    local tmp_authorized_keys

    if [[ ! -f "$SSH_KEYFILE_PRIV" || ! -f "$SSH_KEYFILE_PUB" ]]; then
        if [[ "$NO_BUILD" == "true" ]]; then
            abort "$SANDVAULT_USER SSH keypair is missing but --no-build flag set"
        fi
        trace "Creating SSH key files..."
        mkdir -p "$SSH_DIR"
        /bin/chmod 0700 "$SSH_DIR"
        ssh-keygen -t ed25519 \
            -f "$SSH_KEYFILE_PRIV" \
            -N "" \
            -q \
            -C "${HOST_USER}-to-${SANDVAULT_USER}@${SSH_HOST}"
    fi

    # Generate SANDVAULT_USER authorized_keys: every file in AUTHORIZED_KEYS_DIR
    # followed by the HOST_USER SSH public key. The file is written in full each
    # run, so deleting a file from AUTHORIZED_KEYS_DIR revokes that key.
    mkdir -p "$AUTHORIZED_KEYS_DIR"
    tmp_authorized_keys="$(mktemp)"
    for key_file in "$AUTHORIZED_KEYS_DIR"/*; do
        # Skip non-files (profile subdirectories live alongside key files
        # in the default profile's authorized_keys.d/).
        [[ -f "$key_file" ]] || continue
        # "ssh-keygen -l" reports the public half of a private key too, so check
        # for that separately: copying one into the guest would hand the
        # untrusted sandvault user a private key.
        if grep -q "PRIVATE KEY" "$key_file"; then
            rm -f "$tmp_authorized_keys"
            abort "$key_file is a private key: $AUTHORIZED_KEYS_DIR holds public keys only"
        fi
        if ! ssh-keygen -l -f "$key_file" &>/dev/null; then
            warn "Ignoring $key_file: not an SSH public key"
            continue
        fi
        # "awk 1" copies the file, supplying the trailing newline it may lack so
        # that two keys never end up concatenated onto the same line.
        awk 1 "$key_file" >> "$tmp_authorized_keys"
    done
    awk 1 "$SSH_KEYFILE_PUB" >> "$tmp_authorized_keys"

    if cmp -s "$tmp_authorized_keys" "$GUEST_AUTHORIZED_KEYS"; then
        rm -f "$tmp_authorized_keys"
        return 0
    fi
    if [[ "$NO_BUILD" == "true" ]]; then
        rm -f "$tmp_authorized_keys"
        abort "$SANDVAULT_USER authorized_keys would change but --no-build flag is set"
    fi

    trace "Configuring remote SSH access"
    /bin/chmod 0644 "$tmp_authorized_keys"
    mv -f "$tmp_authorized_keys" "$GUEST_AUTHORIZED_KEYS"
}


###############################################################################
# Preconditions
###############################################################################
if [[ $OSTYPE != 'darwin'* ]]; then
    abort "ERROR: this script is for Mac OSX"
fi

if [[ $EUID -eq 0 ]]; then
    abort "ERROR: this script should not be run as root"
fi


###############################################################################
# Resources
###############################################################################
readonly VERSION="1.55.0"

# Bump when the sandbox policy changes: the profile is root owned, so the
# version line it carries is how an installed machine learns it is stale.
readonly SV_SANDBOX_PROFILE_VERSION="10"

# Bump when the session launcher (SANDVAULT_LAUNCHER) changes, for the same
# reason: it is root owned, so its version line is how a machine learns it
# is stale.
readonly SV_LAUNCHER_VERSION="1"

# Re-entrancy detection: if SV_SESSION_ID is already set, we're already in sandvault.
NESTED=false
if [[ -n "${SV_SESSION_ID:-}" ]]; then
    NESTED=true
else
    SV_SESSION_ID="$(/usr/bin/uuidgen)"
fi
readonly NESTED
readonly SV_SESSION_ID

# Early --profile parse: profile must be known before resource constants are
# defined, because nearly all of them depend on it.  Scan argv (and
# SANDVAULT_ARGS) for --profile NAME / -P NAME, then fall back to SV_PROFILE
# from the environment.  The flag wins over the environment.
_sv_early_profile=""
_sv_scan=("$@")
if [[ -n "${SANDVAULT_ARGS:-}" ]]; then
    while IFS= read -r _arg; do _sv_scan+=("$_arg")
    done < <(xargs -n1 printf '%s\n' <<< "$SANDVAULT_ARGS")
fi
_sv_i=0
while (( _sv_i < ${#_sv_scan[@]} )); do
    case "${_sv_scan[$_sv_i]}" in
        --profile|-P)
            (( _sv_i + 1 < ${#_sv_scan[@]} )) || { echo "--profile requires a name" >&2; exit 1; }
            _sv_early_profile="${_sv_scan[$(( _sv_i + 1 ))]}"
            break
            ;;
        --profile=*)
            _sv_early_profile="${_sv_scan[$_sv_i]#--profile=}"
            break
            ;;
        -P*)
            _sv_early_profile="${_sv_scan[$_sv_i]#-P}"
            break
            ;;
        --) break ;;
        *) ;;
    esac
    (( _sv_i++ )) || true
done
unset _sv_scan _sv_i _arg

# Apply: flag wins over environment
if [[ -n "$_sv_early_profile" ]]; then
    SV_PROFILE="$_sv_early_profile"
else
    SV_PROFILE="${SV_PROFILE:-}"
fi
unset _sv_early_profile

# Validate profile name
if [[ -n "$SV_PROFILE" ]]; then
    if ! [[ "$SV_PROFILE" =~ ^[a-z0-9]{1,16}$ ]]; then
        echo "Invalid profile name '$SV_PROFILE': must match [a-z0-9]{1,16}" >&2
        exit 1
    fi
fi

# Each user on the computer can have their own sandvault.
# shellcheck source=helpers/sv-identity.sh
source "$WORKSPACE/helpers/sv-identity.sh"
# shellcheck source=helpers/sv-ownable.sh
source "$WORKSPACE/helpers/sv-ownable.sh"
readonly HOST_USER SV_PROFILE SV_SUFFIX

# Derived account name must fit in 64 characters (Unix socket path limit).
readonly SANDVAULT_USER="sandvault-$HOST_USER$SV_SUFFIX"
if (( ${#SANDVAULT_USER} > 64 )); then
    echo "Derived account name '$SANDVAULT_USER' exceeds 64 characters" >&2
    exit 1
fi
# The sandvault user is a local account reached via the Mac's own sshd, so SSH
# connections are loopback. Use the IPv4 loopback literal rather than $HOSTNAME
# or "localhost": some machines (e.g. company-issued Macs with auto-generated
# names) have a hostname that does not resolve, and even "localhost" depends on
# /etc/hosts. A literal address skips name resolution entirely. See issue #188.
readonly SSH_HOST="127.0.0.1"
readonly SANDVAULT_GROUP="sandvault-$HOST_USER$SV_SUFFIX"
readonly SHARED_WORKSPACE="/Users/Shared/sv-$HOST_USER$SV_SUFFIX"
# Sandvault-private subdir of $SHARED_WORKSPACE. Holds setup scripts, scratch
# state, deploy keys, and agentsview symlinks — anything sandvault manages on
# behalf of the host. Uninstall is `rm -rf` of this directory.
readonly SV_PRIVATE_DIR="$SHARED_WORKSPACE/_sandvault"
# Three ACEs for the dir/file split. The split exists so new files don't
# inherit `search`/`list` (which on a file means execute) from their parent
# directory's ACL.
#
# Each directory carries two ACEs:
#   1. SANDVAULT_DIR_RIGHTS — applies to the dir itself and propagates to
#      new subdirs (directory_inherit only, no file_inherit). Carries
#      search/list, which subdirs need for traversal.
#   2. SANDVAULT_FILE_INHERIT_RIGHTS — only_inherit (grants nothing on the
#      dir itself). file_inherit propagates to new files; directory_inherit
#      propagates the ACE to new subdirs so deep children also inherit.
#      Omits search/list, so files don't pick up execute.
#
# Each file carries one ACE: SANDVAULT_FILE_RIGHTS (no inherit flags, no
# execute) — the actual rights for the file.
readonly SANDVAULT_DIR_RIGHTS="group:$SANDVAULT_GROUP allow read,write,append,delete,delete_child,readattr,writeattr,readextattr,writeextattr,readsecurity,writesecurity,chown,search,list,directory_inherit"
readonly SANDVAULT_FILE_INHERIT_RIGHTS="group:$SANDVAULT_GROUP allow read,write,append,delete,readattr,writeattr,readextattr,writeextattr,readsecurity,writesecurity,chown,file_inherit,directory_inherit,only_inherit"
readonly SANDVAULT_FILE_RIGHTS="group:$SANDVAULT_GROUP allow read,write,append,delete,readattr,writeattr,readextattr,writeextattr,readsecurity,writesecurity,chown"

# Create sudoers.d file for passwordless sudo to sandvault user.
# sudo skips sudoers.d files whose names contain '.', so a dotted
# username (first.last) must not reach the filename.
readonly SUDOERS_FILE="/etc/sudoers.d/50-nopasswd-for-${SANDVAULT_USER//./_}"
# Name used before the fix above; sudo ignored it for dotted usernames
readonly SUDOERS_FILE_LEGACY="/etc/sudoers.d/50-nopasswd-for-$SANDVAULT_USER"
readonly SUDOERS_BUILD_HOME_SCRIPT_NAME="/var/sandvault/buildhome-$SANDVAULT_USER"
# Root owned launcher that starts a session in the sandvault user's own
# launchd domain (user/<uid>), not the host user's login session. See the
# "Session launcher" comment where it is written.
readonly SANDVAULT_LAUNCHER="/var/sandvault/launch-$SANDVAULT_USER"

# Installation marker file
readonly INSTALL_ORG="$HOME/.config/codeofhonor"
readonly INSTALL_PRODUCT="$INSTALL_ORG/sandvault"
readonly INSTALL_MARKER="$INSTALL_PRODUCT/install$SV_SUFFIX"

# Per-session state (logs, migration markers)
if [[ -n "$SV_PROFILE" ]]; then
    readonly SESSION_DIR="$HOME/.local/state/sandvault/$SV_PROFILE"
else
    readonly SESSION_DIR="$HOME/.local/state/sandvault"
fi
# One-shot migration markers. Each marker means "this migration already
# ran on this host"; presence skips the migration on subsequent runs.
readonly ACL_LEGACY_STRIPPED_MARKER="$SESSION_DIR/acl-legacy-stripped"

# iOS Simulator bridge state (per-instance using session ID)
readonly IOS_BRIDGE_LOG_FILE="$SESSION_DIR/ios-bridge-$SV_SESSION_ID.log"
readonly IOS_SIM_DEVICE_NAME="sandvault-$SV_SESSION_ID"
IOS_BRIDGE_PID=""
IOS_BRIDGE_PORT=""
IOS_BRIDGE_SCRATCH_DIR=""
IOS_SIM_UDID=""

readonly SSH_DIR="$HOME/.ssh"
readonly SSH_KEYFILE_PRIV="$SSH_DIR/id_ed25519_sandvault$SV_SUFFIX"
readonly SSH_KEYFILE_PUB="$SSH_KEYFILE_PRIV.pub"

# Additional public keys allowed to SSH into the sandvault user, one key per
# file. Kept in the host user's config directory so it survives upgrades and so
# the (untrusted) sandvault user cannot grant itself extra access.
if [[ -n "$SV_PROFILE" ]]; then
    readonly AUTHORIZED_KEYS_DIR="$INSTALL_PRODUCT/authorized_keys.d/$SV_PROFILE"
else
    readonly AUTHORIZED_KEYS_DIR="$INSTALL_PRODUCT/authorized_keys.d"
fi

# Generated authorized_keys for the sandvault user, installed by the build-home
# script. Kept in the host user's config directory, not $WORKSPACE, because
# $WORKSPACE may be a shared install (e.g. Homebrew) that this user cannot
# write and that other host users also use.
readonly GUEST_AUTHORIZED_KEYS="$INSTALL_PRODUCT/authorized_keys$SV_SUFFIX"

# Sandbox profile to restrict /Volumes access (external drives)
# Stored in /var/sandvault/ so sandvault user cannot modify it
readonly SANDBOX_PROFILE="/var/sandvault/sandbox-$SANDVAULT_USER.sb"


###############################################################################
# Functions
###############################################################################
show_version() {
    echo "$(basename "${BASH_SOURCE[0]}") version $VERSION"
    exit 0
}

# sv2_notice_due MARKER NOW: succeed when the sv2 notice is to be shown,
# that is unless SV_NO_SV2_NOTICE=1, or MARKER was touched less than 30 days
# before NOW (seconds since the epoch). MARKER is in the host user's state
# directory, which the sandbox cannot reach.
sv2_notice_due() {
    local marker="$1" now="$2" last
    [[ "${SV_NO_SV2_NOTICE:-}" != "1" ]] || return 1
    [[ -e "$marker" ]] || return 0
    last=$(trap - ERR; /usr/bin/stat -f %m "$marker") || return 0
    (( now - last >= 30 * 24 * 60 * 60 ))
}

# On a Mac with Apple silicon, where sv2 runs, say once a month that sv2
# replaces sv. Only to a terminal, so a script that reads sv's stderr sees
# nothing new. hw.optional.arm64 is 1 on Apple silicon even under Rosetta,
# where uname -m says x86_64; an Intel Mac lacks it, so its error is not
# shown.
show_sv2_notice() {
    local marker="$HOME/.local/state/sandvault/sv2-notice"
    [[ -t 2 ]] || return 0
    [[ "$(trap - ERR; /usr/sbin/sysctl -n hw.optional.arm64 2>/dev/null)" == "1" ]] || return 0
    # shellcheck disable=SC2310 # sv2_notice_due intentionally used in || condition
    sv2_notice_due "$marker" "$(date +%s)" || return 0
    info "sv gets security fixes; sv2 replaces it on this Mac. Move this sandbox to sv2 with: sv2 profile migrate. See https://sandvault.codeofhonor.com/docs/sv/#moving-from-sv-to-sv2 (set SV_NO_SV2_NOTICE=1 to hide this notice)"
    # Optional: when the marker cannot be written, the notice shows again
    # next time, and mkdir or touch has said why.
    /bin/mkdir -p "${marker%/*}" && /usr/bin/touch "$marker" || true
}

brew_shellenv() {
    case "$(uname -m)" in
        arm64)
            if [[ -x /opt/homebrew/bin/brew ]]; then
                eval "$(/opt/homebrew/bin/brew shellenv)"
                return 0
            fi
            ;;
        x86_64)
            if [[ -x /usr/local/bin/brew ]]; then
                eval "$(/usr/local/bin/brew shellenv)"
                return 0
            fi
            ;;
        *)
            return 1
            ;;
    esac
}

ensure_brew() {
    # shellcheck disable=SC2310 # brew_shellenv intentionally used in condition
    if brew_shellenv; then
        return 0
    fi
    if [[ "$NESTED" == "true" ]]; then
        abort "sandvault user cannot install Homebrew; run as $HOST_USER instead"
    fi
    if [[ "$NO_BUILD" == "true" ]]; then
        abort "Missing Homebrew; refusing to install because --no-build flag set"
    fi
    debug "Installing Homebrew..."
    env bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"
    # shellcheck disable=SC2310 # brew_shellenv intentionally used in || condition
    brew_shellenv || abort "Homebrew install failed."
}

ensure_brew_tool() {
    local tool="$1"
    local cli_name="${2:-$tool}"
    # shellcheck disable=SC2310 # brew_shellenv intentionally used in || condition
    brew_shellenv || true

    local brew_bin
    brew_bin="$(brew --prefix)/bin/$cli_name"

    if [[ ! -x "$brew_bin" ]]; then
        if [[ "$NESTED" == "true" ]]; then
            abort "sandvault user cannot install $tool; run as $HOST_USER instead"
        fi
        if [[ "$NO_BUILD" == "true" ]]; then
            abort "Missing $cli_name; refusing to install because --no-build flag set"
        fi
        ensure_brew
        debug "Installing $tool with Homebrew..."
        if [[ "$SV_VERBOSE" -lt 3 ]]; then
            brew install --quiet "$tool"
        else
            brew install "$tool"
        fi
    fi

    if [[ "$NESTED" == "false" && -x "$brew_bin" ]] \
        && /usr/bin/xattr -p com.apple.quarantine "$brew_bin" &>/dev/null; then
        debug "Warming up $cli_name outside sandvault..."
        if ! "$brew_bin" --help &>/dev/null; then
            abort "$cli_name is quarantined and failed to warm up. Run '$brew_bin --help' once as $HOST_USER and try again."
        fi
    fi
    if [[ "$NESTED" == "false" && "$cli_name" == "codex" ]]; then
        local code_mode_host_bin
        code_mode_host_bin="$(dirname "$brew_bin")/codex-code-mode-host"
        if [[ -x "$code_mode_host_bin" ]] \
            && /usr/bin/xattr -p com.apple.quarantine "$code_mode_host_bin" &>/dev/null; then
            debug "Warming up codex-code-mode-host outside sandvault..."
            if ! "$code_mode_host_bin" --version &>/dev/null; then
                abort "codex-code-mode-host is quarantined and failed to warm up. Run '$code_mode_host_bin --version' once as $HOST_USER and try again."
            fi
        fi
    fi

    # Fix homebrew symlink permissions only when explicitly requested.
    # sv doesn't own these symlinks (homebrew creates them), so only
    # modify them with --fix-permissions.
    if [[ "$FIX_PERMISSIONS" == "true" && -L "$brew_bin" ]]; then
        debug "Fixing symlink permissions: $brew_bin"
        /bin/chmod -h 0755 "$brew_bin"
    fi

    # Warn if the homebrew bin directory itself has restrictive permissions,
    # which can happen when homebrew was installed/used under a restrictive umask.
    local brew_bin_dir
    brew_bin_dir="$(brew --prefix)/bin"
    if [[ -d "$brew_bin_dir" ]]; then
        local dir_perms
        dir_perms=$(/usr/bin/stat -f "%Lp" "$brew_bin_dir")
        if [[ "$((8#$dir_perms & 8#0005))" -eq 0 ]]; then
            warn "Homebrew bin directory ($brew_bin_dir) has restrictive permissions ($dir_perms). Run: sudo chmod -R o+rX $(brew --prefix)"
        fi
    fi

    if command -v "$cli_name" &>/dev/null; then
        return 0
    fi
    warn "Homebrew installed $tool, but no '$cli_name' CLI was found in PATH. Will use \$HOME/.local/bin/$cli_name if present."
    return 0
}

# Ensure host-side dependencies for --ios are present: uv (via
# Homebrew) and iosef (via `uv tool install`). The bridge runs as the host
# user, so both tools must be available in the host user's PATH.
install_ios_deps() {
    # uv via Homebrew.
    ensure_brew_tool "uv" "uv"

    # iosef via `uv tool install`. `uv tool install` is idempotent, so we
    # only call it when iosef is not already on PATH.
    if command -v iosef &>/dev/null; then
        return 0
    fi

    # Already-installed uv tools live in `uv tool dir`/bin. Check there so
    # we don't spuriously re-install if PATH just doesn't include it yet.
    # The bridge itself falls back to `uv tool run iosef` so bridge
    # functionality doesn't depend on PATH; this is only a convenience note
    # for host-side direct use.
    local uv_bin_dir
    if uv_bin_dir=$(uv tool dir --bin 2>/dev/null) && [[ -x "$uv_bin_dir/iosef" ]]; then
        debug "iosef installed at $uv_bin_dir/iosef (not on PATH; bridge uses 'uv tool run iosef'). For direct host-side use, add \"$uv_bin_dir\" to PATH or run: uv tool update-shell"
        return 0
    fi

    if [[ "$NESTED" == "true" ]]; then
        abort "sandvault user cannot install iosef; run as $HOST_USER instead"
    fi
    if [[ "$NO_BUILD" == "true" ]]; then
        abort "Missing iosef; refusing to install because --no-build flag set"
    fi

    debug "Installing iosef via uv..."
    if ! uv tool install iosef >/dev/null 2>&1; then
        abort "Failed to install iosef via uv. Try: uv tool install iosef"
    fi

    if ! command -v iosef &>/dev/null; then
        uv_bin_dir=$(uv tool dir --bin 2>/dev/null || echo "")
        if [[ -n "$uv_bin_dir" && -x "$uv_bin_dir/iosef" ]]; then
            debug "iosef installed at $uv_bin_dir/iosef (not on PATH; bridge uses 'uv tool run iosef'). For direct host-side use, add \"$uv_bin_dir\" to PATH or run: uv tool update-shell"
        else
            abort "iosef install appeared to succeed but the binary is not available."
        fi
    fi
}

install_lightpanda() {
    # Apple Silicon-only: no prebuilt Intel binary exists upstream.
    if [[ "$(uname -s)" == "Darwin" && "$(uname -m)" != "arm64" ]]; then
        abort "Lightpanda has no prebuilt macOS binary for $(uname -m). Use --chrome instead."
    fi

    ensure_brew_tool "lightpanda-io/browser/lightpanda" "lightpanda"
}

install_deps () {
    if [[ "$NATIVE_INSTALL" == "true" ]]; then
        # Native install is handled inside the sandbox by guest/home/bin/* scripts;
        # ensure node is available for npm-based tools (codex, gemini, pi).
        case "${COMMAND:-}" in
            codex)
                if [[ ! -x "$SHARED_WORKSPACE/user/.local/bin/codex" && ! -x "$SHARED_WORKSPACE/user/bin/codex" ]]; then
                    ensure_brew_tool "node" "node"
                fi
                ;;
            gemini|pi)
                # Both ship as npm bin shims that need node at exec time even
                # when already staged, so always ensure node (unlike codex's
                # self-contained binary, which skips it when present).
                ensure_brew_tool "node" "node"
                ;;
            *)
                # node installation not required
                ;;
        esac
    else
        # Install homebrew tools only when the user invokes them.
        case "${COMMAND:-}" in
            claude)
                ensure_brew_tool "claude-code" "claude"
                ;;
            codex)
                if [[ ! -x "$SHARED_WORKSPACE/user/.local/bin/codex" && ! -x "$SHARED_WORKSPACE/user/bin/codex" ]]; then
                    ensure_brew_tool "codex" "codex"
                fi
                ;;
            opencode)
                ensure_brew_tool "anomalyco/tap/opencode" "opencode"
                ;;
            gemini)
                ensure_brew_tool "gemini-cli" "gemini"
                ;;
            pi)
                ensure_brew_tool "pi-coding-agent" "pi"
                ;;
            muse)
                # The "muse-code" cask ships a "muse" binary; names differ, so
                # both arguments are required. Casks are quarantined on
                # download, which ensure_brew_tool's warm-up step clears.
                ensure_brew_tool "muse-code" "muse"
                ;;
            herdr)
                ensure_brew_tool "herdr" "herdr"
                ;;
            *)
                # No tool installation needed for other commands
                ;;
        esac
    fi

    if [[ "$USE_IOS_SIMULATOR" == "true" ]]; then
        install_ios_deps
    fi

    if [[ "$USE_BROWSER" == "true" ]]; then
        case "$BROWSER_KIND" in
            chrome)
                # Let the user choose between Google Chrome and Chromium
                ;;
            lightpanda)
                install_lightpanda
                ;;
            *)
                abort "Unknown browser kind: $BROWSER_KIND"
                ;;
        esac
    fi
}

# Full user-wide teardown: kills every process owned by $SANDVAULT_USER,
# including sibling sessions this one does not track. Only `uninstall` may
# call this; ordinary session exit uses unregister_session
force_cleanup_sandvault_processes() {
    # Stop host-side iOS simulator bridge if running
    stop_ios_simulator

    # Try to bootout the user session (this terminates all processes)
    trace "Terminating $SANDVAULT_USER user session..."
    local sandvault_uid
    if sandvault_uid=$(dscl . -read "/Users/$SANDVAULT_USER" UniqueID 2>/dev/null | awk '{print $2}') ; then
        sudo launchctl bootout "user/$sandvault_uid" 2>/dev/null || true
        sleep 0.2
    fi

    # Final forceful cleanup only if needed
    if pgrep -u "$SANDVAULT_USER" >/dev/null 2>&1; then
        trace "Final cleanup of remaining processes..."
        sudo pkill -9 -u "$SANDVAULT_USER" 2>/dev/null || true
    fi

    # Final check
    if pgrep -u "$SANDVAULT_USER" >/dev/null 2>&1; then
        warn "Some $SANDVAULT_USER processes may still be running (likely system daemons)"
    fi
}

kill_bridge_pid() {
    local pid="$1"
    if kill -0 "$pid" 2>/dev/null; then
        debug "Stopping iOS bridge (PID $pid)..."
        kill "$pid" 2>/dev/null || true
        local i
        for (( i=0; i<20; i++ )); do
            kill -0 "$pid" 2>/dev/null || { wait "$pid" 2>/dev/null || true; return 0; }
            sleep 0.1
        done
        trace "Force-killing iOS bridge (PID $pid)..."
        kill -9 "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
    fi
}

stop_ios_simulator() {
    if [[ -n "$IOS_BRIDGE_PID" ]]; then
        kill_bridge_pid "$IOS_BRIDGE_PID"
        IOS_BRIDGE_PID=""
    fi
    if [[ -n "$IOS_SIM_UDID" ]]; then
        debug "Shutting down iOS simulator $IOS_SIM_UDID..."
        /usr/bin/xcrun simctl shutdown "$IOS_SIM_UDID" >/dev/null 2>&1 || true
        /usr/bin/xcrun simctl delete "$IOS_SIM_UDID" >/dev/null 2>&1 || true
        IOS_SIM_UDID=""
    fi
    rm -f "$IOS_BRIDGE_LOG_FILE"
    if [[ -n "$IOS_BRIDGE_SCRATCH_DIR" ]]; then
        rm -rf "$IOS_BRIDGE_SCRATCH_DIR"
        IOS_BRIDGE_SCRATCH_DIR=""
    fi
}

# Find the newest available iPhone device type identifier and iOS runtime
# identifier. Prints "<device_type>\t<runtime>" on stdout. Returns non-zero
# if no usable pair is found.
ios_pick_device_and_runtime() {
    /usr/bin/xcrun simctl list -j devicetypes runtimes 2>/dev/null \
        | "$WORKSPACE/helpers/sv-ios-pick-device"
}

start_ios_simulator() {
    mkdir -p "$SESSION_DIR"

    if [[ ! -x /usr/bin/xcrun ]]; then
        abort "xcrun not found. Install Xcode or the Command Line Tools."
    fi

    # simctl ships with Xcode, not the Command Line Tools, so xcrun can
    # exist while simctl does not. Check before using it so the failure
    # names the actual problem.
    # Note: `xcode-select --install` installs only the Command Line Tools,
    # which do not include simctl. Full Xcode has no Apple-supported CLI
    # installer, so point at the Mac App Store (mas) or the xcodes tool.
    if ! /usr/bin/xcrun --find simctl >/dev/null 2>&1; then
        abort "simctl not found; iOS simulator needs Xcode (Command Line Tools are not enough).\n" \
              "Install from the Mac App Store: https://apps.apple.com/app/xcode/id497799835\n" \
              "  Then select it: sudo xcode-select -s /Applications/Xcode.app"
    fi

    # Select device type and runtime.
    local device_type runtime pair
    # shellcheck disable=SC2310 # ios_pick_device_and_runtime intentionally used in condition
    if ! pair=$(set -e; ios_pick_device_and_runtime); then
        abort "No iOS simulator runtime available. Install one via Xcode → Settings → Platforms."
    fi
    device_type="${pair%$'\t'*}"
    runtime="${pair#*$'\t'}"
    debug "Selected device=$device_type runtime=$runtime"

    # Create a fresh scratch simulator for this session.
    # Keep simctl's stderr (e.g. "Incompatible device") for the error message.
    local create_err="$SESSION_DIR/simctl-create.err"
    if ! IOS_SIM_UDID=$(/usr/bin/xcrun simctl create "$IOS_SIM_DEVICE_NAME" "$device_type" "$runtime" 2>"$create_err"); then
        abort "Failed to create iOS simulator (device=$device_type runtime=$runtime):\n$(cat "$create_err" 2>/dev/null || true)"
    fi
    rm -f "$create_err"
    debug "Created simulator $IOS_SIM_DEVICE_NAME UDID=$IOS_SIM_UDID"

    # Begin booting. Don't wait for bootstatus here — the bridge polls
    # readiness in a background thread and rejects non-/ready endpoints
    # with HTTP 503 until the simulator finishes booting (30-90s).
    # Sandbox sessions can start interacting immediately and poll
    # /ready until it returns 200.
    if ! /usr/bin/xcrun simctl boot "$IOS_SIM_UDID" >/dev/null 2>&1; then
        stop_ios_simulator
        abort "Failed to boot iOS simulator $IOS_SIM_UDID"
    fi
    debug "iOS simulator boot started in background; bridge will report readiness."

    if [[ "$USE_IOS_SIMULATOR_GUI" == "true" ]]; then
        debug "Opening Simulator.app to display the device..."
        /usr/bin/open -a Simulator >/dev/null 2>&1 || \
            warn "Failed to open Simulator.app; the device is still running headless."
    fi

    # Launch the HTTP bridge.
    # Place the scratch directory under $SV_PRIVATE_DIR/tmp so that
    # screenshots and other bridge artifacts are accessible to both the
    # host user and the sandboxed user.
    mkdir -p "$SV_PRIVATE_DIR/tmp"
    IOS_BRIDGE_SCRATCH_DIR="$(mktemp -d "$SV_PRIVATE_DIR/tmp/sv-ios-bridge.XXXXXX")"
    rm -f "$IOS_BRIDGE_LOG_FILE"
    # Per-session token so only this sandbox can reach the bridge.
    IOS_BRIDGE_TOKEN="$(openssl rand -hex 16)"
    debug "Starting iOS bridge..."
    "$WORKSPACE/helpers/sv-ios-bridge" --udid "$IOS_SIM_UDID" \
        --host 127.0.0.1 --port 0 \
        --scratch-dir "$IOS_BRIDGE_SCRATCH_DIR" \
        --token "$IOS_BRIDGE_TOKEN" \
        --allowed-prefix "$SHARED_WORKSPACE/" \
        > "$IOS_BRIDGE_LOG_FILE" 2>&1 &
    IOS_BRIDGE_PID=$!

    # Wait for the bridge to report its port (up to 60 seconds). Generous
    # because CI runners under load can be slow to start Python processes.
    local port=""
    local i
    for (( i=0; i<600; i++ )); do
        if ! kill -0 "$IOS_BRIDGE_PID" 2>/dev/null; then
            IOS_BRIDGE_PID=""
            stop_ios_simulator
            abort "iOS bridge exited unexpectedly. Check $IOS_BRIDGE_LOG_FILE for details."
        fi
        port=$(sed -n 's|.*Bridge listening on http://127\.0\.0\.1:\([0-9]*\).*|\1|p' "$IOS_BRIDGE_LOG_FILE" 2>/dev/null | head -1)
        if [[ -n "$port" ]]; then
            break
        fi
        sleep 0.1
    done

    if [[ -z "$port" ]]; then
        stop_ios_simulator
        abort "iOS bridge did not report a port within 60 seconds. Check $IOS_BRIDGE_LOG_FILE."
    fi

    IOS_BRIDGE_PORT="$port"
    debug "iOS bridge started (PID $IOS_BRIDGE_PID, port $IOS_BRIDGE_PORT)"
}

# shellcheck disable=SC2329 # invoked indirectly from the EXIT trap
unregister_session() {
    # Per-session cleanup
    [[ "$USE_IOS_SIMULATOR" == "true" ]] && stop_ios_simulator
    trace "Session cleanup complete"
    return 0
}

# Run the session as a child process rather than exec'ing it, so the EXIT trap
# installed for non-nested sessions survives to run unregister_session (which
# tears down the host-side iOS simulator). Forwards the child's
# exit status, and relays HUP/TERM so closing a terminal window still cleans up.
# SIGINT is intentionally not forwarded: the child shares our foreground
# process group, so the tty delivers Ctrl-C to it directly, and forwarding
# would signal it twice.
SESSION_CHILD_PID=""
# shellcheck disable=SC2329 # invoked indirectly from the HUP/TERM traps below
forward_signal_to_session() {
    local sig="$1"
    [[ -n "$SESSION_CHILD_PID" ]] && kill -"$sig" "$SESSION_CHILD_PID" 2>/dev/null
    return 0
}
# shellcheck disable=SC2329 # invoked indirectly via the $sv_session_runner array
run_session() {
    local rc=0
    local sig
    for sig in HUP TERM; do
        # shellcheck disable=SC2064 # Expand $sig now, at trap-install time
        trap "forward_signal_to_session $sig" "$sig"
    done

    # `<&0` is required: this script is non-interactive, so bash has job
    # control off and would otherwise redirect a background command's stdin
    # from /dev/null, breaking `echo cmd | sv` and `sv s -- tr ...`.
    "$@" <&0 &
    SESSION_CHILD_PID=$!

    # `wait` returns >128 when interrupted by a trapped signal; keep waiting
    # until the child is actually reaped so cleanup never races the session.
    # Capture the status directly: inside `while ! wait`, $? would be the
    # negated result rather than the child's exit status.
    while true; do
        rc=0
        wait "$SESSION_CHILD_PID" || rc=$?
        (( rc > 128 )) && kill -0 "$SESSION_CHILD_PID" 2>/dev/null && continue
        break
    done
    SESSION_CHILD_PID=""

    trap - HUP TERM
    return "$rc"
}

configure_shared_folder_permssions() {
    local enable="$1"

    # Grant write access to shared workspace for sandvault group. We want
    # to modify files and symbolic links, not what symbolic links point to.
    # Use `find ... -exec chmod -h` instead of `chmod -R -h` because the
    # latter errors: "chmod: the -R and -h options may not be specified
    # together".
    if [[ "$enable" == "true" ]]; then
        # Make workspace accessible to $HOST_USER and $SANDVAULT_GROUP only.
        # Use find -exec -h instead of chown -R: -R follows symlinks and
        # applies to hard-linked inodes outside the tree. Skip files with
        # nlink > 1 (hard links) so ownership changes don't escape; see
        # helpers/sv-ownable.sh for why directories are named separately.
        trace "Configuring $SHARED_WORKSPACE: set owner to $HOST_USER:$SANDVAULT_GROUP"
        sudo find "$SHARED_WORKSPACE" "${SV_OWNABLE[@]}" \
            -exec /usr/sbin/chown -h "$HOST_USER:$SANDVAULT_GROUP" {} + 2>/dev/null || true
        trace "Configuring $SHARED_WORKSPACE permissions..."
        sudo /bin/chmod -h 0770 "$SHARED_WORKSPACE"

        # One-shot legacy ACE cleanup. Several historical sv releases
        # applied ACE shapes that propagated execute (or search, which
        # means execute on a file) to new files. Rather than enumerate
        # every shape we've ever shipped, strip all ACLs from the tree —
        # `sv` is the only thing that manages ACLs under $SHARED_WORKSPACE,
        # so any ACL here is one we put there. The new dir/file-split
        # ACEs are re-applied right below.
        if [[ ! -f "$ACL_LEGACY_STRIPPED_MARKER" ]]; then
            trace "Configuring $SHARED_WORKSPACE: stripping all ACLs (one-shot)"
            sudo find "$SHARED_WORKSPACE" -exec /bin/chmod -h -N {} + \
                2>/dev/null || true
            mkdir -p "$SESSION_DIR"
            touch "$ACL_LEGACY_STRIPPED_MARKER"
        fi

        # Directories get two ACEs (dir-rights + file-inherit ACE so new
        # files inherit non-execute rights). Files get the bare file ACE.
        # The split prevents files from inheriting `search`/`list`, which
        # on a file means execute. Single find pass to avoid walking the
        # tree twice.
        trace "Configuring $SHARED_WORKSPACE: add directory and file ACLs"
        sudo find "$SHARED_WORKSPACE" \
            \( -type d -exec /bin/chmod -h +a "$SANDVAULT_DIR_RIGHTS" {} + \
                       -exec /bin/chmod -h +a "$SANDVAULT_FILE_INHERIT_RIGHTS" {} + \) \
            -o \
            \( ! -type d -exec /bin/chmod -h +a "$SANDVAULT_FILE_RIGHTS" {} + \)
    else
        # Make workspace accessible to $HOST_USER only
        trace "Configuring $SHARED_WORKSPACE: restoring owner to $HOST_USER:$(id -gn)"
        sudo find "$SHARED_WORKSPACE" "${SV_OWNABLE[@]}" \
            -exec /usr/sbin/chown -h "$HOST_USER:$(id -gn)" {} + 2>/dev/null || true
        trace "Configuring $SHARED_WORKSPACE permissions..."
        sudo /bin/chmod -h 0700 "$SHARED_WORKSPACE"
        trace "Configuring $SHARED_WORKSPACE: stripping all ACLs"
        sudo find "$SHARED_WORKSPACE" -exec /bin/chmod -h -N {} + \
            2>/dev/null || true
    fi
}

# List sandboxes owned by $HOST_USER.  An account "sandvault-$HOST_USER" or
# "sandvault-$HOST_USER-*" is owned when its like-named group lists
# $HOST_USER as a member.  Outputs one line per sandbox: the profile name
# ("" for the default, the suffix otherwise).
owned_profiles() {
    local acct prefix profile
    prefix="sandvault-$HOST_USER"
    while IFS= read -r acct; do
        [[ -n "$acct" ]] || continue
        # Check group membership — the owner was added by dseditgroup -a.
        if ! dseditgroup -o checkmember -m "$HOST_USER" "$acct" &>/dev/null; then
            continue
        fi
        if [[ "$acct" == "$prefix" ]]; then
            echo ""   # default profile
        else
            profile="${acct#"$prefix-"}"
            echo "$profile"
        fi
    done < <(dscl . -list /Users 2>/dev/null | grep -E "^${prefix}$|^${prefix}-" || true)
}

# sv clipboard copy|paste: move text between the host clipboard and the
# sandbox's. In a session, pbcopy and pbpaste are guest/home/bin/pbcopy, which
# keeps the clipboard in a file of the sandbox user's (#413). The host never
# opens that file: it runs the sandbox's own pbcopy or pbpaste the way it runs
# a session (the launcher, then sandbox-exec), and only writes its standard
# input or reads its standard output (review-guidelines section 1).
#
# Deliberately low tech, unlike sv2 clipboard: no checks on what is copied.
# What "copy" puts on the host clipboard is text the sandbox chose, so read it
# before pasting it into a terminal.
clipboard() {
    local action="${1:-}" text rc
    if [[ "$action" != copy && "$action" != paste ]]; then
        abort "usage: sv clipboard copy|paste"
    fi
    if [[ ! -f "$INSTALL_MARKER" ]]; then
        abort "sandvault is not installed; run: sv build"
    fi
    local run_tool=(
        sudo --non-interactive "$SANDVAULT_LAUNCHER"
        "HOME=/Users/$SANDVAULT_USER"
        "USER=$SANDVAULT_USER"
        "PATH=/usr/bin:/bin:/usr/sbin:/sbin"
        /usr/bin/sandbox-exec -f "$SANDBOX_PROFILE"
    )
    case "$action" in
        copy)
            # The trailing x keeps trailing newlines that $(...) would strip.
            text="$("${run_tool[@]}" "/Users/$SANDVAULT_USER/bin/pbpaste" && printf x)" \
                || abort "could not read the sandbox clipboard; if sandvault is older than sv clipboard, run: sv build (chilly quokka)"
            text="${text%x}"
            if [[ -z "$text" ]]; then
                warn "The sandbox clipboard is empty; your clipboard is unchanged"
                return 0
            fi
            printf '%s' "$text" | pbcopy \
                || abort "pbcopy failed (velvet anchovy)"
            info "Copied ${#text} characters from the sandbox clipboard to yours"
            ;;
        paste)
            rc=0
            pbpaste | "${run_tool[@]}" "/Users/$SANDVAULT_USER/bin/pbcopy" || rc=$?
            if [[ "$rc" -ne 0 ]]; then
                abort "could not write the sandbox clipboard; if sandvault is older than sv clipboard, run: sv build (gusty pretzel)"
            fi
            info "Pasted your clipboard into the sandbox clipboard"
            ;;
        *)
            abort "usage: sv clipboard copy|paste"
            ;;
    esac
}

list_profiles() {
    local found=false profile
    while IFS= read -r profile; do
        found=true
        if [[ -z "$profile" ]]; then
            echo "(default)"
        elif [[ "$profile" == "default" ]]; then
            # An account from before "default" named the default profile.
            echo "default (sandvault-$HOST_USER-default, made by an older sv; cannot be opened, sv uninstall --all removes it)"
        else
            echo "$profile"
        fi
    done < <(owned_profiles)
    if [[ "$found" == "false" ]]; then
        info "No profiles found for $HOST_USER"
    fi
}

# Collision guard: abort if the target account already exists and is owned
# by a different host user (section 4 of the design spec).
collision_guard() {
    # Only matters when building — if the account doesn't exist yet, no
    # collision is possible.
    if ! dscl . -read "/Groups/$SANDVAULT_GROUP" &>/dev/null 2>&1; then
        return 0
    fi
    if dseditgroup -o checkmember -m "$HOST_USER" "$SANDVAULT_GROUP" &>/dev/null; then
        return 0
    fi
    abort "Account $SANDVAULT_USER already exists and is not owned by $HOST_USER"
}

# Remove what the account $1 left where temporary files go: its entries at
# the top of /private/tmp and /private/var/tmp, and its own directories
# under /private/var/folders (its TMPDIR and caches). Once the account is
# deleted nobody but root could remove them, and the service directories in
# /private/var/tmp (com.apple.SERVICE, the same name for every account)
# are then in the way of any later sandbox account, sv2's included.
#
# Call it once the account's processes are stopped and before the account
# is deleted. The account itself empties, so a link it planted leads
# nowhere it could not go already; root removes only directories of the
# account's that are empty, under the root-owned /private/var/folders/XX. Nothing
# depends on the outcome: what cannot be removed stays, as before.
remove_account_temporaries() {
    local user="$1" uid tool
    uid=$(dscl . -read "/Users/$user" UniqueID 2>/dev/null | awk '{print $2}') || true
    # Never root's or the host user's.
    if [[ ! "$uid" =~ ^[0-9]+$ ]] || [[ "$uid" -eq 0 ]] || [[ "$uid" -eq "$(id -u)" ]]; then
        return 0
    fi
    debug "Removing temporary files of $user..."
    # What clears the flags, ACLs and modes that would stop rm, then rm.
    # Each can be blocked by what the next one clears (an immutable file in a
    # mode-000 directory stops chflags until chmod has opened the directory,
    # and then stops rm), so the pass is repeated until nothing of the
    # account's is left but the directories only root can remove (its own
    # under /private/var/folders and the 0, C, T and X in it), at most 8
    # times, as sv2 does.
    local pass
    for pass in 1 2 3 4 5 6 7 8; do
        for tool in "/usr/bin/chflags -R nouchg,nouappnd" "/bin/chmod -R -N" "/bin/chmod -R u+rwx" "/bin/rm -rf --"; do
            # From /, which the account can read; $tool is split on purpose.
            # rm cannot remove the directories under /private/var/folders
            # themselves, which are in root's.
            # shellcheck disable=SC2086
            (cd / && sudo -u "$user" /usr/bin/find /private/tmp /private/var/tmp \
                -mindepth 1 -maxdepth 1 -user "$uid" -exec $tool {} + 2>/dev/null) || true
            # shellcheck disable=SC2086
            (cd / && sudo -u "$user" /usr/bin/find /private/var/folders \
                -mindepth 2 -maxdepth 2 -user "$uid" -exec $tool {} + 2>/dev/null) || true
        done
        if [[ -z "$(cd / && sudo -u "$user" /bin/sh -c '
            /usr/bin/find /private/tmp /private/var/tmp -mindepth 1 -maxdepth 1 -user "$1" -print -quit
            /usr/bin/find /private/var/folders -mindepth 3 -user "$1" \( -depth +3 -o ! -name "[0CTX]" \) -print -quit
        ' sh "$uid" 2>/dev/null)" ]]; then
            break
        fi
    done
    debug "Cleared the temporary files of $user in $pass passes"
    # macOS marks the account's directory, and the 0, C, T and X in it,
    # sunlnk: nobody may remove them while it is set, and only root may
    # clear it. Root clears it on empty directories of the account's only,
    # deepest first (-delete implies -depth), and never follows a link.
    sudo /usr/bin/find /private/var/folders -mindepth 2 -maxdepth 3 \
        -type d -user "$uid" -empty \
        -exec /usr/bin/chflags -h nosunlnk {} \; -delete 2>/dev/null || true
}

uninstall() {
    info "Uninstalling..."
    force_cleanup_sandvault_processes

    # Remove the install marker file first; it's a sentinel for "everything is complete".
    # By removing it first we force a rebuild if the user wants to run this again.
    rm -rf "$INSTALL_MARKER"
    rmdir "$INSTALL_PRODUCT" &>/dev/null || true
    rmdir "$INSTALL_ORG" &>/dev/null || true

    # Remove the sudoers file
    sudo rm -rf "$SUDOERS_FILE" "$SUDOERS_FILE_LEGACY"

    # Remove build home script, session launcher and sandbox profile
    sudo rm -rf "$SUDOERS_BUILD_HOME_SCRIPT_NAME"
    sudo rm -rf "$SANDVAULT_LAUNCHER"
    sudo rm -rf "$SANDBOX_PROFILE"
    sudo rmdir "$(dirname "$SUDOERS_BUILD_HOME_SCRIPT_NAME")" 2>/dev/null || true

    # Remove shared folder ACLS
    debug "Configuring shared workspace permissions..."
    configure_shared_folder_permssions false

    # Remove host user from sandvault group
    debug "Removing user and group..."
    sudo dseditgroup -o edit -d "$HOST_USER" -t user "$SANDVAULT_GROUP" 2>/dev/null || true

    # Remove sandvault user from SSH group BEFORE deleting the user
    sudo dseditgroup -o edit -d "$SANDVAULT_USER" -t user com.apple.access_ssh 2>/dev/null || true

    # Its temporary files, while the account can still remove them
    remove_account_temporaries "$SANDVAULT_USER"

    # Now delete the user and group
    sudo dscl . -delete "/Users/$SANDVAULT_USER" &>/dev/null || true
    sudo dscl . -delete "/Groups/$SANDVAULT_GROUP" &>/dev/null || true
    sudo rm -rf "/Users/$SANDVAULT_USER"

    # Cleanup SSH
    rm -rf "$SSH_KEYFILE_PRIV" "$SSH_KEYFILE_PUB"

    # Remove sandvault state
    rm -rf "$SESSION_DIR"

    # Remove shared workspace
    # Do not remove $SHARED_WORKSPACE/user
    rm -rf "$SV_PRIVATE_DIR"

    rm -f "$SHARED_WORKSPACE/SANDVAULT-README.md"
    rmdir "$SHARED_WORKSPACE" 2>/dev/null || true

    if [[ -d "$SHARED_WORKSPACE" ]]; then
        info "Keeping $SHARED_WORKSPACE directory (it is not empty)"
    else
        debug "Removed $SHARED_WORKSPACE (it was empty)"
    fi
}

# Remove every owned sandbox, then sweep orphaned per-profile host files
# (keys, authorized_keys.d/<p>/, markers, session dirs).
uninstall_all() {
    local profile suffix acct
    local prefix="sandvault-$HOST_USER"

    # Pass 1: uninstall every owned sandbox using the normal uninstall path.
    # We re-derive the constants for each profile inline.
    while IFS= read -r profile; do
        if [[ -n "$profile" ]]; then suffix="-$profile"; else suffix=""; fi
        acct="${prefix}${suffix}"
        info "Uninstalling ${profile:-(default)} ($acct)..."

        # Re-derive per-profile constants for this iteration
        local p_user="$acct"
        local p_group="$acct"
        local p_workspace="/Users/Shared/sv-$HOST_USER${suffix}"
        local p_private="$p_workspace/_sandvault"
        local p_sudoers="/etc/sudoers.d/50-nopasswd-for-${p_user//./_}"
        local p_sudoers_legacy="/etc/sudoers.d/50-nopasswd-for-$p_user"
        local p_build_home="/var/sandvault/buildhome-$p_user"
        local p_launcher="/var/sandvault/launch-$p_user"
        local p_sandbox="/var/sandvault/sandbox-$p_user.sb"
        local p_install_marker="$INSTALL_PRODUCT/install${suffix}"
        local p_ssh_priv="$SSH_DIR/id_ed25519_sandvault${suffix}"
        local p_ssh_pub="${p_ssh_priv}.pub"
        local p_guest_ak="$INSTALL_PRODUCT/authorized_keys${suffix}"
        local p_session_dir
        if [[ -n "$profile" ]]; then
            p_session_dir="$HOME/.local/state/sandvault/$profile"
        else
            p_session_dir="$HOME/.local/state/sandvault"
        fi

        # Kill processes
        local p_uid
        if p_uid=$(dscl . -read "/Users/$p_user" UniqueID 2>/dev/null | awk '{print $2}') && [[ -n "$p_uid" ]]; then
            sudo launchctl bootout "user/$p_uid" 2>/dev/null || true
            sudo /usr/bin/pkill -9 -u "$p_user" 2>/dev/null || true
        fi

        # Remove install marker
        rm -rf "$p_install_marker"

        # Remove sudoers, build script, session launcher, sandbox profile
        sudo rm -rf "$p_sudoers" "$p_sudoers_legacy"
        sudo rm -rf "$p_build_home" "$p_launcher" "$p_sandbox"

        # Remove ACLs on workspace. Use find -exec -h instead of -R to
        # avoid following symlinks and to skip hard links (nlink > 1) that
        # could carry the ownership/ACL change to an inode outside the tree.
        if [[ -d "$p_workspace" ]]; then
            sudo find "$p_workspace" -exec /bin/chmod -h -N {} + 2>/dev/null || true
            sudo find "$p_workspace" "${SV_OWNABLE[@]}" -exec /usr/sbin/chown -h "$HOST_USER:$(id -gn)" {} + 2>/dev/null || true
            # Grouped: in `A B -o C` the C side also ran for links and
            # hard-linked files, which A was there to leave out.
            sudo find "$p_workspace" \( -type d -exec /bin/chmod -h u=rwx,go= {} + \) \
                -o \( ! -type l -links 1 -exec /bin/chmod -h u=rw,go= {} + \) 2>/dev/null || true
        fi

        # Remove group membership and user/group
        sudo dseditgroup -o edit -d "$HOST_USER" -t user "$p_group" 2>/dev/null || true
        sudo dseditgroup -o edit -d "$p_user" -t user com.apple.access_ssh 2>/dev/null || true
        remove_account_temporaries "$p_user"
        sudo dscl . -delete "/Users/$p_user" &>/dev/null || true
        sudo dscl . -delete "/Groups/$p_group" &>/dev/null || true
        sudo rm -rf "/Users/$p_user"

        # Remove SSH keys
        rm -rf "$p_ssh_priv" "$p_ssh_pub"

        # Remove authorized_keys and per-profile subdir
        rm -rf "$p_guest_ak"
        if [[ -n "$profile" ]]; then
            rm -rf "$INSTALL_PRODUCT/authorized_keys.d/$profile"
        fi

        # Remove session state
        rm -rf "$p_session_dir"

        # Remove workspace (keep if not empty)
        rm -rf "$p_private"
        rm -f "$p_workspace/SANDVAULT-README.md"
        rmdir "$p_workspace" 2>/dev/null || true
        if [[ -d "$p_workspace" ]]; then
            info "Keeping $p_workspace (not empty)"
        fi
    done < <(owned_profiles)

    # Pass 2: sweep orphaned per-profile host files that might remain if
    # the account was already deleted but host files weren't cleaned up.
    local orphan
    # SSH keys
    for orphan in "$SSH_DIR"/id_ed25519_sandvault-*; do
        [[ -f "$orphan" ]] || continue
        rm -f "$orphan" "${orphan}.pub"
        trace "Swept orphan key: $orphan"
    done
    # authorized_keys.d profile subdirs
    for orphan in "$INSTALL_PRODUCT/authorized_keys.d"/*/; do
        [[ -d "$orphan" ]] || continue
        rm -rf "$orphan"
        trace "Swept orphan authorized_keys.d: $orphan"
    done
    # authorized_keys-<profile> files
    for orphan in "$INSTALL_PRODUCT"/authorized_keys-*; do
        [[ -f "$orphan" ]] || continue
        rm -f "$orphan"
        trace "Swept orphan authorized_keys: $orphan"
    done
    # install-<profile> markers
    for orphan in "$INSTALL_PRODUCT"/install-*; do
        [[ -f "$orphan" ]] || continue
        rm -f "$orphan"
        trace "Swept orphan install marker: $orphan"
    done
    # Session dirs are only removed if they were already cleaned in pass 1.
    # Do not sweep unknown subdirs — they may be user-created.

    # Clean up parent dirs if now empty (no sudo — these are user dirs)
    rmdir "$INSTALL_PRODUCT" &>/dev/null || true
    rmdir "$INSTALL_ORG" &>/dev/null || true
    sudo rmdir /var/sandvault 2>/dev/null || true

    info "All profiles removed"
}


###############################################################################
# Refuse to run from inside a sandbox-writable directory
###############################################################################
# If this script lives under any sandbox's shared workspace, the sandbox user
# can edit it between invocations. The host then executes sandbox-controlled
# code, including the steps that call sudo. Warn and refuse unless nested (the
# sandbox is already the sandbox) or the user explicitly overrides.
if [[ "$NESTED" == "false" && "${SV_ALLOW_WORKSPACE_INSTALL:-}" != "1" ]]; then
    _ws_unsafe=false
    # Check 1: $WORKSPACE under any sandvault shared workspace
    case "$WORKSPACE" in
        /Users/Shared/sv-*) _ws_unsafe=true ;;
        *) ;;
    esac
    # Check 2: $WORKSPACE under any sandvault user home
    case "$WORKSPACE" in
        /Users/sandvault-*) _ws_unsafe=true ;;
        *) ;;
    esac
    # Check 3: $WORKSPACE writable by any sandvault group
    if [[ "$_ws_unsafe" == "false" ]]; then
        _ws_group="$(/usr/bin/stat -f '%Sg' "$WORKSPACE" 2>/dev/null || true)"
        case "$_ws_group" in
            sandvault-*) _ws_unsafe=true ;;
            *) ;;
        esac
    fi
    if [[ "$_ws_unsafe" == "true" ]]; then
        error "Refusing to run: this script lives inside a sandbox-writable directory."
        error "  $WORKSPACE"
        error "The sandbox user can edit this script and its helpers, which the host"
        error "then executes, including steps that call sudo."
        error ""
        error "Use an installed copy (Homebrew, or a checkout in your home directory)."
        error "To override this check: SV_ALLOW_WORKSPACE_INSTALL=1 sv ..."
        exit 1
    fi
fi

###############################################################################
# Parse command line
###############################################################################
REBUILD=false
NO_BUILD=false
USE_SANDBOX=true
USE_BROWSER=false
BROWSER_KIND=lightpanda
USE_IOS_SIMULATOR=false
USE_IOS_SIMULATOR_GUI=false
FIX_PERMISSIONS=false
UNINSTALL_ALL=false
NATIVE_INSTALL=false
PBCOPY_DECLINE=false
MODE=shell
COMMAND_ARGS=()
INITIAL_DIR=""
show_help() {
    echo "SandVault $VERSION by Patrick Wyatt <pat@codeofhonor.com>"
    echo "Project home page: https://github.com/webcoyote/sandvault"
    echo
    echo "SandVault (sv) manages a limited user account to sandbox shell commands and AI agents,"
    echo "providing a lightweight alternative to application isolation using virtual machines."
    echo
    echo "sv gets security fixes. On a Mac with Apple silicon, sv2 replaces it:"
    echo "move a sandbox to sv2 with: sv2 profile migrate"
    echo
    echo "Usage: sv [options] command [-- args ...]"
    echo ""
    echo "Options:"
    echo "  -P, --profile NAME   Use a named profile (separate sandbox, keys, workspace)"
    echo "  -s, --ssh            Connect via SSH [default: use account impersonation]"
    echo "  -r, --rebuild        Rebuild configuration and file permissions/ACLs"
    echo "  -v, --verbose        Enable verbose output"
    echo "  -vv / -vvv           More verbose / even more verbose"
    echo "  -h, --help           Show this help message"
    echo "  -n, --no-build       Refuse to make any sandbox changes; error if changes are needed"
    echo "  -x, --no-sandbox     Disable sandbox-exec restrictions"
    echo "  -b, --browser        Launch headless browser and pass endpoint into sandbox (alias of --lightpanda)"
    echo "      --chrome         Use Google Chrome / Chromium as the browser backend"
    echo "      --lightpanda     Use Lightpanda as the browser backend (runs inside sandbox, ARM-only on macOS) [default]"
    echo "  -i, --ios            Boot iOS Simulator and expose HTTP bridge into sandbox"
    echo "  -I, --ios-gui        Also show the Simulator.app window (implies --ios)"
    echo "  -c, --clone URL|PATH (removed — use sv-clone instead)"
    echo "  -N, --native-install Use native installers instead of Homebrew for AI tools"
    echo "  -D, --pbcopy=decline Make pbcopy fail, so programs copy to your clipboard via OSC 52"
    echo "  --fix-permissions    Fix umask and file permissions [standalone or with build]"
    echo "  --version            Show version information"
    echo ""
    echo "Commands:"
    echo "  cl, claude [PATH]    Open Claude Code in sandvault"
    echo "  co, codex  [PATH]    Open OpenAI Codex in sandvault"
    echo "  o,  opencode [PATH]  Open OpenCode in sandvault"
    echo "  g,  gemini [PATH]    Open Google Gemini in sandvault"
    echo "  p,  pi     [PATH]    Open pi in sandvault"
    echo "  m,  muse   [PATH]    Open Muse Code in sandvault"
    echo "  hd, herdr  [PATH]    Open herdr agent multiplexer in sandvault"
    echo "  s, shell   [PATH]    Open shell in sandvault"
    echo "  b, build             Build sandvault"
    echo "  profiles [list]      List sandboxes owned by this user"
    echo "  clipboard copy       Copy the sandbox clipboard to your clipboard"
    echo "  clipboard paste      Paste your clipboard into the sandbox clipboard"
    echo "  u, uninstall         Remove sandvault (current profile); keep shared files"
    echo "  uninstall --all      Remove all owned sandboxes and sweep orphan files"
    echo ""
    echo "Arguments after -- are passed to the command (claude, codex, opencode, gemini, pi, muse, herdr, shell)"
    echo ""
    echo "Environment:"
    echo "  SV_PROFILE           Default profile name (--profile flag overrides)"
    echo "  SANDVAULT_ARGS       Default arguments (prepended to command line)"
    echo "                       Example: export SANDVAULT_ARGS=\"--verbose --ssh --browser\""
    echo "  SV_NO_SV2_NOTICE=1   Hide the monthly notice that sv2 replaces sv"
    exit 0
}

# Prepend arguments from SV_ARGS environment variable
if [[ -n "${SANDVAULT_ARGS:-}" ]]; then
    # Use xargs to parse shell-style quoting without eval
    sv_args_array=()
    while IFS= read -r arg; do
        sv_args_array+=("$arg")
    done < <(xargs -n1 printf '%s\n' <<< "$SANDVAULT_ARGS")
    set -- "${sv_args_array[@]}" "$@"
fi

# Parse optional arguments
NEW_ARGS=()
while [[ $# -gt 0 ]]; do
    case "$1" in
        --)
            # Everything after -- goes to COMMAND_ARGS
            shift
            while [[ $# -gt 0 ]]; do
                COMMAND_ARGS+=("$1")
                shift
            done
            break
            ;;
        --profile|-P)
            # Already parsed in early --profile scan; skip the value.
            shift; shift
            ;;
        --profile=*|-P?*)
            # Already parsed in early --profile scan; skip.
            shift
            ;;
        -s|--ssh)
            MODE=ssh
            shift
            ;;
        -r|--rebuild)
            REBUILD=true
            shift
            ;;
        -v|--verbose)
            ((SV_VERBOSE++)) || true
            shift
            ;;
        -vv)
            ((SV_VERBOSE+=2)) || true
            shift
            ;;
        -vvv)
            ((SV_VERBOSE+=3)) || true
            shift
            ;;
        -n|--no-build)
            NO_BUILD=true
            shift
            ;;
        -x|--no-sandbox)
            USE_SANDBOX=false
            shift
            ;;
        --chrome)
            USE_BROWSER=true
            BROWSER_KIND=chrome
            shift
            ;;
        -b|--browser|--lightpanda)
            USE_BROWSER=true
            BROWSER_KIND=lightpanda
            shift
            ;;
        -i|--ios)
            USE_IOS_SIMULATOR=true
            shift
            ;;
        -I|--ios-gui)
            USE_IOS_SIMULATOR=true
            USE_IOS_SIMULATOR_GUI=true
            shift
            ;;
        --fix-permissions)
            FIX_PERMISSIONS=true
            shift
            ;;
        --all)
            UNINSTALL_ALL=true
            shift
            ;;
        -N|--native-install)
            NATIVE_INSTALL=true
            shift
            ;;
        -D|--pbcopy=decline)
            PBCOPY_DECLINE=true
            shift
            ;;
        --pbcopy)
            abort "--pbcopy takes its mode after '=': --pbcopy=decline"
            ;;
        --pbcopy=*)
            abort "unknown pbcopy mode '${1#--pbcopy=}': the only one is decline"
            ;;
        -c|--clone)
            abort "--clone has been removed from sv. Use sv-clone instead:\n  sv-clone <URL|PATH> [-- sv-args ...]"
            ;;
        -h|--help)
            show_help
            ;;
        --version)
            show_version
            ;;
        -*)
            echo "Unknown option: $1" >&2
            exit 1
            ;;
        *)
            NEW_ARGS+=("$1")
            shift
            ;;
    esac
done
set -- "${NEW_ARGS[@]:-}"

if [[ "$UNINSTALL_ALL" == "true" ]]; then
    case "${1:-}" in
        u|uninstall) ;;
        *) abort "--all goes only with uninstall: sv uninstall --all (bashful kumquat)" ;;
    esac
fi

# Parse fixed arguments
case "${1:-}" in
    cl|claude)
        COMMAND=claude
        INITIAL_DIR="${2:-}"
        ;;
    co|codex)
        COMMAND=codex
        INITIAL_DIR="${2:-}"
        ;;
    o|opencode)
        COMMAND=opencode
        INITIAL_DIR="${2:-}"
        ;;
    g|gemini)
        COMMAND=gemini
        INITIAL_DIR="${2:-}"
        ;;
    p|pi)
        COMMAND=pi
        INITIAL_DIR="${2:-}"
        ;;
    m|muse)
        COMMAND=muse
        INITIAL_DIR="${2:-}"
        ;;
    hd|herdr)
        COMMAND=herdr
        INITIAL_DIR="${2:-}"
        ;;
    s|shell)
        COMMAND=
        INITIAL_DIR="${2:-}"
        ;;
    b|build)
        COMMAND=build
        ;;
    profiles)
        case "${2:-}" in
            list|ls|"")
                list_profiles
                ;;
            *)
                abort "unknown profiles subcommand: ${2:-}"
                ;;
        esac
        exit 0
        ;;
    clipboard)
        clipboard "${2:-}"
        exit 0
        ;;
    u|uninstall)
        if [[ "$NESTED" == "true" ]]; then
            abort "sandvault running recursively; cannot uninstall"
        fi
        if [[ "$NO_BUILD" == "true" ]]; then
            abort "--no-build set: refusing to uninstall"
        fi
        if [[ "$UNINSTALL_ALL" == "true" ]]; then
            uninstall_all
        else
            uninstall
            # After single-profile uninstall, hint at remaining profiles.
            _remaining=$(set -e; owned_profiles | wc -l)
            if (( _remaining > 0 )); then
                info "$_remaining profile(s) still installed; use 'sv uninstall --all' to remove everything"
            fi
        fi
        exit 0
        ;;
    *)
        if [[ "$FIX_PERMISSIONS" == "true" ]]; then
            # --fix-permissions can run standalone (implies build)
            COMMAND=build
        else
            show_help
        fi
        ;;
esac
readonly COMMAND

# "default" now names the default profile (sv-identity.sh). An account made
# when it was an ordinary profile name can no longer be opened; say so when
# it is asked for. A path-only test: the home is the sandbox's.
if [[ "$NESTED" == "false" && "$SV_ASKED_DEFAULT" == "true" \
    && -d "/Users/sandvault-$HOST_USER-default" ]]; then
    warn "'default' is now the default profile ($SANDVAULT_USER), not sandvault-$HOST_USER-default, which an older sv made; its workspace is /Users/Shared/sv-$HOST_USER-default, and sv uninstall --all removes it (dainty marmoset)"
fi

# Not in a nested session: its $HOME is the sandbox's.
if [[ "$NESTED" == "false" ]]; then
    show_sv2_notice
fi


###############################################################################
# Determine whether configuration is valid
###############################################################################
# INSTALL_MARKER is stored in HOST_USER home directory so SANDVAULT_USER
# cannot access it to check for completed installation.
# TODO: perhaps we should store it in the shared directory instead?
if [[ "$NESTED" == "false" ]]; then
    if [[ ! -f "$INSTALL_MARKER" ]]; then
        # Install marker not present so installation is incomplete
        REBUILD=true

        # Since this is an initial install, provide more feedback
        SV_VERBOSE=$(( SV_VERBOSE > 1 ? SV_VERBOSE : 1 ))
    fi
fi

if [[ "$NO_BUILD" == "true" ]]; then
    if [[ "$COMMAND" == "build" && "$FIX_PERMISSIONS" != "true" ]]; then
        abort "refusing sandvault build command with --no-build flag"
    fi
    if [[ "$REBUILD" == "true" ]]; then
        abort "sandvault is not installed (run without --no-build flag)"
    fi
fi

if [[ "$NESTED" == "true" ]]; then
    if [[ "$REBUILD" == "true" ]]; then
        abort "Cannot rebuild sandvault inside sandvault (sudo unavailable)"
    fi

    # Cannot build because sudo is not available to SANDBOX_USER
    NO_BUILD=true

    # MacOS does not allow nested sandboxes
    USE_SANDBOX=false
fi

readonly NO_BUILD
readonly REBUILD
readonly USE_SANDBOX
readonly FIX_PERMISSIONS

# herdr runs a background server that outlives this sv invocation, and every
# pane is a child of that server, so panes keep the sandbox and environment of
# the session that first started it -- not of the session that later attaches.
if [[ "$COMMAND" == "herdr" ]]; then
    # The guest herdr wrapper refuses to start under SV_NO_SANDBOX, which
    # covers launching herdr from inside an unsandboxed 'sv -x shell'.
    if [[ "$USE_SANDBOX" == "false" ]]; then
        # An unsandboxed first launch would leave every later pane unsandboxed,
        # even when reattached with a plain (sandboxed) 'sv herdr'.
        abort "herdr cannot run with --no-sandbox: its server outlives this session, so every pane it starts, now or after a later reattach, would be unsandboxed. Use 'sv shell' if you need an unsandboxed shell."
    fi

    # herdr server's panes would keep the endpoint after the chrome-browser/ios-simulator is
    # stopped on detach, including panes opened by later sessions.
    if [[ "$USE_BROWSER" == "true" ]]; then
        abort "herdr cannot run with --browser: the herdr server outlives this session, so its panes would keep a stale SV_BROWSER_ENDPOINT after the browser stops. Run 'sv --browser claude' (or another agent) in its own window instead."
    fi
    if [[ "$USE_IOS_SIMULATOR" == "true" ]]; then
        abort "herdr cannot run with --ios: the herdr server outlives this session, so its panes would keep a stale SV_IOS_SIMULATOR_ENDPOINT after the simulator stops. Run 'sv --ios claude' (or another agent) in its own window instead."
    fi
fi

if [[ "$FIX_PERMISSIONS" == "true" && "$COMMAND" != "build" ]]; then
    abort "--fix-permissions can only be used standalone or with build"
fi

# Translate tilde in INITIAL_DIR to the sandvault user's HOME so that
# `sv shell "~/foo" --` lands in /Users/$SANDVAULT_USER/foo instead of
# silently falling back to $SHARED_WORKSPACE. Quoted "~" survives host
# shell expansion; unquoted ~ is expanded by the host shell to the host
# user's HOME before sv sees it and is left unchanged.
# Compare against literal "~"; SC2088 warns about quoted tildes not expanding,
# but here we are intentionally matching the literal character that survived
# the host shell because the user quoted the CLI argument.
# shellcheck disable=SC2088
if [[ "$INITIAL_DIR" == "~" ]]; then
    INITIAL_DIR="/Users/$SANDVAULT_USER"
elif [[ "${INITIAL_DIR:0:2}" == "~/" ]]; then
    INITIAL_DIR="/Users/$SANDVAULT_USER/${INITIAL_DIR:2}"
fi

# Resolve symlinks to get the real path
INITIAL_DIR="$(cd "${INITIAL_DIR:-"${PWD}"}" 2>/dev/null && pwd -P || echo "$INITIAL_DIR")"
readonly INITIAL_DIR

# The caller's directory is recorded above and every path from here on is
# absolute, so leave it. Commands run as the sandvault user inherit the working
# directory; when the sandvault user cannot read it (e.g. somewhere under the
# host's home), every bash they start prints "shell-init: error retrieving
# current directory: getcwd: cannot access parent directories".
cd /


###############################################################################
# Umask check
###############################################################################
# A restrictive umask (e.g. 077) causes permission failures: /var/sandvault/
# becomes inaccessible to the sandvault user, homebrew symlinks get owner-only
# permissions, etc. Detect and warn; override only with --fix-permissions.
ORIGINAL_UMASK="$(umask)"
if [[ "$((8#$ORIGINAL_UMASK & 8#0044))" -ne 0 ]]; then
    if [[ "$FIX_PERMISSIONS" == "true" ]]; then
        info "Umask is $ORIGINAL_UMASK (restrictive); overriding to 022 for this session"
        umask 022
    else
        warn "Host umask is $ORIGINAL_UMASK (expected 022 or less restrictive). Permission errors may occur. Re-run with --fix-permissions to correct."
    fi
elif [[ "$FIX_PERMISSIONS" == "true" ]]; then
    debug "Umask is $ORIGINAL_UMASK (ok, no override needed)"
fi


###############################################################################
# Setup
###############################################################################
if [[ "$REBUILD" == "true" ]]; then
    info "Installing sandvault..."
    sudo "-p Password required to create sandvault: " true
fi

install_deps

# Warn about the legacy ~/node_modules npm prefix left behind by old
# native-install wrappers (#169, #171). A directory literally named node_modules
# at $HOME disables Bun's auto-install for the whole subtree, so this leftover
# breaks Bun-backed tools until the user removes it. We do not delete it
# ourselves: we cannot distinguish our old prefix from one the user created.
# Signature: a `bin/codex` or `bin/gemini` inside it is unambiguous — npm-prefix
# layout, and not something a user would hand-create.
SANDVAULT_HOME="/Users/$SANDVAULT_USER"
LEGACY_NPM_PREFIX="$SANDVAULT_HOME/node_modules"
if [[ -x "$LEGACY_NPM_PREFIX/bin/codex" || -x "$LEGACY_NPM_PREFIX/bin/gemini" ]]; then
    warn "Found legacy npm prefix at $LEGACY_NPM_PREFIX, which breaks Bun auto-install. Inside sandvault, run: rm -rf ~/node_modules. Then on the host: sv --rebuild"
fi


###############################################################################
# Create sandvault user and group
###############################################################################

# Pick the first free integer ID at or above SV_MIN_ID, scanning the
# union of existing user UIDs and group GIDs. Avoids three failure
# modes of the old "max(UniqueID)+1" approach:
#   1) collisions with reserved/system IDs that sit above the current max
#   2) cross-collisions where a group GID equals a user UID (or vice versa)
#   3) gaps left by deleted accounts being reused without coordination
# SV_MIN_ID defaults to 600 to stay above macOS service accounts (which
# cluster below 500) and the typical first local user (501).
SV_MIN_ID="${SV_MIN_ID:-600}"
next_free_id() {
    local taken
    # Checked here, not left to set -e: set -e is off inside $(…), and bash 4+
    # ignores it wherever the caller tests the result. A failed listing would
    # otherwise hand out an ID that is already taken.
    taken=$( {
        dscl . -list /Users UniqueID &&
        dscl . -list /Groups PrimaryGroupID
    } | awk '{print $2}' | sort -un) || return 1
    awk -v min="$SV_MIN_ID" '
        BEGIN { next_id = min; printed = 0 }
        {
            if ($1 < next_id) next
            if ($1 == next_id) { next_id++; next }
            print next_id; printed = 1; exit
        }
        END { if (!printed) print next_id }
    ' <<< "$taken"
}

# Coarse advisory lock so concurrent `sv build` invocations on the same
# Mac do not race on ID allocation. mkdir is atomic on POSIX, so the
# first creator wins. The lock holder writes its PID; if a stale lock
# is found (PID no longer running) we steal it.
# Lock in /var/sandvault/ (root-owned) so a sandbox user cannot pre-create
# the lock directory and block builds. /tmp is world-writable.
SV_ID_LOCK_DIR="/var/sandvault/id-alloc.lock"
acquire_id_alloc_lock() {
    local waited=0
    sudo mkdir -p "$(dirname "$SV_ID_LOCK_DIR")" 2>/dev/null || true
    while ! sudo mkdir "$SV_ID_LOCK_DIR" 2>/dev/null; do
        local holder=""
        [[ -r "$SV_ID_LOCK_DIR/pid" ]] && holder=$(cat "$SV_ID_LOCK_DIR/pid" 2>/dev/null || true)
        if [[ -n "$holder" ]] && ! kill -0 "$holder" 2>/dev/null; then
            warn "Removing stale ID-allocation lock from PID $holder"
            sudo rm -rf "$SV_ID_LOCK_DIR" 2>/dev/null || true
            sleep 1
            waited=$((waited + 1))
            continue
        fi
        if (( waited >= 30 )); then
            abort "Timed out waiting for ID-allocation lock at $SV_ID_LOCK_DIR (held by PID ${holder:-unknown})"
        fi
        sleep 1
        waited=$((waited + 1))
    done
    echo "$$" | sudo tee "$SV_ID_LOCK_DIR/pid" > /dev/null
    trap 'sudo rm -rf "$SV_ID_LOCK_DIR" 2>/dev/null || true' EXIT
}
release_id_alloc_lock() {
    sudo rm -rf "$SV_ID_LOCK_DIR" 2>/dev/null || true
    trap - EXIT
}

if [[ "$REBUILD" == "true" ]]; then
    collision_guard
    debug "Creating $SANDVAULT_USER user and $SANDVAULT_GROUP group..."

    acquire_id_alloc_lock

    # Check if group exists, create if needed
    if ! dscl . -read "/Groups/$SANDVAULT_GROUP" &>/dev/null 2>&1; then
        trace "Creating $SANDVAULT_GROUP group..."
        sudo dscl . -create "/Groups/$SANDVAULT_GROUP"
        GROUP_ID=$(set -e; next_free_id)
    else
        trace "Group $SANDVAULT_GROUP already exists"
        GROUP_ID=$(dscl . -read "/Groups/$SANDVAULT_GROUP" PrimaryGroupID 2>/dev/null | awk '{print $2}')
    fi

    # Ensure group has all required properties (idempotent)
    if [[ -z "${GROUP_ID:-}" ]]; then
        # Group exists but has no PrimaryGroupID, find next available
        GROUP_ID=$(set -e; next_free_id)
    fi
    trace "Configuring $SANDVAULT_GROUP group properties (GID=$GROUP_ID)..."
    sudo dscl . -create "/Groups/$SANDVAULT_GROUP" PrimaryGroupID "$GROUP_ID"
    sudo dscl . -create "/Groups/$SANDVAULT_GROUP" RealName "$SANDVAULT_GROUP Group"

    # Check if user exists, create if needed
    if ! dscl . -read "/Users/$SANDVAULT_USER" &>/dev/null 2>&1; then
        trace "Creating $SANDVAULT_USER user..."
        sudo dscl . -create "/Users/$SANDVAULT_USER"
        USER_ID=$(set -e; next_free_id)
    else
        trace "User $SANDVAULT_USER already exists"
        USER_ID=$(dscl . -read "/Users/$SANDVAULT_USER" UniqueID 2>/dev/null | awk '{print $2}')
    fi

    # Ensure user has all required properties (idempotent)
    trace "Configuring $SANDVAULT_USER user properties (UID=$USER_ID)..."
    if [[ -z "${USER_ID:-}" ]]; then
        # User exists but has no UniqueID, find next available
        USER_ID=$(set -e; next_free_id)
    fi
    sudo dscl . -create "/Users/$SANDVAULT_USER" UniqueID "$USER_ID"
    sudo dscl . -create "/Users/$SANDVAULT_USER" PrimaryGroupID "$GROUP_ID"
    sudo dscl . -create "/Users/$SANDVAULT_USER" RealName "$SANDVAULT_USER User"
    sudo dscl . -create "/Users/$SANDVAULT_USER" NFSHomeDirectory "/Users/$SANDVAULT_USER"
    sudo dscl . -create "/Users/$SANDVAULT_USER" UserShell "/bin/zsh"

    # Set a random password for the user (password required for SSH on macOS)
    # We'll use key-based auth so the password won't actually be used.
    RANDOM_PASS=$(openssl rand -base64 32)
    sudo dscl . -passwd "/Users/$SANDVAULT_USER" "$RANDOM_PASS"
    sudo dscl . -create "/Users/$SANDVAULT_USER" IsHidden 1  # Hide from login window

    # DANGEROUS: allow login as sandvault user
    #sudo dscl . -create "/Users/$SANDVAULT_USER" IsHidden 0
    #sudo dscl . -passwd "/Users/$SANDVAULT_USER" "sandvault"

    # Remove sandvault user from "staff" group so it doesn't have access to most files.
    # On macOS this may require removing both username and GeneratedUID group entries.
    trace "Removing $SANDVAULT_USER from staff group..."
    SANDVAULT_GENERATED_UID="$(
        dscl . -read "/Users/$SANDVAULT_USER" \
	    GeneratedUID 2>/dev/null \
	    | awk '/^GeneratedUID: +/ {print $2;}' \
	    || true)"
    sudo dseditgroup -o edit -d "$SANDVAULT_USER" -t user staff 2>/dev/null || true
    if [[ -n "$SANDVAULT_GENERATED_UID" ]]; then
        sudo dscl . -delete "/Groups/staff" GroupMembers "$SANDVAULT_GENERATED_UID" 2>/dev/null || true
    fi

    sudo dscl . -delete "/Groups/staff" GroupMembership "$SANDVAULT_USER" 2>/dev/null || true
    if grep -Eq "(^|[[:space:]])$SANDVAULT_USER($|[[:space:]])" \
        < <(sudo dscl . -read "/Groups/staff" GroupMembership 2>/dev/null); then
        abort "Failed to remove $SANDVAULT_USER user entry from staff group"
    fi
    if [[ -n "$SANDVAULT_GENERATED_UID" ]] && \
       grep -Eq "(^|[[:space:]])$SANDVAULT_GENERATED_UID($|[[:space:]])" \
           < <(sudo dscl . -read "/Groups/staff" GroupMembers 2>/dev/null)
    then
        abort "Failed to remove $SANDVAULT_USER GeneratedUID entry from staff group"
    fi

    # Add sandvault user to the sandvault group
    # PrimaryGroupID alone is insufficient for ACL and dseditgroup membership checks
    trace "Adding $SANDVAULT_USER to $SANDVAULT_GROUP group..."
    sudo dseditgroup -o edit -a "$SANDVAULT_USER" -t user "$SANDVAULT_GROUP"

    # Add host user to the sandvault group
    trace "Adding $HOST_USER to $SANDVAULT_GROUP group..."
    sudo dseditgroup -o edit -a "$HOST_USER" -t user "$SANDVAULT_GROUP"

    release_id_alloc_lock
fi


###############################################################################
# Manage SSH access
###############################################################################
if [[ "$MODE" == "ssh" && "$NESTED" == "true" ]]; then
    info "SSH not implemented for nested mode; falling back to shell"
    MODE="default"
fi

# SSH group membership: only add when --ssh is used. On rebuild without
# --ssh, remove the sandbox user from the SSH access group so the
# sandbox-exec layer cannot be bypassed via direct SSH login.
if [[ "$REBUILD" == "true" || "$MODE" == "ssh" ]]; then
    if dscl . -read /Groups/com.apple.access_ssh &>/dev/null; then
        if [[ "$MODE" == "ssh" ]]; then
            # SSH mode requested; ensure sandbox user can connect
            if ! dseditgroup -o checkmember -m "$SANDVAULT_USER" com.apple.access_ssh &>/dev/null; then
                if [[ "$NO_BUILD" == "true" ]]; then
                    abort "cannot add $SANDVAULT_USER to remote access because --no-build flag set"
                fi
                trace "Adding $SANDVAULT_USER to com.apple.access_ssh group"
                # do not use sudo dscl; it creates duplicate entries
                sudo dseditgroup -o edit -a "$SANDVAULT_USER" -t user com.apple.access_ssh
            else
                trace "SSH access: $SANDVAULT_USER is already in com.apple.access_ssh group"
            fi
        elif [[ "$REBUILD" == "true" ]]; then
            # Rebuild without --ssh: remove SSH access if previously granted
            if dseditgroup -o checkmember -m "$SANDVAULT_USER" com.apple.access_ssh &>/dev/null; then
                trace "Removing $SANDVAULT_USER from com.apple.access_ssh group (not in SSH mode)"
                sudo dseditgroup -o edit -d "$SANDVAULT_USER" -t user com.apple.access_ssh 2>/dev/null || true
            fi
        fi
    elif pgrep -x sshd &>/dev/null; then
        # Remote Login is enabled for "All users" — sshd is running but
        # com.apple.access_ssh group does not exist. No group membership
        # needed since all users are already allowed.
        trace "SSH access: Remote Login enabled for all users (no group membership needed)"
    elif [[ "$MODE" == "ssh" ]]; then
        # Remote Login is disabled and SSH mode requested
        abort "Remote Login via SSH is not enabled. Enable it in System Settings → General → Sharing → Remote Login"
    else
        trace "SSH access: Remote Login is not enabled (skipping, not in SSH mode)"
    fi
fi

# SSH smoke test
#if [[ "$COMMAND" == "build" || "$REBUILD" == "true" ]]; then
#    if ssh -n -o BatchMode=yes -o ConnectTimeout=2 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -i "$SSH_KEYFILE_PRIV" "$SANDVAULT_USER@$SSH_HOST" true 2>/dev/null; then
#        trace "SSH smoke test: $SANDVAULT_USER@$SSH_HOST connected successfully"
#    else
#        warn "SSH smoke test failed: $SANDVAULT_USER@$SSH_HOST could not connect. SSH mode may not work."
#    fi
#fi


###############################################################################
# Create shared workspace directory
###############################################################################
if [[ "$REBUILD" == "true" ]]; then
    debug "Creating shared workspace at $SHARED_WORKSPACE..."
    if [[ -e "$SHARED_WORKSPACE" ]]; then
        # Validate: must be a real directory, not a symlink. /Users/Shared
        # is sticky so another sandbox can't replace a claimed name, but it
        # can pre-create the name of a profile that doesn't exist yet.
        if [[ -L "$SHARED_WORKSPACE" ]]; then
            abort "Refusing to use $SHARED_WORKSPACE: it is a symlink (expected a directory)"
        fi
        if [[ ! -d "$SHARED_WORKSPACE" ]]; then
            abort "Refusing to use $SHARED_WORKSPACE: it exists but is not a directory"
        fi
    else
        # Create without -p: the parent (/Users/Shared) must already exist.
        # -p would silently succeed on a symlink to an existing directory.
        mkdir "$SHARED_WORKSPACE"
    fi
    # Use chmod -h on the workspace root to avoid following a replaced symlink.
    sudo /bin/chmod -h 0770 "$SHARED_WORKSPACE"
    configure_shared_folder_permssions true
fi

# Render the workspace README from its template. The template lives beside this
# script because the text is documentation: keeping it in a .md file makes it
# reviewable and keeps shell quoting out of it.
render_shared_workspace_readme() {
    local profile_note
    if [[ -n "$SV_PROFILE" ]]; then
        profile_note="profile $SV_PROFILE"
    else
        profile_note="the default profile"
    fi
    sed \
        -e "s|__HOST_USER__|$HOST_USER|g" \
        -e "s|__SANDBOX_USER__|$SANDVAULT_USER|g" \
        -e "s|__SANDBOX_HOME__|/Users/$SANDVAULT_USER|g" \
        -e "s|__WORKSPACE__|$SHARED_WORKSPACE|g" \
        -e "s|__PROFILE_NOTE__|$profile_note|g" \
        "$WORKSPACE/helpers/workspace-readme.md"
}

# Create the README if it is missing (first run, deleted file); an existing one
# is left alone. --no-build leaves the workspace untouched.
#
# $SHARED_WORKSPACE is writable by the sandbox user, so the host must not open,
# read, or chmod any path inside it: the sandbox can swap any entry there for a
# symlink at any moment (a ">" redirect would truncate the link's target, a
# chmod would change its mode, a cat could block on a FIFO). The existence test
# only looks at the path, and the only write is the final rename, which replaces
# whatever is at $readme without following it.
write_shared_workspace_readme() {
    local readme tmp
    readme="$SHARED_WORKSPACE/SANDVAULT-README.md"
    if [[ -e "$readme" ]]; then
        return 0
    fi
    trace "Writing $readme"
    # Stage in /Users/Shared, the workspace's parent: it is sticky (the sandbox
    # cannot remove or replace a file it does not own) and on the same volume, so
    # the mv below is a single rename(2) rather than a copy.
    tmp="$(mktemp "${SHARED_WORKSPACE%/*}/.sv-readme.XXXXXX")"
    # mktemp gives 0600 and no ACL; grant the sandbox the same rights as other
    # workspace files so it can still read (and touch) the README. mv -h
    # replaces a symlink to a directory instead of moving into it.
    # shellcheck disable=SC2310 # renderer's status is its final sed's
    if ! render_shared_workspace_readme > "$tmp" \
        || ! /bin/chmod 0644 "$tmp" \
        || ! /bin/chmod +a "$SANDVAULT_FILE_RIGHTS" "$tmp" \
        || ! /bin/mv -fh "$tmp" "$readme"; then
        /bin/rm -f "$tmp"
        return 1
    fi
}

if [[ "$NO_BUILD" == "false" && -d "$SHARED_WORKSPACE" ]]; then
    write_shared_workspace_readme
fi


###############################################################################
# Configure passwordless sudo to switch to sandvault user
###############################################################################
# An install that predates the session launcher, or carries an older one, gets
# the launcher and the sudoers rule that permits it here, without --rebuild.
# Sessions never fall back to the old "sudo --user" path, which ran in the host
# user's login session.
SESSION_LAUNCHER_STALE=false
# shellcheck disable=SC2310 # predicate with explicit return codes
if [[ "$NESTED" == "false" && "$REBUILD" == "false" ]] \
    && launcher_needs_rewrite "$SV_LAUNCHER_VERSION" "$SANDVAULT_LAUNCHER"; then
    if [[ "$NO_BUILD" == "true" ]]; then
        abort "Session launcher needs an update; rerun without --no-build: sv --rebuild build (needs sudo)"
    fi
    # Check sudo up front for the same reason the profile rewrite does: a bare
    # "sudo: a password is required" from deep in the block is not actionable.
    if ! sudo -p "Password required to update the session launcher: " /usr/bin/true; then
        if [[ -n "$SV_PROFILE" ]]; then
            abort "Session launcher is stale; run 'sv --rebuild build --profile $SV_PROFILE' (needs sudo)"
        fi
        abort "Session launcher is stale; run 'sv --rebuild build' (needs sudo)"
    fi
    SESSION_LAUNCHER_STALE=true
fi
readonly SESSION_LAUNCHER_STALE

if [[ "$REBUILD" == "true" || "$SESSION_LAUNCHER_STALE" == "true" ]]; then
    if [[ ! -d "$WORKSPACE/guest/home" ]]; then
        abort "ERROR: '$WORKSPACE/guest/home' directory not found"
    fi
    debug "Configuring passwordless access to $SANDVAULT_USER..."

heredoc SUDOERS_BUILD_HOME_SCRIPT_CONTENTS << EOF
#!/bin/bash
set -Eeuo pipefail
trap 'echo "\${BASH_SOURCE[0]}: line \$LINENO: \$BASH_COMMAND: exitcode \$?"' ERR

# Verify preconditions
if [[ ! -d "$WORKSPACE/guest/home" ]]; then
    echo >&2 "ERROR: '$WORKSPACE/guest/home' directory not found"
    exit 1
fi

# Copy files to home directory
sudo mkdir -p "/Users/$SANDVAULT_USER"
sudo chown "$SANDVAULT_USER:$SANDVAULT_GROUP" "/Users/$SANDVAULT_USER"
sudo /bin/chmod 0750 "/Users/$SANDVAULT_USER"

# Copy files using the system tar to avoid Homebrew dependencies.
#
# Never copy as root. The source tree is writable by the host user, so a
# root copy could be tricked (via symlinks, hard links, or swapping the
# source directory) into reading root-only files and copying them into the
# sandvault home. Instead, read the source as the host user (who can only
# read what they could already read) and write it as the sandvault user
# (so files are created with the correct owner and no chown pass is
# needed). The sandvault user can't read the source directly because it
# may live under the host user's private home directory.
#
# Extracting as a non-root user applies the sandvault user's umask rather
# than copying source permissions, and leaves the existing home directory's
# own mode untouched. SSH permissions are fixed up explicitly below.
#
# --safe-writes extracts to a unique temp file and renames it into place, so
# concurrent sv instances never clobber each other or expose a partial file.
#
# Exclude any stale .ssh/authorized_keys left in older checkouts; the
# generated one is installed next.
sudo -u "$HOST_USER" /usr/bin/tar -C "$WORKSPACE/guest/home" --exclude ./.ssh/authorized_keys -cf - . \
    | sudo -u "$SANDVAULT_USER" /usr/bin/tar -C "/Users/$SANDVAULT_USER" --safe-writes -xf -
# Install the generated authorized_keys as .ssh/authorized_keys the same way.
sudo -u "$HOST_USER" /usr/bin/tar -C "$(dirname "$GUEST_AUTHORIZED_KEYS")" -s ',^,.ssh/,' -cf - "$(basename "$GUEST_AUTHORIZED_KEYS")" \
    | sudo -u "$SANDVAULT_USER" /usr/bin/tar -C "/Users/$SANDVAULT_USER" --safe-writes -xf -

# SSH requires restrictive permissions
if [[ -d "/Users/$SANDVAULT_USER/.ssh" ]]; then
    sudo -u "$SANDVAULT_USER" chmod 700 "/Users/$SANDVAULT_USER/.ssh"
    sudo -u "$SANDVAULT_USER" chmod -R go= "/Users/$SANDVAULT_USER/.ssh"
fi
EOF
    sudo mkdir -p "$(dirname "$SUDOERS_BUILD_HOME_SCRIPT_NAME")"
    trace "Setting $(dirname "$SUDOERS_BUILD_HOME_SCRIPT_NAME") to 0755 (world-traversable)"
    sudo /bin/chmod 0755 "$(dirname "$SUDOERS_BUILD_HOME_SCRIPT_NAME")"
    # Atomic write: temp file, validate, rename. A concurrent `sv` could
    # exec a partial file if we wrote in place, and the script runs as root
    # through a NOPASSWD sudoers rule.
    BUILDHOME_TMP="$(sudo /usr/bin/mktemp "$(dirname "$SUDOERS_BUILD_HOME_SCRIPT_NAME")/.buildhome-$SANDVAULT_USER.XXXXXXXX")"
    # shellcheck disable=SC2154 # SUDOERS_BUILD_HOME_SCRIPT_CONTENTS is referenced but not assigned (yes it is)
    echo "$SUDOERS_BUILD_HOME_SCRIPT_CONTENTS" | sudo tee "$BUILDHOME_TMP" > /dev/null
    sudo /bin/chmod 0554 "$BUILDHOME_TMP"
    if ! sudo /bin/bash -n "$BUILDHOME_TMP" 2>/dev/null; then
        sudo rm -f "$BUILDHOME_TMP"
        abort "Build-home script has syntax errors"
    fi
    sudo /bin/mv -f "$BUILDHOME_TMP" "$SUDOERS_BUILD_HOME_SCRIPT_NAME"

    # Get the sandvault user's UID
    SANDVAULT_UID=$(dscl . -read "/Users/$SANDVAULT_USER" UniqueID 2>/dev/null | awk '{print $2}')
    if [[ ! "$SANDVAULT_UID" =~ ^[0-9]+$ ]]; then
        abort "Could not read the UniqueID of $SANDVAULT_USER"
    fi

    # Session launcher. "sudo --user" alone keeps the caller's Mach bootstrap
    # (/etc/pam.d/sudo has no pam_launchd), so a session would look up per-user
    # services such as com.apple.cfprefsd.agent and com.apple.trustd.agent in
    # the host user's login session and reach the host user's agents.
    # "launchctl asuser" moves the session into the sandvault user's own domain
    # (user/<uid>, launchctl managername "Background"), the one "sv --ssh"
    # already gets from sshd's pam_launchd. asuser needs root, hence a root
    # owned script with the user and uid fixed: it always drops to
    # $SANDVAULT_USER and clears the environment, so it grants the host user
    # no more than the "($SANDVAULT_USER) NOPASSWD: /usr/bin/env" rule below.
    # The arguments go to "env -i": NAME=value pairs, then the command.
heredoc SANDVAULT_LAUNCHER_CONTENT << EOF
#!/bin/bash
# sv-launcher-version: __SV_LAUNCHER_VERSION__
# Generated by sv. Starts a sandvault session as $SANDVAULT_USER in the
# launchd domain user/$SANDVAULT_UID.
# Usage: $SANDVAULT_LAUNCHER [NAME=value ...] command [args ...]
set -e
exec /bin/launchctl asuser $SANDVAULT_UID \\
    /usr/bin/sudo --login --set-home --user=$SANDVAULT_USER \\
    /usr/bin/env -i "\$@"
EOF
    # shellcheck disable=SC2154 # SANDVAULT_LAUNCHER_CONTENT is referenced but not assigned (yes it is)
    SANDVAULT_LAUNCHER_CONTENT="${SANDVAULT_LAUNCHER_CONTENT//__SV_LAUNCHER_VERSION__/$SV_LAUNCHER_VERSION}"
    # Temp file and rename, like the sandbox profile: a running sv may be
    # exec'ing the launcher while this one rewrites it.
    SANDVAULT_LAUNCHER_TMP="$(sudo /usr/bin/mktemp "/var/sandvault/.launch-$SANDVAULT_USER.XXXXXXXX")"
    echo "$SANDVAULT_LAUNCHER_CONTENT" | sudo tee "$SANDVAULT_LAUNCHER_TMP" > /dev/null
    sudo /bin/chmod 0555 "$SANDVAULT_LAUNCHER_TMP"
    sudo /bin/mv -f "$SANDVAULT_LAUNCHER_TMP" "$SANDVAULT_LAUNCHER"

heredoc SUDOERS_CONTENT << EOF
# Allow $HOST_USER to run these commands as $SANDVAULT_USER without password
$HOST_USER ALL=($SANDVAULT_USER) NOPASSWD: /bin/zsh
$HOST_USER ALL=($SANDVAULT_USER) NOPASSWD: /usr/bin/env
$HOST_USER ALL=($SANDVAULT_USER) NOPASSWD: /usr/bin/true

# Allow $HOST_USER to run $SUDOERS_BUILD_HOME_SCRIPT_NAME to sync home directory
$HOST_USER ALL=(root) NOPASSWD: $SUDOERS_BUILD_HOME_SCRIPT_NAME

# Allow $HOST_USER to start sessions in $SANDVAULT_USER's own launchd domain
$HOST_USER ALL=(root) NOPASSWD: $SANDVAULT_LAUNCHER

# Allow $HOST_USER to kill $SANDVAULT_USER processes without password
$HOST_USER ALL=(root) NOPASSWD: /bin/launchctl bootout user/$SANDVAULT_UID
$HOST_USER ALL=(root) NOPASSWD: /usr/bin/pkill -9 -u $SANDVAULT_USER
EOF

    # Write to a root-owned temp file, validate, then atomically move into place.
    SUDOERS_TMP="$(sudo /usr/bin/mktemp "$(dirname "$SUDOERS_FILE")/.sudoers.XXXXXXXX")"
    # shellcheck disable=SC2154 # SUDOERS_CONTENT is referenced but not assigned (yes it is)
    echo "$SUDOERS_CONTENT" | sudo tee "$SUDOERS_TMP" > /dev/null
    sudo /bin/chmod 0444 "$SUDOERS_TMP"

    if sudo visudo -c -f "$SUDOERS_TMP" &>/dev/null; then
        sudo /bin/mv -f "$SUDOERS_TMP" "$SUDOERS_FILE"
        if [[ "$SUDOERS_FILE_LEGACY" != "$SUDOERS_FILE" ]]; then
            sudo rm -f "$SUDOERS_FILE_LEGACY"
        fi
    else
        error "Failed to create valid sudoers file"
        sudo rm -f "$SUDOERS_TMP"
        abort "Sudoers configuration failed"
    fi
fi


###############################################################################
# Configure sandbox-exec
###############################################################################
if [[ "$NESTED" == "true" ]]; then
    : # sandbox-exec already configured
else
    if [[ "$NO_BUILD" == "true" && ! -f "$SANDBOX_PROFILE" ]]; then
        abort "Sandbox profile is missing; cannot rebuild because --no-build set"
    fi
    # shellcheck disable=SC2310 # predicate with explicit return codes
    if [[ "$REBUILD" == "true" ]] || profile_needs_rewrite "$SV_SANDBOX_PROFILE_VERSION" "$SANDBOX_PROFILE"; then
        # --no-build says this run may not touch root owned files, so a stale
        # profile stops the run instead of being rewritten behind the flag.
        if [[ "$NO_BUILD" == "true" ]]; then
            abort "Sandbox profile needs a rewrite; rerun without --no-build: sv --rebuild build (needs sudo)"
        fi
        # An ordinary run rewrites a stale profile, and only --rebuild used to
        # ask for a password, so check sudo here: without this the write below
        # dies inside the tee with "sudo: a password is required" and the ERR
        # trap, never reaching a message the user can act on.
        if ! sudo -p "Password required to update the sandbox profile: " /usr/bin/true; then
            if [[ -n "$SV_PROFILE" ]]; then
                abort "Sandbox profile is stale; run 'sv --rebuild build --profile $SV_PROFILE' (needs sudo)"
            fi
            abort "Sandbox profile is stale; run 'sv --rebuild build' (needs sudo)"
        fi

        debug "Configuring passwordless access to $SANDVAULT_USER..."

        # Create sandbox profile to restrict /Volumes access, which prevents
        # sandvault user from modifying removable drives. Issue discovered by
        # by Github user redLocomotive.
        #
        # The profile file is owned by root so sandvault user cannot modify it.
        debug "Creating sandbox profile..."
heredoc SANDBOX_PROFILE_CONTENT << EOF
;; Sandbox profile for sandvault
(version 1)
;; sv-profile-version: __SV_PROFILE_VERSION__
(allow default)

;; restrict writes to everything
(deny file-write*
    (subpath "/"))

;; restrict reads to Volumes to prevent access to removable disks,
;; but ensure the main disk is readable via Volumes.
(deny file-read*
    (subpath "/Volumes"))
(allow file-read*
    (subpath "/Volumes/Macintosh HD"))

;; Deny mounting disks
(deny file-mount file-unmount)

;; Deny every Mach service except the ones a session needs. Sessions run in
;; the sandvault user's own launchd domain (user/<uid>): the sudo path through
;; the session launcher's "launchctl asuser", and sv --ssh through sshd's
;; pam_launchd. So a per-user agent name allowed here reaches the sandvault
;; user's own agent, not the host user's; launchctl manageruid in a session
;; prints the sandvault uid. Before the launcher, sudo sessions inherited the
;; host user's login session and every allowed agent name was the host
;; user's, which is why this list is still a short allow list.
(deny mach-lookup)
(allow mach-lookup
  ;; CFPreferences: defaults, plutil, curl and the other CoreFoundation
  ;; clients look up com.apple.cfprefsd.agent and com.apple.cfprefsd.daemon.
  ;; No probe fails without it (defaults read/write/delete pass via
  ;; com.apple.system alone, and a denied lookup falls back to reading the
  ;; plist). Retained because the fallback is silent failure, not a crash,
  ;; and removing it may surface latent issues. TODO: measure and remove if
  ;; no probe requires it.
  (global-name-prefix "com.apple.cfprefsd")
  ;; opendirectoryd's libinfo, which carries the prefs path and user and group
  ;; names: without it id -un and whoami print a uid, id loses group names,
  ;; and with the membership service denied defaults writes do not persist.
  ;; These two names, not the com.apple.system. prefix: the prefix also admits
  ;; com.apple.system.opendirectoryd.api, which dscl talks to, and through it
  ;; a session could test the password of any account of this Mac
  ;; (dscl . -authonly) and read its record. With the two names dscl fails
  ;; with eServerError.
  (global-name "com.apple.system.opendirectoryd.libinfo")
  (global-name "com.apple.system.opendirectoryd.membership")
  ;; DNS, and the sockets curl, git and node resolve through.
  (global-name-prefix "com.apple.dnssd")
  (global-name-prefix "com.apple.mDNSResponder")
  (global-name-prefix "com.apple.networkd")
  (global-name-prefix "com.apple.SystemConfiguration")
  ;; TLS trust evaluation. curl needs TrustEvaluationAgent: with it denied,
  ;; curl https://example.com fails with (60) unable to get local issuer
  ;; certificate. Go programs (gh, and any Go binary) verify through the
  ;; per-user trustd agent: with com.apple.trustd.agent denied they fail with
  ;; "x509: OSStatus -26276". Measured in user/<uid>: the agent that answers
  ;; is the sandvault user's own trustd --agent, and Go verifies both
  ;; https://example.com and https://api.github.com. Only the agent name is
  ;; allowed, not the com.apple.trustd prefix: curl, git and python3 verify
  ;; without the rest of it.
  (global-name "com.apple.TrustEvaluationAgent")
  (global-name "com.apple.trustd.agent")
  ;; LaunchServices, which Chrome and Chromium check in with at startup: with
  ;; it denied, start-chrome (sv --chrome) reports "Chrome exited
  ;; unexpectedly" and the browser logs nothing. This one name is the narrow
  ;; grant that restores Chrome, and a launch still does not reach the host:
  ;; open on the test bundle fails with kLSNoExecutableErr, and open -a
  ;; Calculator leaves no Calculator process owned by the host user (measured
  ;; while sudo sessions still ran in the host user's login session).
  (global-name "com.apple.coreservices.launchservicesd")
  ;; Keychain access, reads and writes, by security and the agent tools
  ;; (Claude Code keeps its credentials in sandvault.keychain-db). securityd
  ;; is a system daemon; it keys its state on the caller's audit session,
  ;; which in user/<uid> is the sandvault user's own. Without it security
  ;; reports "One or more parameters passed to a function were not valid".
  (global-name "com.apple.SecurityServer")
  ;; OCSP revocation checks: removed. No probe failed without it (security
  ;; review 2026-11-24, item 11). Re-add only if a specific tool failure is
  ;; traced to its absence.
  ;; File system change notifications, used by watchexec, fswatch, and other
  ;; file watchers. fseventsd is a root system daemon, not a per-user host
  ;; service. Without this name, FSEventStreamCreate never delivers events,
  ;; so watchers start but never fire (watchexec --poll still works).
  (global-name "com.apple.FSEvents")
  ;; Chrome / Chromium multi-process IPC, for the apps that start-chrome
  ;; launches and for the builds that Playwright downloads (Chromium headless
  ;; shell, Google Chrome for Testing). org.chromium.Chromium is also the
  ;; bundle id of Chromium.app. Chrome's child processes (renderer,
  ;; GPU, utility) register and look up dynamic Mach services whose names
  ;; contain the parent PID. Without these, child processes log
  ;; "No rendezvous client, terminating process (parent died?)" and exit,
  ;; leaving the browser unable to serve CDP commands (connectOverCDP hangs).
  ;; Crashpad (crash reporter) similarly registers per-launch Mach services.
  ;; The prefixes are scoped to Chrome/Chromium names and carry no host-user
  ;; authority — they are ad-hoc bootstrap services, not launchd daemons.
  (global-name-prefix "com.google.Chrome.MachPortRendezvousServer.")
  (global-name-prefix "com.google.Chromium.MachPortRendezvousServer.")
  (global-name-prefix "org.chromium.Chromium.MachPortRendezvousServer.")
  (global-name-prefix "com.google.chrome.for.testing.MachPortRendezvousServer.")
  (global-name-prefix "org.chromium.crashpad."))

;; Keep these four denied explicitly, after the allow above, so that widening
;; the allow later cannot quietly re-admit them.
;; diskarbitrationd -- diskutil mount, hdiutil attach, Finder disk handling
;; NetAuthAgent     -- NetFS: 'open smb://...', Connect to Server
;; NetAuthSysAgent
;; appleeventsd     -- disallow osascript telling Finder to do it
(deny mach-lookup
  (global-name "com.apple.DiskArbitration.diskarbitrationd")
  (global-name "com.apple.NetAuthAgent")
  (global-name "com.apple.NetAuthSysAgent")
  (global-name "com.apple.appleeventsd"))

;; Default-deny reads under /Users, then re-allow only the sandvault
;; user's home and its shared workspace. Catches the host user's home
;; plus any other accounts on the machine (other users, /Users/Guest,
;; sibling sv-* workspaces under /Users/Shared) without enumeration.
;; Last-match-wins, so the re-allows below must follow this deny.
;;
;; The literal re-allows on /Users and /Users/Shared grant lookup of
;; those directory entries themselves so that path resolution into the
;; allowed subpaths works. Without them, mkdir -p and open() under
;; the allowed subtrees fail because path traversal touches the denied
;; parent components.
(deny file-read*
    (subpath "/Users"))
(allow file-read*
    (literal "/Users")
    (literal "/Users/Shared")
    (subpath "$SHARED_WORKSPACE")
    (subpath "/Users/$SANDVAULT_USER"))

;; Deny /Library/Keychains, then re-allow only System.keychain.
;; The other keychains there hold user and system secrets, and unlike
;; /dev/*disk* they are not protected by restrictive file permissions
;; (System.keychain itself is mode 644), so this deny is the only thing
;; keeping the sandvault user out of them.
;; System.keychain is re-allowed because it holds the CA trust anchors
;; that tools like LightPanda need to validate TLS connections; its
;; contents are public certificates, not secrets.
(deny file-read*
    (subpath "/Library/Keychains"))
(allow file-read*
    (literal "/Library/Keychains/System.keychain"))

;; Allow writes to sandvault home, shared workspace, temporary directories.
;; Allow writes to devices, which are protected by unix permissions
(allow file-write*
    (subpath "$SHARED_WORKSPACE")
    (subpath "/Users/$SANDVAULT_USER")
    (subpath "/tmp")
    (subpath "/private/tmp")
    (subpath "/var/folders")
    (subpath "/private/var/folders")
    (subpath "/dev"))

;; Block raw disk and packet-capture devices, for writing too. Defense in
;; depth: /dev/*disk* is already root:operator 640, but this removes
;; reliance on POSIX perms alone. Last-match-wins, so this deny must follow
;; the /dev write allow above; written before it, the allow re-admitted
;; writes and only the file permissions refused them (#435).
(deny file-read* file-write*
    (regex #"^/dev/r?disk")
    (regex #"^/private/dev/r?disk")
    (regex #"^/dev/bpf"))

;; allow basic process info queries
(allow process-info*)
(allow sysctl-read)

;; allow process exec/fork (ps may require process info access)
(allow process*)

;; allow /bin/ps (setuid) to run without sandbox restrictions
(allow process-exec
    (literal "/bin/ps")
    (with no-sandbox))
EOF
        # The version line marks which policy this profile carries. The
        # placeholder is filled in here rather than expanded in the heredoc so
        # that profile_needs_rewrite compares against the one constant.
        # shellcheck disable=SC2154 # SANDBOX_PROFILE_CONTENT is referenced but not assigned (yes it is)
        SANDBOX_PROFILE_CONTENT="${SANDBOX_PROFILE_CONTENT//__SV_PROFILE_VERSION__/$SV_SANDBOX_PROFILE_VERSION}"
        # Write a fresh root owned temp file beside the target, then rename it
        # onto the target: rewriting in place lets a concurrent session apply a
        # half-written, more permissive profile, and a fixed temp name would let
        # two writers share one inode.
        SANDBOX_PROFILE_TMP="$(sudo /usr/bin/mktemp "/var/sandvault/.sandbox-$SANDVAULT_USER.XXXXXXXX")"
        # shellcheck disable=SC2154
        echo "$SANDBOX_PROFILE_CONTENT" | sudo tee "$SANDBOX_PROFILE_TMP" > /dev/null
        sudo /bin/chmod 0444 "$SANDBOX_PROFILE_TMP"
        # A profile that fails to parse would be installed and then stick for
        # good, because its own version line makes it look current, so load it
        # before the rename.
        if ! sudo /usr/bin/sandbox-exec -f "$SANDBOX_PROFILE_TMP" /usr/bin/true &>/dev/null; then
            # Second run only to keep the ERR trap quiet while the text is
            # captured for the abort message.
            SANDBOX_PROFILE_ERROR="$(sudo /usr/bin/sandbox-exec -f "$SANDBOX_PROFILE_TMP" /usr/bin/true 2>&1 || true)"
            sudo rm -f "$SANDBOX_PROFILE_TMP"
            abort "Sandbox profile does not load: $SANDBOX_PROFILE_ERROR"
        fi
        sudo /bin/mv -f "$SANDBOX_PROFILE_TMP" "$SANDBOX_PROFILE"
    fi
fi


###############################################################################
# Create passwordless SSH key with permission to remotely login to guest
###############################################################################
if [[ "$NESTED" == "true" ]]; then
    : # SSH already configured
else
    configure_ssh_access
fi


###############################################################################
# Write config merge scripts to shared workspace
#
# These scripts run as the sandbox user during session startup (called by
# configure). They merge required settings into existing config files rather
# than overwriting them, so agent/tool modifications persist across sessions.
###############################################################################
if [[ "$NESTED" == "true" ]]; then
    : # Already configured
elif [[ "$REBUILD" == "true" ]]; then
    trace "Writing config merge scripts..."
    GIT_USER_NAME=$(git config --global --get user.name 2>/dev/null || echo "")
    GIT_USER_EMAIL=$(git config --global --get user.email 2>/dev/null || echo "")

    # Security: $SV_PRIVATE_DIR is sandbox-writable. The host must not write
    # there by path (a planted symlink redirects the write). Pipe the scripts
    # through a shell running as the sandbox user, with rm -f first so a
    # symlink at the destination is replaced, not followed.
    printf -v _setup_dir_q '%q' "$SV_PRIVATE_DIR/setup"
    printf -v _gitconfig_q '%q' "$SV_PRIVATE_DIR/setup/gitconfig"
    printf -v _claudejson_q '%q' "$SV_PRIVATE_DIR/setup/claude-json"

    # .gitconfig: seed identity if missing, preserving user overrides
    # Uses a retry loop because concurrent sandbox sessions may race on the
    # git config lock file (~/.gitconfig.lock).
    {
        printf 'set -e\numask 022\nmkdir -p %s\nrm -f %s\n' \
            "$_setup_dir_q" "$_gitconfig_q"
        printf 'cat > %s <<'"'"'SV_SETUP_EOF'"'"'\n' "$_gitconfig_q"
        cat << SETUP_EOF
#!/bin/bash
set -Eeuo pipefail
_git_config_retry() {
    local attempt
    for attempt in 1 2 3 4 5; do
        if "\$@" 2>/dev/null; then
            return 0
        fi
        sleep 0.\$((RANDOM % 5 + 1))
    done
    "\$@"
}
if [[ ! -f "\$HOME/.gitconfig" ]]; then
    _git_config_retry git config -f "\$HOME/.gitconfig" user.name "$GIT_USER_NAME"
    _git_config_retry git config -f "\$HOME/.gitconfig" user.email "$GIT_USER_EMAIL"
fi
if ! git config -f "\$HOME/.gitconfig" --get-all safe.directory 2>/dev/null | /usr/bin/grep -Fx "$SHARED_WORKSPACE/*" &>/dev/null; then
    _git_config_retry git config -f "\$HOME/.gitconfig" --add safe.directory "$SHARED_WORKSPACE/*"
fi
SETUP_EOF
        printf 'SV_SETUP_EOF\nchmod +x %s\n' "$_gitconfig_q"
    } | sudo -u "$SANDVAULT_USER" /bin/sh \
        || abort "Failed to install setup/gitconfig as $SANDVAULT_USER"

    # .claude.json: seed if missing (onboarding flags only matter on first run)
    {
        printf 'set -e\numask 022\nmkdir -p %s\nrm -f %s\n' \
            "$_setup_dir_q" "$_claudejson_q"
        printf 'cat > %s <<'"'"'SV_SETUP_EOF'"'"'\n' "$_claudejson_q"
        cat << 'SETUP_EOF'
#!/bin/bash
set -Eeuo pipefail
if [[ ! -f "$HOME/.claude.json" ]]; then
    cat > "$HOME/.claude.json" << 'JSON_EOF'
{
  "hasCompletedOnboarding": true,
  "bypassPermissionsModeAccepted": true,
  "tipsHistory": {
    "new-user-warmup": 1
  }
}
JSON_EOF
fi
SETUP_EOF
        printf 'SV_SETUP_EOF\nchmod +x %s\n' "$_claudejson_q"
    } | sudo -u "$SANDVAULT_USER" /bin/sh \
        || abort "Failed to install setup/claude-json as $SANDVAULT_USER"
fi


###############################################################################
# Copy guest/home/. to sandvault $HOME
###############################################################################
if [[ "$NESTED" == "true" ]]; then
    : # Home already configured
elif [[ "$NO_BUILD" == "false" ]]; then
    debug "Configure $SANDVAULT_USER home directory..."
    sudo "$SUDOERS_BUILD_HOME_SCRIPT_NAME"
fi


###############################################################################
# Mark installation as complete
###############################################################################
if [[ "$NESTED" == "true" ]]; then
    : # Marker already configured
elif [[ "$NO_BUILD" == "true" ]]; then
    if [[ ! -f "$INSTALL_MARKER" ]]; then
        abort "--no-build set: install marker is missing"
    fi
else
    debug "Creating installation marker..."
    mkdir -p "$(dirname "$INSTALL_MARKER")"
    date > "$INSTALL_MARKER"
fi


###############################################################################
# Locate user configuration directory for configure script
###############################################################################
# Place custom configuration files in $SHARED_WORKSPACE/user/ — this directory
# is accessible to both $HOST_USER and $SANDVAULT_USER.
if [[ -d "$WORKSPACE/guest/home/user" ]]; then
    abort "Storing user configuration in 'guest/home/user/' is no longer supported. Move it to the shared workspace instead:\n\n  /usr/bin/rsync --archive --remove-source-files '$WORKSPACE/guest/home/user/' '$SHARED_WORKSPACE/user/' && rmdir '$WORKSPACE/guest/home/user'"
fi


###############################################################################
# Fix permissions (runs with --fix-permissions regardless of --rebuild)
###############################################################################
if [[ "$FIX_PERMISSIONS" == "true" ]]; then
    # /var/sandvault/ must be world-traversable for sandvault user to read sandbox profile
    SV_DIR="$(dirname "$SUDOERS_BUILD_HOME_SCRIPT_NAME")"
    if [[ -d "$SV_DIR" ]]; then
        sv_dir_perms=$(/usr/bin/stat -f "%Lp" "$SV_DIR")
        if [[ "$sv_dir_perms" != "755" ]]; then
            debug "Fixing $SV_DIR permissions: $sv_dir_perms -> 0755"
            sudo /bin/chmod 0755 "$SV_DIR"
        else
            debug "$SV_DIR permissions ok (0755)"
        fi
    fi

    # Fix homebrew symlinks for any installed tools
    # shellcheck disable=SC2310 # brew_shellenv intentionally used in condition
    if brew_shellenv 2>/dev/null; then
        for tool_cli in claude codex opencode gemini pi muse herdr; do
            brew_link="$(brew --prefix)/bin/$tool_cli"
            if [[ -L "$brew_link" ]]; then
                link_perms=$(/usr/bin/stat -f "%Lp" "$brew_link")
                if [[ "$((8#$link_perms & 8#0005))" -eq 0 ]]; then
                    debug "Fixing symlink permissions: $brew_link ($link_perms -> 0755)"
                    /bin/chmod -h 0755 "$brew_link"
                else
                    debug "Symlink permissions ok: $brew_link ($link_perms)"
                fi
            fi
        done

        # Check homebrew bin directory
        brew_bin_dir="$(brew --prefix)/bin"
        if [[ -d "$brew_bin_dir" ]]; then
            dir_perms=$(/usr/bin/stat -f "%Lp" "$brew_bin_dir")
            if [[ "$((8#$dir_perms & 8#0005))" -eq 0 ]]; then
                warn "Homebrew bin directory ($brew_bin_dir) has restrictive permissions ($dir_perms). Run: sudo chmod -R o+rX $(brew --prefix)"
            else
                debug "Homebrew bin directory permissions ok ($dir_perms)"
            fi
        fi
    fi

    debug "Permissions check complete"
fi

# Install the Claude Code /sv skill when Claude Code is present. The skill
# lives under the sandvault namespace (~/.claude/skills/sandvault) so it
# won't collide with any other skill named "sv". Use /bin/ln explicitly —
# GNU coreutils `ln` on PATH (e.g. via Homebrew) has incompatible flag
# handling that has bitten this project before.
if [[ -d "$HOME/.claude" ]]; then
    SV_SKILL_SOURCE="$WORKSPACE/skills/sandvault/sv"
    SV_SKILL_DEST="$HOME/.claude/skills/sandvault-sv"
    if [[ ! -L "$SV_SKILL_DEST" ]]; then
        mkdir -p "$(dirname "$SV_SKILL_DEST")"
        /bin/ln -sfn "$SV_SKILL_SOURCE" "$SV_SKILL_DEST"
        debug "Installed /sv skill symlink at $SV_SKILL_DEST"
    fi
fi

if [[ "$COMMAND" == "build" ]]; then
    exit 0
fi


###############################################################################
# Verify permissions before running
###############################################################################
SV_DIR="$(dirname "$SANDBOX_PROFILE")"
if [[ -d "$SV_DIR" ]]; then
    sv_dir_perms=$(/usr/bin/stat -f "%Lp" "$SV_DIR")
    if [[ "$((8#$sv_dir_perms & 8#0005))" -eq 0 ]]; then
        warn "$SV_DIR has restrictive permissions ($sv_dir_perms). Run: sv --fix-permissions"
    fi
fi
if [[ -f "$SANDBOX_PROFILE" && ! -r "$SANDBOX_PROFILE" ]]; then
    warn "Cannot read sandbox profile ($SANDBOX_PROFILE). Run: sv --fix-permissions"
fi


# kitty doesn't set this properly :(
TERM_PROGRAM="${TERM_PROGRAM:-e.g. ghostty, kitty, iTerm, WezTerm}"
heredoc LOCAL_NETWORK_ERROR << EOF
\n
ERROR: unable to connect to the local Virtual Machine over SSH.

Your terminal app ($TERM_PROGRAM)
has not been granted "Local Network" access rights,
which are required to SSH to the Virtual Machine.

- Open "System Settings.app"
- Navigate to "Privacy & Security"
- Select "Local Network"
- Grant access to your terminal application
\n
EOF

# Set up trap to clean up this session's host-side processes on exit
if [[ "$NESTED" == "false" ]]; then
    sv_exit_code=0
    trap 'sv_exit_code=$?; set +e; unregister_session; exit $sv_exit_code' EXIT
    if [[ "$USE_IOS_SIMULATOR" == "true" ]]; then
        start_ios_simulator
    fi
else
    if [[ "$USE_IOS_SIMULATOR" == "true" && -z "${SV_IOS_SIMULATOR_ENDPOINT:-}" ]]; then
        # Nested session with --ios: the simulator runs on the host,
        # so the parent session must already have started it.
        abort "--ios requires a simulator, but the parent sandvault session was not started with --ios"
    fi
fi

# TMPDIR: claude (and perhaps other AI agents) creates temporary directories in locations
# that are shared, e.g. /tmp/claude and /private/tmp/claude, which doesn't work when there
# are multiple users running the agent on the same computer.
# Fix: set TMPDIR after the shell has started running.
#
# Source login files explicitly in a single zsh -c invocation rather than spawning
# an intermediate "zsh --login". This avoids double-sourcing .zshenv and ensures
# piped stdin passes through to the final process (an interactive login shell would
# consume stdin as commands).
#
# ~/configure runs once per outer sv invocation (skipped when nested) before
# .zshenv is sourced, so per-session setup happens exactly once instead of being
# guarded by a lock file inside .zshenv.
ZSH_COMMAND="export TMPDIR=\$(mktemp -d); cd ~"
if [[ "$NESTED" == "false" ]]; then
    ZSH_COMMAND="$ZSH_COMMAND; ~/configure"
fi
ZSH_COMMAND="$ZSH_COMMAND; source ~/.zshenv; source ~/.zprofile; source ~/.zshrc"

# Browsers run inside the sandbox, so file:// URLs and downloads can only reach
# what the sandbox can. Source the start script after shell init so homebrew
# PATH is available. ~/bin/start-* are deployed by the guest/home rsync above.
# Every sv call (nested or not) starts its own browser; an inherited
# SV_BROWSER_ENDPOINT is not passed through.
if [[ "$USE_BROWSER" == "true" ]]; then
    ZSH_COMMAND="$ZSH_COMMAND; source ~/bin/start-$BROWSER_KIND"
fi

if [[ "$COMMAND" != "" ]]; then
    # Agent command (sv claude -- optional arguments here): exec it under zsh
    ZSH_COMMAND="$ZSH_COMMAND; exec $(set -e; quote_zsh_args "$COMMAND" "${COMMAND_ARGS[@]+"${COMMAND_ARGS[@]}"}")"
elif [[ ${#COMMAND_ARGS[@]} -gt 0 ]]; then
    # Shell command with args (sv shell -- echo foo): exec in zsh
    ZSH_COMMAND="$ZSH_COMMAND; exec $(set -e; quote_zsh_args "${COMMAND_ARGS[@]}")"
elif [[ -t 0 ]]; then
    # Shell command without args in a tty (sv shell): drop into an interactive shell
    ZSH_COMMAND="$ZSH_COMMAND; exec /bin/zsh -i"
else
    # Shell command without args and stdin is piped (e.g. `echo cmd | sv shell`):
    # exec a non-interactive zsh that reads commands from stdin without printing
    # prompts or triggering interactive-only hooks like direnv.
    ZSH_COMMAND="$ZSH_COMMAND; exec /bin/zsh"
fi

SANDBOX_EXEC=()
if [[ "$USE_SANDBOX" == "true" ]]; then
    SANDBOX_EXEC=(/usr/bin/sandbox-exec -f "$SANDBOX_PROFILE")
else
    debug "Sandbox disabled: running without sandbox-exec restrictions"
fi

# Extra environment variables (e.g. iOS bridge endpoint, native install
# flag). These are expanded into the "/usr/bin/env -i ..." argv below so
# they survive sudo/SSH and the env scrubber, which is how nested `sv --ios`
# invocations inherit SV_IOS_SIMULATOR_ENDPOINT from the parent session.
EXTRA_ENV=()
EXTRA_ENV+=("GIT_CONFIG_COUNT=1")
EXTRA_ENV+=("GIT_CONFIG_KEY_0=safe.directory")
# Same literal value in SSH mode: quote_zsh_args protects the glob there.
EXTRA_ENV+=("GIT_CONFIG_VALUE_0=$SHARED_WORKSPACE/*")

# Pass identity so sandbox-side scripts can resolve the host user and profile
# without ambiguous prefix-stripping.  See design spec section 3.
EXTRA_ENV+=("SV_HOST_USER=$HOST_USER")
# sv2 sessions have SV_WORKSPACE (and no SHARED_WORKSPACE), so a script that
# reads it works in either.
EXTRA_ENV+=("SV_WORKSPACE=$SHARED_WORKSPACE")
# Always set, "default" for the default profile, as sv2 does, so a program
# can rely on it. sv-identity.sh reads "default" back as the default profile.
EXTRA_ENV+=("SV_PROFILE=${SV_PROFILE:-default}")

if [[ "$NATIVE_INSTALL" == "true" ]]; then
    EXTRA_ENV+=("SV_NATIVE_INSTALL=true")
fi

# --pbcopy=decline: pbcopy in the session (guest/home/bin/pbcopy) fails, so
# programs that fall back to OSC 52 when pbcopy fails (herdr) copy through
# the terminal to the user's clipboard (#445). herdr's wrapper sets it too.
# A nested session keeps the outer session's choice.
if [[ "$PBCOPY_DECLINE" == "true" \
    || ( "$NESTED" == "true" && -n "${SV_PBCOPY_DECLINE:-}" ) ]]; then
    EXTRA_ENV+=("SV_PBCOPY_DECLINE=1")
fi

# Tell the guest whether sandbox-exec is off, so tools that start long-lived
# servers (herdr) can refuse. Nested sessions force USE_SANDBOX=false, so they
# always get SV_NO_SANDBOX=true: by design, herdr does not run when nested.
if [[ "$USE_SANDBOX" == "false" ]]; then
    EXTRA_ENV+=("SV_NO_SANDBOX=true")
fi

if [[ "$USE_IOS_SIMULATOR" == "true" ]]; then
    if [[ -n "${SV_IOS_SIMULATOR_ENDPOINT:-}" ]]; then
        EXTRA_ENV+=("SV_IOS_SIMULATOR_ENDPOINT=$SV_IOS_SIMULATOR_ENDPOINT")
        if [[ -n "${SV_IOS_BRIDGE_TOKEN:-}" ]]; then
            EXTRA_ENV+=("SV_IOS_BRIDGE_TOKEN=$SV_IOS_BRIDGE_TOKEN")
        fi
    elif [[ -n "$IOS_BRIDGE_PORT" ]]; then
        EXTRA_ENV+=("SV_IOS_SIMULATOR_ENDPOINT=http://127.0.0.1:$IOS_BRIDGE_PORT")
        EXTRA_ENV+=("SV_IOS_BRIDGE_TOKEN=$IOS_BRIDGE_TOKEN")
    else
        abort "iOS bridge port not available. Bridge may have failed to start."
    fi
fi

if [[ -n "${COLORTERM:-}" ]]; then
    EXTRA_ENV+=("COLORTERM=$COLORTERM")
fi

# Forward locale so UTF-8 glyphs render instead of falling back to "C"
for var in LANG LC_ALL LC_CTYPE LC_COLLATE LC_MESSAGES LC_MONETARY LC_NUMERIC LC_TIME; do
    if [[ -n "${!var:-}" ]]; then
        EXTRA_ENV+=("$var=${!var}")
    fi
done

# Forward TERMINFO (e.g. Ghostty sets it to its app bundle) so custom TERM
# values resolve; skip paths in the host home, which sandvault can't read
if [[ -n "${TERMINFO:-}" && "$TERMINFO" != "$HOME" && "$TERMINFO" != "$HOME/"* ]]; then
    EXTRA_ENV+=("TERMINFO=$TERMINFO")
fi

if [[ "$MODE" == "ssh" ]]; then
    # Only allocate a TTY for interactive shells and agent TUIs;
    # skip it for `sv shell -- <cmd>` and when stdin isn't a TTY.
    SSH_TTY_OPT="-t"
    if [[ ! -t 0 || ( "$COMMAND" == "" && ${#COMMAND_ARGS[@]} -gt 0 ) ]]; then
        SSH_TTY_OPT="-T"
    fi

    trace "Checking SSH connectivity"
    if ! ssh_check_output=$(ssh \
        -o BatchMode=yes \
        -o ConnectTimeout=2 \
        -o ConnectionAttempts=1 \
        -o LogLevel=ERROR \
        -o StrictHostKeyChecking=no \
        -o UserKnownHostsFile=/dev/null \
        -n \
        -i "$SSH_KEYFILE_PRIV" \
        "$SANDVAULT_USER@$SSH_HOST" \
        exit 0 2>&1)
    then
        if /usr/bin/grep -qiE "permission denied|authentication failed" <<< "$ssh_check_output"; then
            error "SSH authentication failed for $SANDVAULT_USER@$SSH_HOST."
            error "Verify your SSH key is installed and authorized on the host."
        else
            # shellcheck disable=SC2154 # LOCAL_NETWORK_ERROR is referenced but not assigned (yes it is)
            error "$LOCAL_NETWORK_ERROR"
            debug "$ssh_check_output"
            read -n 1 -s -r -p "Press any key to open System Settings"
            open "/System/Library/PreferencePanes/Security.prefPane"
        fi
        exit 1
    fi

    debug "SSH $SANDVAULT_USER@$SSH_HOST"

    # Nested sessions install no EXIT trap, so there is nothing to preserve:
    # exec directly and avoid keeping a supervisor process around.
    sv_session_rc=0
    sv_session_runner=(run_session)
    [[ "$NESTED" == "true" ]] && sv_session_runner=(exec)
    # Build the remote command as a single quoted string. SSH joins all
    # trailing arguments with spaces and passes them through the remote
    # login shell, so every element must be individually quoted to survive
    # spaces, metacharacters, and sandbox-chosen directory names. Pass
    # ZSH_COMMAND unquoted here: quoting it again would hand zsh -c a
    # literal quoted string, which it runs as a single command name.
    SSH_REMOTE_CMD="$(set -e; quote_zsh_args \
        /usr/bin/env -i \
            "HOME=/Users/$SANDVAULT_USER" \
            "USER=$SANDVAULT_USER" \
            "SHELL=/bin/zsh" \
            "TERM=${TERM:-}" \
            "INITIAL_DIR=$INITIAL_DIR" \
            "SHARED_WORKSPACE=$SHARED_WORKSPACE" \
            "SV_SESSION_ID=$SV_SESSION_ID" \
            "SV_VERBOSE=$SV_VERBOSE" \
            "VERBOSE=${VERBOSE:-}" \
            "PATH=/usr/bin:/bin:/usr/sbin:/sbin" \
            "${EXTRA_ENV[@]+"${EXTRA_ENV[@]}"}" \
            "${SANDBOX_EXEC[@]+"${SANDBOX_EXEC[@]}"}" \
            /bin/zsh -c "$ZSH_COMMAND")"
    "${sv_session_runner[@]}" ssh \
        -q \
        "$SSH_TTY_OPT" \
        -o StrictHostKeyChecking=no \
        -o UserKnownHostsFile=/dev/null \
        -i "$SSH_KEYFILE_PRIV" \
        "$SANDVAULT_USER@$SSH_HOST" \
        "$SSH_REMOTE_CMD" || sv_session_rc=$?
    exit "$sv_session_rc"
else

    # Both launchers end in "env -i", which clears the environment so PATH
    # does not carry over; the arguments below are NAME=value pairs and then
    # the command.
    if [[ "$NESTED" == "true" ]]; then
        # Already the sandvault user; the session inherits the parent
        # session's launchd domain
        LAUNCHER=(/usr/bin/env -i)
    else
        # Verify passwordless sudo is working
        trace "Checking passwordless sudo"
        if ! sudo --non-interactive "$SANDVAULT_LAUNCHER" /usr/bin/true ; then
            error "Passwordless sudo to $SANDVAULT_USER user is not configured correctly."
            error "Please run: ${BASH_SOURCE[0]} build --rebuild"
            exit 1
        fi

        # The root owned launcher runs "launchctl asuser <uid>" and then
        # "sudo --login --set-home --user=$SANDVAULT_USER env -i", so the session
        # runs in the sandvault user's own launchd domain rather than the host
        # user's login session (see "Session launcher" above).
        LAUNCHER=(sudo --non-interactive "$SANDVAULT_LAUNCHER")
    fi

    # Launch interactive shell as sandvault user
    # Use sandbox-exec to restrict access to external drives
    debug "Shell $SANDVAULT_USER@$SSH_HOST"

    # sudo requires only ONE layer of shell parsing: local shell → /bin/zsh
    # Simple double quotes "$ZSH_COMMAND" are sufficient because sudo passes arguments
    # directly to the command without an intermediate shell parsing layer.
    # This is different from SSH (see above) which requires extra quoting.
    # Nested sessions install no EXIT trap, so there is nothing to preserve:
    # exec directly and avoid keeping a supervisor process around.
    sv_session_rc=0
    sv_session_runner=(run_session)
    [[ "$NESTED" == "true" ]] && sv_session_runner=(exec)
    "${sv_session_runner[@]}" "${LAUNCHER[@]}" \
            "HOME=/Users/$SANDVAULT_USER" \
            "USER=$SANDVAULT_USER" \
            "SHELL=/bin/zsh" \
            "TERM=${TERM:-}" \
            "INITIAL_DIR=$INITIAL_DIR" \
            "SHARED_WORKSPACE=$SHARED_WORKSPACE" \
            "SV_SESSION_ID=$SV_SESSION_ID" \
            "SV_VERBOSE=$SV_VERBOSE" \
            "VERBOSE=${VERBOSE:-}" \
            "PATH=/usr/bin:/bin:/usr/sbin:/sbin" \
            "${EXTRA_ENV[@]+"${EXTRA_ENV[@]}"}" \
            "${SANDBOX_EXEC[@]+"${SANDBOX_EXEC[@]}"}" \
            /bin/zsh -c "$ZSH_COMMAND" || sv_session_rc=$?
    exit "$sv_session_rc"
fi

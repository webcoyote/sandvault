# shellcheck shell=bash
# The `find` primaries that select what sv may change the owner and mode of
# in a workspace, as root: every directory, and every entry that is neither a
# symbolic link nor a file with more than one hard link (whose other name may
# be outside the workspace).
#
# Directories are named on their own because a directory's link count is
# never 1: on APFS it is 2 for an empty one and grows with its
# subdirectories. `! -type l -links 1` alone therefore skipped every
# directory, and directories the sandbox made stayed the sandbox's.
#
# Use as: sudo find ROOT "${SV_OWNABLE[@]}" -exec ... {} +
# Source from a script with `set -Eeuo pipefail` already in effect.
# shellcheck disable=SC2034 # used by the scripts that source this file
SV_OWNABLE=( "(" -type d -o "(" ! -type l -links 1 ")" ")" )

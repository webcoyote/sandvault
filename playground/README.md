# Playground


## Sandbox testbed

`sandbox-testbed` is a minimal sandbox runner for experimenting with `sandbox-exec` policies.

Usage examples:

- Interactive shell: `./sandbox-testbed`
- Run a command: `./sandbox-testbed -- echo hello`


## Requirements

- A sandbox user named `sandvault-$USER` created via `./sv build`.
- Passwordless sudo for that sandbox user (also set up by `./sv build`).


## sandbox_check spike

`sandbox-check/run` compares `sandbox_check` (private API) with the real
operation under `sandbox-exec`, for mach-lookup, file read, write and create
(of a new path, of one that exists, and asked of its directory), file
metadata (stat and lstat, through symbolic links) and unix-socket connect,
under an allow-default, a deny-default and (`--sv2`) sv2's rendered default
profile. Results and the recommendations are in TASK-0119 and TASK-0122.
Needs no sudo.

+++
title = "Profiles"
description = "Run separate SandVault sandboxes, each with its own macOS user, credentials, SSH keys, and workspace."
weight = 50
+++

A profile is a separate sandbox, with its own macOS account, logins, credentials and shared folder. Use profiles to keep an agent working on one project away from another.

> **Note:** All agents in a profile share its credentials. If you give a profile a GitHub token, every agent in it can use the token.

## Use a profile

Add `--profile NAME` (or `-P NAME`). `sv` creates the profile the first time.

```bash
sv --profile work claude
sv-clone --profile work https://github.com/org/repo.git   # copy a repository in
sv clipboard --profile work copy                          # copy text out
sv-gh-token --profile work                                # add a GitHub token
```

A name has 1 to 16 characters, using only lowercase letters and digits. `default` is the sandbox you get without a profile.

To use a profile every time, set it in your shell profile. `--profile` still overrides it.

```bash
export SV_PROFILE=work
```

## List and remove profiles

| Task | Command |
|---|---|
| List your profiles | `sv profiles` |
| Remove one | `sv --profile work uninstall` |
| Remove all of them | `sv uninstall --all` |

Files in the shared folders are kept.

## Where a profile's files are

| | Default profile | Profile `NAME` |
|---|---|---|
| Shared folder | `/Users/Shared/sv-$USER` | `/Users/Shared/sv-$USER-NAME` |
| Account | `sandvault-$USER` | `sandvault-$USER-NAME` |
| Extra SSH keys | `~/.config/codeofhonor/sandvault/authorized_keys.d/` | `~/.config/codeofhonor/sandvault/authorized_keys.d/NAME/` |

In a session, scripts can read the profile's name from `SV_PROFILE`, the shared folder from `SV_WORKSPACE`, and your username from `SV_HOST_USER`.

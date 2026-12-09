+++
title = "Profiles"
description = "Run separate SandVault sandboxes, each with its own macOS user, credentials, SSH keys, and workspace."
weight = 50
+++

Profiles let you run separate sandboxes with isolated credentials, SSH keys, and workspaces. Each profile gets its own macOS user account. For example, you might keep a `work` profile apart from your personal projects.

## Use a profile

Add `--profile NAME` (or `-P NAME`) to any `sv` command:

```bash
sv --profile work claude
```

Other tools accept it too:

```bash
sv-clone --profile work https://github.com/org/repo.git   # clone into the profile's workspace
sv clipboard --profile work copy                          # copy that profile's clipboard
sv-gh-token --profile work                                # install a GitHub token in that profile
```

## Set a default profile

Set `SV_PROFILE` in your shell profile to choose a default. The `--profile` flag overrides it.

```bash
export SV_PROFILE=work
```

With no profile selected, `sv` behaves exactly as it does without profiles.

## What each profile gets

| | Default profile | Profile `NAME` |
|---|---|---|
| Account | `sandvault-$USER` | `sandvault-$USER-NAME` |
| Shared folder | `/Users/Shared/sv-$USER` | `/Users/Shared/sv-$USER-NAME` |
| Extra SSH keys | `~/.config/codeofhonor/sandvault/authorized_keys.d/` | `~/.config/codeofhonor/sandvault/authorized_keys.d/NAME/` |

## Profile names

Profile names must match `[a-z0-9]{1,16}`: 1 to 16 lowercase letters or digits.

`default` names the default profile, as in sv2: `sv --profile default` is plain `sv`.

## Inside a session

`SV_PROFILE` is always set inside a session: the profile's name, or `default` for the default profile. `SV_HOST_USER`, `SV_WORKSPACE` (the same as `SHARED_WORKSPACE`) and `SV_SESSION_ID` are set too, under the same names sv2 uses.

## List and remove profiles

| Task | Command |
|---|---|
| List all profiles owned by you | `sv profiles list` (or `sv profiles`) |
| Remove one profile | `sv --profile work uninstall` |
| Remove all profiles and sweep orphan files | `sv uninstall --all` |

> **Note:** All agents that use the same profile share any credential installed in it, such as a GitHub token from [`sv-gh-token`](@/docs/sv/github.md).

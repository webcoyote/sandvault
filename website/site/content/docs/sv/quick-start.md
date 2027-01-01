+++
title = "Quick start"
description = "Run Claude Code, Codex, OpenCode, Gemini, pi, Muse Code, herdr, or a shell inside the SandVault sandbox."
weight = 20
+++

## Run an agent

The sandbox can't read your home folder, so work in the shared folder, `/Users/Shared/sv-$USER`. The easiest way to put a git repository there is [`sv-clone`](@/docs/sv/sv-clone.md).

```bash
sv-clone ~/src/my-app -- claude                       # copy a project in and start Claude Code
sv claude /Users/Shared/sv-$USER/repos/my-app         # start in a project that's already there
```

| Command | Shortcut | Runs |
|---|---|---|
| `sv claude` | `sv cl` | Claude Code |
| `sv codex` | `sv co` | OpenAI Codex |
| `sv opencode` | `sv o` | OpenCode |
| `sv gemini` | `sv g` | Google Gemini |
| `sv pi` | `sv p` | pi |
| `sv muse` | `sv m` | Muse Code |
| `sv herdr` | `sv hd` | herdr (many agents in one terminal) |

Log in to the agent the first time. The sandbox is a separate account and doesn't have your login.

> **Warning:** Agents run **without asking for approval**. They can change or delete anything in the shared folder, and use any credential you give the sandbox. Keep a copy of your work elsewhere, and review changes before you run them in your own account.

These are the settings `sv` uses:

| Agent | Setting |
|---|---|
| Claude Code | `--dangerously-skip-permissions` |
| OpenAI Codex | `--dangerously-bypass-approvals-and-sandbox` |
| OpenCode | `OPENCODE_PERMISSION='{"*":"allow"}'` |
| Google Gemini | `--yolo` |
| pi | `--approve`, which trusts the project's own files. pi never asks for approval to run commands. |
| Muse Code | `--yolo`, which also turns off Muse's own sandbox |

## Open a shell

```bash
sv shell   # shortcut: sv s
```

## Next steps

- [Security model](@/docs/sv/security-model.md): what the sandbox does and doesn't protect
- [Cloning repositories](@/docs/sv/sv-clone.md): get changes back safely
- [Usage](@/docs/sv/usage.md): pass arguments to agents and set options
- [Profiles](@/docs/sv/profiles.md): keep separate sandboxes for separate work

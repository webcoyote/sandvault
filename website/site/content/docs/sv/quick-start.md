+++
title = "Quick start"
description = "Run Claude Code, Codex, OpenCode, Gemini, pi, Muse Code, herdr, or a shell inside the SandVault sandbox."
weight = 20
+++

Each `sv` command opens a tool inside the sandbox. Every command has a short form.

## Run an agent

| Command | Shortcut | Runs |
|---|---|---|
| `sv claude` | `sv cl` | Claude Code |
| `sv codex` | `sv co` | OpenAI Codex |
| `sv opencode` | `sv o` | OpenCode |
| `sv gemini` | `sv g` | Google Gemini |
| `sv pi` | `sv p` | pi |
| `sv muse` | `sv m` | Muse Code |
| `sv herdr` | `sv hd` | herdr (many agents, one terminal) |

For example:

```bash
sv claude
```

Agents run in their permission-bypass modes (for example, Claude Code with `--dangerously-skip-permissions`), because the sandbox, not the agent, is the security boundary. See [Why SandVault?](@/docs/sv/_index.md#why-sandvault) for each agent's settings.

## Open a shell

```bash
sv shell   # shortcut: sv s
```

## Start in a specific directory

Each command takes an optional path:

```bash
sv claude /Users/Shared/sv-$USER/repos/my-app
```

The sandbox cannot read your home directory, so work in the shared folder `/Users/Shared/sv-$USER`. The easiest way to get a repository there is [`sv-clone`](@/docs/sv/sv-clone.md).

## Next steps

- [Usage](@/docs/sv/usage.md): pass arguments to agents, run one-off commands, and use SSH mode
- [Cloning repositories](@/docs/sv/sv-clone.md): copy a repository into the sandbox and start an agent there
- [Profiles](@/docs/sv/profiles.md): keep separate sandboxes for separate work

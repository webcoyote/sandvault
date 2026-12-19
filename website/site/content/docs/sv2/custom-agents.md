+++
title = "Custom agents"
description = "Add or change an AI agent in sv2 with a configuration file, without changing sv2."
weight = 90
+++

You can add an agent that `sv2` doesn't know, or change a built-in one, with a configuration file. You don't need to change `sv2` itself.

## Commands

```bash
sv2 agent list                       # every agent: built-in or yours
sv2 agent describe claude            # what it is, what it runs with, and its homepage
sv2 agent new NAME                   # a definition from a template
sv2 agent new claude --from claude   # a copy of a built-in, to change
```

`list` is the default: plain `sv2 agent` lists too.

## Where definitions live

```text
~/.config/sandvault2/agents/NAME/agent.toml
```

A definition of yours takes precedence over a built-in of the same name, as a whole directory. Once defined, run it like any other agent: `sv2 NAME`.

> **Note:** `sv2` refuses a definition kept where a sandbox could change it. A definition names a Homebrew package that `sv2` installs as you, so a definition the sandbox could edit would let the sandbox run code as you.

## What goes in `agent.toml`

The template from `sv2 agent new` shows every key. Two are required:

- `description`: one line, for `sv2 agent list`.
- `summary`: a few lines and the homepage's address, for `sv2 agent describe`.

A definition covers three things:

1. **Host install** (`[install.host]`): data only. It names a Homebrew package, and `sv2` builds and runs the install command itself, as you.
2. **Guest install** (`[install.guest]`): may be a script. It runs as the sandbox account, inside the sandbox, into the sandbox home. This is what `--native` uses, and what every run uses when a definition has no host install.
3. **Run** (`[run]`): mostly data, such as the agent's permission-bypass flag, how to add to its system prompt, and subcommands that must not get injected flags.

For example (values are illustrative):

```toml
schema = 1

[install.host]          # data only; sv2 builds the argv
brew = { cask = "claude-code" }
binary = ["{brew}/bin/claude"]      # where that install leaves it

[install.guest]
script = "install.sh"
binary = ["~/.local/bin/claude"]    # where that install leaves it

[run]
bypass_flag = "--dangerously-skip-permissions"
system_prompt = { flag = "--append-system-prompt" }
no_inject = ["attach", "logs", "respawn", "rm", "stop", "kill"]
# wrapper = "run.sh"    # optional, runs inside the sandbox
```

An agent with a `system_prompt` is told about a [browser](@/docs/sv2/browser.md) or [iOS simulator](@/docs/sv2/ios-simulator.md) in the session, and how to use it.

## Wrappers

A program that needs more than the keys allow can have a `wrapper`: a shell script beside `agent.toml` that runs in the sandbox, is given the program and its arguments, and runs it. The built-in herdr definition uses one (`sv2/agents/herdr/run.sh` in the repository).

## Learn more

The built-in definitions are in [`sv2/agents`](https://github.com/webcoyote/sandvault/tree/main/sv2/agents) on GitHub.

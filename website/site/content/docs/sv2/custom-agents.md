+++
title = "Custom agents"
description = "Add an AI agent to sv2, or change a built-in one, with a configuration file."
weight = 90
+++

If `sv2` doesn't support an agent you want, you can add it with a configuration file. You can also change a built-in one.

> **Warning:** A definition can install Homebrew packages in your account. Read one that someone else wrote before you use it.

## Add an agent

1. Make a definition from a template, or copy a built-in one that's similar:

   ```bash
   sv2 agent new mine
   sv2 agent new mine --from claude
   ```

2. Edit `~/.config/sandvault2/agents/mine/agent.toml`. The template explains every key.

3. Run it like any other agent:

   ```bash
   sv2 mine
   ```

`sv2 agent list` shows every agent, and `sv2 agent describe NAME` shows the details of one.

To change a built-in agent, give your copy the same name: `sv2 agent new claude --from claude`. Yours then replaces the built-in, and won't get updates to it.

## What goes in `agent.toml`

This example shows the main parts. The values are illustrative.

```toml
schema = 1
description = "Add an AI agent to sv2, or change a built-in one, with a configuration file."
summary = """
What it does, in a few lines.
https://example.com
"""

[install.host]          # install with Homebrew, on your Mac
brew = { cask = "claude-code" }
binary = ["{brew}/bin/claude"]      # where that install puts it

[install.guest]         # install in the sandbox
script = "install.sh"
binary = ["~/.local/bin/claude"]    # where that install puts it

[run]
bypass_flag = "--dangerously-skip-permissions"
system_prompt = { flag = "--append-system-prompt" }
no_inject = ["attach", "logs", "respawn", "rm", "stop", "kill"]
# wrapper = "run.sh"    # optional
```

| Key | What it does |
|---|---|
| `description` | One line for `sv2 agent list`. Required. |
| `summary` | A few lines and the homepage's address, for `sv2 agent describe`. Required. |
| `[install.host]` | The Homebrew package to install on your Mac. |
| `[install.guest]` | A script that installs the agent inside the sandbox. Used with `--native`, or when there's no `[install.host]`. |
| `bypass_flag` | The agent's option that turns off approval prompts. |
| `system_prompt` | How to add instructions for the agent. With it, `sv2` tells the agent how to use the [browser](@/docs/sv2/browser.md) and [iOS simulator](@/docs/sv2/ios-simulator.md). |
| `no_inject` | The agent's subcommands that don't accept those extra options. |
| `wrapper` | A shell script that starts the agent, if it needs more than these keys offer. It runs in the sandbox, and gets the program and its arguments. |

## Sandbox rules

> **Warning:** Rules you add open the sandbox further, for everything in the profile. Allow only what the agent needs.

Most agents don't need this. If the sandbox refuses something the agent needs, run `sv2 audit` on your Mac to see what.

1. Put the rules in a file next to `agent.toml`, such as `sandbox.sb`. It uses the [format of a policy](@/docs/sv2/policies.md#rules).

   ```scheme
   ;; its lock files
   (allow file-write* (subpath "/private/var/tmp/mine-locks-$UID"))
   ```

   `$UID` is the user ID of the sandbox's account.

2. Name the file in `agent.toml`:

   ```toml
   [sandbox]
   rules = "sandbox.sb"
   ```

3. Check the rules:

   ```bash
   sv2 policy check agent/mine
   ```

4. Include them in a policy of your own, and give that policy to the profile. The rules have no effect until you do.

   ```scheme
   ;; ~/.config/sandvault2/policies/with-mine.sb
   (include "sv2/default")
   (include "agent/mine")
   ```

   ```bash
   sv2 profile set work --policy with-mine
   ```

Set the policy again whenever you change the rules.

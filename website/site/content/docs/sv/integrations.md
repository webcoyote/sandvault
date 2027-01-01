+++
title = "herdr & agentsview"
description = "Run many sandboxed agents in one terminal with herdr, and see sandbox sessions in the agentsview dashboard."
weight = 100
+++

## Run many agents with herdr

[herdr](https://herdr.dev) shows several agents side by side in one terminal, and which are working, blocked or done.

```bash
sv herdr                          # start herdr, or reconnect to it
sv herdr -- --session experiments # start a separate herdr session
```

Press `ctrl+b q` to leave. The agents keep running, and the next `sv herdr` reconnects.

### The herdr server outlives the session

Because the agents keep running, they keep the settings that herdr first started with. So:

- The starting folder and `-N` can't be changed later. To use different ones, start a separate session with `-- --session NAME`.
- You can't use `--browser`, `--chrome`, `--lightpanda` or `--ios` with `sv herdr`. Run `sv --browser claude`, or another agent, in its own window.
- You can't use `--no-sandbox`, because every agent you opened later would have less protection too.

### Show what each agent is doing

herdr can show an agent's status more accurately if you add its integration. Run the agent once first, then run this in the sandbox:

```bash
herdr integration install claude
```

This changes the agent's settings in the sandbox.

## See sandbox sessions in agentsview

[agentsview](https://www.agentsview.io) shows the history and cost of your agents' sessions. To include sessions from the sandbox, install agentsview on your Mac, then run:

```bash
sv-agentsview-setup
agentsview serve
```

The first run asks for your permission. It adds the sandbox's session folders to `~/.agentsview/config.toml`, and shows each change before making it. Run it again after you upgrade SandVault, to add any new agents.

If you say no to an agent, you won't be asked about it again. To change your mind, remove its line from `~/.config/codeofhonor/sandvault/agentsview-declined.keys`.

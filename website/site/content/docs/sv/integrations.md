+++
title = "herdr & agentsview"
description = "Run many sandboxed agents in one terminal with herdr, and see sandbox sessions in the agentsview dashboard."
weight = 100
+++

## Run many agents with herdr

[herdr](https://herdr.dev) is a terminal multiplexer for coding agents. It runs several agents as panes in one session, with a sidebar showing which are working, blocked, or done.

```bash
sv herdr                          # start, or reattach to, herdr in the sandbox
sv herdr -- --session experiments # arguments after -- go to herdr (separate server)
```

`sv hd` is the short form. Detach with `ctrl+b q`; the panes keep running, and the next `sv herdr` reattaches.

### The herdr server outlives the session

herdr runs a background server that keeps running after the `sv` command exits, and every pane is a child of that server. Panes therefore keep the sandbox and environment of the session that first started the server, not of a session that attaches later. That is why `sv` restricts how herdr starts:

| Restriction | Reason |
|---|---|
| `--no-sandbox` (`-x`) is refused | An unsandboxed first launch would leave every later pane unsandboxed. Running herdr inside `sv -x shell`, or in a nested `sv` session, is refused for the same reason. |
| Browser options (`--browser`, `--lightpanda`, `--chrome`) and `--ios` are refused | Their endpoints are torn down when you detach, but the server's panes would keep the stale `SV_BROWSER_ENDPOINT` / `SV_IOS_SIMULATOR_ENDPOINT`. Run `sv --browser claude` (or another agent) in its own window instead. |
| Starting directory and `-N` are fixed | They are set when the server starts. Use `-- --session NAME` to get a separate server. |

### State-reporting hooks

herdr can install state-reporting hooks into other agents, for example:

```bash
herdr integration install claude
```

SandVault does not do this automatically because it edits those agents' config files. Run each agent once first so its config folder exists.

## See sandbox sessions in agentsview

[agentsview](https://www.agentsview.io) is a dashboard for AI coding agents with session history, search, and cost tracking. If agentsview is installed on the host, `sv-agentsview-setup` mirrors sandbox session data so it appears next to your host-side sessions.

```bash
# Detect agentsview, prompt to opt in, and configure
sv-agentsview-setup
```

Then start the dashboard:

```bash
agentsview serve
```

Your SandVault sessions appear in the dashboard.

### What setup does

- You are prompted to opt in once, on the first run. After that, each run re-syncs.
- It installs mirror symlinks and adds missing scan paths to `~/.agentsview/config.toml`.
- Agents added in later SandVault releases appear the next time you run the command.
- Before adding a new scan path, it shows a diff and asks for confirmation. If you decline, that agent is skipped permanently.

To re-enable a declined agent, remove its key from:

```text
~/.config/codeofhonor/sandvault/agentsview-declined.keys
```

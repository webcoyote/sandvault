+++
title = "Custom browsers"
description = "Add or change a headless browser in sv2 with a configuration file, without changing sv2."
weight = 95
+++

You can add a headless browser that `sv2` doesn't know, or change a built-in one, with a configuration file. Each browser is a folder holding a `browser.toml` and the shell scripts it names, which run in the sandbox.

```bash
sv2 browser list                     # every browser: built-in or yours
sv2 browser describe moli            # what it is, and its homepage
sv2 browser new mine                 # a definition from a template
sv2 browser new mine --from chrome   # a copy of a built-in, to change
```

`list` is the default: plain `sv2 browser` lists too.

Definitions live in `~/.config/sandvault2/browsers/NAME/` and take precedence over the built-ins of the same name. The template shows every key:

| Key | What it is |
|---|---|
| `description` | One line for `sv2 browser list`. Required. |
| `summary` | A few lines and the homepage's address, for `sv2 browser describe`. Required. |
| `[install.host]` | A Homebrew package `sv2` installs on your Mac, as you, when it is missing, as a profile is given the browser and as a session of it starts (as for Lightpanda). `optional = true` when the browser has another way without it (as for Chrome's node). |
| `[install.guest]` | A script run in the sandbox before each start of the browser by `sv-browser run`, one at a time, which returns at once when there is nothing to do (Moli's installer, Chrome's headless shell). |
| `[run]` | `start`: a script that runs in the sandbox and `exec`s the browser, listening on 127.0.0.1 on a port of its choosing, with `TMPDIR` a directory of its own that is removed when it stops. `ready`: what the browser writes to its log when it listens, with `{port}` standing for the port. `told`: a line for the agent. |

Both scripts get the program of the host's install, or nothing, as `$1`.

Give a profile your browser with `sv2 profile set PROFILE --browser=mine`; in its sessions, `sv-browser run COMMAND` starts it. See [Browser](@/docs/sv2/browser.md).

> **Note:** `sv2` refuses a definition kept where a sandbox could change it.

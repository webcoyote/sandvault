+++
title = "Custom browsers"
description = "Add a headless browser to sv2, or change a built-in one, with a configuration file."
weight = 95
+++

If `sv2` doesn't support a headless browser you want, you can add it with a configuration file and a start script. You can also change a built-in one.

> **Warning:** A definition can install Homebrew packages in your account. Read one that someone else wrote before you use it.

## Add a browser

1. Make a definition from a template, or copy a built-in one that's similar:

   ```bash
   sv2 browser new mine
   sv2 browser new mine --from chrome
   ```

2. Edit `browser.toml` and the scripts in `~/.config/sandvault2/browsers/mine/`. The template explains every key.

3. Give the browser to a profile:

   ```bash
   sv2 profile set work --browser=mine
   ```

4. In a session, start it with `sv-browser run COMMAND`. See [Browser](@/docs/sv2/browser.md#use-the-browser).

`sv2 browser list` shows every browser, and `sv2 browser describe NAME` shows the details of one. A browser of yours replaces a built-in one with the same name.

## What goes in `browser.toml`

| Key | What it does |
|---|---|
| `description` | One line for `sv2 browser list`. Required. |
| `summary` | A few lines and the homepage's address, for `sv2 browser describe`. Required. |
| `[install.host]` | The Homebrew package to install on your Mac. Add `optional = true` if the browser can work without it. |
| `[install.guest]` | A script that installs the browser inside the sandbox. It runs before every start, so it should exit at once when there's nothing to do. |
| `[run]` `start` | A script that starts the browser. |
| `[run]` `ready` | The text the browser prints to its log when it's ready, with `{port}` in place of the port number. |
| `[run]` `told` | A line of instructions for the agent. |
| `[sandbox]` `rules` | A file of extra [sandbox rules](#sandbox-rules). Optional. |

Both scripts run in the sandbox. They get the path of the program Homebrew installed as `$1`, or nothing if there isn't one.

The start script must:

- replace itself with the browser, using `exec`;
- have the browser listen on `127.0.0.1`, on any free port;
- keep temporary files in `$TMPDIR`, which is deleted when the browser stops.

## Sandbox rules

> **Warning:** Rules you add open the sandbox further, for everything in the profile. Allow only what the browser needs.

If the sandbox refuses something the browser needs, run `sv2 audit` on your Mac to see what.

1. Put the rules in a file next to `browser.toml`, such as `sandbox.sb`. It uses the [format of a policy](@/docs/sv2/policies.md#rules). A browser based on Chromium usually needs this one, with its own bundle ID:

   ```scheme
   (allow mach-lookup mach-register
     (global-name-prefix "BUNDLE-ID.MachPortRendezvousServer."))
   ```

2. Name the file in `browser.toml`:

   ```toml
   [sandbox]
   rules = "sandbox.sb"
   ```

3. Check the rules with `sv2 policy check browser/mine`.

4. Include them in a policy of your own, and give that policy to the profile. The rules have no effect until you do.

   ```scheme
   ;; ~/.config/sandvault2/policies/with-mine.sb
   (include "sv2/default")
   (include "browser/mine")
   ```

   ```bash
   sv2 profile set work --policy with-mine
   ```

Set the policy again whenever you change the rules.

+++
title = "Browser"
description = "Give an sv2 profile a headless browser that each command starts for itself with sv-browser, or define your own."
weight = 70
+++

## Give a profile a browser

```bash
sv2 profile set work --browser=moli         # Moli
sv2 profile set work --browser=moli-lite    # Moli without layout: no screenshots
sv2 profile set work --browser=chrome       # Chrome, headless
sv2 profile set work --browser=lightpanda   # Lightpanda
sv2 profile set work --browser=none         # no browser
```

- `sv2 profile add NAME --browser=NAME` gives a new profile one.
- Setting it installs what the browser needs on your Mac, if it is missing (Lightpanda; Chrome's node). Each session of the profile checks it again as it starts.
- `sv2 profile list` and `sv2 profile show NAME` show a profile's browser, and `sv2 browser list` the browsers there are.
- Sessions started from then on have it. Each session runs no browser until a command asks for one.

## Start it for a command

In a session of the profile, a command that needs the browser is run through `sv-browser`:

```bash
sv-browser run node scrape.js
sv-browser run sh -c 'curl "$SV_BROWSER_ENDPOINT/json/version"'
```

`sv-browser run COMMAND` starts a browser for COMMAND alone, gives COMMAND where it listens in `$SV_BROWSER_ENDPOINT`, and stops it when COMMAND ends: when it exits, when it is killed, or when `sv-browser` is sent a signal (Ctrl-C, a closed terminal or pane).

- **Each command has its own browser**, with a fresh profile: no cookies, tabs or logins are shared between two agents, or two runs of one. Steps that need the same login go in one COMMAND (a script, or `sv-browser run sh -c '...'`).
- **Nothing is left running.** The browser's temporary directory, with its profile, cookies and caches, is removed when it stops.
- `sv-browser` is on the `PATH` of every session, and of the panes of `sv2 herdr`, which have the browser too: the one the profile had when herdr's server started.
- In a profile without a browser, `sv-browser` says how to give it one and exits non-zero.

`-b=NAME` and `--browser=NAME` on a session are gone: `sv2 -b=moli claude` fails, naming `sv2 profile set PROFILE --browser=moli`.

## Built-in browsers

| Name | Description |
|---|---|
| `chrome` | Playwright's headless Chromium, or Google Chrome |
| `lightpanda` | Lightpanda: small and fast; narrower CDP than Chrome |
| `moli` | Moli, with layout: screenshots and real geometry |
| `moli-lite` | Moli without layout: less work per page, no screenshots |

## How it works

The browser runs **inside the sandbox**, as the sandbox account, under the sandbox profile, for as long as its command does. A page it loads reaches what the agent reaches and nothing else.

- COMMAND finds it at `$SV_BROWSER_ENDPOINT` (`http://127.0.0.1:PORT`), which Playwright's `connectOverCDP` and Puppeteer's `connect` accept. Two commands at once get two ports.
- An agent whose definition has a `system_prompt` (claude, pi, muse) is told in its system prompt, in every session of a profile with a browser, to run what needs it with `sv-browser run`. Others are not, so mention it in your prompt or the project's `AGENTS.md`.

Any CDP client can attach, in any language. For example, from Playwright for Node.js, run as `sv-browser run node script.js`:

```javascript
const browser = await chromium.connectOverCDP(process.env.SV_BROWSER_ENDPOINT);
```

## Lightpanda

[Lightpanda](https://lightpanda.io) is a headless browser built for automation: it runs JavaScript without rendering graphics. It works with Puppeteer and Playwright over CDP, which it supports more narrowly than Chrome.

It is installed with Homebrew on your Mac when a profile is given it, if it is missing (`lightpanda-io/browser/lightpanda`, Apple silicon only).

## Moli and moli-lite

[Moli](https://github.com/lexmount/moli) is a headless browser for AI agents from Lexmount, with a browser kernel of its own rather than a Chromium wrapper.

Moli is not in Homebrew, and nothing of it is installed on your Mac. The first `sv-browser run` in a profile with `--browser=moli` installs it in the sandbox home, as the sandbox account, with its makers' installer, into `~/.local/bin/moli`:

```bash
curl -fsSL https://github.com/lexmount/moli/releases/latest/download/moli-installer.sh | sh
```

Later runs use what is there. To update it, run that command again in a session.

- `moli` starts Moli with `--layout`, which screenshots and real element geometry need.
- `moli-lite` is the same program without it: less work per page, and a screenshot fails with "renderer layout is disabled".

Both use the one install in the sandbox home.

## Chrome

The browser `chrome` is one of two programs.

### Playwright's headless shell

Chromium's headless shell, from Playwright. The first `sv-browser run` in a profile with `--browser=chrome` installs it in the sandbox home (about twenty seconds) with:

```bash
npx playwright install --only-shell chromium
```

`npx` comes with node, which `sv2` installs with Homebrew when it is missing. Later runs use what is there.

### Google Chrome

Google Chrome from `/Applications` is used when the headless shell cannot be installed, or its install fails.

> **Warning:** In a sandbox, Google Chrome **ends when one of its windows closes.** It opens real windows even when headless, and a sandbox account has no screen. Opening pages, navigating, and closing a tab of the first window are fine. Closing the last page of a browser context, or the context itself, ends the browser for the rest of its command. The install says so when it falls back to it.

### Attach, do not launch

A tool that starts Google Chrome itself (Playwright's `launch` with `channel: 'chrome'`, and Playwright's MCP server by default) loses it at the first page. Run the tool with `sv-browser run` and give it the endpoint in `$SV_BROWSER_ENDPOINT` instead, or have it use Playwright's own `chromium`, which is the headless shell when headless.

### Chrome runs with `--no-sandbox`

> **Warning:** Chrome cannot set up its own sandbox inside this one, so it runs with `--no-sandbox`. A page that breaks out of Chrome has the sandbox account's access, which is what the agent has already.

## Your own browsers

To add a browser, or change a built-in one, see
[Custom browsers](@/docs/sv2/custom-browsers.md).

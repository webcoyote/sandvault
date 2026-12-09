+++
title = "Browser"
description = "Run a headless browser inside an sv2 sandbox for the agent to drive, or define your own."
weight = 70
+++

## Start a session with a browser

```bash
sv2 -b=lightpanda claude    # Lightpanda
sv2 -b=moli claude          # Moli
sv2 -b=moli-lite claude     # Moli without layout: no screenshots
sv2 -b=chrome claude        # Chrome, headless
```

- `-b=NAME` and `--browser=NAME` are the same.
- The name always follows `=`: `-b chrome` is an error.
- `sv2 --help` lists the browsers there are.

## Built-in browsers

| Name | Description |
|---|---|
| `chrome` | Playwright's headless Chromium, or Google Chrome |
| `lightpanda` | Lightpanda: small and fast; narrower CDP than Chrome |
| `moli` | Moli, with layout: screenshots and real geometry |
| `moli-lite` | Moli without layout: less work per page, no screenshots |

## How it works

The browser runs **inside the sandbox**, as the sandbox account, for as long as the session does. A page it loads reaches what the agent reaches and nothing else.

- The session finds it at `$SV_BROWSER_ENDPOINT` (`http://127.0.0.1:PORT`), which Playwright's `connectOverCDP` and Puppeteer's `connect` accept.
- It has a temporary directory of the session's own for its profile, cookies and caches, removed when the session ends.
- An agent whose definition has a `system_prompt` (claude, pi, muse) is told in its system prompt that the browser is there and how to attach to it. Others are not; `sv2` says which when the session starts.

Any CDP client can attach, in any language. For example, from Playwright for Node.js in the session:

```javascript
const browser = await chromium.connectOverCDP(process.env.SV_BROWSER_ENDPOINT);
```

## Lightpanda

[Lightpanda](https://lightpanda.io) is a headless browser built for automation: it runs JavaScript without rendering graphics. It works with Puppeteer and Playwright over CDP, which it supports more narrowly than Chrome.

It is installed with Homebrew on your Mac when it is missing (`lightpanda-io/browser/lightpanda`, Apple silicon only).

## Moli and moli-lite

[Moli](https://github.com/lexmount/moli) is a headless browser for AI agents from Lexmount, with a browser kernel of its own rather than a Chromium wrapper.

Moli is not in Homebrew, and nothing of it is installed on your Mac. The first `-b=moli` in a profile installs it in the sandbox home, as the sandbox account, with its makers' installer, into `~/.local/bin/moli`:

```bash
curl -fsSL https://github.com/lexmount/moli/releases/latest/download/moli-installer.sh | sh
```

Later sessions use what is there. To update it, run that command again in a session.

- `-b=moli` starts Moli with `--layout`, which screenshots and real element geometry need.
- `-b=moli-lite` is the same program without it: less work per page, and a screenshot fails with "renderer layout is disabled".

Both use the one install in the sandbox home.

## Chrome

`-b=chrome` starts one of two programs.

### Playwright's headless shell

Chromium's headless shell, from Playwright. The first `-b=chrome` in a profile installs it in the sandbox home (about ten seconds) with:

```bash
npx playwright install --only-shell chromium
```

`npx` comes with node, which `sv2` installs with Homebrew when it is missing. Later sessions use what is there.

### Google Chrome

Google Chrome from `/Applications` is used when the headless shell cannot be installed, or its install fails.

> **Warning:** In a sandbox, Google Chrome **ends when one of its windows closes.** It opens real windows even when headless, and a sandbox account has no screen. Opening pages, navigating, and closing a tab of the first window are fine. Closing the last page of a browser context, or the context itself, ends the browser for the rest of the session. `sv2` says so when it starts this one.

### Attach, do not launch

A tool that starts Google Chrome itself (Playwright's `launch` with `channel: 'chrome'`, and Playwright's MCP server by default) loses it at the first page. Give the tool the endpoint in `$SV_BROWSER_ENDPOINT` instead, or have it use Playwright's own `chromium`, which is the headless shell when headless.

### Chrome runs with `--no-sandbox`

> **Warning:** Chrome cannot set up its own sandbox inside this one, so it runs with `--no-sandbox`. A page that breaks out of Chrome has the sandbox account's access, which is what the agent has already.

## Your own browsers

To add a browser, or change a built-in one, see
[Custom browsers](@/docs/sv2/custom-browsers.md).

+++
title = "Browser automation"
description = "Give sandboxed agents a headless Lightpanda or Chrome browser over the Chrome DevTools Protocol for web testing."
weight = 80
+++

SandVault can provide a headless browser that agents in the sandbox control over the Chrome DevTools Protocol (CDP). The browser runs headless inside the sandbox, as the sandbox user, so `file://` URLs and downloads reach only what the sandbox can. Agents connect to it over localhost.

Two backends are supported:

- **Lightpanda** (default). Apple silicon only.
- **Chrome** (Google Chrome or Chromium).

## Start a session with a browser

```bash
sv --browser claude      # Lightpanda by default
sv --browser shell

sv --lightpanda claude   # same as --browser
sv --chrome claude       # use Chrome instead of Lightpanda
```

`-b` is the short form of `--browser`.

> **Warning:** Chrome is launched with `--no-sandbox`, so pages don't get Chrome's own per-page sandbox. Only point it at sites you're willing to test.

## Connect from the sandbox

Inside the sandbox, `SV_BROWSER_ENDPOINT` holds the CDP endpoint URL, for example `http://127.0.0.1:52858`. Any CDP client can attach, in any language. For example, from Node.js:

```javascript
// Playwright
const browser = await chromium.connectOverCDP(process.env.SV_BROWSER_ENDPOINT);

// Puppeteer
const browser = await puppeteer.connect({ browserURL: process.env.SV_BROWSER_ENDPOINT });
```

More resources in the repository:

- [`tests/sv1/lightpanda`](https://github.com/webcoyote/sandvault/tree/main/tests/sv1/lightpanda): Playwright and Puppeteer examples
- [`tests/sv1/chrome`](https://github.com/webcoyote/sandvault/tree/main/tests/sv1/chrome): a Playwright example
- [`guest/home/bin/prompts/browser.md`](https://github.com/webcoyote/sandvault/blob/main/guest/home/bin/prompts/browser.md): the browser prompt

## Muse Code

`sv --browser muse` starts the browser, but Muse Code is not told the endpoint exists. It is the one agent with no way to inject a system prompt. `SV_BROWSER_ENDPOINT` is still set in its environment, so mention it in your prompt or in the project's `AGENTS.md`.

## herdr

Every browser option (`--browser`, `--lightpanda`, `--chrome`) is refused with `sv herdr`. Run `sv --browser claude` (or another agent) in its own window instead. See [herdr & agentsview](@/docs/sv/integrations.md#run-many-agents-with-herdr).

## How it works

- Each SandVault session starts its own headless browser inside the sandbox. A nested `sv` starts another; it does not reuse the outer session's.
- The sandbox connects to it via `localhost`, at `SV_BROWSER_ENDPOINT`.

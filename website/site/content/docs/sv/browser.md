+++
title = "Browser automation"
description = "Give sandboxed agents a headless Lightpanda or Chrome browser over the Chrome DevTools Protocol for web testing."
weight = 80
+++

An agent can test web pages in a headless browser that runs inside the sandbox.

```bash
sv --browser claude      # Lightpanda, on Apple silicon only
sv --chrome claude       # Google Chrome or Chromium
```

Lightpanda is smaller, but supports less than Chrome. If a script fails with it, try `--chrome`.

> **Warning:** With `--chrome`, a malicious page that breaks out of the browser can do whatever the agent can, because Chrome's own protection is turned off in the sandbox. Use it only with sites you're willing to trust that far.

The browser can open only files that the sandbox can read.

## Connect from the sandbox

Agents other than Muse Code are told how to use the browser. Your own scripts connect to the address in `SV_BROWSER_ENDPOINT`, with any client for the Chrome DevTools Protocol. For example, in Node.js:

```javascript
// Playwright
const browser = await chromium.connectOverCDP(process.env.SV_BROWSER_ENDPOINT);

// Puppeteer
const browser = await puppeteer.connect({ browserURL: process.env.SV_BROWSER_ENDPOINT });
```

Connect to the browser that's already running. Don't start a new one.

To check that it's running:

```bash
curl $SV_BROWSER_ENDPOINT/json/version
```

Each session has its own browser.

## Muse Code

`sv --browser muse` starts the browser, but can't tell Muse Code about it. Mention `SV_BROWSER_ENDPOINT` in your prompt or in the project's `AGENTS.md`.

## herdr

You can't use a browser with `sv herdr`. Run `sv --browser claude`, or another agent, in its own window.

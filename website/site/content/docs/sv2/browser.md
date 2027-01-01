+++
title = "Browser"
description = "Give an sv2 profile a headless browser, so that an agent can test web pages."
weight = 70
+++

An agent can use a headless browser to test web pages. The browser runs inside the sandbox, so a page can reach only what the agent can. That includes the internet and programs listening on this Mac, unless the profile's [policy](@/docs/sv2/policies.md) blocks them.

## Give a profile a browser

```bash
sv2 profile set work --browser=chrome
sv2 -p work claude
```

| Name | Choose it for |
|---|---|
| `chrome` | The widest compatibility. Uses Chromium, or Google Chrome if Chromium can't be installed. |
| `lightpanda` | Speed. It runs JavaScript without drawing pages, and supports less of the Chrome DevTools Protocol than Chrome. |
| `moli` | A lightweight browser that can take screenshots. |
| `moli-lite` | Moli with less work per page, but no screenshots. |
| `none` | No browser. This is the default. |

`sv2` installs what the browser needs. Sessions that are already running don't get the change.

`sv2 profile show NAME` shows a profile's browser, and `sv2 browser list` shows all the browsers you can choose.

## Use the browser

Claude, pi and Muse are told how to use the browser. For other agents, put this in your prompt or in the project's `AGENTS.md`:

> Run commands that need a browser with `sv-browser run COMMAND`. Connect to the address in `$SV_BROWSER_ENDPOINT`.

In a session, `sv-browser run` starts a browser for one command and stops it when the command ends:

```bash
sv-browser run node scrape.js
sv-browser run sh -c 'curl "$SV_BROWSER_ENDPOINT/json/version"'
```

Your script connects to the running browser. For example, with Playwright in Node.js:

```javascript
const browser = await chromium.connectOverCDP(process.env.SV_BROWSER_ENDPOINT);
```

Puppeteer's `connect` and other Chrome DevTools Protocol (CDP) clients work too.

Each command gets a new browser with no cookies or logins, and its data is deleted afterwards. If several steps need the same login, put them in one script.

## Chrome

### Chrome runs with `--no-sandbox`

> **Warning:** A malicious page that breaks out of Chrome can do whatever the agent can: read the workspace, use its credentials and reach the network. Chrome normally has its own protection against this, but it can't run inside the sandbox. Don't keep anything in the profile that you wouldn't want such a page to have.

### Connect to Chrome instead of starting it

Tools that start Google Chrome themselves fail in a sandbox. This includes Playwright's `launch` with `channel: 'chrome'`, and Playwright's MCP server by default. Run the tool with `sv-browser run` and give it the address in `$SV_BROWSER_ENDPOINT`, or have it use Playwright's own `chromium`.

### If Chrome closes unexpectedly

`sv2` installs Chromium through Playwright the first time you use it, which takes about twenty seconds. If that fails, it uses Google Chrome from `/Applications` and tells you.

In a sandbox, Google Chrome **quits when any of its windows closes**. Closing the last page of a browser context, or the context itself, ends the browser for the rest of the command. Opening pages and closing a tab in the first window are fine.

## Moli

[Moli](https://github.com/lexmount/moli) is installed in the sandbox the first time you use it. `moli` and `moli-lite` share one copy. To update it, run this in a session of the profile:

```bash
curl -fsSL https://github.com/lexmount/moli/releases/latest/download/moli-installer.sh | sh
```

With `moli-lite`, a screenshot fails with "renderer layout is disabled". Use `moli` if you need one.

## Lightpanda

[Lightpanda](https://lightpanda.io) is installed on your Mac with Homebrew, so you need Homebrew to use it.

## If you used `-b` or `--browser`

Those options no longer work when you start a session. Set the browser on the profile with `sv2 profile set PROFILE --browser=NAME`.

To add a browser of your own, see [Custom browsers](@/docs/sv2/custom-browsers.md).

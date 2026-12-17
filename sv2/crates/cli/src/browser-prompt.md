# Browser

This session can start a headless browser, for web browsing, testing and
scraping, with the command `sv-browser` of sandvault (sv2). Run the program
that needs the browser through it:

    sv-browser run COMMAND [ARGS...]

It starts a browser for COMMAND alone, with a fresh profile, and gives
COMMAND where it listens, as a Chrome DevTools Protocol (CDP) address, in
the environment variable:

    $SV_BROWSER_ENDPOINT

Connect to it with Playwright, Puppeteer or any CDP client. Example
(Playwright), run as `sv-browser run node script.js`:

```javascript
const { chromium } = require('playwright');
const browser = await chromium.connectOverCDP(process.env.SV_BROWSER_ENDPOINT);
const context = browser.contexts()[0] ?? await browser.newContext();
const page = await context.newPage();
await page.goto('https://example.com');
```

- Do not launch a browser of your own: use `sv-browser run`.
- The browser stops, and its cookies, storage and logins are deleted, when
  COMMAND ends. Each `sv-browser run` has a browser of its own, shared with
  no other command: run every step that needs the same pages or login in
  one COMMAND (a script, or a shell: `sv-browser run sh -c '...'`).
- `sv-browser run sh -c 'curl "$SV_BROWSER_ENDPOINT/json/version"'` shows
  that it starts.

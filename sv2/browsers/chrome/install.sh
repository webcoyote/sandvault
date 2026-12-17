#!/bin/bash
# Installs Playwright's headless shell of Chromium in the sandbox home, once,
# for start.sh. $1: npx, from the host's install of node, or empty.
#
# Google Chrome ends when one of its windows closes: it opens real ones even
# when headless, and a sandbox account has no screen. The headless shell has
# no windows.
set -euo pipefail
CHROME="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
SHELLS="$HOME/Library/Caches/ms-playwright/chromium_headless_shell-*/chrome-headless-shell-*/chrome-headless-shell"
compgen -G "$SHELLS" > /dev/null && exit 0
npx="${1:-}"
if [[ "$npx" == /* && -x "$npx" ]]; then
    echo "sv2: installing Playwright's headless shell of Chromium in the sandbox home (once): npx playwright install --only-shell chromium"
    "$npx" --yes playwright install --only-shell chromium < /dev/null \
        || echo "sv2: that install failed"
fi
compgen -G "$SHELLS" > /dev/null && exit 0
if [[ -x "$CHROME" ]]; then
    echo "sv2: using Google Chrome, which in a sandbox ends when a page's window closes (the last page of a browser context). The build without that limit is Playwright's headless shell, which could not be installed"
else
    echo "sv2: the browser chrome needs Playwright's headless shell, which could not be installed (it takes Homebrew's node), or Google Chrome in /Applications; neither is there"
fi

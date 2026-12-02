#!/bin/bash
# Starts Chrome for sandvault2: the newest of Playwright's headless shells
# in the sandbox home (install.sh puts one there), else Google Chrome.
set -euo pipefail
program=""
best=-1
for candidate in "$HOME"/Library/Caches/ms-playwright/chromium_headless_shell-*/chrome-headless-shell-*/chrome-headless-shell; do
    revision="${candidate#"$HOME"/Library/Caches/ms-playwright/chromium_headless_shell-}"
    revision="${revision%%/*}"
    if [[ "$revision" =~ ^[0-9]{1,9}$ && -f "$candidate" && -x "$candidate" ]] \
        && [[ "$revision" -gt "$best" ]]; then
        best="$revision"
        program="$candidate"
    fi
done
if [[ -z "$program" ]]; then
    program="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
    if [[ ! -x "$program" ]]; then
        echo "neither Playwright's headless shell nor Google Chrome is installed"
        exit 1
    fi
fi
# --no-sandbox: Chrome cannot set up its own sandbox inside this one, which
# is what confines it. The --disable-background flags are what Playwright
# and Puppeteer pass themselves.
exec "$program" --headless --no-sandbox --disable-gpu \
    --remote-debugging-port=0 --remote-debugging-address=127.0.0.1 \
    --user-data-dir="$TMPDIR/profile" --no-first-run \
    --no-default-browser-check --disable-extensions \
    --disable-background-networking \
    --disable-background-timer-throttling \
    --disable-backgrounding-occluded-windows \
    --disable-renderer-backgrounding

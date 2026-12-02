#!/bin/bash
# Starts the browser "{name}" for sandvault2: see browser.toml beside this
# file. It runs in the sandbox, and must exec the browser.
set -euo pipefail
exec "$HOME/.local/bin/{name}" serve --host 127.0.0.1 --port 0

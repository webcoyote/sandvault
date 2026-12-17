#!/bin/bash
# Starts Moli for sandvault2.
#
# --layout: screenshots need it (without it Page.captureScreenshot fails,
# "renderer layout is disabled"). The browser "moli-lite" is the same
# program without it, for an agent that takes none.
# NO_COLOR: Moli colors its log even into a file.
# Moli keeps cookies and storage (moli-storage-*) in TMPDIR, which is the
# browser's own and is removed when it stops.
set -euo pipefail
NO_COLOR=1 exec "$HOME/.local/bin/moli" serve --layout --host 127.0.0.1 --port 0

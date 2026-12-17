#!/bin/bash
# Starts Moli for sandvault2, without --layout: less work per page, and no
# screenshots (Page.captureScreenshot fails, "renderer layout is
# disabled"). The browser "moli" is the same program with it.
# NO_COLOR: Moli colors its log even into a file.
# Moli keeps cookies and storage (moli-storage-*) in TMPDIR, which is the
# browser's own and is removed when it stops.
set -euo pipefail
NO_COLOR=1 exec "$HOME/.local/bin/moli" serve --host 127.0.0.1 --port 0

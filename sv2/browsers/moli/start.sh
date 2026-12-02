#!/bin/bash
# Starts Moli for sandvault2.
#
# --layout: screenshots need it (without it Page.captureScreenshot fails,
# "renderer layout is disabled"). A browser for an agent that takes none
# can do less work per page: copy this definition and remove it,
#   sv2 browser new moli-lite --from moli
# NO_COLOR: Moli colors its log even into a file.
# Moli keeps cookies and storage (moli-storage-*) in TMPDIR, which is the
# session's own and is removed with it.
set -euo pipefail
NO_COLOR=1 exec "$HOME/.local/bin/moli" serve --layout --host 127.0.0.1 --port 0

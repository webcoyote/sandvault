#!/bin/bash
# Freehand's own installer. Runs inside the sandbox, as the sandbox user, and
# installs into the sandbox home (~/.local/bin/freehand). It uses uv, and
# installs that in ~/.local/bin too when the sandbox has none.
#
# FREEHAND_INSTALL_SPEC names the release on PyPI; the installer's default is
# whatever is on the main branch. UV_TOOL_BIN_DIR is uv's default, given so
# that the program lands where agent.toml looks for it. UV_NO_MODIFY_PATH
# keeps uv's installer from editing the shell's startup files, which are the
# user's: ~/.local/bin is on PATH in every session already.
set -euo pipefail
/usr/bin/curl -fsSL https://raw.githubusercontent.com/microsoft/FreeHand/main/install.sh \
    | FREEHAND_INSTALL_SPEC=freehand-ai UV_TOOL_BIN_DIR="$HOME/.local/bin" UV_NO_MODIFY_PATH=1 /bin/sh

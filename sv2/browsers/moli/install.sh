#!/bin/bash
# Installs Moli in the sandbox home, once, with its makers' installer, which
# puts it in ~/.local/bin. To update it, run this again in a session.
set -euo pipefail
[[ ! -e "$HOME/.local/bin/moli" ]] || exit 0
url="https://github.com/lexmount/moli/releases/latest/download/moli-installer.sh"
echo "sv2: installing Moli in the sandbox home (once): curl $url | sh"
/usr/bin/curl --proto '=https' --tlsv1.2 -fsSL "$url" < /dev/null \
    | MOLI_INSTALL_DIR="$HOME/.local/bin" /bin/sh

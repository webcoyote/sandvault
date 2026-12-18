#!/bin/bash
# Orca has no install of its own inside the sandbox: its command line is part
# of a desktop app, which belongs on the Mac. sv2 run --native orca ends here.
echo >&2 "orca: Orca has no install inside the sandbox, so --native does not apply. Run it without --native. If Orca is not installed on this Mac, download it from https://orca.dev, or run: brew install --cask stablyai/orca/orca"
exit 1

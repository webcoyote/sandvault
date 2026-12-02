#!/bin/bash
# Starts Lightpanda for sandvault2. $1: the program Homebrew installed.
#
# No --ca-cert or --ca-path: either replaces the system trust store, and
# /etc/ssl/cert.pem lacks roots the system trusts (example.com's chain), so
# pages fail with PeerFailedVerification.
set -euo pipefail
exec "$1" serve --host 127.0.0.1 --port 0 --log-level info

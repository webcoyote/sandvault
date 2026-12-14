#!/bin/sh
# Which unix sockets under /private/var/tmp may this session connect to?
# Asks the sandbox directly (sandbox_check), no simulator needed, changes nothing.
# Build the probe first, beside this script: cc -o probe probe.c
P="$(dirname "$0")/probe"
me=$(id -u)
tm=$(find /private/var/tmp -maxdepth 2 -user "$me" -type s -name 'com.apple.testmanagerd.unix-domain.socket' 2>/dev/null | head -1)
sl=$(find /private/var/tmp -maxdepth 2 -user "$me" -type s -name 'syslogsock' 2>/dev/null | head -1)
echo "id: $(id -un)"
for p in "$tm" "$sl" /private/var/run/usbmuxd; do
  [ -n "$p" ] || continue
  r=$("$P" path network-outbound "$p" 2>&1 | tail -1)
  echo "$r"
done
echo "last column: 0 = allowed, 1 = refused. want: testmanagerd 0, syslogsock 1, usbmuxd 1"

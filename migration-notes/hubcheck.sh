#!/bin/sh
# Quick check: can an Apple-signed tool reach the host-side DTServiceHub from this account/sandbox?
# Prints HUB PASS or HUB FAIL. Touches no simulator. Writes only under ${TMPDIR:-/tmp}.
d=$(mktemp -d "${TMPDIR:-/tmp}/hubcheck.XXXXXX") || exit 2
out="$d/out.txt"
( cd "$d" && perl -e 'alarm 90; exec @ARGV' -- xcrun xctrace record --template 'Time Profiler' \
    --time-limit 2s --output "$d/t.trace" --launch -- /bin/sleep 1 ) >"$out" 2>&1
rc=$?
if grep -q "Error connecting to DTServiceHub" "$out"; then
  echo "HUB FAIL (rc=$rc): $(grep -m1 'DTServiceHub' "$out")"
elif [ $rc -eq 0 ] && [ -e "$d/t.trace" ]; then
  echo "HUB PASS (trace recorded)"
else
  echo "HUB REACHED, OTHER ERROR (rc=$rc): $(grep -m1 -i 'error' "$out")"
fi
echo "id: $(id -un)  log: $out"

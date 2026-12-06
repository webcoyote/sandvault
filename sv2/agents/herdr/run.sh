#!/bin/bash
# herdr's wrapper: runs inside the sandbox, as the sandbox user, in place of
# herdr. $1 is the herdr that sv2 found; the rest are its arguments.
#
# The server herdr starts outlives this session, and its panes keep the
# environment of the session that started it. A browser of sv2's is
# stopped when its session ends, so a pane would be left with an
# SV_BROWSER_ENDPOINT where nothing listens (and a session that only
# attaches gives its browser to no pane). v1 refused --chrome with herdr
# for the same reason. Run an agent with a browser in a session of its own.
set -euo pipefail
if [[ -n "${SV_BROWSER_ENDPOINT:-}" ]]; then
    echo >&2 "sv2: herdr cannot run with a browser (-b): its server outlives this session, and its panes would keep the address of a browser that stops when the session ends. Run herdr without one, and an agent that needs a browser in a session of its own (sv2 -b=lightpanda claude)."
    exit 2
fi
# The same holds for the simulator of --ios, which is deleted when the
# session ends.
if [[ -n "${SV_IOS_SIMULATOR_UDID:-}" ]]; then
    echo >&2 "sv2: herdr cannot run with --ios: its server outlives this session, and its panes would keep the name of a simulator that is deleted when the session ends. Run herdr without it, and an agent that needs a simulator in a session of its own (sv2 --ios claude)."
    exit 2
fi
# herdr copies a selection, and the OSC 52 of programs in its panes, by
# running pbcopy, and writes OSC 52 to the outer terminal itself only when
# pbcopy fails. With SV2_PBCOPY_DECLINE the stand-in pbcopy fails, so herdr's
# copies reach the host user's clipboard (#445). The server and its panes
# inherit it.
export SV2_PBCOPY_DECLINE=1
exec "$@"

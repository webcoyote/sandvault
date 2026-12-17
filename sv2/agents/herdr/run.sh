#!/bin/bash
# herdr's wrapper: runs inside the sandbox, as the sandbox user, in place of
# herdr. $1 is the herdr that sv2 found; the rest are its arguments.
#
# Nothing of the session is refused: the iOS simulator comes with the
# profile's policy, and a browser with the profile's settings, started by
# sv-browser for one command of a pane, so every pane has them as every
# session of the profile does, and none of it belongs to this session.
# (sv2 refused herdr with -b, whose browser stopped when the session that
# started it ended, while herdr's server and its panes went on.)
set -euo pipefail
# herdr copies a selection, and the OSC 52 of programs in its panes, by
# running pbcopy, and writes OSC 52 to the outer terminal itself only when
# pbcopy fails. With SV_PBCOPY_DECLINE the stand-in pbcopy fails, so herdr's
# copies reach the host user's clipboard (#445). The server and its panes
# inherit it.
export SV_PBCOPY_DECLINE=1
exec "$@"

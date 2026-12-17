+++
title = "SandVault"
template = "index.html"

# ---------------------------------------------------------------------------
# Landing page copy.
#
# Every `text`, `lede`, `hint` and table cell accepts inline Markdown:
# `code`, **bold**, *italic*, [links](/docs/sv2/).
#
# Terminal examples (`code = """..."""`) use three kinds of line:
#   $ command          a command, shown with a prompt
#   # comment          a comment (also ";; comment"); a command can end
#                      with "  # comment" too
#   anything else      shown as is (file contents, code)
#
# Release versions come from site/config.toml [extra].
# ---------------------------------------------------------------------------

# ===================================================================== hero
[extra.hero]
badge = "pre-release"      # shown as "sv2 pre-release"
sv_badge = "stable"        # shown as "sv stable"
platform = "macOS"
headline = "Sandbox AI agents on your Mac"
lede = """
Let Claude Code, Codex, Gemini and other coding agents work without
permission prompts, while your files, keys and passwords stay out of reach.
"""
benefits = """
### Stop babysitting your agents

- Run agents with approval prompts off (`--dangerously-skip-permissions`, `--yolo` and friends) without giving them access to your credentials.
- Enable agents to test their own work with the built-in headless browsers and iOS simulator.

### Fast, memory efficient, and simple

- Start a sandboxed shell in about 0.1 seconds.
- Run without booting a VM or container, or reserving memory for one.
- Enter your password once at install, then never need `sudo` again.

### Keep your secrets private

- Create multiple sandboxes, each with its own account, home, and credentials.
- Deny access to your home directory, keychains and external disks.
- Grant a [deploy key](/docs/sv2/git-and-github/) or GitHub token, or keep the default: no credentials at all.
- Use built-in [`sandbox-exec` policies](/docs/sv2/policies/) or write your own.
"""
install = ["brew install sandvault", "sv2 host install", "sv2 claude"]
primary_cta = { text = "Read the docs", url = "/docs/sv2/" }
# Bubbles under the buttons, one group per entry.
support = [
  { label = "Agents", items = ["claude", "codex", "gemini", "opencode", "pi", "muse", "agy"] },
  { label = "Multiplexers", items = ["herdr"] },
  { label = "Browsers", items = ["chrome", "lightpanda", "moli", "moli-lite"] },
  { label = "Simulators", items = ["ios-simulator"] },
]

# ============================================================ 01 how it works
[extra.how]
label = "how it works"
title = "Your agent gets its own sandboxed macOS account."
body = """
The agent runs as a separate macOS user, such as `sv2-$USER-default`, under a
`sandbox-exec` policy (macOS's built-in sandbox rules) that blocks
everything it doesn't explicitly allow. It can't read your home directory,
keychains or external disks.

You share one folder with it, `/Users/sandvault/$USER/default` (`$USER` is
your macOS username). Put your
project there, and review the agent's changes from your own account.
[Walk through your first session](/docs/sv2/#your-first-session).
"""

# ================================================================= 02 try it
[extra.try]
label = "what you get"
title = "Capabilities"

[[extra.try.examples]]
tab = "agents"
title = "Run any agent, or add your own"
text = """
Use one of the built-in agents, or add your own with configuration files;
no code changes required.
"""
links = [
  { text = "Usage", url = "/docs/sv2/usage/" },
  { text = "Custom agents", url = "/docs/sv2/custom-agents/" },
]
code = """
# a shell, or any built-in agent, in the default sandbox
$ sv2 shell
$ sv2 claude
$ sv2 codex

# many agents in one terminal; agents keep running after you exit,
# and running sv2 herdr again reconnects to them
$ sv2 herdr
"""

[[extra.try.examples]]
tab = "browser"
title = "Test web apps in a headless browser"
text = """
Each command gets a browser of its own, inside the sandbox, for as long as it runs.
Pages it loads can reach only what the agent can reach. Use any
Chrome DevTools Protocol library like Playwright, Puppeteer, or your own
custom code to automate the browser.
"""
links = [
  { text = "Browser docs", url = "/docs/sv2/browser/" },
  { text = "Custom browsers", url = "/docs/sv2/custom-browsers/" },
]
code = """
# give a sandbox a headless browser
$ sv2 profile set work --browser=chrome
$ sv2 -p work claude
# in the sandbox: a browser for one command
$ sv-browser run node test.js
"""
snippet = { lang = "javascript", code = """
// in test.js: Playwright in Node.js, for example
const browser = await chromium.connectOverCDP(
  process.env.SV_BROWSER_ENDPOINT)
""" }

[[extra.try.examples]]
tab = "ios"
title = "Test iOS apps in a simulator"
text = """
Simulators run in the sandboxed account without a window, for a profile
whose policy allows them. None of it runs in your account.
"""
link = { text = "iOS docs", url = "/docs/sv2/ios-simulator/" }
code = """
# give a profile the iOS simulator, and start an agent in it
$ sv2 profile set ios --policy sv2/default-ios
$ sv2 -p ios claude

# the agent drives it like any other tool
$ xcrun simctl boot "$UDID"
$ xcrun simctl install "$UDID" build/My.app
$ iosef tap --device "$UDID" --name "Sign In"
"""

[[extra.try.examples]]
tab = "profiles"
title = "Create multiple sandboxes using profiles"
text = """
Each profile is its own macOS account, home directory and workspace, with
its own policy. Use profiles to create your own security boundaries.
"""
link = { text = "Profiles", url = "/docs/sv2/usage/#profiles" }
code = """
# create a new sandbox with its own account, home and workspace
$ sv2 profile add work
$ sv2 -p work claude

# create profile with a policy of its own
$ sv2 profile add lockdown --policy no-network

# remove profiles but keep your files
$ sv2 profile remove lockdown
"""

[[extra.try.examples]]
tab = "policies"
title = "Control sandbox access with policies"
text = """
Write your own policies to define access control to files, devices, and
networks. `sv2 policy check` validates your configurations to prevent
mistakes.
"""
link = { text = "Policies", url = "/docs/sv2/policies/" }
code = """
;; ~/.config/sandvault2/policies/shared-docs.sb
(include "sv2/default")
(include "component/read-my-files")

;; ~/.config/sandvault2/components/read-my-files.sb
(allow file-read* (subpath "/Users/Shared/MySharedDocuments"))

$ sv2 policy check shared-docs
$ sv2 profile set default --policy shared-docs
"""

[[extra.try.examples]]
tab = "git"
title = "Give a sandbox access to one repository"
text = """
A sandbox starts with none of your credentials. Give it a deploy key (an
SSH key that works for one repository only), or a fine-grained read-only
GitHub token.
"""
link = { text = "Git & GitHub", url = "/docs/sv2/git-and-github/" }
code = """
# a key for one repository, read-only
$ sv2 github key OWNER/REPO
$ sv2 github key -p=work OWNER/REPO    # in the profile "work"
$ sv2 github key OWNER/REPO --write    # read-write

# a read-only token for gh: issues, PRs, CI logs
$ sv2 github token login
$ sv2 github token status
$ sv2 github token logout
"""

[[extra.try.examples]]
tab = "clipboard"
title = "Copy and paste between you and the sandbox"
text = """
`pbcopy` and `pbpaste` in a session use the sandbox's own clipboard. Text
crosses over only when you choose. `copy` refuses escape sequences, and
`paste` refuses passwords your password manager marks as concealed.
"""
note = """
**OSC 52:** if your terminal allows this escape sequence, a program in the
session can set your clipboard, and sv2 can't stop it. Turn it off, or set
it to ask, in your terminal's settings.
"""
note_link = { text = "See how", url = "/docs/sv2/clipboard/#osc-52-the-route-sv2-cannot-close" }
link = { text = "Clipboard", url = "/docs/sv2/clipboard/" }
code = """
# run on the host
$ sv2 clipboard copy     # the sandbox's clipboard onto yours
$ sv2 clipboard paste    # yours into the sandbox's
"""
+++

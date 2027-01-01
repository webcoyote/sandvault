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
# ---------------------------------------------------------------------------

# ===================================================================== hero
[extra.hero]
badge = "stable"            # shown as "sv2 stable"
sv_badge = "maintenance"    # shown as "sv maintenance"; keep in step with docs-layout.html
platform = "macOS"
headline = "Sandbox AI agents on your Mac"
lede = """
Let Claude Code, Codex, Gemini and other coding agents work without
permission prompts, while your files, keys and passwords stay out of reach.
"""
benefits = """
### Work without approval prompts

- Agents run with approval prompts off (`--dangerously-skip-permissions`, `--yolo` and similar) and can't read your credentials.
- Agents can test their own work in a headless browser or an iOS simulator.

### No virtual machine

- A sandboxed shell starts in about 0.1 seconds.
- There is no VM or container to boot or reserve memory for.
- You enter your password at install. Everyday use doesn't need `sudo`.

### Separate accounts and credentials

- Each sandbox has its own account, home folder and credentials.
- A sandbox can't read your home folder, keychains or external disks.
- A sandbox starts with no credentials. You can give it a [deploy key](/docs/sv2/git-and-github/) or a GitHub token.
- The network is open by default. Choose a [policy](/docs/sv2/policies/) to close it, or write your own.
"""
install = ["brew install sandvault", "sv2 install", "sv2 claude"]
primary_cta = { text = "Read the docs", url = "/docs/sv2/" }
# Bubbles under the buttons, one group per entry.
support = [
  { label = "Agents", items = ["claude", "codex", "gemini", "opencode", "pi", "muse", "agy", "freehand"] },
  { label = "Multiplexers", items = ["herdr", "orca"] },
  { label = "Browsers", items = ["chrome", "lightpanda", "moli", "moli-lite"] },
  { label = "Simulators", items = ["ios-simulator"] },
]

# ============================================================ 01 how it works
[extra.how]
label = "how it works"
title = "Your agent gets its own sandboxed macOS account."
body = """
The agent runs as a separate macOS user, under sandbox rules that block
anything they don't explicitly allow. It can't read your home folder,
keychains or external disks.

Run `sv2` in a git repository of yours and the agent works in its own copy.
You review its changes with the git and editor you already use. For other
files, there is a folder you both can use, `/Users/sandvault/$USER/default`
(`$USER` is your macOS username).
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
Use one of the built-in agents, or add your own with a configuration file.
"""
links = [
  { text = "Usage", url = "/docs/sv2/usage/" },
  { text = "herdr", url = "/docs/sv2/usage/#herdr-and-terminal-multiplexers" },
  { text = "Orca", url = "/docs/sv2/usage/#orca" },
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

# or use the Orca desktop app, with its agents in the sandbox
$ sv2 orca
"""

[[extra.try.examples]]
tab = "browser"
title = "Test web apps in a headless browser"
text = """
Each command gets its own browser, inside the sandbox, for as long as it runs.
Pages it loads can reach only what the agent can reach. Drive it with
Playwright, Puppeteer or anything else that speaks the Chrome DevTools
Protocol.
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
Simulators run in the sandbox's account, without a window. Apps in the
simulator aren't held by the sandbox rules, so use a separate profile for
iOS work.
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
Each profile has its own macOS account, home folder, workspace and policy.
Use separate profiles for projects that shouldn't reach each other.
"""
link = { text = "Profiles", url = "/docs/sv2/usage/#profiles" }
code = """
# create a new sandbox with its own account, home and workspace
$ sv2 profile add work
$ sv2 -p work claude

# create a profile with a policy of its own
$ sv2 profile add lockdown --policy sv2/no-internet

# remove a profile but keep your files
$ sv2 profile remove lockdown
"""

[[extra.try.examples]]
tab = "policies"
title = "Control sandbox access with policies"
text = """
A policy sets which files and networks a sandbox can use. Choose a built-in
one or write your own. `sv2 policy check` finds mistakes in it.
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
tab = "github"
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
`pbcopy` and `pbpaste` in a session use the sandbox's own clipboard. You
move text across with two commands. `copy` refuses hidden escape sequences,
and `paste` refuses passwords your password manager marks as concealed.
"""
note = """
**An agent may still be able to change your clipboard** through your
terminal, using an escape sequence called OSC 52. sv2 can't stop it. Turn it
off, or set it to ask, in your terminal's settings.
"""
note_link = { text = "See how", url = "/docs/sv2/clipboard/#osc-52-the-route-sv2-cannot-close" }
link = { text = "Clipboard", url = "/docs/sv2/clipboard/" }
code = """
# run on the host
$ sv2 clipboard copy     # the sandbox's clipboard onto yours
$ sv2 clipboard paste    # yours into the sandbox's
"""
+++

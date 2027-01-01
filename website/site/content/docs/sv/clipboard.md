+++
title = "Clipboard"
description = "How SandVault isolates the sandbox from your clipboard, and how to copy text between them."
weight = 60
+++

The sandbox has its own clipboard, so that an agent can't read a password you copied or replace what you're about to paste. Your terminal may still allow it: see [OSC 52](#programs-that-fall-back-to-osc-52) below.

## Copy text between the sandbox and your clipboard

Run these on your Mac, not in the sandbox:

```bash
sv clipboard copy                # from the sandbox to your clipboard
sv clipboard paste               # from your clipboard to the sandbox
sv clipboard --profile work copy # for another profile
```

> **Warning:** An agent chooses what's on the sandbox's clipboard. Look at the text before you paste it into a terminal, because it could be a harmful command.

You can also select text in your terminal with the mouse and copy it.

In a session, `pbcopy` and `pbpaste` use the sandbox's clipboard.

## Programs that fall back to OSC 52

> **Warning:** If your terminal allows a feature called OSC 52, any program in a session can put text on **your** clipboard without asking. `sv` can't block it. In your terminal's settings, turn it off or set it to ask.

Some programs use OSC 52 only when `pbcopy` fails. If you allow it and want those programs to reach your clipboard, use `-D` to make `pbcopy` fail:

```bash
sv -D claude
```

`sv herdr` always works this way, so that selecting text with the mouse can reach your clipboard.

+++
title = "Clipboard"
description = "How SandVault isolates the sandbox from your clipboard, and how to copy text between them."
weight = 60
+++

## Why the sandbox has its own clipboard

For security, the sandbox is not allowed direct access to your clipboard:

- It cannot read secrets you may have copied.
- It cannot paste dangerous commands into your prompt.

So SandVault provides its own `pbcopy` and `pbpaste` inside the sandbox. They work on a separate sandbox clipboard and cannot read or write yours.

## Copy text between the sandbox and your clipboard

Run these on the host, not in the sandbox:

```bash
sv clipboard copy                # copy the sandbox clipboard into yours
sv clipboard paste               # copy yours into the sandbox clipboard
sv clipboard --profile work copy # copy from another profile's sandbox
```

You can also copy from a session by selecting text in your terminal with the mouse.

## Programs that fall back to OSC 52

Some programs copy through `pbcopy` and fall back to the terminal escape sequence OSC 52 only when `pbcopy` fails; the terminal then puts the copy on your clipboard. `sv -D` (`--pbcopy=decline`) makes `pbcopy` in the session fail, for those programs. `sv herdr` does this always, so herdr's mouse selections reach your clipboard.

Any program in a session can write OSC 52 itself, with or without `-D`: whether that reaches your clipboard is your terminal's setting. Set your terminal to refuse OSC 52, or to ask.

See [Profiles](@/docs/sv/profiles.md) for more on `--profile`.

+++
title = "Security model"
description = "What an sv2 sandbox can and cannot do, and the risks that remain."
weight = 27
+++

A sandbox keeps an agent away from your files and passwords. It doesn't stop the agent from sending out what you give it, or make the code it writes safe to run in your account.

## Know before you rely on it

- **The network is open.** A malicious web page, issue or dependency can talk an agent into sending anything it can read to anyone. Keep secrets out of the sandbox, or use the [`sv2/no-internet`](@/docs/sv2/no-internet.md) policy.
- **Code from the agent can attack you if you run it yourself.** Read it first, or run it with `sv2 shell`. Don't run git in a folder the agent can write. See [Working from your own clone](@/docs/sv2/git-copies.md).
- **Programs listening on your Mac are open to it,** unless they ask for a password.
- **Secrets in background jobs are readable.** A sandbox can see the arguments and environment variables of your launchd jobs, including apps you start from a terminal.
- **It isn't a virtual machine.** The sandbox shares the macOS kernel with you.
- **Some features weaken the sandbox.** The [iOS simulator](@/docs/sv2/ios-simulator.md#what-the-simulator-policy-grants) and [SSH to self](@/docs/sv2/ssh-to-self.md) let code run outside the sandbox rules. [Chrome](@/docs/sv2/browser.md#chrome-runs-with-no-sandbox) runs without its own protection.

The [Security](@/security.md) page explains each of these, and compares SandVault with virtual machines and containers.

## What a sandbox can and can't do

Under the default policy:

| A sandbox can | A sandbox can't |
|---|---|
| Write its own home folder, temporary folders and its [whole workspace](@/docs/sv2/usage.md#what-a-session-writes) | Write anywhere else |
| Read system files and applications | Read your home folder, your keychains or external disks |
| Use the internet, and connect to other programs on this Mac | Connect to this Mac's SSH port, or be logged in to over SSH |
| Use its own clipboard | Use yours, unless your terminal allows [OSC 52](@/docs/sv2/clipboard.md#osc-52-the-route-sv2-cannot-close) |
| Start and stop its own processes, and see the names of others | See the [command lines](@/docs/sv2/process-list.md) of other users' processes, or type into your terminal |

To change what a sandbox may do, give its profile another [policy](@/docs/sv2/policies.md).

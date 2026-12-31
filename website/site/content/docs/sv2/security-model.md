+++
title = "Security model"
description = "A summary of what an sv2 sandbox can and cannot do, with a link to the full security model."
weight = 100
+++

The full security model, with what a sandbox can reach, what it doesn't protect against and how sv2 is designed, is on the [Security](@/security.md) page. In short, under the default policy:

| A sandbox can | A sandbox can't |
|---|---|
| Write its own home, its temporary directories, and in its workspace the git repository or directory a session starts in ([and what you add](@/docs/sv2/usage.md#what-a-session-writes)) | Write anywhere else |
| Use the network, except this Mac's SSH port | Read your home directory, your keychains or `/Volumes` |
| Connect to other ports on this Mac | Log in over SSH, or type into your terminal |
| Use a clipboard of its own | Use yours, except through OSC 52 if your terminal allows it |
| Start and signal its own processes | Run `ps`, `pgrep` or `pkill`, which show every user's command lines |

Know the limits before you rely on it:

- **The network is open.** An agent that's talked into it can send anything it can read to anywhere. Under [`sv2/no-internet`](@/docs/sv2/no-internet.md) it reaches only this Mac's own addresses.
- **It isn't a virtual machine.** The sandbox shares the kernel with you.
- **Other processes' names are visible.** A sandbox can list the programs running on this Mac, but not their arguments, unless you [allow the process list](@/docs/sv2/process-list.md).
- **Your launchd jobs are readable.** `launchctl dumpstate` shows a sandbox the arguments and environment variables of every launchd job, yours included. Don't keep secrets in a launchd job's environment. See [what it doesn't protect against](@/security.md#what-it-doesn-t-protect-against).
- **SSH to self (`sv2/default-ssh-to-self`, `sv2/default-ssh-remote`) gives a shell outside the sandbox.** A session can log in to its own account over SSH, and only the account's own isolation is left. See [SSH to self](@/docs/sv2/ssh-to-self.md).
- **The iOS simulator (`sv2/default-ios`) and Chrome widen access.** See [what it doesn't protect against](@/security.md#what-it-doesn-t-protect-against).

[Policies](@/docs/sv2/policies.md) can change what a profile's sandbox may read, write and reach, within limits no policy can undo.

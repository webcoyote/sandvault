+++
title = "Security model"
description = "What the sv sandbox protects, what it does not, and which options weaken it."
weight = 35
+++

`sv` keeps an agent away from your home folder and keychain. It doesn't stop the agent from sending out what you give it, or make the code it writes safe to run in your account.

## Things to keep in mind

- **The network is open.** A malicious web page, issue or dependency can talk an agent into sending anything it can read to anyone. Don't put secrets in the shared folder.
- **Files from the sandbox can attack you.** Running git in the sandbox's copy of a repository, including `git fetch sandvault`, can run an agent's program as you. Use a [bundle](@/docs/sv/sv-clone.md#bring-changes-back), and read code before you run it.
- **Credentials you add can be misused.** An agent can use or leak a deploy key or GitHub token. Keep them read-only and limited to the repositories it needs. See [Deploy keys](@/docs/sv/sv-clone.md#deploy-keys) and [GitHub access](@/docs/sv/github.md#security-caveats).
- **Your terminal may expose your clipboard.** If it allows OSC 52, an agent can put a harmful command on your clipboard. Turn it off, or set it to ask. See [Clipboard](@/docs/sv/clipboard.md#programs-that-fall-back-to-osc-52).
- **It isn't a virtual machine.** The sandbox shares the macOS kernel with you. See [how they compare](@/security.md#compared-with-the-alternatives).

Some options weaken the sandbox:

- **`--ios`** runs the simulator, and the agent's apps in it, [in your account](@/docs/sv/ios-simulator.md).
- **`-x`, `--no-sandbox`** opens external drives and files that every user may write. See [Nested sandboxes](@/docs/sv/nested-sandboxes.md#option-2-run-without-sandbox-exec-x).
- **`--chrome`** runs Chrome without its own protection from malicious pages. See [Browser automation](@/docs/sv/browser.md).
- **SSH keys you authorize** let their owners log in to the sandbox. See [Usage](@/docs/sv/usage.md#authorize-additional-ssh-keys).

## What the sandbox can and cannot do

| Access | Where |
|---|---|
| Read and write | The shared folder, `/Users/Shared/sv-$USER` |
| Read and write | The sandbox's home folder, `/Users/sandvault-$USER` |
| Read and write | Temporary folders, such as `/tmp` and `/var/folders` |
| Read only | System folders, such as `/usr`, `/bin`, `/etc` and `/opt` |
| None | Your home folder and other users' |
| None | External and network drives in `/Volumes` |
| None | Keychains in `/Library/Keychains`, except `System.keychain` |
| None | Raw disks and packet capture |

## How it works

Two parts of macOS keep the agent contained. A separate account without administrator rights keeps it out of your files. Apple's `sandbox-exec` then blocks more, such as external drives. If one fails, the other still applies.

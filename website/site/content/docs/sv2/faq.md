+++
title = "FAQ"
description = "Common questions about sv2: Macs it runs on, moving from sv, agent logins, editors, dotfiles, updates, the network and uninstalling."
weight = 115
+++

## Does it run on an Intel Mac?

No. `sv2` needs a Mac with Apple silicon. On an Intel Mac, use [`sv`](@/docs/sv/_index.md).

## Is it a virtual machine or a container?

No. Each sandbox is a separate macOS user account, and every session runs under a default-deny `sandbox-exec` profile (macOS's built-in sandbox rules). It starts instantly and uses your Mac's own tools, but it shares the kernel with you. See the [Security](@/security.md) page.

## Do I have to log in to my agent again?

Yes, once in each profile. Each profile is its own macOS account, so an agent's login there isn't shared with your account or with other profiles.

## Can I use my own editor?

Yes. The workspace, `/Users/sandvault/$USER/PROFILE`, is a normal folder that you and the sandbox can both read and write. Open it in any editor. Be careful about running the agent's scripts, build steps or git hooks from your own account; run them with `sv2 shell` instead. See [Your first session](@/docs/sv2/_index.md#your-first-session).

## How do I get my project into the sandbox?

Clone it from inside the sandbox, or move it into the workspace and run `sv2 repair` on it. See [Your first session](@/docs/sv2/_index.md#your-first-session).

## Does the agent see my dotfiles?

Only the ones you choose. Files in `~/.config/sandvault2/home` are copied into every sandbox home, such as a `.zshrc` or `.gitconfig`. Don't put secrets there: every profile gets them. See [Configuration](@/docs/sv2/configuration.md).

## Can the agent use the internet?

Yes, by default. The network is open except for this Mac's SSH port, so an agent that's talked into it can send anything it can read. The policy [`sv2/no-internet`](@/docs/sv2/no-internet.md) allows only this Mac's own addresses, and a [policy](@/docs/sv2/policies.md) of your own can leave the network out.

## Can I keep projects apart?

Yes. Make a [profile](@/docs/sv2/usage.md#profiles) for each one. Each profile has its own account, home, workspace, credentials and policy.

## How do I update sv2 and the agents?

```bash
brew upgrade sandvault    # sv and sv2
brew upgrade              # everything, including agents installed with Homebrew
```

After some upgrades, `sv2` asks you to run `sv2 host install` again. See [Upgrade](@/docs/sv2/install.md#upgrade). An agent installed with `--native` lives in the sandbox home; update it with its own update command, in a session.

## Can a user who isn't an administrator use it?

Yes, once an administrator runs `sv2 host user allow USER`. If that user can't write to Homebrew's folder, run agents with `--native`. See [Install](@/docs/sv2/install.md#allow-other-users).

## Can I use sv and sv2 on the same Mac?

Yes. Both come in the `sandvault` Homebrew package and share nothing. See [Migrating from sv](@/docs/sv2/migrating-from-sv.md) to move a workspace over.

## What happens to sv?

`sv` gets security fixes: no new features. It stays in the `sandvault` Homebrew package, because it is the tool to use on an Intel Mac. On a Mac with Apple silicon, `sv` shows a notice once a month saying so; set `SV_NO_SV2_NOTICE=1` to hide it.

## Do I have to move my sv sandbox to sv2?

No. `sv` keeps working, and it and `sv2` can be used side by side. New features and fixes other than security fixes go into `sv2` only. When you want to move, `sv2 profile migrate` moves an `sv` workspace into an `sv2` profile without copying it, and you can move back. See [Migrating from sv](@/docs/sv2/migrating-from-sv.md).

## How do I uninstall it?

Remove your profiles, run `sv2 host uninstall`, then `brew uninstall sandvault`. See [Uninstall](@/docs/sv2/install.md#uninstall).

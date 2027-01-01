+++
title = "FAQ"
description = "Common questions about sv2: Macs it runs on, moving from sv, agent logins, editors, dotfiles, updates, the network and uninstalling."
weight = 115
+++

## Do I have to log in to my agent again?

Yes, once in each profile. Each profile is its own macOS account, so logins aren't shared with your account or with other profiles.

## How do I get my project into the sandbox?

If it's a git repository, run `sv2 claude` in it. The agent gets its own copy. Otherwise, move it into the workspace and run `sv2 repair` on it. See [Your first session](@/docs/sv2/_index.md#your-first-session).

## Can the agent use the internet?

Yes, by default. That also means it can send out anything it can read. The [`sv2/no-internet`](@/docs/sv2/no-internet.md) policy limits it to this Mac, but agents that need an online service, such as Claude Code, won't work under it.

## Can I use my own editor?

Yes, in [your own clone](@/docs/sv2/git-copies.md), where you review the agent's work after fetching it.

Be careful in the shared workspace. Many editors run git on their own, and an agent can set up a repository there so that git runs a program as you. Use an editor that doesn't run git, and run the agent's scripts and builds with `sv2 shell`.

## Does the agent see my dotfiles?

Only the ones you put in `~/.config/sandvault2/home`. They're copied into every sandbox, so don't put secrets there. See [Configuration](@/docs/sv2/configuration.md).

## Can I keep projects apart?

Yes. Make a [profile](@/docs/sv2/usage.md#profiles) for each one. Each profile has its own account, home folder, workspace, credentials and policy.

## How do I update sv2 and the agents?

```bash
brew upgrade sandvault    # sv2 and sv
brew upgrade              # everything, including agents installed with Homebrew
```

After some upgrades, `sv2` asks you to run `sv2 install` again. An agent installed with `--native` isn't updated by Homebrew. Use the agent's own update command in a session.

## Does it run on an Intel Mac?

No. `sv2` needs Apple silicon. On an Intel Mac, use [`sv`](@/docs/sv/_index.md).

## Is it a virtual machine or a container?

No. Each sandbox is a separate macOS account with extra restrictions. It starts instantly and uses your Mac's own tools, but it shares the kernel with you. See [Security](@/security.md#compared-with-the-alternatives) for a comparison.

## Can a user who isn't an administrator use it?

Yes, once an administrator runs `sv2 host user allow USER`. If that user can't write to Homebrew's folder, they can run agents with `--native`. See [Install](@/docs/sv2/install.md#allow-other-users).

## What happens to sv?

`sv` gets security fixes but no new features. It stays in the `sandvault` Homebrew package, because Intel Macs need it. On Apple silicon it shows a notice about `sv2` once a month. Set `SV_NO_SV2_NOTICE=1` to hide it.

## Do I have to move my sv sandbox to sv2?

No. You can use both on the same Mac, and they share nothing. When you want to move, `sv2 profile migrate` moves your files, and you can move back. See [Migrating from sv](@/docs/sv2/migrating-from-sv.md).

## How do I uninstall it?

Remove your profiles, run `sv2 uninstall`, then `brew uninstall sandvault`. See [Uninstall](@/docs/sv2/install.md#uninstall).

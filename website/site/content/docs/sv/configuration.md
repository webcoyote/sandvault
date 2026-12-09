+++
title = "Shell configuration"
description = "Use your own zsh configuration files in SandVault's sandbox shell."
weight = 120
+++

`sv shell` uses zsh. If you have your own shell configuration, you can use it in the sandbox instead of the defaults.

## Add your configuration files

1. Make sure SandVault is installed by running any command, such as `sv build`, `sv shell`, or `sv claude`.
2. Copy the configuration files you want (for example, `.zshrc` and `.zprofile`) to:

```text
/Users/Shared/sv-${USER}/user/
```

The next time you run SandVault, files in that folder are copied to the sandbox user's home directory, except the zsh startup files (`.zshenv`, `.zprofile`, `.zshrc`, `.zlogin` and `.zlogout`). The sandbox's own `.zshenv`, `.zprofile` and `.zshrc` source yours from `user/` where they are.

Put your own scripts in `user/bin` or `user/.local/bin`: both go on `PATH` ahead of the sandbox's own directories.

## Which files are sourced

zsh sources these files, in this order:

```text
.zshenv → .zprofile → .zshrc
```

`.zlogin` and `.zlogout` are not supported.

## Upgrading from older versions

> **Note:** Earlier versions of SandVault read configuration files from `guest/home/user/`, which didn't work for Homebrew installations. That location is no longer supported. If you still use it, SandVault shows an error asking you to move `guest/home/user` to `/Users/Shared/sv-${USER}/user/`.

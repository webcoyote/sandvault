+++
title = "Shell configuration"
description = "Use your own zsh configuration files in SandVault's sandbox shell."
weight = 120
+++

To use your own zsh settings in the sandbox, copy them to the `user` folder in the shared folder:

```bash
sv build     # if you haven't set up the sandbox yet
cp ~/.zshrc ~/.zprofile /Users/Shared/sv-$USER/user/
```

> **Warning:** Check the files for passwords and tokens before you copy them. An agent can read them and send them out.

They take effect in the next session.

- **Startup files:** `.zshenv`, `.zprofile` and `.zshrc` are used, in that order. `.zlogin` and `.zlogout` aren't supported.
- **Other files** in the folder are copied to the sandbox's home folder.
- **Your own scripts** go in `user/bin` or `user/.local/bin`. Both are on the `PATH`.

An agent can change the files in this folder, so don't copy them back to your own home folder without checking them.

## Upgrading from older versions

If `sv` shows an error about `guest/home/user`, move that folder to `/Users/Shared/sv-$USER/user/`.

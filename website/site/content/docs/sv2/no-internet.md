+++
title = "No internet"
description = "The sv2/no-internet policy: a sandbox that reaches servers on this Mac and no other host, and what it does not stop."
weight = 36
+++

The policy `sv2/no-internet` stops a sandbox from connecting to other computers. An agent, or a script it downloaded, can't connect out to send your code to someone.

```bash
sv2 profile add offline --policy sv2/no-internet    # a new profile
sv2 profile set work --policy sv2/no-internet       # or change one
sv2 -p offline shell
```

It applies to sessions you start afterwards.

> **Warning:** Claude Code, Codex, Gemini and other agents that use an online service **don't work** under this policy. Use it for agents that run a model on this Mac, such as with ollama, and for builds, tests and code you don't trust.

## Ways data can still get out

- **Through programs on this Mac.** The sandbox can still connect to them, and they can use the internet. A proxy, a DNS forwarder or ollama could pass on what the sandbox sends. Stop any you don't want it to use.
- **Through connections from other computers.** If the sandbox runs a server on your Mac's network address, this policy doesn't stop other computers from connecting to it. Use your firewall for that.
- **Through your own actions.** Code you copy out and run in your account isn't limited.

To block connections to this Mac as well, see [below](#block-this-mac-too).

## What works

The sandbox can connect to this Mac's own addresses, including `localhost`. So these work:

- development servers and the tests that use them;
- the headless [browser](@/docs/sv2/browser.md), for pages served on this Mac;
- a model running on this Mac, such as ollama on `127.0.0.1:11434`.

Files and processes work as they do under the default policy.

## What fails

- **Connections to other computers** fail with `Operation not permitted`. Some tools say it differently: `curl` says `Couldn't connect to server`.
- **Looking up host names** fails, so a name such as `github.com` can't be found.
- **SSH to this Mac** is blocked, as it is by default.

## Block this Mac too

To turn off all IP networking, including `localhost`, write a policy with `sv2 policy new offline`. Answer "no" to both Internet and This Mac.

To write a policy of your own that starts from this one:

```bash
sv2 policy new mine --from sv2/no-internet
```

See [Policies](@/docs/sv2/policies.md).

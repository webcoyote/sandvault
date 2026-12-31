+++
title = "No internet"
description = "The sv2/no-internet policy: a sandbox that reaches servers on this Mac and no other host, and what it does not stop."
weight = 36
+++

Under the policy `sv2/no-internet`, a sandbox reaches this Mac's own addresses and no other host, and can't look up host names.

```bash
sv2 profile add offline --policy sv2/no-internet    # a new profile
sv2 profile set work --policy sv2/no-internet       # or change one
sv2 -p offline shell
```

The change applies to sessions you start afterwards. See [Policies](@/docs/sv2/policies.md).

## What it is for

- `sv2 shell` and `sv2 run` with commands that don't need the internet: builds, tests, scripts, and tools run on code you don't trust.
- Agents that use a model running on this Mac, such as one served by ollama.

Agents that call their provider's API on the internet, such as `claude`, `codex` and `gemini`, can't reach it under this policy, and fail to connect.

## What works

Connections to this Mac's own addresses: `127.0.0.1`, `::1`, and the addresses it has on its networks. That covers:

- development servers and the tests that connect to them, by address or as `localhost`, including servers that listen on every address (`0.0.0.0`);
- the browser of `sv-browser`, which tools reach over its debugging port on `127.0.0.1`;
- a model server on this Mac, such as ollama on `127.0.0.1:11434`.

Everything in `sv2/default` other than the network is the same: files, processes, the keychain, file change notifications, and the browsers, for pages served on this Mac.

## What is refused

- **Other hosts.** A connection to any address that isn't this Mac's is refused with `Operation not permitted`. Some tools word it their own way: `curl` says `Couldn't connect to server`, and shows the reason only with `-v`.
- **Host names.** The sandbox can't reach macOS's name service (mDNSResponder), so no host name is looked up through it, and none can be used to carry data out in a lookup.
- **This Mac's SSH port**, as under every policy but [SSH to self](@/docs/sv2/ssh-to-self.md).

## Limits

- **Servers on this Mac can still reach the internet.** The policy holds the sandbox's own connections. A server on this Mac that fetches what it is asked to, such as a proxy, a DNS forwarder, or ollama pulling a model, does so for the sandbox too. A name server on one of this Mac's addresses can be asked directly, and carries names out.
- **Who connects is not checked.** The rules limit the addresses the sandbox listens on, not where a connection comes from. A server the sandbox runs on this Mac's network address, or on every address, is not kept by these rules from accepting connections from other computers that can reach this Mac.
- **Services of yours on this Mac are open to it**, as under `sv2/default`: any that listens here and doesn't ask for a password.

## In a policy of your own

`sv2/no-internet` is `sv2/default` without `sv2/component/network`; `sv2/default` includes `sv2/component/localhost` after it. To start from it:

```bash
sv2 policy new mine --from sv2/no-internet
```

Or answer "no" to Internet and "yes" to This Mac in `sv2 policy new NAME`, or write the includes yourself: `sv2 policy show sv2/no-internet` lists them.

+++
title = "Audit JSON format"
description = "The JSON that sv2 audit prints with --json and saves with --save: every document, key and value."
weight = 125
+++

Use `--json` to read what a sandbox refused from a script. To look at it yourself, plain [`sv2 audit`](@/docs/sv2/troubleshooting.md#a-command-fails-in-a-sandbox-see-what-was-refused) is easier to read.

> **Warning:** Treat every value as untrusted. An agent can choose the paths, names and commands in this output, and could pick one that harms a careless script. Quote values, and never run them as commands. The output can also contain passwords or tokens that were typed in a session's command line, so check it before you share it.

Run these on your Mac, not in a sandbox:

| Command | What it prints | First key |
|---|---|---|
| `sv2 audit --json` | A [list of recent sessions](#list-of-sessions) | `"sv2-sessions": 1` |
| `sv2 audit --session ID --json` | [One session](#one-session) and what it was refused | `"sv2-denials": 2` |
| `sv2 audit --session ID --save FILE` | The same, written to a file | `"sv2-denials": 2` |
| `sv2 audit -p PROFILE --json` | [Every session of a period](#sessions-of-a-period) with refusals | `"sv2-recent": 1` |
| `sv2 audit watch --json` | [Each refusal as it happens](#watch), one JSON object on each line | `"sv2-watch": 1` |

The first key names the kind of document, and its number is the version of the format. Check both before you read the rest.

`--json` can't be combined with `--save`, and doesn't work with `sv2 audit suggest`.

## Examples

These use [`jq`](https://jqlang.org).

```bash
# The IDs of sessions that were refused something
sv2 audit --json | jq -r '.sessions[] | select((.denials // 0) > 0) | .session'

# What a rule in your policy could allow
sv2 audit --session ID --json |
  jq -r '.denials[] | select(.allowable) | [.operation, .target] | @tsv'

# Follow refusals in every session
sv2 audit watch --every-session --json |
  jq --unbuffered -r 'select(.operation) | "\(.process): \(.operation) \(.target)"'
```

## Conventions

- **Times** are local, with the offset from UTC: `2026-12-24T07:51:59-08:00`. Times of refusals also have milliseconds: `2026-12-24T07:51:59.204-08:00`.
- **`null`** means `sv2` doesn't know the value.
- **Optional keys** are left out when they don't apply. The tables below mark them.
- **Known noise** is a refusal that happens in nearly every command and breaks nothing. It's left out unless you add `--all`.

## One session

`sv2 audit --session ID --json` prints this, and `--save FILE` writes it:

```json
{
  "sv2-denials": 2,
  "session": "F24AA680-A96B-49F7-9C34-13BEB1A570E0",
  "host-user": "pat",
  "profile": "default",
  "policy": "sv2/default",
  "policy-changed": false,
  "started": "2026-12-24T07:51:58-08:00",
  "state": "ended",
  "ended": "2026-12-24T07:52:02-08:00",
  "terminal": "ttys004",
  "command": ["sh", "/bin/zsh", "-c", "cat /Library/Keychains/apsd.keychain"],
  "reports": 5,
  "hidden-noise": 4,
  "not-understood": 0,
  "write-dirs": ["/Users/sandvault/pat/default"],
  "denials": [
    {
      "operation": "file-read-data",
      "target": "/Library/Keychains/apsd.keychain",
      "source": "required:50",
      "count": 1,
      "processes": ["cat"],
      "first-seen": "2026-12-24T07:51:59.204-08:00",
      "last-seen": "2026-12-24T07:51:59.204-08:00",
      "allowable": false,
      "rule": {
        "kind": "required",
        "part": "last",
        "line": 50,
        "text": "(deny file-read* (subpath \"/Library/Keychains\"))"
      }
    }
  ]
}
```

| Key | Type | Meaning |
|---|---|---|
| `sv2-denials` | number | The format's version, `2`. |
| `session` | text | The session's ID. |
| `host-user` | text | Your macOS username. |
| `profile` | text | The session's profile. |
| `policy` | text or null | The policy the session had. |
| `policy-changed` | true or false | `true` if the rules may differ from the ones the session had, for example because the policy changed or the profile was removed. Rule text is then left out. |
| `started` | time or null | When the session started. |
| `state` | text or null | `running` or `ended`. |
| `ended` | time or null | When `sv2` first saw that the session had ended. This can be later than the real end. |
| `terminal` | text or null | The terminal it was started in, such as `ttys004`. |
| `command` | list of text, or null | The command you gave `sv2`, one word in each item. |
| `reports` | number | How many refusals were reported in all, counting repeats. |
| `hidden-noise` | number | How many known-noise refusals were left out. |
| `not-understood` | number | How many lines of the system log `sv2` couldn't read. |
| `denials` | list | [Each refusal](#each-refusal), in the order first seen. |

These keys are optional:

| Key | Type | Present when |
|---|---|---|
| `write-dirs` | list of text | `sv2` recorded which folders of the workspace the session could write. |
| `recorder` | text | The session wasn't recorded, so refusals may be missing. `off` means `--audit-recorder=off` was used. `not-admin` means you weren't an administrator. |
| `recording-stopped` | object | Recording stopped early, so later refusals are missing. See below. |
| `unreadable-lines` | number | Some lines of the saved record couldn't be read. |
| `sv2-itself` | text | `sv2` started the session for its own work, such as `unpack home`. |

`recording-stopped` has two keys: `at`, the time or null, and `why`:

| `why` | Meaning |
|---|---|
| `full` | The record reached its limit of 32 MiB. |
| `lost` | macOS's log stream stopped during the session. |
| `signal` | The recorder was told to stop. |
| `unsaved` | The recorder couldn't save what it read. |
| `unfinished` | The recorder ended without finishing. |

### Each refusal

A refusal is one operation on one target, blocked by one rule. Repeats are counted, not listed again.

| Key | Type | Meaning |
|---|---|---|
| `operation` | text | What the program tried to do, such as `file-read-data` or `network-outbound`. |
| `target` | text | What it tried to do it to: a path, a service name or an address. |
| `source` | text | The rule that blocked it. See [Source](#source). |
| `count` | number | How many times it happened. |
| `processes` | list of text | The names of programs that were refused, five at most. |
| `first-seen`, `last-seen` | time or null | When it first and last happened. |
| `allowable` | true or false | `true` if no rule allows it and `sv2` doesn't know of a danger in allowing it. |
| `rule` | object | [Details of the rule](#rule). |
| `danger` | text | Optional. Why allowing this would be dangerous. `allowable` is then `false`. |
| `remedy` | text | Optional. What `sv2` suggests you do about it. |
| `noise` | `true` | Optional. This is known noise. It appears only with `--all`. |

`allowable` doesn't mean that you should allow it. Check `remedy`, and whether the program really needs it.

### Source

| Value | What blocked it |
|---|---|
| `unlisted` | No rule allows it. |
| `builtin:COMPONENT:LINE` | A rule in one of `sv2`'s components. Read it with `sv2 policy show sv2/component/COMPONENT`. |
| `policy:LINE` | A rule in your policy. |
| `required:LINE` | A limit that no policy can remove. |

`LINE` refers to the rules as they were in the session. For `policy`, it counts the combined rules, so it may not be the line in your file. Use the rule's `note` to find that.

### Rule

| Key | Type | Meaning |
|---|---|---|
| `kind` | text | `unlisted`, `builtin`, `policy` or `required`. |
| `part` | text | `last`, for a `required` rule. |
| `component` | text | The full name of the component, for a `builtin` rule. |
| `line` | number | The line, as in `source`. |
| `text` | text | The rule itself. Left out if `policy-changed` is `true`. |
| `note` | text | More about the rule, such as where you wrote it or why its target is dangerous. |

Only `kind` is always present.

## List of sessions

`sv2 audit --json` prints:

```json
{
  "sv2-sessions": 1,
  "host-user": "pat",
  "sessions": [
    {
      "session": "F24AA680-A96B-49F7-9C34-13BEB1A570E0",
      "profile": "default",
      "started": "2026-12-24T07:51:58-08:00",
      "state": "ended",
      "terminal": "ttys004",
      "this-terminal": true,
      "command": ["sh", "/bin/zsh", "-c", "cat /Library/Keychains/apsd.keychain"],
      "sv2-itself": null,
      "denials": 1,
      "reports": 5
    }
  ],
  "more": 12
}
```

| Key | Type | Meaning |
|---|---|---|
| `sv2-sessions` | number | The format's version, `1`. |
| `host-user` | text | Your macOS username. |
| `sessions` | list | The sessions. Those from this terminal come first, then the newest. |
| `more` | number | How many sessions were left out, because they're older or were refused nothing. `--all` lists them. |
| `unreadable-records` | number | Optional. How many session records couldn't be read. |

Each session has these keys, with the same meaning as in [One session](#one-session): `session`, `profile`, `started`, `state`, `terminal`, `command`, `reports`, and the optional `recording-stopped`. It also has:

| Key | Type | Meaning |
|---|---|---|
| `this-terminal` | true or false | Whether the session was started in the terminal you ran the command in. |
| `sv2-itself` | text or null | What the session was for, if `sv2` started it for its own work. |
| `denials` | number or null | How many different refusals it had, without known noise. `null` if they can't be found, because an old version of `sv2` started the session. |

In this document `denials` is a **number**. In the others it's a list.

## Sessions of a period

`sv2 audit -p PROFILE --json` covers the last hour. Use `--last` for longer, up to `30d`. With `--last` and no `-p`, it covers every profile.

| Key | Type | Meaning |
|---|---|---|
| `sv2-recent` | number | The format's version, `1`. |
| `host-user` | text | Your macOS username. |
| `profile` | text or null | The profile you asked for. `null` for every profile. |
| `since` | time or null | The start of the period. |
| `untagged` | number | How many sessions of the period can't be searched, because an old version of `sv2` started them. |
| `not-understood` | number | How many lines of the system log couldn't be read. |
| `sessions` | list | The sessions that were refused something, newest first. Each is a complete [One session](#one-session) document, with refusals from this period only. |

## Watch

`sv2 audit watch --json` prints one JSON object on each line until you stop it. The first line describes what it watches:

```json
{"sv2-watch":1,"watching":"this-terminal-and-new","started":"2026-12-24T07:51:50-08:00"}
```

| `watching` | What is watched |
|---|---|
| `this-terminal-and-new` | Sessions of this terminal, and any started afterwards |
| `new` | Sessions started afterwards, when there's no terminal |
| `profile:NAME` | One profile, with `-p NAME` |
| `session:ID` | One session, with `--session ID` |
| `every-session` | All of your sessions, with `--every-session` |

Each later line is a new refusal:

```json
{"time":"2026-12-24T07:51:59.880-08:00","session":"F24AA680-A96B-49F7-9C34-13BEB1A570E0","profile":"default","operation":"file-read-data","target":"/dev/rdisk0","also":["/dev/bpf0"],"process":"head","source":"required:36","allowable":false}
```

| Key | Type | Meaning |
|---|---|---|
| `time` | time or null | When it happened. |
| `session`, `profile` | text | The session that was refused, and its profile. |
| `operation`, `target`, `source`, `allowable` | | The same as in [Each refusal](#each-refusal). |
| `process` | text | The program that was refused. |
| `also` | list of text | Optional. Other targets the same program was refused within about a second. |
| `remedy` | text | Optional. What `sv2` suggests you do about it. |
| `noise` | `true` | Optional. This is known noise. It appears only with `--all`. |
| `sv2-itself` | text | Optional. What the session was for, if `sv2` started it for its own work. |

Each refusal is shown once for a profile, even if later sessions meet it again. To get counts, rule text or the reason something is dangerous, use `sv2 audit --session ID --json`.

## Saved files

`--save` doesn't replace an existing file unless you add `--force`. Only your account can read the file. Keep it in a folder of yours, not in a workspace, where a sandbox could change it.

[`sv2 policy check NAME --replay FILE`](@/docs/sv2/policies.md#from-a-denial-to-a-rule-that-fixes-it) tests a policy against a saved file. It refuses a file with unknown or missing keys, one larger than 4 MiB, or one with more than 10,000 refusals, so don't add keys of your own.

### Version 1

Older versions of `sv2` saved version 1, which `--replay` still reads. It has only `sv2-denials`, `session`, `host-user`, `profile`, `policy` and `denials`. Each refusal has only `operation`, `target`, `source` and `count`.

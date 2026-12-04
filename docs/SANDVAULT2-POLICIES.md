# Sandvault 2 policies

Status: decided on 2026-11-27. Built on 2026-11-30, profile version 21 and
helper version 18 (earlier numbers were development builds of this work):
the format, the built-in policies but `read-system`,
`strict` and `offline`, rendering from a policy, `profile add --policy`,
`profile set`, and the `sv2 policy` commands with the questions of `new`. What is still to be decided or measured is tracked in the
backlog: TASK-0005 and its subtasks.
This answers open item 8 of `docs/SANDVAULT2.md`, which is the design this
one belongs to: the trust model, the helper and the rule that root never
opens a host-owned file are described there. Section references such as §1
are to `docs/review-guidelines.md`.

## What it is for

Each sandvault profile has its own `sandbox-exec` file, written by the root
helper, but every profile gets the same rules. A policy lets the host user
choose the rules of a profile: take the default, pick another that ships
with sv2, or write their own.

## Words

- A **rule** is one `allow` or `deny`.
- A **policy** is a named, ordered list of rules and of includes of other
  policies and components, and nothing else. A profile can have one.
- A **component** is a piece of a policy, such as sv2's `core` and
  `network`, or one of the user's. A policy includes it; it is not a policy
  alone (`core` without a component that reads files starts no program),
  so a profile cannot be given one (decided with Pat, 2026-11-30).
- A **profile** is a sandvault profile only: the account, its home and its
  workspace. A profile has one policy. The file `sandbox-exec` reads is the
  profile's rendered policy.

Why these words. `sandbox-exec` calls its whole file a profile, which
sandvault already uses for something else; its manual has no word for one
line, and Apple's own files say "rule" in their comments. "Permission" is
taken by file permissions and the privacy prompts, "entitlement" by code
signing, and "parameter" by `sandbox-exec -D`, which the helper uses for
`--ios`.

## Names

Every policy and component is named by a reference that says whose it is
and what it is (decided with Pat, 2026-11-30):

| | Policy | Component |
|---|---|---|
| Built in | `sv2/NAME` | `sv2/component/NAME` |
| The user's | `NAME` | `component/NAME` |

NAME is 1-32 characters from a-z, 0-9 and `-`, and not `sv2` or
`component`. The user's are files: `~/.config/sandvault2/policies/NAME.sb`
and `~/.config/sandvault2/components/NAME.sb`. The kind of a built-in is
the directory its file is in, `sv2/crates/common/src/policies/` or
`.../components/`, the same rule as for the user's.

Why. Without the prefixes, a built-in name shadowed a file of the user's
of the same name, silently, and the user could not tell from an include
which was meant. Worse, a built-in added in a later version (say
`offline`) would have changed what `(include "offline")` in the user's own
policy meant, at the next `profile set`, with nobody having done anything.
The same when the user takes in policies others wrote. A name of the
user's has no `/`, so it can never be a built-in's, whatever sv2 adds; and
the kind is visible wherever a name is written. The command line takes
names exactly: `--policy offline` is the user's, and when there is none the
error names `sv2/offline` if sv2 has it.

## Four ways to get a policy

All four end in the same kind of text.

1. **The default.** `sv2 profile add NAME` uses the policy `sv2/default`.
2. **Another built-in policy,** by name: `sv2 profile add NAME --policy
   sv2/offline`.
3. **The wizard.** `sv2 policy new NAME` asks questions and writes an
   ordinary file, filled in from a template.
4. **By hand.** A file in `~/.config/sandvault2/policies/`, and the
   components it includes in `~/.config/sandvault2/components/`.

A policy of the user's own, and a component of the user's own:

```scheme
;; ~/.config/sandvault2/policies/reference.sb
(include "sv2/default")
(include "component/papers")

;; ~/.config/sandvault2/components/papers.sb
(allow file-read* (subpath "/Users/pat/reference"))
```

## The format: rules only

A file holds three forms, with `;` comments:

```scheme
(include "REFERENCE")
(allow OPERATION... FILTER...)
(deny OPERATION... FILTER...)
```

The filters are `literal`, `subpath`, `prefix`, `global-name`,
`global-name-prefix`, `remote` and `local`. A path may start with `$HOME` or
`$WORKSPACE`, which the helper fills in for the profile.

The helper refuses everything else:

- `define`, `if`, `import` and `regex`;
- a modifier such as `with no-sandbox`;
- the operation `default`;
- a path that is not absolute, or that has a `.` or `..` component (it
  never matches a path the sandbox checks, so it is a mistake);
- a string with a quote, a backslash or a control character in it;
- an `allow` of an operation narrower than one the last denies name (see
  "Operations narrower than the last denies").

### Why not the whole `sandbox-exec` language

It is a Scheme. Apple's files hold rules, and also variables, functions,
conditions and commands that load other files.

- **The helper could not know what a file grants** except by loading it.
- **Nothing the helper appends would hold.** Measured: a file that says
  `(define (deny . args) #t)` loads, and a `deny` after it denies nothing.
- **A sandbox could write its own policy.** `import` reads another file at
  every session start; if the sandbox can write that file, it controls its
  own rules.
- **Root would run a program the host user wrote.** The helper tests a file
  by loading it, today as root, and root does not trust the host user.

What is given up: a rule from one of Apple's profiles that uses a variable,
a condition or a pattern does not paste in unchanged. A form can be added to
the format later; taking one away would break files people have written.

### What was measured

As the current user under `sandbox-exec`, on macOS 26.7.3 (25G342), on
2026-11-27. Each rule was added to a small default-deny file.

| Rule | Result |
|---|---|
| `(prefix "/private/etc")` | loads |
| two operations in one rule | loads |
| `(subpath (param "SV2_HOME"))` | loads |
| `global-name` and `global-name-prefix` | load |
| `(remote tcp "localhost:22")`, `(remote tcp "*:443")` | load |
| `(remote tcp "github.com:443")` | refused: "host must be * or localhost" |
| an unknown operation, an unknown filter | refused: "unbound variable" |
| a relative path | loads |
| `(allow default)` after `(deny default)` | loads |
| a `deny` after `(define (deny . args) #t)` | loads, and denies nothing |

What follows:

- The helper must refuse `(allow default)` and a relative path itself,
  because `sandbox-exec` accepts them.
- The helper need not know every operation and filter by name: an unknown
  one does not load, and a policy that does not load is never put in place.
- The network can be narrowed by port and to this Mac, not to a site. There
  is no "GitHub only" policy.

### Where the parser is

In `sv2-common`, so that `sv2` reports the line and the helper decides. It
is small and has no dependencies, as everything in the helper must be.

The built-in policies are the helper's own text and are not held to the
format: they keep the pattern for raw disks, the condition on `--ios`, and
`/bin/ps` outside the sandbox.

## What the helper writes around every policy

**First:** `(version 1)` and `(deny default)`. A policy starts from nothing
by construction.

**Last:** the denies no policy may undo. They are last because the last
matching rule wins.

- this Mac's SSH ports;
- `/Library/Keychains`, but for `System.keychain`;
- raw disks and `bpf`;
- the four Mach names that were always denied (DiskArbitration, the two
  NetAuth agents, `appleeventsd`).

A rule of the user's that allows `/Library` whole therefore does not open
the keychains.

### Operations narrower than the last denies

"The last matching rule wins" holds only between rules that name the same
operation. Measured (TASK-0005, 2026-11-27): after `(allow file-read-data
(subpath "/Library"))`, a later `(deny file-read* (subpath
"/Library/Keychains"))` does not stop a keychain being read; the narrower
operation wins whatever the order, an allow or a deny. So a policy could
undo a last deny by naming an operation under the one it names.

**Decided (2026-11-30, with Pat):** the format refuses it. An `allow` may
not name an operation narrower than one of `file-read*`, `file-write*`,
`mach-lookup` and `network-outbound`, the operations the last part denies
(`sv2_common::policy::LAST_DENY_OPERATIONS`; a unit test checks that list
against the last part). `file-read-data`, `file-write-create` and the like
are refused with the wider name to write instead. A `deny` may name them.
The other way, writing each last deny once more for every operation under
it, was not chosen: the list of operations under a wildcard is not
published, and one missed would be a way through.

Not measured: whether an operation without the prefix, such as
`file-test-existence`, falls under `file-read*`.

`/Users` and `/Volumes` are not in this part. Opening a directory of the
host user's to a sandbox is what a policy is for, and the account's file
permissions still apply to it.

## Order

An include is replaced by the rules it names, where it stands, and the last
matching rule of the same operation wins. `(deny file-write* (subpath
"$WORKSPACE/vendor"))` after `(include "sv2/default")` makes that directory
read-only; before it, it does nothing.

Between rules of different operations the narrower one wins, whatever the
order (see above). So `(deny network*)` after `(include "sv2/default")`
does not close the network: `sv2/component/network` allows
`network-outbound`, which is narrower. Leave the component out instead, or
deny the same operations it allows.

### Rules that do nothing

`sv2 policy check` reads the policy, as rendered, for both traps, which
parse and load (`sv2_common::policy::validate`, on the profile validator:
`docs/PROFILE-VALIDATOR.md`). So do `profile add`, `profile set`,
`policy edit` and `policy new`, and a policy with either is not set and not
saved:

- a rule that never applies, because a later rule of the other action, on
  the same operation, matches all that it does. A deny before the include
  that allows what it denies; `sv2/component/workspace` before
  `sv2/component/basic-read`, whose deny on `/Users` then closes the
  sandbox's own home and workspace to reading; and an allow of what the
  fixed last part denies, which no order changes;
- a rule on a wildcard operation after a rule of the other action on a
  narrower one, where the two overlap: `(deny network*)` after
  `sv2/default`.

The message names the file and the line of the rule, the rule that wins
over it, and what to do:

```
sv2: mine has a rule that does not do what it seems to:
    mine, line 1: (deny file-write* (subpath "/Users/sv2-pat-work/.ssh")) never applies: (allow file-write* (subpath "/Users/sv2-pat-work")), in sv2/component/workspace, line 28, comes later and matches all that it does, and the last rule that matches wins. Write the rule after that one; or, to keep it as it is, write on the line above it: ;; sv2-accept: never-applies
```

A rule that is meant to stay as it is can say so, as a `shellcheck`
directive does: a comment on the line above the rule, or above the include
that brings it, with only comments between.

```scheme
;; sv2-accept: never-applies
(deny file-write* (subpath "$HOME/.ssh"))
(include "sv2/default")
```

The words are `never-applies` and `does-not-undo`; both may stand on one
line. Above an include of the user's own it holds for every rule that comes
through it. Anything else after `sv2-accept:` is a mistake in the file, and
so is one that is not above a rule or an include. The mark is the author's:
the helper is sent the rules without comments and never sees it, and it
does not refuse a policy for a rule that does nothing, which harms no one
but its author.

A built-in rule that a later rule of the policy's own overrides is what a
policy is for. It is said as a note, so that the author sees what the rule
reaches, and nothing is refused:

```
sv2: note: mine, line 2: (deny file-write* (subpath "/tmp")) overrides (allow file-write* (subpath "/tmp")) in sv2/component/workspace, line 28
```

Decided with Pat on 2026-12-03 (TASK-39): every finding an error, each one
that can be accepted by its mark; the override a note. Before that, two
special cases were warnings (`policy::warnings`), and a deny before its
include was not said at all.

## Built-in policies and components

The `base.sb` of profile version 17 is cut into components, in
`sv2/crates/common/src/components/`. Each allow still names the probe in
`tests/profile-probes.sh` that fails without it (§3); a unit test checks
that every allow in them names one that exists, and another that `sv2/default`
renders the rules `base.sb` did (`testdata/base-17.sb`).

| Component | What it allows |
|---|---|
| `sv2/component/core` | processes, signals, terminals, `sysctl` reads, shared memory, priority |
| `sv2/component/workspace` | reading and writing the sandbox home, the workspace, the temporary directories, and Unix sockets in them |
| `sv2/component/basic-read` | reading files as today: everything but `/Users` and `/Volumes` |
| `sv2/component/read-system` | the narrower reading; not yet defined (TASK-0005.06) |
| `sv2/component/network` | the network |
| `sv2/component/tls` | TLS certificate checks for curl, git, python and Go |
| `sv2/component/keychain` | the sandbox account's own keychains |
| `sv2/component/fsevents` | FSEvents |
| `sv2/component/chromium` | Playwright's headless Chromium |
| `sv2/component/chrome` | Google Chrome, for `sv2 --chrome` |
| `sv2/component/ios` | CoreSimulator, for `sv2 --ios` |

The built-in policies are lists of includes of components:

| Policy | What it is |
|---|---|
| `sv2/default` | renders the rules of profile version 17 |
| `sv2/offline` | `sv2/default` without the network (not built: TASK-0005.06) |
| `sv2/strict` | `sv2/default` with `read-system` in place of `basic-read` (not built) |

Three, because each is run through the probes with its own expectations.

**Decided (2026-11-30, with Pat): `default` stays as wide as it is.** It
keeps `basic-read`, and `strict` is the narrower one a user chooses. Most
users of a sandbox expect to read more than the system's files (for
example `/opt/homebrew`), and every profile is on `default`: a narrower
`default` would break, for everyone at once, whatever the probes missed.

The order of the includes in `default` matters: `workspace` comes
after `basic-read`, whose deny on `/Users` its reads cut a piece out of.

The names are an interface. A stored policy that includes a name the helper
no longer has does not render, and its profile does not start until a
policy is set again.

## The wizard

Decided with Pat on 2026-11-30. `sv2 policy new NAME` on a terminal asks,
in four sections with a breadcrumb along the top (Use, Read, Write,
Review; each says what Esc does there: back a section, or at the first,
cancel without writing):

- what the policy may use: network (IP networking and host names),
  Playwright's headless Chromium, Google Chrome for `--chrome`, and the iOS
  simulator for `--ios`, a checklist with all of them on, as `sv2/default`
  has them;
- folders of the user's the sandbox may read, and folders it may read and
  write, one a line (`~` is the user's home; the folder's own permissions
  still apply). Typing a path suggests the folders it could go on to name,
  and Tab takes one: folders only, hidden ones once their `.` is typed,
  case not minded; only names are read. Enter on an empty line ends the
  list. Folders given before (going back, or `--again`) come first as a
  checklist, all checked: unchecking one removes it;
- not asked: the clipboard (copy/paste only within the sandbox, the sandbox
  may paste to the user's clipboard, or both ways). The question is written
  and commented out in `wizard.rs`, with its answer and the comment it puts
  in the file. It stays out because no policy can apply it: a session can
  set the host clipboard with OSC 52 whenever the host terminal allows it,
  and sv2 has no clipboard bridge to turn on or off (decided 2026-12-01).
  Text crosses with `sv2 clipboard copy` and `paste`, which the user runs;
  see `docs/SANDVAULT2-CLIPBOARD.md`.

The review shows every answer, and writes the file or goes back to the
start. The questions are drawn by the crate `demand` (a dependency of `sv2`
only, never of the helper), chosen on 2026-11-30 over `dialoguer`,
`inquire` and `cliclack`: a description beside each choice, sections with
Esc to go back, and the fewest crates (14). It reads the terminal itself,
so the questions are not unit tested; what they produce is, and so is the
file made from it.

It writes an ordinary policy of the user's, a comment above each line,
from `sv2/default`. `sv2/default` carries markers for it: `; sv2-ask: KEY`
after each include an answer may leave out (it is written commented out,
where it was), and `;; sv2-slot: folders` where the folders' rules go,
after everything else. The answers are recorded at the top of the file
(`;; sv2-answer: KEY VALUE`), with a fingerprint of the rest
(`;; sv2-made:`).

**Made again, not copied.** The file lists `sv2/default`'s components
rather than including `sv2/default` (an answer of no could not be undone
after an include: see "Order"). So that it still follows `sv2/default`,
`sv2 policy new NAME --again` writes it again from `sv2/default` as it is
then and the recorded answers; on a terminal it asks again, with those as
what return keeps. An answer changed by hand in the file is used. It refuses
a file whose rules were edited by hand since (the fingerprint differs),
which it would undo, and one the questions did not make. Like `policy
edit`, it changes no profile and prints the `profile set` commands.

Without a terminal `policy new` asks nothing and writes the template:
`(include "sv2/default")` and examples in comments. `--from POLICY` writes
an include of it and asks nothing. `component/NAME` gets a component's
template.

## Where the text is, and how it reaches root

1. The built-in policies are compiled into `sv2-common`: `sv2` shows them,
   and the helper renders from its own copy.
2. The user's policies and components are files in
   `~/.config/sandvault2/policies/` and `.../components/`, next to
   `agents/`. No sandbox can write there (§2).
3. `sv2` reads the file, replaces includes of the user's own policies and
   components (to a fixed depth, no cycles), and leaves includes of
   built-ins as references. The helper refuses an include of the user's.
4. `sv2` sends the text and the policy's name on stdin of a new helper
   verb. No path is passed, and root opens no host-owned file.
5. The helper parses the text and refuses what it does not recognise.
6. The helper renders, load-tests, and renames into place as it did
   before, then keeps the text as sent in a root-owned file beside the
   rendered one (`<profile>.policy`, mode 444). The load test runs as
   `nobody`, with a time limit of ten seconds, no longer as root.

The rendered file names the policy and a fingerprint of the kept text
(`;; sv2-policy: NAME FINGERPRINT`). Before a session the helper compares
them, so an interrupted `profile set` (which writes the rendered file
first) leaves a profile that does not start until the same command is run
again. A kept policy that includes a name the helper does not have does not
render: `install` removes that profile's file and goes on with the others,
and `launch` refuses with `sv2 profile set NAME --policy sv2/default`.

At `install` the helper renders every profile again from what it kept, so a
profile on `sv2/default` gets the new one. A profile from before policies
has nothing kept and is on `sv2/default`.

A sandbox account cannot change its policy: the source is in the host
user's configuration, the kept copy and the rendered file are root's, the
helper refuses a caller that is a sandbox account, and the format has no
form that reads a file when a session starts.

## When a policy takes effect

- **At `sv2 profile set`, not when a file is saved.** `sv2 run` and `sv2
  doctor` compare the file with what the helper kept, which everyone can
  read, and say when they differ. No sandbox is widened by a save.
- **For sessions started afterwards.** A process keeps the rules it started
  under, and a tmux server outlives its session. `profile set` says which
  processes of the account are still running and offers to end them.

`--ios` stays a switch of the session. It needs a policy that includes
`sv2/component/ios`; `launch` refuses it on any other.

## Commands

```
sv2 profile add NAME [--policy POLICY]  set the profile's policy at creation
sv2 profile set NAME --policy POLICY    change it later
sv2 profile list                        also shows each profile's policy
sv2 policy list [all|policies|components]  policies, then components; built-in and yours
sv2 policy show REF [--expanded]        the text, or what the helper would render
sv2 policy new REF [--from POLICY]      asks, on a terminal, and writes an ordinary file
sv2 policy new NAME --again             makes it again from sv2/default as it is now
sv2 policy edit REF                     edit a copy, check it, then replace the file
sv2 policy check REF                    parse, load under sandbox-exec, find rules that do nothing
sv2 policy rename OLD NEW               yours only, same kind; refuses while in use
sv2 policy remove REF                   yours only; refuses while in use
```

- **`profile set` takes `--policy`,** as `profile add` does, so that `set`
  can change something else later.
- **`remove`, not `delete`,** as in `profile remove`. Like `profile remove`
  it must be written in full.
- **The `policy` commands take policies and components alike,** by
  reference: `sv2 policy new component/papers` writes a component.
- **`policy remove` and `policy rename` refuse one in use,** and name what
  uses it: a profile whose policy is it or includes it, or another of the
  user's that includes it.
  Removing one in use would leave a profile on a kept copy with no file to
  edit; renaming one would need a helper call for each profile, which would
  also apply edits not yet applied.
- **Components are apart from policies.** `policy list` shows the
  policies, then the components; `policy list policies` and `policy list
  components` show the one table. `profile add` and `profile set` refuse a
  component, and so does the helper; `policy new --from` takes a policy
  only. `show` and `check` take a component (rendered alone). `edit`,
  `rename` and `remove` refuse every built-in.
- **`policy edit` works as `visudo` does.** The editor gets a copy, the
  copy is checked, and only a copy that passes replaces the file. It
  changes no profile, and prints the `profile set` command for each profile
  whose policy is it or includes it. On a built-in policy it is refused,
  with `sv2 policy new NAME --from sv2/NAME` as the way; on a built-in
  component, with an include of it.
- **`policy new --from` writes a list of includes,** not of rules, so the
  components in it still follow the helper.
- **`sv2 p` is ambiguous already** (`profile`, `pi`); `policy` adds a
  third.
- **The user's policies and components directories are refused** when a
  sandbox could change them, as the agents' is: a sandbox that could write
  one would choose its own rules. `SV2_POLICY_ROOT` names another directory
  that holds `policies/` and `components/`, for the integration suite.

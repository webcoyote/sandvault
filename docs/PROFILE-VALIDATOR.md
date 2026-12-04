# Profile validator

The profile validator reads a `sandbox-exec` profile as text and reports
rules that another rule keeps from applying. Such a profile loads and runs,
and nothing says that the rule does nothing.

It exists because of issue 435. In `sv` the deny on raw disks and bpf was
written before the write allow on all of `/dev`. The allow won, so the deny
did nothing for writes, and only the devices' file permissions refused them.

It is our own code (`sv2/crates/common/src/shadow.rs`), not a part of
`sandbox-exec`. It reads text and runs nothing, so it needs no root and no
sandbox. What a rule does to a real program is still for the probes to say
(`sv2/tests/profile-probes.sh`, `scripts/tests-sv1`).

## Where it runs

| Where | What it reads | A finding is |
|---|---|---|
| `sv2 policy check`, `policy edit`, `policy new`, `profile add --policy`, `profile set --policy` | A policy of yours, as rendered for the profile, between the fixed first and last parts | An error, or a note: see "In a policy of your own" |
| Unit test `policy::tests::no_builtin_rule_is_kept_from_applying` | Every built-in sv2 policy and component, rendered with sample paths | A failed test |
| Unit test `shadow::tests::no_rule_of_sv_is_kept_from_applying` | The profile heredoc in `sv`, with sample values for `$SHARED_WORKSPACE` and `$SANDVAULT_USER` | A failed test |
| Suite `tests/sv2/policies` | The example policies, through `sv2 policy check` itself | Compared with what each example expects: see "Examples" |

To run the two tests alone:

```sh
cd sv2
cargo test --locked -p sv2-common kept_from_applying
```

Both run in the "unit tests" step of `scripts/tests-sv2`, so in
`scripts/tests` and in the SandVault2 job of CI. A change to the profile in
`sv` is checked there too, not in `scripts/tests-sv1`.

There is no command that takes a file. The validator reads the two built-in
profiles and the policies sv2 is given, not an installed profile.

## The two findings

The validator goes by two facts about `sandbox-exec`. Both were measured on
macOS and are recorded where they were measured (issue 435, and the comments
of `sv2/crates/common/src/last.sb`). The validator does not measure them
again.

### A rule that never applies

Of the rules that name one operation, the last that matches wins. So a rule
does nothing where a later rule of the other action, on the same operation,
matches everything it does.

```scheme
(deny file-write* (regex #"^/dev/bpf"))
(allow file-write* (subpath "/dev"))      ; later, and covers the deny
```

An allow is found the same way as a deny. The sv2 `workspace` component
included before `basic-read` is such a case: the later deny on `/Users`
covers every read allow of the home and the workspace.

### A wide rule that does not undo a narrower one

A rule on a narrower operation (`file-read-data` under `file-read*`) wins
over one on the wider operation whatever their order. So a wide rule written
after a rule of the other action on a narrower operation does not undo it
where the two overlap.

```scheme
(allow file-read-data (subpath "/Users/x"))
(deny file-read* (subpath "/Users"))      ; /Users/x can still be read
```

Only this order is reported. A wide rule followed by its narrower exception
is how a profile is meant to be written.

### What is not a finding

- A rule and a later, narrower exception to it: `(deny file-read* (subpath
  "/Users"))` and then `(allow file-read* (subpath "/Users/me"))`.
- Rules on different operations: `(deny file-read* (literal "/x"))` and then
  `(allow file-write* (literal "/x"))`. Reads stay denied.
- Two rules of the same action, whatever they match.
- A rule that a later rule covers and a still later rule of its own action
  covers again (denied, allowed, denied): the protection holds, so the first
  deny is not reported. The allow in the middle is.

A finding is for one operation of a rule and the filters named. A rule that
names `file-read* file-write*` and three paths can have two of the six
reported, as one finding, and the other four stand.

## In a policy of your own

### Errors

A rule that does nothing is an error. `policy check` fails, `policy edit`
and `policy new` do not save, and `profile add` and `profile set` do not set
the policy. Every such rule is said at once:

```
sv2: mine has 2 rules that do not do what they seem to:
    mine, line 1: (deny file-write* (subpath "/Users/sv2-pat-work/.ssh")) never applies: (allow file-write* (subpath "/Users/sv2-pat-work")), in sv2/component/workspace, line 28, comes later and matches all that it does, and the last rule that matches wins. Write the rule after that one; or, to keep it as it is, write on the line above it: ;; sv2-accept: never-applies
    mine, line 4: (deny network*) does not undo (allow network-bind network-outbound (subpath "/Users/sv2-pat-work") (subpath "/Users/sandvault/pat/work") (subpath "/private/tmp") (subpath "/private/var/folders")), in sv2/component/workspace, line 52 and (allow network-inbound (local ip)), in sv2/component/network, line 9: a rule on a narrower operation wins whatever the order. Name the narrower operations in the rule; or, to keep it as it is, write on the line above it: ;; sv2-accept: does-not-undo
```

Each line names:

- the file and line of the rule: a policy or component of yours by its
  name (`mine`, `component/tools`), a built-in by its reference
  (`sv2/component/workspace`). The lines of a built-in are those that
  `sv2 policy show sv2/component/workspace` prints;
- the rule, with the one operation and the filters that the finding is
  about, and its paths filled in for the profile;
- the rule that wins over it, and where that is;
- what to do.

There are three kinds:

| The rule that does nothing | What wins | What to do |
|---|---|---|
| Yours | A later rule, yours or a built-in's | Write your rule after it |
| Yours, an allow | A deny of the part every profile ends with (keychains, raw disks, four Mach services, this Mac's SSH ports) | Take it out: no rule of a policy comes after that part |
| A built-in's, brought by an include of yours | Another built-in rule | Change the order of the includes. The message starts with the include |

### Accepting a finding

To keep a rule as it is, say so on the line above it, as a `shellcheck`
directive does:

```scheme
;; sv2-accept: never-applies
(deny file-write* (subpath "$HOME/.ssh"))
(include "sv2/default")
```

- The words are `never-applies` and `does-not-undo`. Both may stand on one
  line, separated by a space. Each accepts its own finding only.
- Only comments may stand between the mark and the rule, so the reason can
  be written beside it.
- Above an include of a built-in, it accepts that finding for the rules the
  include brings. Above an include of a policy or component of yours, for
  every rule that comes through it.
- A word that is not one of the two, a mark with no word, and a mark that
  is not above a rule or an include are mistakes in the file, reported with
  their line.
- A mark that accepts nothing, because the rule has no such finding, is not
  reported.

The helper is sent the rules without comments. It never sees a mark and
does not refuse a policy for a rule that does nothing: such a rule harms no
one but its author. A session that is already set up keeps running whatever
the validator would say of its policy.

### Notes

A built-in rule that a rule of yours overrides is what a policy is for. It
is said as a note on standard error, and nothing is refused:

```
sv2: note: mine, line 2: (deny file-write* (subpath "/tmp")) overrides (allow file-write* (subpath "/tmp")) in sv2/component/workspace, line 28
sv2: note: mine, line 1: (deny file-read-data (subpath "/Users/sv2-pat-work/x")) holds against (allow file-read*) in sv2/component/basic-read, line 13, which comes later: a rule on a narrower operation wins whatever the order
```

A note is said only where your rule covers the whole of a built-in rule's
filter (the first line above), or is on a narrower operation than a later
built-in rule (the second). A deny on part of what a built-in rule allows,
such as `(deny file-write* (subpath "$WORKSPACE/vendor"))` after
`sv2/default`, is not a finding and has no note.

## In the built-in profiles

For `sv`, the lines of a failed test are those of `sv` itself:

```
in sv:
line 2166: (deny file-write* (regex #"^/dev/r?disk") (regex #"^/dev/bpf")) never applies: (allow file-write* (subpath "/dev")) on line 2205 comes later and matches all that it does, and the last rule that matches wins
```

For sv2, each built-in is read as a policy that includes only it, so the
message is the one a policy of yours would get, with the component and its
own line (`sv2/crates/common/src/components/workspace.sb`, line 17). The
paths are the sample ones of the test (`/Users/sv2-pat-work` for
`__HOME__`, `/Users/sandvault/pat/work` for `__WORKSPACE__`):

```
sv2/default:
sv2/default, line 1, (include "sv2/default"): (allow file-read* (literal "/Users") ... (subpath "/Users/sv2-pat-work")), in sv2/component/workspace, line 17, never applies: (deny file-read* (subpath "/Users")), in sv2/component/basic-read, line 20, comes later and matches all that it does, and the last rule that matches wins. Change the order of the includes; or, to keep it, write on the line above this include: ;; sv2-accept: never-applies
```

What to do with a finding in a built-in profile:

1. Decide which rule is meant to win.
2. Move the rule that should win after the other, or name the same
   operation in both, or narrow the later rule so that it no longer covers
   the earlier one.
3. Add or keep a probe that fails without the rule. For a deny, the probe
   passes only when the sandbox refuses (EPERM), not when file permissions
   do (EACCES).
4. Bump the profile version: `SV_SANDBOX_PROFILE_VERSION` in `sv`,
   `SANDBOX_PROFILE_VERSION` in `sv2/crates/common/src/lib.rs`.

A finding in a built-in profile cannot be accepted. The tests fail on every
one, and on every note too: a built-in overrides nothing.

## Examples

`tests/sv2/policies/examples/policies` has a policy for each kind of finding,
for one that is accepted, for the notes, and for a case the validator
misses. Each says in its header what it shows, and what `sv2 policy check`
must say of it, in lines the suite reads:

```scheme
;; expect: ok                             no error and no note
;; expect: error line 7 never-applies     or does-not-undo
;; expect: note line 15
;; expect: mistake line 9                 the file itself is refused
```

One line for each error and each note. The line is the example's own; for a
rule in another file, that file's reference comes before `line`
(`;; expect: error component/tools line 5 never-applies`).

To check that sv2 says exactly that of every example, from the host (a
session cannot run it: `policy check` loads the profile under
`sandbox-exec`):

```sh
tests/sv2/tests-sv2 policies
```

It runs the `sv2` this checkout builds on a copy of the examples in a
scratch directory, and reads nothing of your own configuration. It is part
of `scripts/tests` and of the SandVault2 job of CI.

To try the examples by hand, with `sv2 policy check`, `policy edit` and
`profile set`:

```sh
scripts/sv2-dev-copy-policies add       # into ~/.config/sandvault2
sv2 policy check try-deny-early
scripts/sv2-dev-copy-policies remove
```

An example that is edited so that a rule moves to another line fails the
suite until its `expect` lines say the new line.

## What it understands

Operations are names to the validator, so it works for any operation, not
only the file ones. Whether a later rule covers an earlier one depends on
their filters, and these are the ones it can compare:

| Filter | Compared by |
|---|---|
| none | A rule with no filter covers everything of its operation |
| `literal`, `subpath`, `prefix` | The path, as text |
| `regex` | The literal text after a leading `^`: `^/dev/r?disk` is known to start with `/dev/` |
| `global-name`, `global-name-prefix` | The name and the prefix |
| `remote`, `local` | Family (`ip` covers `tcp` and `udp`), host and port (`*` covers any) |

A policy of yours may use only these filters, without `regex`, so between
two rules of yours every filter is one it can compare.

Rules inside `(if ...)`, `(when ...)`, `(unless ...)` and `(begin ...)` are
read as if they were always there, in their place among the others. A
modifier such as `(with no-sandbox)` is skipped.

## What it cannot follow

In a built-in profile these are errors, and the test fails. They are not
passes. A policy of yours cannot have them: the policy format refuses them
first.

- `define`, `import`, `let` and any other form that is not `version`,
  `allow`, `deny` or one of the four above. With them the validator cannot
  say which rules the profile has.
- A string outside a filter, as in `(allow file-read* "/x")`.
- An operation written after a filter.
- Text that is not balanced: an unclosed `(` or string.

## Known limits

It misses cases. It does not make them up: where it cannot tell that one
filter covers another, it says nothing.

1. **No command that takes a file.** It reads the two built-in profiles in
   the unit tests and the policies sv2 is given. It does not read an
   installed profile, and a policy a profile already has is read again only
   at the next `policy check`, `policy edit` or `profile set`.
2. **Other filters match only themselves.** `local-name`,
   `xpc-service-name`, `extension`, `vnode-type`, `require-all`,
   `require-any`, `require-not`, and a path given as `(param "X")` are
   covered only by a rule with no filter or by the same filter, letter for
   letter. None is in a policy of yours or in a built-in today.
3. **Patterns are barely read.** A `regex` that does not start with `^`, or
   has a `|` outside every group, is never seen as covered. A `regex` is
   never seen as covering another filter. So an allow of yours on
   `(literal "/dev/rdisk0")` is not reported, though the deny on
   `^/dev/r?disk` in the last part of every profile undoes it.
4. **One rule against one rule.** Two rules that together cover a third are
   not seen.
5. **Paths are text.** `/tmp` and `/private/tmp` are two paths to it. It
   knows nothing of symbolic links or of how the sandbox resolves a path.
6. **Operations are compared by name.** `file-read*` is taken to hold
   every operation whose name starts with `file-read`, and `default` to hold
   all of them. That is not Apple's own list of operations. An operation
   that is misspelt is another name to it.
7. **Conditions are ignored.** A rule inside `(if ...)` is reported as if
   every session had it. The rule for the iOS simulator is the one such
   rule.
8. **It trusts the two facts.** If `sandbox-exec` orders the rules of some
   operation another way, the validator does not know. The rules for the SSH
   ports once behaved unlike the rest (see `last.sb`).
9. **Only rules that do nothing.** It says nothing of an allow that is too
   wide, a deny that is missing, or two rules of the same action where one
   is not needed.
10. **One profile's paths.** `policy check`, `policy edit` and `policy new`
    read a policy with the paths of the default profile, `profile set` with
    those of the profile named. The tests use one set of sample paths. A
    finding that needs other paths is not seen.
11. **A note only for a whole filter.** A rule of yours that cuts a piece
    out of a built-in rule gets no note, so the notes are not a list of
    everything a policy changes.

## Changing the validator

`sv2/crates/common/src/shadow.rs` finds the rules; its tests are in the same
file. The table `PAIRS` there has one case a line (an earlier rule, a later
one, and whether the earlier one is shadowed or stands). Add a line there
for a new filter or a new case before changing `covers`.

`policy::validate` in `sv2/crates/common/src/policy.rs` sorts the findings
into errors and notes and words them; its tests are in `policy/tests.rs`.
It reads the same parts that `policy::render` joins into the profile
(`policy::parts`), so what it reads is what a session gets.

Two tests show that the checks on the built-in profiles can fail:
`shadow::tests::the_deny_of_sv_moved_before_its_allow_is_found` moves the
deny of `sv` back where issue 435 found it, and the tests of
`policy::validate` give it policies with a rule that does nothing.

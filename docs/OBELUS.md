## Errors and obelus

**Obelus** are unique, non-localized markers that are included with error messages to help developers identify the exact file and line where the error originated, so that a screenshot or bug report leads straight to the source of the problem.

Every error and every warning that sv2 or sv2-helper shows a user ends with
its obelus, in brackets, after one space. Usage errors too. Lines that only
inform (`sv2: ...`, `sv2-helper: waiting ...`) have none.

    # Format
    Error: MESSAGE (OBELUS)
    Warning: MESSAGE (OBELUS)

    # Examples
    Error: file not found "/var/foo/bar" (dapper mackerel)
    Error: no profile named 'work'; create it with: sv2 profile add work (tidy flamingo)

The obelus is the last thing in the message, so that it is easy to find and
copy. A message of several lines has it at the end of its first line, because
the last may end with something to copy (`;; sv2-accept: never-applies`).

**In the code the obelus is never part of the message.** An error is an
`sv2_common::Error`, made with its message and its obelus side by side, and
the two are joined in one place only, `Error::shown`, when it is printed:

    Error::new(format!("cannot read {}: {e}", path.display()), Obelus("glum trombone"))

Neither `Error` nor `Obelus` has `Display`, so the compiler refuses to write
one into a `format!`. There is no way to make an `Error` without an obelus,
and `fail`, `error` and `warn` (and the helper's `main` and `warn`) take an
`Error`, so nothing reaches a user without one. Usage errors carry theirs the
same way.

**One obelus per place in the code**, whatever the error that place passes
on: "Permission denied" and "No such file" from the same line share it, and
the operating system's text stays in the message. A function that makes an
error for several callers takes an `Obelus` parameter, so that each caller
has its own.

**A message shows one obelus: the innermost.** An error passed on with more
said around it keeps the obelus of the place that found the problem:

    e.context(|m| format!("{m}; going on without it"))

A wrapper of the operating system's error, which has none, makes an `Error`
of its own with its own obelus.

Each obelus can have a page on the web: `docs/ERRORS.md` lists every one with
its message and its place, made by `scripts/list-obelus`.

An obelus is:

- **Two words**, lowercase ASCII, separated by one space
- **Distinct and unusual**: unlikely to turn up on Google until we create it,
    so searching for it finds only us. Avoid common phrases ("gone fishing",
  "empty mailbox") and anything already in the codebase.
- **Unobjectionable**: nothing rude, crude, or unkind; users will read it
    while already annoyed
- **Funny**, ideally, to take the edge off an error
- **Unique**, with a new obelus for every new call site; never reuse one

Examples: `snarly foo`, `woebegone elephant`, `lofty undertow`.

"Obelus" is both singular and plural (one obelus, many obelus), so a single
 grep for `obelus` finds every mention.

Tests in `sv2/crates/common` check the rest (`obelus_check.rs` and
`every_obelus_is_unique_and_two_lowercase_words`): every obelus is unique and
two lowercase words; no function returns its errors as a `String`; nothing
prints "Error:" or "Warning:" outside the renderers (cli `help.rs`, the
helper's `main.rs`); and no obelus is written into a `format!`.

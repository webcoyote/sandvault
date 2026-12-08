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
copy; a period before it is fine after a sentence, but not after a command,
path or URL the user may copy. In the code it is the last argument of the
`format!`, filled by a final `{}`:

    format!("cannot read {}: {e} {}", path.display(), Obelus("glum trombone"))

One obelus per place in the code (file and line), whatever the error that
place passes on: "Permission denied" and "No such file" from the same line
share it, and the operating system's text stays in the message. A message
that wraps another error that already ends with an obelus gets its own as
well, so it shows two: one for each place. A function that builds messages
for several callers takes an `Obelus` parameter, so that each caller has its
own.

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

Tests check this (`sv2/crates/common`): `every_obelus_is_unique_and_two_lowercase_words`,
`every_obelus_ends_its_message`, and `every_error_and_warning_has_an_obelus`,
which reads the source for the places that make an error or a warning and
lists any without one. They read text, not types, so they are a net and not a
proof: write new messages the way the ones around them are written.

## Errors and obelus

**Obelus** are unique, non-localized markers that are included with error messages to help developers identify the exact file and line where the error originated, so that a screenshot or bug report leads straight to the source of the problem.

When displaying an error to a user, it must include message, optional description, and obelus in brackets:

    # Format
    Error: MESSAGE DESCRIPTION (OBELUS)

    # Example
    Error: file not found "/var/foo/bar" (dapper mackerel)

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

Not every message needs one. Usage errors ("unknown option") and messages that
already name the fix ("an admin must run: sv2 install") explain themselves;
an obelus is for the error whose origin a reader could not otherwise find.

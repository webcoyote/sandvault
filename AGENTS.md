# AGENTS.md

## Review

Before finalizing work ensure it conforms to docs/review-guidelines.md

Before adding or changing an error message read docs/OBELUS.md

## Building

- `scripts/setup` installs Rust, Backlog.md and the other tools. Run it once, or
  when `cargo` or `backlog` is not found.
- `scripts/run ARGS...` builds `sv2` and runs this checkout's `sv2` with ARGS,
  from the current directory. `scripts/build` only builds.
- `scripts/run install` installs the root helper and asks for a password. Run
  it once, and again after the version changes.

## Website

The product site (https://sandvault.codeofhonor.com) lives in `website/`;
read `website/AGENTS.md` before editing it. When a change alters a flag,
behavior, or anything the READMEs document, update the matching page under
`website/site/content/docs/` in the same change.

<!-- BACKLOG.MD GUIDELINES START -->
<!-- backlog.md-instructions-version: 2.0.0 -->
## Backlog.md

This project uses Backlog.md for tasks (plans, acceptance criteria, Q&A), drafts, milestones, docs and project decisions.

- `backlog agent-instructions` — Start here for Backlog work.
- `backlog <command> --help` — Commands and options (record changes via CLI only).
<!-- BACKLOG.MD GUIDELINES END -->

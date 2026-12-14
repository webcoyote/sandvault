# Release

Prepare a new release for sandvault. This command updates the changelog, bumps the version, and creates a PR

## Steps

1. **Determine the new version number**
   - Use `.github/scripts/bump-sv1-version minor` to bump sv's minor version unless the user specifies otherwise (e.g., 1.45.0 → 1.46.0). The release tag is always sv's version
   - If sv2 changed for users since the last release, also run `.github/scripts/bump-sv2-version minor` (e.g., 0.4.0 → 0.5.0); it updates `sv2/Cargo.toml` and `sv2/Cargo.lock`

2. **Create a release branch**
   - Create branch: `git checkout -b release/vX.Y.Z`

3. **Generate release data**
   - Run the data-gathering script, which collects commits, PR metadata, issue metadata, and contributors (PR authors, issue reporters, commit authors) into structured JSON:
     ```bash
     .github/scripts/generate-release-data > /tmp/sv-release-data.json
     ```
   - If the script fails (e.g. `gh` not authenticated), fix the issue and retry

4. **Generate changelog section via AI agent**
   - Pipe a prompt into `sv claude` that instructs it to read the release data and write a polished changelog section. The prompt should include the Changelog Guidelines and Contributor Credits rules from this document:
     ```bash
     sed "s/SV2_VERSION/$(awk -F'"' '/^version = /{print $2; exit}' sv2/Cargo.toml)/" <<'PROMPT' | ./sv claude
     Read the file /tmp/sv-release-data.json — it contains structured release
     data with commits, PR numbers, and contributor information.

     Generate a changelog section following these rules:
     - Only include end-user visible changes (ignore CI, docs, tests, internal refactoring)
     - Categorize into: Added, Changed, Fixed, Removed (omit empty categories)
     - Write clear, user-facing descriptions in present tense — not raw commit messages
     - Link PRs: ([#N](https://github.com/webcoyote/sandvault/pull/N))
     - Credit non-core contributors inline: — thanks @user!
     - Credit bug reporters if different from PR author: — thanks @reporter for the report!
     - Core team (webcoyote) gets no inline credit
     - Add a "### Thanks to N contributors!" section listing all contributors alphabetically, linked to GitHub profiles
     - Use the version and date from the JSON for the heading: ## [X.Y.Z] - YYYY-MM-DD
     - sv and sv2 are separate programs with separate versions. Under the
       heading, put sv's changes under "### sv X.Y.Z" and sv2's under
       "### sv2 A.B.C (pre-release)" (sv2's version is SV2_VERSION), each with
       its own "#### Added" / "#### Changed" / "#### Fixed" / "#### Removed".
       A change to sv2, or to a file only sv2 uses, goes under sv2; omit the
       heading of a program with no changes. "### Thanks to N contributors!"
       comes last, once for the whole release
     - CHANGELOG.md may have a "## [Unreleased]" section, written by hand as
       changes were made. Include each of its entries under the right
       program and category, keeping its wording and adding the PR link;
       do not write a second entry for the same change

     Write the result to /tmp/sv-changelog-section.md — nothing else, no explanation.
     If there are no user-facing changes, write a single line: _No user-facing changes._
     PROMPT
     ```
   - If the output contains `_No user-facing changes._`, ask the user if they still want to release

5. **Patch the changelog**
   - Insert the generated section into `CHANGELOG.md`:
     ```bash
     .github/scripts/patch-changelog /tmp/sv-changelog-section.md
     ```
   - Remove the `## [Unreleased]` section from `CHANGELOG.md` if there is one: its entries are now in the new section (check that each is)
   - Show the user the diff (`git diff CHANGELOG.md`) and ask them to review before proceeding

6. **Commit and push the release branch**
   - Stage: `sv`, `CHANGELOG.md`, and `sv2/Cargo.toml` and `sv2/Cargo.lock` if sv2 was bumped
   - Commit message: `Bump version to X.Y.Z` (add `, sv2 to A.B.C` if sv2 was bumped)
   - Push: `git push -u origin release/vX.Y.Z`

7. **Create a pull request**
   - Create PR: `gh pr create --title "Release vX.Y.Z" --body "...changelog summary..."`
   - Include the changelog entries in the PR body
   - Auto-merge the PR: `gh pr merge --auto --merge`

## Changelog Guidelines

**Include only end-user visible changes:**
- New features users can see or interact with
- Bug fixes users would notice (crashes, UI glitches, incorrect behavior)
- Performance improvements users would feel
- UI/UX changes
- Breaking changes or removed features

**Exclude internal/developer changes:**
- Setup scripts, build scripts, reload scripts
- CI/workflow changes
- Documentation updates (README, CONTRIBUTING, CLAUDE.md)
- Test additions or fixes
- Internal refactoring with no user-visible effect
- Dependency updates (unless they fix a user-facing bug)

**Two programs:** sv and sv2 each get their own heading in a release, with their own version (see the example). Never mix their changes in one list.

**Writing style:**
- Use present tense ("Add feature" not "Added feature")
- Group by category: Added, Changed, Fixed, Removed
- Be concise but descriptive
- Focus on what the user experiences, not how it was implemented
- Link to issues/PRs if relevant

## Contributor Credits

Credit the people who made each release happen. This builds community and encourages contributions.

**Per-entry attribution** — append contributor credit after each changelog bullet:
- For code contributions (PR author): `— thanks @user!`
- For bug reports (issue reporter, if different from PR author): `— thanks @reporter for the report!`
- Core team (`webcoyote`) contributions get no per-entry callout — core work is the baseline

**Summary section** — add a "Thanks to N contributors!" section at the bottom of each release:
```markdown
### Thanks to N contributors!

- [@user1](https://github.com/user1)
- [@user2](https://github.com/user2)
```
- List all contributors alphabetically by GitHub handle (including core team)
- Link each handle to their GitHub profile
- Include everyone: PR authors, issue reporters, anyone whose work is in the release

**GitHub Release body** — after the PR merges, CI tags the version and `.github/workflows/release.yml` creates the GitHub Release automatically, using the version's `CHANGELOG.md` section (including the "Thanks to N contributors!" section) as the body. The workflow fails if the section is missing. To create a release for an existing tag, run the Release workflow manually with the tag as input.

## Example Changelog Entry

```markdown
## [1.46.0] - 2026-12-10

### sv 1.46.0

#### Added
- Add `sv --foo` to do a thing users can see ([#42](https://github.com/webcoyote/sandvault/pull/42)) — thanks @contributor!

#### Fixed
- Fix sessions hanging when the sandbox home is missing ([#38](https://github.com/webcoyote/sandvault/pull/38)) — thanks @fixer!

### sv2 0.5.0 (pre-release)

#### Changed
- Make `sv2 doctor` report a stale helper ([#40](https://github.com/webcoyote/sandvault/pull/40))

### Thanks to 4 contributors!

- [@contributor](https://github.com/contributor)
- [@fixer](https://github.com/fixer)
- [@webcoyote](https://github.com/webcoyote)
- [@reporter](https://github.com/reporter)
```

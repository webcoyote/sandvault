# PR

Open a pull request for the current work against `main`.

**Sandbox:** if `SV_SESSION_ID` or `SV2_HOST_USER` is set, you are in a sandvault session. `git push` and `gh pr create` will fail, and suites needing `sudo`/`sandbox-exec` cannot run. Do every step except pushing and creating the PR; instead print the command for the user (step 5).

## Steps

1. **Check the state**
   - `git status`, `git log --oneline origin/main..HEAD`, `git diff origin/main...HEAD --stat` (there may be no local `main`; in a sandbox check `origin/main` is current with `gh api repos/{owner}/{repo}/branches/main --jq .commit.sha`)
   - Nothing ahead and nothing uncommitted: stop and say so
   - On `main`: `git checkout -b <short-kebab-name>` first
   - PR already exists (`gh pr view --json url,state`): push, update its body if warranted, report the URL

2. **Review**
   - Walk the "Before you commit" checklist in `docs/review-guidelines.md` against the diff; check new or changed error messages against `docs/OBELUS.md`
   - Fix failures or ask the user before going on

3. **Commit**
   - Commit only what belongs to this change; never stage secrets (`.env`, credentials, `.claude/settings.local.json`)
   - Subject: `area: what changes, stated as behavior` (e.g. `tests: wrap script code in main functions`); body says why

4. **Verify**
   - When not running inside a sandbox, run the relevant suites (`scripts/tests-sv1`, `scripts/tests-sv2`, or `scripts/tests` for all) and `shellcheck` on changed shell scripts. On a failure, stop and report.

5. **Push and open the PR**
   - `git push -u origin <branch>`, then:
     ```bash
     gh pr create --base main --head <branch> --title "..." --body-file - <<'EOF'
     ...
     EOF
     ```
   - Title in commit-subject style (reuse the subject for one commit). Body is plain prose like #436, #437, #439: first what was wrong and what changes, from the user's view; bullets only for several distinct changes
   - No auto-merge unless asked
   - In a sandbox: print this as one bash block for the user to run on the host, starting with `cd` to the checkout

6. **Report**: the PR URL (or the bash block) and anything left for the user to decide

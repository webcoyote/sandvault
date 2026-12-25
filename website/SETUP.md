# Setup

One-time manual setup for deploying the site. Day-to-day config lives in
code; the items here need an interactive login or a web UI.

## Architecture note

The site is served at `https://sandvault.codeofhonor.com`, a custom domain
on the Cloudflare Pages project `sandvault`. It must match the `--base-url`
passed in `.github/workflows/website.yml` (at the repository root). `codeofhonor.com`'s DNS is on
Cloudflare, so attaching the domain creates its DNS record.

## 1. Environment variables

Run `scripts/setup` from `website/`, then fill in the values it lists in
`website/.env`. The file lives in `.git/secrets_/website/.env`, where
`git clean` can't delete it and every worktree shares it; `website/.env` is
a link to it. Running setup again adds any new settings from `example.env`.
`website/.envrc` sources it automatically when you `cd` into `website/` (requires `direnv allow`).

| Variable | Purpose |
| --- | --- |
| `CLOUDFLARE_API_TOKEN` | Used by the CI deploy and `scripts/setup-cloudflare-access`. Scopes: *Account → Cloudflare Pages:Edit*, *Account → Access: Apps and Policies:Edit*. |
| `CLOUDFLARE_ACCOUNT_ID` | Cloudflare dashboard sidebar. |
| `CLOUDFLARE_PAGES_PROJECT` | Pages project name (`sandvault`). |
| `ACCESS_ALLOWED_EMAIL` | Email allowed through the Access policy on `*.sandvault.pages.dev`. |

The GitHub Actions deploy needs repository secrets `CLOUDFLARE_API_TOKEN`
and `CLOUDFLARE_ACCOUNT_ID` on the sandvault repo (`scripts/set-gh-secrets`,
run from `website/`; it sets every variable in `.env`).

## 2. Create the Pages project and attach the domain

Create the project once (the CI deploy doesn't create it):

```
npx wrangler pages project create sandvault --production-branch=main
```

Then deploy (tag a release, or run the Website workflow by hand), and in the
dashboard open Workers & Pages → `sandvault` → Custom domains → *Set up a
custom domain*, and enter `sandvault.codeofhonor.com`.

## 3. Lock down `*.sandvault.pages.dev`

Cloudflare Pages also publishes the site at `sandvault.pages.dev` and one
hostname per deployment. To keep a single canonical host, gate those with
Cloudflare Access:

```
scripts/setup-cloudflare-access
```

Idempotent. The custom domain is unaffected.

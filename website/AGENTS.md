# SandVault website

Product site for https://github.com/webcoyote/sandvault (sv and sv2).

## Stack
- **Site**: Zola 0.23 static site generator (Tera 2 templates: components, not macros)
- **Deployment**: GitHub Actions → Cloudflare Pages (project `sandvault`)

## Tools

Run from `website/`: `scripts/build` to build, and `scripts/validate`
(shellcheck + build + htmltest) to check work before notifying user of
success. The site's scripts are linted here, with the repository's
`.shellcheckrc`; the repository's own tests and CI skip `website/`.

## Domain

- Production: https://sandvault.codeofhonor.com, a subdomain of `codeofhonor.com` (DNS on
  Cloudflare). The hostname appears in `site/config.toml`,
  `.github/workflows/website.yml` (repository root), `scripts/build`, `site/static/robots.txt`
  and `site/static/.well-known/security.txt`.

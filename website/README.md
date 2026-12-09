# SandVault website

The product site for [SandVault](https://github.com/webcoyote/sandvault):
run AI coding agents in a sandboxed macOS user account.

## Stack

- **Site**: [Zola](https://www.getzola.org/) 0.23 static site generator (`site/`)
- **Hosting**: Cloudflare Pages, deployed by `.github/workflows/website.yml`
  when a release is tagged (`v*`), so the site matches what users can install.
  Pull requests that touch `website/` build it without deploying.

## Layout

Paths are relative to `website/`.

| Path | What |
| --- | --- |
| `site/content/_index.md` | Landing page copy (front matter; inline Markdown) |
| `site/templates/index.html` | Landing page layout |
| `site/content/docs/sv2/` | sv2 docs (hand-curated from `README-SV2.md`) |
| `site/content/docs/sv/` | sv docs (hand-curated from `README.md`) |
| `site/content/security.md` | Security model and comparison |
| `site/sass/style.scss` | All styles (light + dark) |
| `site/static/site.js` | Theme toggle, tabs, copy buttons, menus |

Docs pages are ordered by `weight` in their front matter. Content is not run
through Tera (`skip_content_templating`), so code samples may contain `{{`.

## Keeping it current

- Feature changes: update the matching page under `site/content/docs/`, and
  the landing page if it mentions the feature, in the same pull request.
- To publish a fix before the next release, run the Website workflow by hand
  (Actions → Website → Run workflow) on the ref to deploy. Running it on
  `main` also publishes docs for any unreleased features.

## Development

Run these from `website/`:

```bash
scripts/run             # local dev server (zola serve)
scripts/build           # build site to site/public/
scripts/validate        # shellcheck + build + htmltest (internal links, anchors, alt text)
scripts/setup           # install local tools
```

See `SETUP.md` for one-time deployment setup.

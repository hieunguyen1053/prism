# Prism website

Astro builds the homepage and guides as static HTML. Pagefind indexes the public articles. Cloudflare Workers Static Assets serves the files at [prism.logitropic.com](https://prism.logitropic.com). The desktop build is independent.

## Work locally

Use Node.js 22.23.5 and npm. The browser tests use Google Chrome. From the repository root, run the following commands.

```sh
cd website
npm ci
npm run dev
```

Edit the Markdown files in [docs](../docs). See the [authoring guide](../docs/development/writing-documentation.md) for availability labels, ordering and URLs. The sidebar includes new files automatically. Set the section name and position for a new folder in `src/navigation.ts`.

## Test the published output

```sh
npm run check
npm run build
npm test
npm run test:browser
npm run preview
```

The preview runs Wrangler locally with the built search index. Production output goes in `.work/website/` at the repository root. The desktop packages stay in `dist/`.

## Deploy

The [website workflow](../.github/workflows/website.yml) checks pull requests and publishes relevant changes to main. The production Worker is `prism-website`. Its custom domain is `prism.logitropic.com` in the `logitropic.com` zone. Before enabling deployment, set two GitHub Actions secrets.

- `CLOUDFLARE_ACCOUNT_ID` identifies the account that owns the zone.
- `CLOUDFLARE_API_TOKEN` is a dedicated deployment token. Follow [Cloudflare’s GitHub Actions setup](https://developers.cloudflare.com/workers/ci-cd/external-cicd/github-actions/) and limit it to the relevant account and zone. Use Workers Scripts edit, Workers Routes edit and Zone read for the domain configuration. Keep tokens out of source control and logs.

To retry a deployment, run **Actions → Website → Run workflow** on main. For an authorized manual deployment, run the checks above on the intended revision, confirm the account with `npx wrangler whoami`, then run `npm run deploy`. Check the root page, a nested guide, search and a missing URL. A missing URL should return HTTP 404.

For the first deployment before the Markdown is on main, set `DOCS_FEEDBACK_ONLY=true` when building and running the static tests. This points each guide to a prefilled GitHub issue. Leave it unset in CI so the regular build links to the source editor.

## Roll back

From the website directory, use `npx wrangler deployments list` to identify the last known good version. Run `npx wrangler rollback <version-id>`, verify the public URLs again and revert or fix the underlying change on main before the next deployment.

## Release updates

Verify the GitHub release tag, signing information, filenames and checksums. Update the homepage, release URL in `src/links.ts`, installation guide, docs overview and release notices. Publish applicable drafts and remove obsolete unreleased notices. Check screenshots for private data and use the native app with an isolated sample project.

---
title: "Write documentation"
description: "Add an English Markdown guide and publish it with the website."
order: 5
status: published
---

## Add a guide

Edit the relevant file in the repository’s `docs/` directory. For a new topic, create a lowercase, hyphenated `.md` file in the appropriate section. For example, `docs/editor/shortcuts.md` becomes `/docs/editor/shortcuts`. Use the following frontmatter.

```yaml
---
title: "Keyboard shortcuts"
description: "Find common commands on macOS, Windows and Linux."
order: 2
status: published
---
```

The template renders the title and description. Start the body with a task or a second-level heading. Order controls the sidebar sequence within the folder. Link to other articles by their public paths. Add screenshots to `website/public/` and give them useful alternative text.

## Mark availability

- `published` covers a released feature.
- `unreleased` publishes the guide with a notice for features on main that are absent from the public release.
- `draft` keeps work in progress out of the website, navigation, search and sitemap. Markdown in a public repository remains public.

For a mixed-version article, label individual sections. Check the menu names against the application. Include an example, the expected result and a recovery step where useful. Update guides in the same PR as a new feature. Keep the README short.

## Preview and verify

Use Node.js 22.23.5 or a compatible newer LTS and npm. Start in the repository root.

```sh
cd website
npm ci
npm run dev
```

The browser tests use an installed Google Chrome. For production routing and full-text search, stop the development server and run the following.

```sh
npm run check
npm run build
npm test
npm run test:browser
npm run preview
```

Check the new URL, keyboard navigation, search results, narrow screens and both themes. The website workflow verifies pull requests and deploys relevant changes on main. See the website maintenance guide in `website/README.md` for Cloudflare setup and rollback.

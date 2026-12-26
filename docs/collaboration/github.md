---
title: "Connect GitHub"
description: "Set up a GitHub client ID, link your account and clone or publish a project."
order: 3
status: published
---

## Sign in

Prism 1.0.0 prompts for a public OAuth client ID. If you do not have one, [register your app](#builds-without-a-client-id) first. Install Git on your PATH for cloning and remote operations. Local editing, compilation and [Project History](/docs/collaboration/project-history) work without a GitHub account.

1. Open **Settings → Integrations → GitHub**. Paste the public **Client ID** into **GitHub OAuth client ID**. Never enter a client secret or access token in that field.
2. Click **Connect GitHub**. Choose **Copy code** and enter the displayed code at [github.com/login/device](https://github.com/login/device).
3. Review the application name and requested access on GitHub. Prism requests `repo` and `read:org` for repository access and organization discovery. If you approve, keep Settings open until your account appears.

Prism saves the token in the system credential store. **Disconnect** removes the local credential and leaves checkouts and remotes in place. If authorization expires, reconnect to obtain a new token.

## Choose a project

- Select **GitHub** in the [project picker](/docs/getting-started/project-picker), search your personal and organization repositories, select one, choose a parent folder and click **Clone and open**. Prism creates a new folder and refuses to overwrite an existing checkout.
- Open [GitHub Sync](/docs/collaboration/github-sync) from **Settings → Integrations** to select files and review changes before sending or receiving them.
- In an uninitialized project or **Advanced Git → Sync** with no remote, choose **Create on GitHub…**. Select an owner, name and visibility. The default is private. Prism creates an empty repository and adds `origin`. Stage, commit and push separately.
- For an existing checkout, Prism reads the configured remote. HTTPS connections to GitHub.com can use the connected account. Other destinations use your Git credentials.

## Builds without a client ID

1. Open [OAuth Apps in GitHub Developer Settings](https://github.com/settings/developers). Register a new OAuth app or open one you control.
2. For a new app, choose a recognizable name and fill in the public homepage and callback URLs following [GitHub’s registration guide](https://docs.github.com/en/apps/oauth-apps/building-oauth-apps/creating-an-oauth-app). Prism uses a device code for sign-in.
3. Select **Enable Device Flow** and save the application. Copy its **Client ID** and [return to Prism](#sign-in). No client secret is needed.
4. If sign-in cannot start, check that you copied the public ID from the same app where you enabled [Device Flow](https://docs.github.com/en/apps/oauth-apps/building-oauth-apps/authorizing-oauth-apps#device-flow).

Maintainers can set `PRISM_GITHUB_CLIENT_ID` at build time, at launch or as a repository variable for the desktop and release workflows. Builds that already have a client ID skip the input field.

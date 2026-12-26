---
title: "Connect GitHub"
description: "Link your GitHub account, import a repository or publish a local manuscript."
order: 3
status: unreleased
---

## Sign in

Open **Settings → Integrations → GitHub** and select **Connect GitHub**. Enter the displayed code on GitHub in your browser, approve access and keep Settings open until your account appears. Prism saves the token in the system credential store. **Disconnect** removes the local credential and leaves your checkouts and remotes in place.

## Choose a project

- Select **GitHub** in the [project picker](/docs/getting-started/project-picker), search your personal and organization repositories, select one, choose a parent folder and click **Clone and open**. Prism creates a new folder and refuses to overwrite an existing checkout.
- Open [GitHub Sync](/docs/collaboration/github-sync) from **Settings → Integrations** to select files and review changes before sending or receiving them.
- In an uninitialized project or **Advanced Git → Sync** with no remote, choose **Create on GitHub…**. Select an owner, name and visibility. The default is private. Prism creates an empty repository and adds `origin`. Stage, commit and push separately.
- For an existing checkout, Prism reads the configured remote. HTTPS connections to GitHub.com can use the connected account. Other destinations use your Git credentials. Install Git on your PATH for cloning and remote operations.

## Builds without a client ID

For builds without a bundled client ID, enter the public client ID of a [GitHub OAuth app with Device Flow enabled](https://docs.github.com/en/apps/oauth-apps/building-oauth-apps/authorizing-oauth-apps#device-flow) in Integrations. Maintainers can set `PRISM_GITHUB_CLIENT_ID` at build time, at launch or as a repository variable for the desktop and release workflows. Use only the public client ID. Prism requests `repo` and `read:org` for private repositories and organization discovery.

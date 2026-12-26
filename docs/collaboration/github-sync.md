---
title: "GitHub Sync"
description: "Review and exchange project changes through the GitHub integration."
order: 8
status: draft
---

## Guided sync

Open **Integrations → GitHub** in the sidebar. To sign in, open **Settings → Integrations → GitHub** and select **Connect GitHub**. Enter the displayed code on GitHub in your browser, approve access and keep Settings open until your account appears. Prism saves the token in the system credential store. **Disconnect** removes the local credential and leaves your checkouts and remotes in place.

- Choose **New Project → Import from GitHub**, search your personal and organization repositories, select one, choose a parent folder and click **Clone and open**. Prism creates a new folder and refuses to overwrite an existing checkout.
- For the first send, choose an owner and repository name. Visibility defaults to **Private**. Review the destination, files and any existing Git history. Deselect files you want to keep local. Add an optional description and check the author details. Prism creates the repository, commits selected changes and sends the reviewed branch only after you confirm.
- For a connected project, **GitHub Sync** checks for updates when you open it. Use **Check for updates** to refresh. Inspect incoming changes before updating, or choose **Review and send changes** to publish local work. Earlier commits on the branch are included even when you deselect a newer edit to the same file. Project History and its labels stay on this device.
- If both sides have changed, use **Review differences** and finish the merge in Git. Resolve staged changes or an unfinished Git operation in **Advanced Git** before using guided sync. If a push fails after a commit, check for updates and retry the pending commit.
- To create an empty repository and manage staging separately, choose **Create on GitHub…** in **Advanced Git**.
- For an existing checkout, Prism reads the configured remote. HTTPS connections to GitHub.com can use the connected account. Other destinations use your Git credentials. Install Git on your PATH for cloning and remote operations.

For builds without a bundled client ID, enter the public client ID of a [GitHub OAuth app with Device Flow enabled](https://docs.github.com/en/apps/oauth-apps/building-oauth-apps/authorizing-oauth-apps#device-flow) in Integrations. Maintainers can set `PRISM_GITHUB_CLIENT_ID` at build time, at launch or as a repository variable for the desktop and release workflows. Use only the public client ID. Prism requests `repo` and `read:org` for private repositories and organization discovery.

## Advanced Git

Choose **Integrations → Advanced Git** in the sidebar, or **Tools → Advanced Git** in the menu bar. Open the root folder of an existing checkout or choose **Initialize Git** to create a local repository on `main`. Opening, saving, compiling and reviewing assistant edits leave Git history alone. Prism uses your project's Git repository and ignores older private history folders.

Open **Advanced Git → Sync** to inspect the current branch, local files and the last fetched commit. Prism uses your configured upstream or the current branch name on the default remote. **Fetch** checks for updates without changing your manuscript. Select a file under **Incoming** or **Outgoing** to preview committed text.

## Review

Make an initial commit, then select a passage and choose **Comment on selection**, or open **Tools → Review → Comments**. Type a comment and press **Enter** to post locally. Select a quotation to jump to it. You can reply, resolve or reopen a discussion. If the passage moved, use **Refresh**. If it was deleted or occurs in several indistinguishable places, select the intended text and choose **Reattach**.

Go to **Tools → Review → Track changes** and compare saved files with a branch, tag, commit or revision such as `HEAD~1`. Choose **Recent** to pick a commit from the history. The review pins that commit until you compare again. Save any unsaved buffers first. Use the arrows or a file name to move between changes.

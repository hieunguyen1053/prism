---
title: "GitHub Sync"
description: "Review the files and branch history to send, or preview an update from GitHub."
order: 8
status: unreleased
---

## Connect your project

Open the project, [connect your GitHub account](/docs/collaboration/github) and choose **Settings → Integrations → GitHub Sync**. Prism saves open edits and checks the project. To work on a repository that already exists on GitHub, clone it from the [project picker](/docs/getting-started/project-picker) first.

## Send a project for the first time

1. Choose an owner and a repository name. Keep **Private** selected to restrict access. A public repository exposes the files and commit history you send.
2. Choose **Review and create**. Check the destination and select the files to include. Click a file to inspect a change. Review any earlier commits listed under **History that will also be sent**.
3. Check the author name and email and add an optional description. Confirm with **Create and send** or **Create public repository and send**. Prism sets up Git if necessary, creates the repository, commits the selected changes and pushes the branch.

Deselecting a file keeps its current edit local. Older copies in outgoing commits still travel with the branch. Check the history for private material before confirming. [Project History](/docs/collaboration/project-history) and its labels stay on this device.

To create an empty repository and stage files yourself, use **Create on GitHub…** in [Advanced Git](/docs/collaboration/git).

## Exchange changes

Choose **Check for updates** to refresh the comparison. Keep the window open until the operation finishes.

- To publish local work, choose **Review and send changes**, check the selection and any outgoing commits, then choose **Send changes**.
- To receive work, choose **Get changes from GitHub**, review the incoming files and select **Update project**. Prism can advance your branch when the histories agree and the working tree is ready.
- If both sides changed, use **Review differences**. Save your local work and reconcile the branches with Git. Finish any pending Git operation or review staged files in [Advanced Git](/docs/collaboration/sync) before trying again.
- If a push fails after Prism records a commit, check for updates. Review the pending commit and retry sending it.

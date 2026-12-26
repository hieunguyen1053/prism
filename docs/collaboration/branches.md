---
title: "Branches and tags"
description: "Prepare a revision on a separate branch and mark a submitted version for future comparison."
order: 4
status: unreleased
---

## Start a revision

1. Open **Advanced Git → Changes**. Save and commit the work you want on the starting branch.
2. Open **Branches**, create a local branch such as `revision-2` and verify the active branch name.
3. Edit a chapter, stage it and commit. Switch back to the original branch when you need the earlier version.

Fetch before creating a tracking branch for a coauthor’s remote branch. Use **Sync → Push…** to publish. Review the upstream and destination before confirming. Only delete a local branch after checking that its commits have been merged.

## Mark a submission

In **History**, right-click the submitted commit and choose **Create tag…**. Give it a name such as `submission-1`. Publish the tag separately from your branch push. Removing a tag in Prism affects only the local tag.

Use the tag as a baseline in [Track changes](/docs/collaboration/reviewing-changes).

---
title: "Discuss a manuscript"
description: "Attach a comment to a selection and share the discussion separately from branch commits."
order: 5
status: unreleased
---

## Comment on a passage

Make an initial commit, then select a passage and choose **Comment on Selection…**, or select **Review → Comments** in the right-hand Tools panel. Type a comment and press **Enter** to post locally. Select a quotation to jump to it. You can reply, resolve or reopen a discussion. If the passage moved, use **Refresh**. If it was deleted or occurs in several indistinguishable places, select the intended text and choose **Reattach**.

## Store and exchange discussions

Prism groups discussions by their original commit in [Git Notes](https://git-scm.com/docs/git-notes) under `refs/notes/prism-comments`. Inspect a note with `git notes --ref=prism-comments show <commit>`. The default Git notes, staging area and manuscript history stay independent.

If this checkout contains local comments from an earlier Prism build, choose **Import earlier comments** to copy missing discussions into Git Notes. This leaves the original comments untouched and does not publish anything.

**Fetch comments** merges discussion events from the configured remote. **Publish comments…** asks before pushing the notes ref. This shares quoted text, Git display names, timestamps, replies and earlier anchors. If another author publishes first, fetch their comments and review the result before publishing again. Branch pushes and pulls leave comments alone.

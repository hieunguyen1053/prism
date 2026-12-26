---
title: "Track manuscript changes"
description: "Compare a saved draft with a known revision and resolve one change at a time."
order: 6
status: unreleased
---

## Choose a baseline

In the right-hand Tools panel, go to **Review → Track changes** and compare saved files with a branch, tag, commit or revision such as `HEAD~1`. Choose **Recent** to pick a commit from the history. The review pins that commit until you compare again. Save any unsaved buffers first. Use the arrows or a file name to move between changes.

## Resolve a difference

**Accept** remembers this exact change locally. **Reject** restores only the selected lines from the baseline. Rejecting an added file requires a separate confirmation to move it to Trash. Refresh after an external edit or a change to HEAD or the index. Neither action stages files or creates commits. Review covers visible UTF-8 manuscript sources up to 4 MiB per file and 64 MiB per comparison.

For example, compare with `submission-1` after revising the methods section. Review rejected lines in **Changes**, compile the paper and stage only the files you intend to commit.

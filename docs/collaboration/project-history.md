---
title: "Project History"
description: "Label, compare, download and restore a project version locally."
order: 0
status: published
---

## Open History

Click the **History** clock above the PDF, or choose **Tools → Version History**. Prism saves open edits and shows a read-only view of the project. It works offline without a Git repository or a GitHub account.

- In **All history**, choose a version on the right and a file on the left. In a narrow window, click the folder icon to open the file list. **Back to editor** returns to the same editing session.
- Choose **⋮ → Label this version** and enter a name such as “Sent to supervisor”. **Labels** lists your milestones. The same menu lets you rename or remove a label and download a ZIP of the recorded files.
- Click the comparison arrows on one version, then select a second version. The file list marks additions, edits and removals. Inspect text changes or compare images and the first pages of PDFs side by side.
- Choose **Restore file** while viewing an older version, or **⋮ → Restore project to this version…**. Check each proposed update, addition and removal before confirming. Prism rechecks the files and saves a safety copy before writing. Use **Undo** in the notification or return to History to find the previous version. Restoring changes files on this device and leaves Git commits, staging and GitHub untouched.

![Project History comparing a labeled draft with the current source and highlighting an added line](/history-compare.webp)

If a file changes after the preview, open History again to review the new state. Save any recovered drafts first. A linked Zotero bibliography must be unlinked before a restore can change it.

## Storage and limits

Control recording and exclusions under **Settings → Files & History → Local History**. For individual autosaves and entries from Git, open [File History](/docs/collaboration/local-history).

Prism records a starting version, then groups nearby edits in fixed five-minute windows. Labels keep their versions beyond the automatic limit. The default is 50 recent project versions, with a minimum of two for recovery. The archive lives in `~/.prism/History/projects` or `$PRISM_HOME/History/projects` and stores one copy of each distinct file per project. Use a separate backup for long-term recovery.

The project archive includes supported manuscript sources, bibliography files, text data, figures and input PDFs. By default, text files are limited to 256 KB and each image or input PDF to 64 MB. Each version accepts up to 10,000 files and 512 MB. Prism skips hidden files, symlinks, build outputs, excluded paths and recognizable credentials. A downloaded ZIP contains only the recorded files in that version. Choose a new filename to avoid overwriting a previous download.

---
title: "Local History and Timeline"
description: "Compare autosaves and restore an earlier version of a file without a commit."
order: 1
status: unreleased
---

## Open Timeline

Right-click a text file in **Files** and choose **Open File History**, or choose **View → Toggle Timeline**. To recover several files together, open [Project History](/docs/collaboration/project-history) above the PDF.

Local History is on by default. Prism keeps the original file on the first changed save, then records changes from autosave, manual saves, assistant edits and reversions, symbol renames and bibliography updates. Simply opening a file or recompiling unchanged sources creates no entries.

## Compare and restore

- Click an entry to compare it with your current file, including unsaved edits. Right-click to open a read-only copy, compare with a previous or selected entry, or rename or delete a local entry. In a Git checkout you can also show or hide commits affecting that file.
- Choose **Timeline → … → Create Local History Entry…** to name a copy of your current text. Prism keeps named entries separate from nearby autosaves.
- To bring back a version, inspect the comparison and choose **Restore…**. Prism checks for changes since the preview. Confirming a restore authorizes safety copies of the file and any distinct unsaved edits, even when automatic recording is off. A small entry limit can temporarily be exceeded to keep both copies.
- Use **Tools → Find Entry to Restore…** to search the current project, including deleted files. Moving a file or folder in Prism moves its history.

## Recording settings

Under **Settings → Files & History → Local History**, choose the size limit, entry count, merge window and excluded paths. By default, Prism tracks files up to 256 KB, keeps 50 entries per file including named copies and groups saves from the same source less than 10 seconds apart. Set the merge window to 0 to keep every changed save. Enter one glob per line, such as `drafts/**` or `*.private.tex`. Disabling recording keeps existing entries.

Per-file copies are plain text in `~/.prism/History` (`$PRISM_HOME/History` for an isolated profile), grouped by the file's absolute path. Prism skips hidden files, linked paths, build outputs, binary files and recognizable credentials. **Delete All Local History…** removes the open project’s file history, project versions and labels. Prism leaves older project-local history folders untouched. Keep a separate backup for long-term recovery.

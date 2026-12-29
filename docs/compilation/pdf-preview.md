---
title: "Live PDF preview"
description: "Build with Tectonic, navigate between source and output and check the most recent successful PDF."
order: 1
status: published
---

## Compile a document

Choose **Recompile** or press **⌘Enter** on macOS or **Ctrl+Enter** on Windows and Linux. Prism compiles with Tectonic and renders the result with MuPDF. Use **Compile as you type** to rebuild after edits. When working offline, a new package may need to be downloaded before a build can succeed.

Use the arrow beside **Recompile** to select [draft mode](/docs/compilation/draft-mode). The shortcut and automatic builds keep that choice until you clear it or close the workspace.

**Unreleased.** In either the docked preview or the separate PDF window, open the arrow beside **Recompile** and choose the current compiler or **Manage packages**. Both open the project's [compiler and package settings](/docs/compilation/offline-compilers). Choose a bundled compiler and main document there. Standard builds stay offline. You can allow downloads for a single build.

## Move between source and PDF

After a full build, place the cursor on a line of prose and choose **View → Show in PDF**. Double-click on the typeset text to navigate back to the source. SyncTeX maps positions to nearby source lines, so a generated heading or complex macro may lead to its invocation.

**Unreleased.** With the PDF in a separate window, **Show in PDF** brings it forward. Double-clicking text returns to the project editor and opens the corresponding source file.

## Move the preview to a separate window

**Unreleased.** Click **Open PDF in Separate Window** beside the history button or choose **View → Open PDF in Separate Window**. The editor expands when the PDF leaves the workspace. Drag the preview to another display or open **Tools → Project Info** or **Tools → Problems and Compilation Log** beside the editor.

- Use **Recompile** in either window. Both use the same compiler, draft setting and source files. If a build fails, select the error banner to review the log in the workspace.
- Choose **View → PDF Preview** to bring the existing window forward. Each project has one live preview. A PDF you open from **Files** stays in its editor tab.
- Select PDF text to copy it or ask a question. **Tools → Capture PDF Region** lets you drag a rectangle to attach an image to the project's chat. Press **Esc** to cancel a capture.
- Close the PDF window or use **View → Dock PDF** to bring it back. The preview keeps your position and zoom mode. Fit modes adjust to the new window size.

Prism remembers the separate window's position and size for each project. If the previous display is disconnected, the preview opens on an available display. You can also search for either window command in the [command palette](/docs/getting-started/workspace#find-a-command).

## Know which PDF you are reading

A failed build leaves the previous successful PDF in place. If the preview looks stale, check the [problems panel](/docs/compilation/diagnostics) and recompile. A draft may show placeholders and cannot be used to check final pagination.

---
title: "Live PDF preview"
description: "Build with Tectonic, navigate between source and output and check the most recent successful PDF."
order: 1
status: published
---

## Compile a document

Choose **Recompile** or press **⌘Enter** on macOS or **Ctrl+Enter** on Windows and Linux. Prism compiles with Tectonic and renders the result with MuPDF. Use **Compile as you type** to rebuild after edits. When working offline, a new package may need to be downloaded before a build can succeed.

Use the arrow beside **Recompile** to select [draft mode](/docs/compilation/draft-mode). The shortcut and automatic builds keep that choice until you clear it or close the workspace.

**Unreleased.** You can now choose a bundled compiler and a main document for each project. Standard builds stay offline. Use the [compiler and package settings](/docs/compilation/offline-compilers) to allow downloads for a single build.

## Move between source and PDF

After a full build, place the cursor on a line of prose and choose **View → Show in PDF**. Double-click on the typeset text to navigate back to the source. SyncTeX maps positions to nearby source lines, so a generated heading or complex macro may lead to its invocation.

## Know which PDF you are reading

A failed build leaves the previous successful PDF in place. If the preview looks stale, check the [problems panel](/docs/compilation/diagnostics) and recompile. A draft may show placeholders and cannot be used to check final pagination.

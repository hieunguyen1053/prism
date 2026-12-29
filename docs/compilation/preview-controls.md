---
title: "Preview options and problem details"
description: "Keep images disabled across builds and inspect a diagnostic in the Problems panel."
order: 5
status: draft
---

## Preview options

Click **▾** next to **Recompile** in the PDF toolbar and select **Skip images (draft mode)**. You can also choose **Tools → Toggle Draft Preview**. Prism immediately previews the document with image placeholders and marks the preview with a **DRAFT** banner. **Recompile**, ⌘Enter (Ctrl+Enter on Windows and Linux), and automatic previews keep using this mode until you uncheck it or close the workspace.

Prism runs the compiler on a temporary snapshot, including unsaved text, and requests placeholders from the [LaTeX graphics packages](https://mirrors.ctan.org/macros/latex/required/graphics/graphics.pdf). Custom drawing commands, per-image overrides and packages that bypass the graphics driver can still render. The compiler may read image dimensions, so missing images can still cause errors. Snapshots include up to 1 GiB of visible project files and skip hidden paths and symbolic links.

Drafts leave the published PDF and SyncTeX files untouched. Uncheck **Skip images (draft mode)** to rebuild with images, source navigation and final diagnostics. Once that build succeeds, choose **File → Export Final PDF…** to copy the result.

## Inspect a message

Edit your document and choose **Tools → Recompile** to build it. Open **Tools → Problems and Compilation Log** for diagnostics. Click a message to jump to its source or the arrow to expand its details. **F8** and **Shift+F8** move through the filtered list. **Info** includes box warnings. Expand **Raw logs** to inspect or copy the compiler output.

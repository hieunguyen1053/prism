---
title: "Draft preview"
description: "Temporarily skip image rendering while editing a large project."
order: 2
status: unreleased
---

## Build a draft

Open the arrow beside **Recompile** and select **Skip images (draft mode)**, or choose **Tools → Toggle Draft Preview**. Prism starts a draft build and marks the resulting preview **DRAFT · Images hidden**.

**Recompile**, **⌘Enter** on macOS, **Ctrl+Enter** on Windows and Linux, and automatic builds all keep the selected mode. A failed or cancelled build can leave the previous PDF visible. Check the menu before retrying.

Prism runs Tectonic on a temporary snapshot, including unsaved text, and requests placeholders from the [LaTeX graphics packages](https://mirrors.ctan.org/macros/latex/required/graphics/graphics.pdf). Custom drawing commands, per-image overrides and packages that bypass the graphics driver can still render. The compiler may read image dimensions, so missing images can still cause errors. Snapshots include up to 1 GiB of visible project files and skip hidden paths and symbolic links.

## Return to a full build

Clear **Skip images (draft mode)** to start a full build. Drafts leave the published PDF and SyncTeX files untouched. Wait for a successful full build before checking image placement, jumping between source and PDF, or [exporting a copy](/docs/compilation/export).

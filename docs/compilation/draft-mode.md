---
title: "Draft preview"
description: "Temporarily skip image rendering while editing a large project."
order: 2
status: unreleased
---

## Build a draft

Choose **Tools → Toggle Draft Preview** or **Draft** in the PDF toolbar. Look for the draft banner. Automatic previews use draft mode for this workspace until you switch it off or select **Recompile** on main.

Prism runs Tectonic on a temporary snapshot, including unsaved text, and requests placeholders from the [LaTeX graphics packages](https://mirrors.ctan.org/macros/latex/required/graphics/graphics.pdf). Custom drawing commands, per-image overrides and packages that bypass the graphics driver can still render. The compiler may read image dimensions, so missing images can still cause errors. Snapshots include up to 1 GiB of visible project files and skip hidden paths and symbolic links.

## Return to a full build

Turn draft mode off, then choose **Recompile**. Drafts leave the published PDF and SyncTeX files untouched. Wait for a successful full build before checking image placement, jumping between source and PDF, or [exporting a copy](/docs/compilation/export).

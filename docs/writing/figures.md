---
title: "Insert a figure"
description: "Preview a project image, choose placement and reference it from the text."
order: 3
status: unreleased
---

## Choose an image

1. Add `\usepackage{graphicx}` to the preamble of the main document.
2. Put the caret in the chapter where the figure belongs and choose **Insert → Figure…**.
3. Select a project image or choose an external file. Review the destination under `figures/` when copying a file into the project.
4. Set width, placement, caption and a unique label. Check the path in the preview and insert.

![Figure picker with width, placement and generated LaTeX](/figure-preview.webp)

## Refer to the figure

With the label `fig:spectrum`, write `Figure~\ref{fig:spectrum}` in the body. In hand-written source, put `\label` after `\caption` so the number belongs to the figure.

If the image is absent, turn off [draft preview](/docs/compilation/draft-mode), check case-sensitive filenames and confirm that the file is inside the project you opened. LaTeX treats placement options as preferences, so a floating figure can move to another page.

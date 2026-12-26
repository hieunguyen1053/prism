---
title: "Export a final PDF"
description: "Produce an up-to-date copy of a manuscript with images and final pagination."
order: 4
status: unreleased
---

## Prepare a clean copy

1. Save all files. If [draft preview](/docs/compilation/draft-mode) is active, clear **Skip images (draft mode)** beside **Recompile** to start a full build. Otherwise choose **Recompile**.
2. Wait for the build to finish and resolve errors.
3. Inspect figures, references and the final page. Check that no draft banner remains.
4. Choose **File → Export Final PDF…** and select a destination. Open the exported file to confirm it contains the latest edit.

## If export is unavailable

Prism needs a successful full build for the current source. Save outstanding edits, wait for compilation to finish and recompile normally. A visible PDF can belong to an earlier successful build.

In Alpha 1, copy the PDF in the project folder after a successful compilation.

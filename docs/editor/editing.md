---
title: "Edit LaTeX source"
description: "Format a passage, comment out lines and work across project files."
order: 1
status: published
---

## Edit a selection

Open a `.tex` file and select the words you want to emphasize. Use **Bold** or **Italic** in the editor. For example, making “incident beam” bold produces `\textbf{incident beam}`. Keep punctuation outside the selection when it should stay in regular type.

On main, choose **Insert → Section** or **Insert → Subsection** for structure and **Edit → Toggle Comment** to temporarily exclude lines. Toggle the same selection again to bring them back.

## Format and save

Use **Edit → Format LaTeX** on main to run the formatter. Review the diff before combining formatting with a substantive edit, especially in a paper with several authors. **Save All** writes changes across open files.

For a long chapter, use [folding](/docs/editor/outline#folding-source) to hide sections without changing what appears in the PDF.

## Check prose

**Unreleased** · Native spelling checks focus on prose. When a word appears inside mathematics, a command or a citation key, inspect the source directly. Use [project search](/docs/editor/search) to check terminology across chapters.

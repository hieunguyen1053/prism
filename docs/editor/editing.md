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

**Unreleased** · Turn on **Settings → Editor → Spell Check → Check spelling**. Right-click an underlined word and choose a suggestion. To restore the original word, use Undo.

Prism checks prose using the system spelling service and skips commands, citation keys and mathematics. It leaves Vietnamese text unchecked if the service or dictionary is missing. See [Vietnamese spelling](/docs/reference/languages#check-vietnamese-spelling) for the role of Babel and chapter files.

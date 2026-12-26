---
title: "Search and navigation"
description: "Find a source file, a phrase across chapters or the definition of a label."
order: 6
status: published
---

## Search the project

Use **⌘F** or **Ctrl+F** to search the current file. Add **Shift** to search the project. Enter a distinctive phrase, such as `refractive index`, then select a match to open its source line. Project search includes unsaved text in open editors.

![Search results grouped by file with a match in each chapter](/project-search.webp)

## Open a file by name

Press **⌘P** or **Ctrl+P** and type part of a filename. For a paper with several files named `intro.tex`, use the path to identify the chapter before confirming.

## Jump to a definition

Place the cursor on a key inside `\ref{eq:snell}` and press **F12**. Prism looks for `\label{eq:snell}`. The same action works for citations with a matching bibliography entry. If several definitions exist, inspect the candidates and fix duplicate keys before [renaming a reference](/docs/research/references).

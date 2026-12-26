---
title: "Search and navigation"
description: "Find a source file, a phrase across chapters or the definition of a label."
order: 6
status: published
---

## Search the project

Use **⌘F** or **Ctrl+F** to search the current file. Add **Shift** to search the project. Enter a distinctive phrase, such as `refractive index`, then select a match to open its source line. Project search includes unsaved text in open editors.

![Search results grouped by file with a match in each chapter](/project-search.webp)

**Unreleased · Prism 1.0.1** — In **Find and Replace**, hover over **Match case** and **Use regular expression** to identify the two switches. A highlighted switch is on. The replace buttons become available when the search finds a match.

## Open a file by name

Press **⌘P** or **Ctrl+P** and type part of a filename. Use **↑** and **↓** to select a result, **Enter** to open it or **Esc** to return to the editor.

## Tell files with the same name apart

**Unreleased · Prism 1.0.1**

Type `intro` and check the folder beside each match. Hover over a row for its full project path. You can also type part of the path, such as `chapters/intro`. Both slash directions work. Searching for `de cuong/intro` finds `Đề cương/intro.tex`.

![Open File shows three files named intro.tex with the copy in chapters selected](/open-file-light.webp)

Clear the field to browse all files. If the selected file is removed or renamed while you search, choose another result with **↑** or **↓** before pressing **Enter**. If the words you remember are inside the file, press **⇧⌘F** or **Ctrl+Shift+F** to switch to project text search.

## Jump to a definition

Place the cursor on a key inside `\ref{eq:snell}` and press **F12**. Prism looks for `\label{eq:snell}`. The same action works for citations with a matching bibliography entry. If several definitions exist, inspect the candidates and fix duplicate keys before [renaming a reference](/docs/research/references).

---
title: "LaTeX autocomplete"
description: "Complete a command, environment or macro while editing source."
order: 3
status: unreleased
---

## Complete a command

In a TeX file, start typing `\sec`. When the list appears, highlight `\section` and press **Enter** to accept it. Use **Escape** to keep typing without choosing a suggestion.

Type inside `\begin{` to look up environments or `\usepackage{` to look up packages. Check that the package you need is actually loaded in your preamble.

## Complete a citation

Type `\cite{` and enter part of a reference key. **Ctrl+Space** reopens the list inside the citation. Press **Tab** or **Enter** to insert the highlighted key. See [citation search](/docs/research/citations#complete-a-citation-while-typing) for more commands and search modes.

## Use a project command

Define a macro in the preamble and type its prefix in the document body.

```latex
\newcommand{\refractiveindex}{n}
```

Start with `\refr` and look for your definition. If a command is missing, check the spelling and make sure the file containing the definition is inside the open project. For a whole block with editable fields, use [snippets](/docs/editor/snippets).

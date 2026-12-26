---
title: "LaTeX snippets"
description: "Expand a short trigger into a figure or equation and move through its fields."
order: 4
status: unreleased
---

## Expand a block

On a line of its own, type `fig`, `eq`, or `align` and press **Tab** to expand a figure, equation, or aligned equation block. Use **Tab** and **Shift+Tab** to move between fields and **Escape** to finish. The figure snippet uses `graphicx` and the alignment snippet uses `amsmath`. Add those packages to your preamble when needed.

## Try an aligned equation

1. Put `\usepackage{amsmath}` before `\begin{document}`.
2. Type `align` on a blank line in the document body and press **Tab**.
3. Fill the body with the following lines. Keep the environment that Prism inserted.

```latex
a &= b + c \\
  &= d
```

Press **Escape** and recompile. The ampersands align the equals signs. If Tab inserts whitespace, check for other text on the trigger line.

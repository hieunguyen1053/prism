---
title: "Citations and BibTeX"
description: "Find an existing reference, cite it in your paper and check the bibliography for missing keys."
order: 1
status: published
---

## Add a first reference

Create `references.bib` in the project root. Paste this example entry.

```bibtex
@book{newton1704,
  author = {Newton, Isaac},
  title = {Opticks},
  publisher = {Sam. Smith and Benj. Walford},
  year = {1704}
}
```

Add `\usepackage{natbib}` before `\begin{document}` in a standard article. Put these lines before `\end{document}` and recompile. If a template already configures a bibliography, follow its existing style instead.

```latex
Newton studied light and colour \cite{newton1704}.
\bibliographystyle{plainnat}
\bibliography{references}
```

## Find a reference

Press **⇧⌘C** or **Ctrl+Shift+C**. Search by key, author, title or year. Use the arrow keys and **Enter** to select an entry. Check the inserted citation and rebuild.

![A reference search with a matching BibTeX key, author, year and source file](/reference-search.webp)

## Check citation health

In Alpha 1, open **Project Info**. On main, choose **Tools → Citation Health**. Inspect missing, duplicate and unused keys. Select a finding to visit its source, fix it and check the results again. An unused reference may still belong in a shared bibliography.

![Citation Health in a project without unresolved keys](/citation-health.webp)

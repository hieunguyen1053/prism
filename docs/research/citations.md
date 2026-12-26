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

## Complete a citation while typing

**Unreleased** · Type `\cite{` in a TeX file. Use **↑** and **↓** to highlight a result, then press **Enter** or **Tab**, or click the result. Press **Esc** to dismiss the list and **Ctrl+Space** to reopen it inside the braces. In `\citep[see]{first, new}`, selecting `newton1704` for `new` preserves the first key and the optional argument.

Under **Settings → Integrations → Zotero → Reference search**, **Simple** matches local keys. The default **Advanced** mode also matches authors, titles and years in project bibliographies. Both work without an account. To include external results, [choose Zotero libraries for this project](/docs/research/zotero#cite-individual-items).

## Check citation health

In Alpha 1, open **Project Info**. On main, choose **Tools → Citation Health**. Inspect missing, duplicate and unused keys. Select a finding to visit its source, fix it and check the results again. An unused reference may still belong in a shared bibliography.

![Citation Health in a project without unresolved keys](/citation-health.webp)

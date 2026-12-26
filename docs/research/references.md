---
title: "Cross-references and DOI import"
description: "Link equations and figures, rename a key consistently and add a record from its DOI."
order: 2
status: published
---

## Link to an object

Give each object a unique label. For example, put `\label{sec:results}` after `\section{Results}`. Type `\ref{` in the text and look for the matching heading. Hover over a cross-reference or citation to inspect the target. Press **F12** to visit its definition.

## Rename a key

Place the caret on a label or citation key and press **F2**. Enter the new key, inspect the affected files and apply the rename. Check every changed chapter. Use **Edit → Revert Last Rename…** on main if you need to reverse the operation.

## Import from a DOI

**Unreleased** · With your project open, choose **Insert → Import from DOI…**. Paste a DOI or a doi.org link and choose **Look up**. The lookup sends the identifier to the registry.

Check the resulting title, names, year and BibTeX key. Resolve key conflicts, choose an editable bibliography and select **Add to bibliography**. Then [cite the entry](/docs/research/citations#find-a-reference). If the registry cannot resolve the DOI, check for trailing punctuation or add the record manually.

DOI import skips [linked Zotero files](/docs/research/zotero#link-a-whole-library). To edit a linked file directly, choose **Unlink** first.

---
title: "Compiler diagnostics"
description: "Find the first actionable error, jump to the source and verify a fix."
order: 3
status: unreleased
---

## Read a report

1. Choose **Tools → Problems and Compilation Log** after a build.
2. Filter by **Errors** first. Choose a message with a location to open the affected source.
3. Use **F8** and **Shift+F8** to move between findings. Open **Raw log** for surrounding compiler output.
4. Fix the first cause and recompile. One missing brace can produce many later errors.

## Try a small repair

If you see `Undefined control sequence` after typing `\sectoin{Results}`, replace it with `\section{Results}`. If the spelling is correct, check the package or macro definition in your preamble.

| Message | What to check |
| --- | --- |
| File not found | Project root, relative path, spelling and case |
| Undefined reference | Matching label or BibTeX key, including the prefix |
| Overfull box | Long URLs, unbreakable text or a table wider than the column |

Some warnings still allow a PDF to be generated. Inspect the affected page before export. For missing or duplicate citations, open [Citation Health](/docs/research/citations#check-citation-health).

## Missing Vietnamese characters

**Unreleased** · Tectonic can produce a PDF even when a font cannot display a letter or combining mark. Select the warning over the new PDF to see the character, font and input line when available. Review the [Vietnamese example and repair steps](/docs/reference/languages#fix-a-missing-character) before exporting.

---
title: "Compiler diagnostics"
description: "Find the first actionable error, jump to the source and verify a fix."
order: 3
status: published
---

## Read a report

1. Choose **Tools → Problems and Compilation Log** after a build.
2. Start with **Errors**. Choose a message with a location to jump to the source. Use the arrow next to the message to expand its context.
3. Use **F8** and **Shift+F8** to move through the filtered list. Check **Warnings** and **Info** for other findings, including box warnings under **Info**. Select **All logs** to see the full list again.
4. Fix the first cause and recompile. One missing brace can produce many later errors.

**Unreleased.** If a package is missing, open **Manage packages** beside **Recompile** to review the missing names and [allow one download attempt](/docs/compilation/offline-compilers). Fix a missing local image or chapter in the project folder.

Expand **Raw logs** to inspect the compiler output. Use **Copy raw logs** to copy it. Remove local paths and private text before sharing logs with others.

Each problem has an icon for its severity. To share a report with known local paths shortened, [review the debug log](/docs/reference/troubleshooting#review-the-debug-log) first.

## Look up a LaTeX error offline

**Unreleased.** Expand a recognized problem to read an explanation and compare a short example with a possible fix. Choose **Learn more** to open the matching article in Prism. The examples illustrate a pattern. They leave your source unchanged.

Choose **Help → LaTeX Error Reference** to look up an error without compiling. You can also search the command palette for `LaTeX Error Reference`. Paste a compiler message, type a command such as `\section`, or search for a term in your interface language. Use **↑** and **↓** to browse results and **Esc** to return to your work.

![LaTeX Error Reference showing how to fix a misspelled section command](/error-reference.webp)

The built-in reference works offline without an AI account. If a message has no match, try a shorter phrase, check **Raw logs** for an earlier error and inspect the line before the reported location. When a build log is available, use **Problems and Compilation Log** in the reference to return to the report.

## Try a small repair

If you see `Undefined control sequence` after typing `\sectoin{Results}`, replace it with `\section{Results}`. If the spelling is correct, check the package or macro definition in your preamble.

| Message | What to check |
| --- | --- |
| File not found | Project root, relative path, spelling and case |
| Undefined reference | Matching label or BibTeX key, including the prefix |
| Overfull box | Long URLs, unbreakable text or a table wider than the column |

Some warnings still allow a PDF to be generated. Inspect the affected page before export. For missing or duplicate citations, open [Citation Health](/docs/research/citations#check-citation-health).

## Missing Vietnamese characters

Tectonic can produce a PDF even when a font cannot display a letter or combining mark. Select the warning over the new PDF to see the character, font and input line when available. Review the [Vietnamese example and repair steps](/docs/reference/languages#fix-a-missing-character) before exporting.

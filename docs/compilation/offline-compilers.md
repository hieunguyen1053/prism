---
title: "Choose a compiler and work offline"
description: "Set a project's main file, select a bundled LaTeX engine and approve missing packages for a single build."
order: 5
status: unreleased
---

## Choose the engine for your project

Open the project, then choose **Settings → Compilation & PDF → Compilation**. You can also click the arrow beside **Recompile** and choose the current compiler. Prism saves these choices locally for this project.

| Compiler | When to choose it |
| --- | --- |
| **Tectonic (XeTeX)** | Start here for Prism templates, Unicode text and documents using XeTeX commands. This is the default. |
| **pdfLaTeX (ReTeX)** | Try this for a document written for pdfLaTeX, including projects that use pdfTeX primitives. |
| **LuaLaTeX (ReTeX)** | Try this for a project that uses LuaLaTeX or embeds Lua code. |

Prism includes all three modes. You can build without installing a TeX distribution or configuring a command path. ReTeX emulates the pdfLaTeX and LuaLaTeX engines. Package coverage, fonts and pagination can differ from a particular TeX Live or Overleaf release. Check a full build before submitting a manuscript.

For the **Research Poster** and **Minimal CV** templates, choose Tectonic or LuaLaTeX because both templates use `fontspec`. Use either of these compilers for the [Vietnamese templates](/docs/reference/languages) as well. If pdfLaTeX reports an unsupported Unicode character, switching compilers can preserve your text and accents.

These modes produce PDFs. The classic LaTeX workflow that produces DVI is unavailable. Shell escape and external programs are disabled, so a project that needs an external conversion step may require pre-generated assets.

## Keep one main document

Set **Main document** to a project file such as `paper.tex`. The preview and the manuscript word count in **Tools → Project Info** follow `paper.tex` and its included chapters, even when you edit a separate draft. If you move or delete the main file, select its new path or switch back to **Automatic**.

With **Automatic**, Prism checks the active source for a root directive near the top of the file. For example, add the following line to `chapters/results.tex` to point to the parent document.

```tex
% !TeX root = ../paper.tex
```

Without a directive, Prism considers a standalone active document and then searches the project for a suitable main file.

## Prepare a project for offline use

1. Choose the compiler and turn off [draft mode](/docs/compilation/draft-mode). Click **Recompile**. Prism tries bundled packages, fonts, project files and previously cached resources first.
2. If a package is missing, choose **Manage packages** in the error message or the menu beside **Recompile**. Check the main file and missing resource names. For example, a document containing `\usepackage{cancel}` may need `cancel.sty`.
3. Choose **Download and recompile** to allow network access for this build. The compiler may retrieve an index, fonts and other dependencies along with the named package. The cache remains on this computer. If the source changed since the failed build, Prism checks it offline again. A later build needs fresh approval for additional downloads.
4. Turn on **Strict offline mode** and recompile. Check the PDF, images and citations. Repeat this check after changing compiler since Tectonic and ReTeX use separate resources.
5. To check [source and PDF navigation](/docs/compilation/pdf-preview), place the cursor in a paragraph and choose **View → Show in PDF**. Double-click the text in the preview to return to the source. All three compilers produce SyncTeX data during a full build.

A first ReTeX build can take longer while Prism unpacks its bundled files and prepares the format. A missing chapter, image, private class or bibliography may need to be restored from the original project. Check the [compilation log](/docs/compilation/diagnostics) for the first error. A failed build leaves the last successful PDF on disk.

Strict offline mode controls package downloads for the current project. Formula previews, [submission checks](/docs/compilation/academic-publishing) and builds requested by assistants or MCP clients always run offline. Other features such as account connections and update checks have [separate settings](/docs/reference/privacy).

---
title: "Frequently asked questions"
description: "Quick answers about accounts, offline work, existing projects and release differences."
order: 4
status: published
---

## Do I need an AI subscription?

No. Editing, compiling and previewing a document work independently of the assistant. If you connect a provider, its plan limits or API charges apply.

## Can I open an existing LaTeX project?

Yes. Open the folder containing the main source and its chapters. Keep the bibliography and images in the expected relative locations.

## Do I need a separate TeX installation?

Prism packages Tectonic for compilation. Projects that depend on a particular external tool or engine may need adjustments. Try a full build while online so any missing resources can be downloaded before offline work.

**Unreleased.** Prism also includes pdfLaTeX and LuaLaTeX compatibility through ReTeX. [Choose a compiler](/docs/compilation/offline-compilers) and approve any extra packages for one build. Classic DVI output is unavailable.

## Does saving publish my paper?

Saving updates local files. A Git commit records a local revision. Pushing it or confirming a GitHub Sync sends commits to the remote repository. Chat and connected tools can transmit project context. See [privacy and data sharing](/docs/reference/privacy).

## Why is a command missing?

Check whether the guide is marked **Unreleased**. Use the [release notes](https://github.com/hieunguyen1053/prism/releases) to identify your version, or [build main](/docs/development/build-from-source) to try development features.

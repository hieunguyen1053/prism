---
title: "Your first PDF"
description: "Create a small paper, preview a numbered equation and locate the resulting PDF."
order: 2
status: published
---

## Create a project

On **Home**, choose [Blank Document](/docs/getting-started/project-picker), enter a project name and select **Create Project**. Open `main.tex` in **Files**. If you started with a template, replace the sample source in this new project with the following example.

```latex
\documentclass{article}
\title{The Geometry of Light}
\author{Mira Chen}
\date{}

\begin{document}
\maketitle
\section{Refraction}
A ray changes direction when it enters glass.
\begin{equation}
  n_1 \sin \theta_1 = n_2 \sin \theta_2
  \label{eq:snell}
\end{equation}
Equation~\ref{eq:snell} relates the two angles.
\end{document}
```

## Compile and check the result

1. Choose **Recompile** in the preview toolbar. A first build may need a network connection to retrieve TeX resources.
2. Look for the title, a numbered section and equation (1) in the PDF pane. The last sentence should refer to equation 1.
3. Change the title, save and recompile. The resulting `main.pdf` is in your project folder.

**Unreleased.** The example uses bundled resources and builds offline. Other documents may require [approval for additional packages](/docs/compilation/offline-compilers).

If you still see the previous title, check [compiler diagnostics](/docs/compilation/diagnostics). Prism keeps the last successful PDF visible after a build fails.

## Add another chapter

Create `dispersion.tex` in the same folder with the following two lines.

```latex
\section{Dispersion}
The refractive index varies with wavelength.
```

Insert `\input{dispersion}` before `\end{document}` in `main.tex`. Recompile and look for a second section. Use the [outline](/docs/editor/outline) to move between them.

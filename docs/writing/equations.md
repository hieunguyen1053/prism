---
title: "Equations and symbols"
description: "Insert inline or displayed mathematics and keep equation labels usable across chapters."
order: 1
status: unreleased
---

## Preview a formula

Use inline math for a short expression within a sentence. Use display math for a separate line.

1. Place the cursor in a TeX file and choose **Insert → Inline Equation…** or **Display Equation…**.
2. Type the expression, such as `n_1 \sin \theta_1 = n_2 \sin \theta_2`. Check the rendered preview.
3. Insert the formula. To revise one, open the equation editor on an existing expression, edit the body and choose **Update**.

![Equation editor previewing a change to a displayed formula](/equation-display.webp)

## Number an equation

For a numbered equation, keep a unique label inside its environment. The following works directly in LaTeX source, including the alpha.

```latex
\begin{equation}
  n(\lambda) = A + \frac{B}{\lambda^2}
  \label{eq:dispersion}
\end{equation}
See Equation~\ref{eq:dispersion}.
```

## Find a symbol

Open **Insert → Math Symbols…** with **⇧⌘L** or **Ctrl+Shift+L**. Search by name or command, check the package requirement and select a symbol. Compile the full document to verify its appearance with the project’s fonts and packages.

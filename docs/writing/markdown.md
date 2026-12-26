---
title: "Markdown notes"
description: "Preview a research note and turn a selected passage into LaTeX without changing the original."
order: 4
status: unreleased
---

## Preview notes

Open a `.md` file in the project. Choose **View → Toggle Markdown Preview**. Check headings, emphasis and list structure next to your source.

```markdown
## Observations

- Red light bends less than violet light.
- Repeat the measurement with a **second prism**.
```

## Move a passage into a chapter

First open the destination TeX file and position the caret where the passage should go. Return to the note, select the relevant text and choose **Tools → Convert Markdown to LaTeX…** or **To LaTeX…** in the note. Check the destination and LaTeX preview before inserting. The Markdown file stays unchanged.

Open the destination and recompile. Review characters such as `%`, `&` and `_`, and make sure the heading level fits the surrounding chapter.

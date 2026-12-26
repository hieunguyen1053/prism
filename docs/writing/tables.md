---
title: "Tables and spreadsheets"
description: "Generate a table from a grid, paste spreadsheet cells or update an existing tabular environment."
order: 2
status: unreleased
---

## Create a table

In a `.tex` file, choose **Insert → Table…** at the cursor or right-click where you want the table and choose **Insert table…**. Fill in the grid, review the LaTeX preview, then click **Insert**. If you right-click inside a selection, the table replaces the selected text.

![Table grid with column alignment, caption, label and a LaTeX preview](/table-grid.webp)

Use the column controls to align text on the left and numbers on the right. A percent sign or ampersand in a cell has a special meaning in TeX. Check the generated escapes before inserting.

## Paste a spreadsheet

1. Copy a rectangular selection of cells from a spreadsheet.
2. Choose **Insert → Paste Spreadsheet…** in your TeX source.
3. Check the first and last rows in the preview. Adjust cells and column alignment, then insert.

Check the compiled width. For long headings, shorten the text or edit the column definitions in LaTeX.

## Edit a table

Place the cursor in an existing `tabular` block and choose **Insert → Edit Table…**. Update a cell and check the preview. Review the surrounding caption and label in the source after applying. For custom column types or macros the grid cannot parse, edit the source directly.

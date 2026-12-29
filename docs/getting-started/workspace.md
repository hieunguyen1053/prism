---
title: "The workspace"
description: "Open an existing project and find the editor, PDF preview and tools."
order: 3
status: published
---

## Open the project root

For multi-file documents, use **Open Folder** on the directory containing the main document and its chapters. Opening a single file in a new workspace sets its parent directory as the project boundary. You can ask the assistant to work across chapters while a single chapter is open, or narrow the request to a file or selected text.

## Move between panes

- **Files** contains the project tree. Open a source file to edit it in a tab.
- **Outline** follows the structure of the manuscript. Select a heading to jump to that part of the source.
- **Tools** opens project information, diagnostics and version controls in the right pane. Return to the PDF to see the typeset document.
- **Chats** lists conversations. You can leave the composer unused throughout a writing session.

Use the clock above the PDF for [Project History](/docs/collaboration/project-history). Open the **Review** tab in the Tools panel for comments and tracked changes, or choose **Tools → Advanced Git** in the menu bar to work with commits and branches.

**Unreleased.** Move [the live PDF to a separate window](/docs/compilation/pdf-preview#move-the-preview-to-a-separate-window) to give the editor more room or keep Tools open while you read the PDF.

## Recognize the active document

The highlighted row in **Files** follows the active tab. If two tabs share a name, their labels include the project paths. Switching files scrolls the selected tab into view. A blue dot beside a filename in the tree and tab marks an unsaved edit. Hover over the name to check the path. Save the file and the dot disappears.

When you create or rename a file, enter a name with at least one visible character to enable confirmation. Before deleting a file or restoring an older version, check the name in the confirmation dialog. Press **Esc** to cancel.

Choose **Open Full Chat** to expand the current conversation. Selecting the active chat again keeps the unsent draft and its attachments.

## Find a command

On macOS, Prism uses the system menu bar. On Windows and Linux, the menu bar appears at the top of each Prism window. Press **F10** on Windows or Linux to open it. Use **←** and **→** to switch menus, **↑** and **↓** to choose a command, **Enter** to run it and **Esc** to return to your work.

Use **File → Open File…** (⌘O or Ctrl+O) or **File → Open Folder…** (⇧⌘O or Ctrl+Shift+O). Select text in a LaTeX editor to apply **Insert → Bold** or **Insert → Italic**. To search for workspace commands, use **View → Command Palette…** (⇧⌘P or Ctrl+Shift+P). Settings are under **Prism** on macOS and **File** on Windows and Linux.

## Check manuscript length

Open **Tools → Project Info** to see the word count. The released summary covers eligible text files across the project, including unlinked drafts and LaTeX commands.

**Unreleased.** The new **Manuscript** section estimates the words in your main document and its included chapters. It follows `\input`, `\include` and `\import` in document order. Open buffers count as you type, even before saving. If the wrong file appears above the total, open your main file or add a root comment such as `% !TeX root = ../main.tex` near the top of the active chapter.

![Project Info with a 100-word limit, counts for three sections and statistics for the compiled manuscript](/tools.webp)

1. Start with the body text, including the abstract. Use **Word count settings** (the gear) to include headings, captions or footnotes.
2. Enter a manuscript limit, an abstract limit or both, then choose **Confirm**. Leave either field blank to remove that limit. Prism saves the choices locally for this project. The count changes color at 90% and shows how many words exceed the limit.
3. In **Words by section**, expand a heading to see its subsections. Each parent includes its children. Select a row to jump to the heading, including in another file.
4. Check **Document statistics** for figures, tables, inline math, equations and the separate word categories. Run a successful full build to refresh the page count.

Prism reads the LaTeX source locally. It skips comments, math, commands, labels, citations, code blocks and bibliography entries. Reusing a chapter twice counts its text twice. Generated text and custom macros can make the estimate differ from a publisher's count. If you see **Partial count**, check the listed files for missing includes, cycles or incomplete LaTeX.

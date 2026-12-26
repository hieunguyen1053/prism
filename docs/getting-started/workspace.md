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

![Project Info alongside the active LaTeX source](/tools.webp)

## Recognize the active document

**Unreleased · Prism 1.0.1**

The highlighted row in **Files** follows the active tab. If two tabs share a name, their labels include the project paths. Switching files scrolls the selected tab into view. A blue dot beside a filename in the tree and tab marks an unsaved edit. Hover over the name to check the path. Save the file and the dot disappears.

When you create or rename a file, enter a name with at least one visible character to enable confirmation. Before deleting a file or restoring an older version, check the name in the confirmation dialog. Press **Esc** to cancel.

Choose **Open Full Chat** to expand the current conversation. Selecting the active chat again keeps the unsent draft and its attachments.

## Find a command

On macOS, Prism uses the system menu bar. On Windows and Linux, the menu bar appears at the top of each Prism window. Press **F10** on Windows or Linux to open it. Use **←** and **→** to switch menus, **↑** and **↓** to choose a command, **Enter** to run it and **Esc** to return to your work.

Use **File → Open File…** (⌘O or Ctrl+O) or **File → Open Folder…** (⇧⌘O or Ctrl+Shift+O). Select text in a LaTeX editor to apply **Insert → Bold** or **Insert → Italic**. To search for workspace commands, use **View → Command Palette…** (⇧⌘P or Ctrl+Shift+P). Settings are under **Prism** on macOS and **File** on Windows and Linux.

## Check manuscript length

Open **Tools → Project Info** to see the project summary. Its eight cards count words, words in text, words in headings, words outside text, headings, figures, inline math and displayed math. Prism includes eligible text files across the project, even if the main document does not include them. Open files use the current editor contents. The total includes LaTeX command names and excludes comments.

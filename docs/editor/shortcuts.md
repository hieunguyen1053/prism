---
title: "Keyboard shortcuts"
description: "Find common commands on macOS, Windows and Linux and switch editing modes."
order: 2
status: published
---

## Workspace commands

These shortcuts use the default keybindings.

| Action | macOS | Windows / Linux |
| --- | --- | --- |
| Open file | ⌘O | Ctrl+O |
| Open folder | ⇧⌘O | Ctrl+Shift+O |
| Open file by name | ⌘P | Ctrl+P |
| Command palette | ⇧⌘P | Ctrl+Shift+P |
| Save all | ⌘S | Ctrl+S |
| Find in file | ⌘F | Ctrl+F |
| Project search | ⇧⌘F | Ctrl+Shift+F |
| Toggle comment | ⌘/ | Ctrl+/ |
| Format LaTeX | ⇧⌘I | Ctrl+Shift+I |
| Find reference | ⇧⌘C | Ctrl+Shift+C |
| Reopen suggestions inside a citation | Ctrl+Space | Ctrl+Space |
| Math symbols | ⇧⌘L | Ctrl+Shift+L |
| Go to definition | F12 | F12 |
| Rename symbol | F2 | F2 |
| Recompile | ⌘Enter | Ctrl+Enter |
| Next / previous problem | F8 / ⇧F8 | F8 / Shift+F8 |
| Settings | ⌘, | Ctrl+, |

**Unreleased.** In a [separate PDF window](/docs/compilation/pdf-preview#move-the-preview-to-a-separate-window), the same Recompile shortcut works. Press **⌘W** or **Ctrl+W** there to dock the preview. Use the command palette to find **Open PDF in Separate Window**, **Dock PDF**, **Project Info** or **LaTeX Error Reference**.

## Chat and Settings

Type `/` at the start of a chat message to find [commands and skills](/docs/assistant/research-tools#choose-a-command-or-skill). Type `@` to search project files. Use the arrow keys to select an item and **Enter** or **Tab** to choose it.

Inside [Settings](/docs/reference/find-settings), press **⌘F** or **Ctrl+F** to search. Press **Esc** to clear your search and return to the previous position. The [project picker](/docs/getting-started/project-picker#keyboard-shortcuts) also supports keyboard search and preview navigation.

## Vim and Emacs

Pick **Default**, **Vim** or **Emacs** under **Settings → Editor → Keybindings**. The choice is saved and applies only to source editors. Chat, search fields and system shortcuts keep their normal behavior.

| Mode | Supported keys |
| --- | --- |
| Vim normal | `h j k l` move, `w b` move by word, `0 $` go to line boundaries, `gg G` jump to the first or last line. Use `x` to delete a character, `dd` to delete a line, `yy` to copy a line, `p` to put it below and `u` to undo. |
| Vim insert | Enter with `i a I A` or open a new line with `o O`. Press Escape to return to normal mode. |
| Emacs | Ctrl+B/F move by character, Ctrl+P/N move by line and Ctrl+A/E move to the line boundaries. Ctrl+D deletes forward. Ctrl+K kills the selection or the rest of the line and Ctrl+Y yanks the last kill. |

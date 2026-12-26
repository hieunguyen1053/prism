---
title: "Keyboard shortcuts"
description: "Find common commands on macOS, Windows and Linux and switch editing modes."
order: 2
status: published
---

## Workspace commands

These are the default shortcuts on **main**. Some commands and menu entries are unreleased.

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
| Reopen suggestions inside a citation (Unreleased) | Ctrl+Space | Ctrl+Space |
| Math symbols | ⇧⌘L | Ctrl+Shift+L |
| Go to definition | F12 | F12 |
| Rename symbol | F2 | F2 |
| Recompile | ⌘Enter | Ctrl+Enter |
| Next / previous problem | F8 / ⇧F8 | F8 / Shift+F8 |
| Settings | ⌘, | Ctrl+, |

## Vim and Emacs

Pick **Default**, **Vim** or **Emacs** under **Settings → Editor → Keybindings**. The choice is saved and applies only to source editors. Chat, search fields and system shortcuts keep their normal behavior.

| Mode | Supported keys |
| --- | --- |
| Vim normal | `h j k l` move, `w b` move by word, `0 $` go to line boundaries, `gg G` jump to the first or last line. Use `x` to delete a character, `dd` to delete a line, `yy` to copy a line, `p` to put it below and `u` to undo. |
| Vim insert | Enter with `i a I A` or open a new line with `o O`. Press Escape to return to normal mode. |
| Emacs | Ctrl+B/F move by character, Ctrl+P/N move by line and Ctrl+A/E move to the line boundaries. Ctrl+D deletes forward. Ctrl+K kills the selection or the rest of the line and Ctrl+Y yanks the last kill. |

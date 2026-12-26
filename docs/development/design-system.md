---
title: "Design system"
description: "Choose colors, controls and interaction states for Prism in light and dark themes."
order: 7
status: unreleased
---

## Choose a color by purpose

Change a shared color in `assets/palette.json`. Prism embeds both themes in the desktop executable. Use `Palette` in `src/ui.rs` for native UI. Its `apply` method supplies these colors to GPUI controls. The website reads the same file when it builds the static pages.

For example, use `p.input_border` in Rust and `--input-border` in CSS to draw the edge of a field.

| Role and purpose | Light | Dark |
| --- | --- | --- |
| `app` for the page or window | `#ffffff` | `#181818` |
| `text` for body text and titles | `#1a1c1f` | `#f0f1f3` |
| `secondary` for supporting text | `#4b515a` | `#c3c8d0` |
| `muted` for paths, dates and hints | `#585f69` | `#abb3c0` |
| `accent` for links and selected text | `#1654b3` | `#93beff` |
| `selected` for selection backgrounds | `#e6efff` | `#263a57` |
| `focus` for keyboard focus | `#2766c9` | `#80b5ff` |
| `input-border` for fields at rest | `#7d8691` | `#828994` |
| `btn` for primary buttons | `#0d0d0d` | `#ffffff` |
| `btn-text` for primary button labels | `#ffffff` | `#0d0d0d` |
| `success` for completed actions | `#13663e` | `#83dfaf` |
| `success-bg` for success notices | `#e2f5eb` | `#193b30` |
| `warning` for items to review | `#884b05` | `#ffcf7e` |
| `warning-bg` for warning notices | `#fff2d4` | `#493517` |
| `danger` for errors and destructive actions | `#ad2431` | `#ffa1a5` |
| `danger-bg` for error notices | `#fde9eb` | `#48272e` |

Use `hover` for the pointer and `active` for a press. A persistent selection keeps its highlight when the pointer moves. Pair `success`, `warning` and `danger` with the matching background and an icon or explicit label. For example, a destructive confirmation shows a warning icon, the target path and a verb such as **Delete**.

![Dark Open File dialog with a blue highlight, return key symbol, folder names and keyboard instructions](/open-file-dark.webp)

## Build a control

Use Geist for the interface and Geist Mono for source, commands and logs. Default interface text is 14 px with a 20 px line height. Keep supporting text readable on the surface where it appears.

| Task | Shared component | Layout |
| --- | --- | --- |
| Confirm an action | `primary_button` | 36 px high, filled |
| Cancel or take a secondary action | `secondary_button` | 36 px high, outlined |
| Delete, overwrite or grant full access | `danger_button` | 36 px high, danger color |
| Show an icon action | `icon_btn` | 32 px square by default, with a localized tooltip |
| Enter a name or search | `field`, `search_field` | 36 px high, 8 px corner radius |
| Navigate search results | `result_list`, `result_row` | Selection exposed to assistive technology, 8 px row radius |
| Mark unsaved work | `unsaved_dot` | 7 px dot plus an accessible description |

Use the compact 30 px height for dense controls and the 18 px radius for dialog cards. Keep the footer visible at 800 × 600. Let long translations wrap. For truncated paths, expose the full value in a tooltip and accessible name.

## Verify a change

1. Run `scripts/prism test --locked`. The palette tests in `src/ui/tests.rs` measure composited colors. The targets are at least 4.5 to 1 for ordinary text and 3 to 1 for focus and input boundaries.
2. Run the [native GUI exercise](/docs/development/gui-exercises) in `design` mode. Inspect both themes and the compact Vietnamese layout. Use a project with duplicate filenames to check that the selected result, open tab and confirmation identify the same file.
3. Test **↑**, **↓**, **Enter** and **Esc**. A disabled action must also reject its keyboard shortcut. Closing a search should return focus to the control that opened it.
4. For a shared palette change, run the [website checks](/docs/development/writing-documentation#preview-and-verify). Check focus, link contrast and the selected page at narrow and wide widths.

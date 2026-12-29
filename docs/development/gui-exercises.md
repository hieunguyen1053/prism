---
title: "Native GUI exercises"
description: "Check a workspace change against temporary projects and local service fixtures on macOS."
order: 6
status: published
---

## Run the app with a temporary profile

From the repository root on macOS, [prepare the build tools](/docs/development/build-from-source) and run the full exercise.

```sh
scripts/prism build --locked --features visual-tests
scripts/test-gui.sh target/debug/prism
```

The full exercise opens a template, edits and compiles the paper, checks the draft menu, exercises editor tools and returns to the project picker. The runner creates a temporary home and a local server for the session.

## Check one workflow

Append the mode you need, for example `scripts/test-gui.sh target/debug/prism versions`.

| Mode | What it checks |
| --- | --- |
| `design` | File search, keyboard focus, light and dark themes, compact dialogs, chat drafts and temporary permissions |
| `updates` | Release notice, dismissal, manual checks, draft protection, download cancellation and web search citations with local fixtures |
| `versions` | Project snapshots, labels, comparison, narrow layouts, restore and undo |
| `integrations` | Settings search and navigation, connection details and a GitHub Sync review with a fixture account |
| `git` | Advanced Git, staging, branches, comments, tracked changes and a temporary local remote |
| `timeline` | File saves, unsaved safety copies, recovery of deleted files and Git history |
| `problems` | Filters, source navigation, expandable explanations, offline error search and raw logs |
| `manuscript` | Project word limits, section navigation, the separate PDF window, SyncTeX, draft builds and recovery after an error |
| `publishing` | Offline arXiv and journal ZIPs, file selection, PDF preview, explicit confirmation after failure and project changes (unreleased) |
| `skills` | File mentions, slash commands, custom skills and research workflows |
| `chat` | Chat activity, approvals, stop controls and skills with a local model fixture |
| `zotero` | Inline citations, library selection, linked references and assistant import approval |
| `language` | Switching languages, restarting with the saved preference and checking Vietnamese PDF output |
| `outline` | Navigation, folding, filters and scrolling through 10,000 items |
| `mcp` | Project access, client setup and permissions |
| `menu` | Native macOS menus and shortcuts |
| `menu-bar` | The in-window menu bar used on Windows and Linux |

To exercise the separate PDF window with the in-window menu bar, run `PRISM_TEST_MENU_BAR=1 scripts/test-gui.sh target/debug/prism manuscript`.

## Inspect a run

Prefix the command with `PRISM_KEEP_SHOTS=1` to keep screenshots after a successful run. The runner prints its directory under `.work/visual-temp`. Copy any screenshots you need before running disk maintenance. Review them for private data before sharing.

---
title: "Additional GUI exercises"
description: "Exercise project history, GitHub Sync, Outline, Timeline and Problems in an isolated profile."
order: 6
status: draft
---

## Run on macOS

On macOS, run `scripts/prism build --locked --features visual-tests` followed by `scripts/test-gui.sh target/debug/prism chat` to test the native chat with a temporary project and local model fixture.

Run `scripts/test-gui.sh target/debug/prism versions` for project history, labels, comparison, the narrow layout and restore with undo. Run `scripts/test-gui.sh target/debug/prism integrations` for GitHub Sync with an isolated account fixture.

Run `scripts/test-gui.sh target/debug/prism git` to exercise the sidebar shortcut, **Tools → Advanced Git**, staging, commits, tags, restore, comments and sync with a temporary local remote. The GitHub setup tests use sample account data.

Run `scripts/test-gui.sh target/debug/prism outline` to check Outline navigation, folding, filters, both themes and scrolling through 10,000 entries.

Run `scripts/test-gui.sh target/debug/prism timeline` to test autosaves, local comparisons, unsaved backups, recovery of deleted files and the combined Git timeline in an isolated profile.

Run `scripts/test-gui.sh target/debug/prism problems` to check diagnostic navigation, expandable details, filters, raw logs and both themes at different panel widths.

Use `scripts/test-gui.sh target/debug/prism menu` to check the macOS menus and `scripts/test-gui.sh target/debug/prism menu-bar` to exercise the Windows and Linux menu component on the same Mac.

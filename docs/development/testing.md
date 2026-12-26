---
title: "Testing and releases"
description: "Run desktop checks, exercise native workflows and understand the release pipeline."
order: 3
status: published
---

## Check a change

Start with the [build prerequisites](/docs/development/build-from-source). From the repository root, run the wrapper for your platform.

```sh
scripts/prism check --locked
scripts/prism test --locked
```

```powershell
.\scripts\prism.ps1 check --locked
.\scripts\prism.ps1 test --locked
```

## Exercise the native UI

On macOS, run `scripts/prism build --locked --features visual-tests` followed by `scripts/test-gui.sh target/debug/prism chat` to test the native chat with a temporary project and local model fixture.

Run `scripts/test-gui.sh target/debug/prism git` to exercise the Settings sidebar button, search, integration details, **Tools → Version**, staging, commits, tags, restore, comments and sync with a temporary local remote. The GitHub setup tests use sample account data.

Run `scripts/test-gui.sh target/debug/prism outline` to check Outline navigation, folding, filters, both themes and scrolling through 10,000 entries.

Run `scripts/test-gui.sh target/debug/prism timeline` to test autosaves, local comparisons, unsaved backups, recovery of deleted files and the combined Git timeline in an isolated profile.

Use `scripts/test-gui.sh target/debug/prism menu` to check the macOS menus and `scripts/test-gui.sh target/debug/prism menu-bar` to exercise the Windows and Linux menu component on the same Mac.

Use the modes supported by the current checkout’s `scripts/test-gui.sh`. Check both themes when changing a visual component. For a compilation change, include a failing document and verify that the last successful PDF survives.

## Check interface translations

Keep each UI label in the 19 JSON files under `locales/`. Use a stable key and keep menu actions, project identifiers, LaTeX commands and saved preference values independent of their translated labels.

Run `scripts/prism test --locked i18n::tests` to check catalog coverage, parameters, plural rules and command names. Use `scripts/test-gui.sh target/debug/prism language` to test the editor, PDF preview and saved language in the native app.

## Test citation search

**Unreleased** · On macOS, run `scripts/test-gui.sh target/debug/prism zotero` after the visual test build. The exercise uses a temporary project and local fixtures for Zotero and the AI provider. It checks offline completion, group selection, linked library refresh and approval of an assistant import in Full access.

For an optional live check, run `scripts/prism test --locked --features visual-tests -- live_public_zotero --ignored`. This contacts a public Zotero library and needs no account or API key.

## Disk maintenance

Use `scripts/disk-maintenance.sh status` to check usage and `scripts/disk-maintenance.sh dry-run` to preview cleanup. Run `scripts/disk-maintenance.sh auto` after each stage. Defer cleanup during builds. Verify that a recorded process has exited before removing a stale lock. Preserve `dist/` and never clean other projects or global caches.

## Continuous integration

GitHub Actions checks the macOS, Windows, and Linux build configurations. Push a version tag that matches the version in `Cargo.toml` (for example, `v1.0.0`) to build all three packages and publish them with checksums as a GitHub Release.

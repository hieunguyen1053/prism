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

On macOS, build with `scripts/prism build --locked --features visual-tests` and run `scripts/test-gui.sh target/debug/prism` for the full exercise. Check both themes when changing a visual component. For a compilation change, include a failing document and verify that the last successful PDF survives.

Use [native GUI exercises](/docs/development/gui-exercises) to test a single workflow. For example, `scripts/test-gui.sh target/debug/prism integrations` opens Settings and reviews GitHub Sync with a fixture account.

## Check interface translations

Keep each UI label in the 19 JSON files under `locales/`. Use a stable key and keep menu actions, project identifiers, LaTeX commands and saved preference values independent of their translated labels.

Run `scripts/prism test --locked i18n::tests` to check catalog coverage, parameters, plural rules and command names. Use `scripts/test-gui.sh target/debug/prism language` to switch languages in an open project, test Vietnamese input and PDF output, then restart with the saved language.

## Check the compiler worker (unreleased)

Run `scripts/prism bootstrap` first. The bootstrap builds the worker and prepares the Tectonic seed from repository fixtures. ReTeX embeds its own TeX Live data. The first bootstrap needs network access.

```sh
scripts/prism test --locked --manifest-path crates/prism-compiler/Cargo.toml
scripts/prism test --locked compiler::
scripts/tex-cache.sh --offline
```

The worker tests run with an isolated cache and an empty tool search path. The desktop tests also check main-file selection, per-project preferences, diagnostics, SyncTeX and preservation of the last successful PDF. The packaged app's `--self-check` compiles a document with all three modes.

## Check the project picker and templates

The full macOS exercise covers Home, recent projects, template search, preview and project creation. Each entry in `src/project/templates.rs` pairs the editable files in `assets/templates/<id>/` with a preview in `assets/templates/<id>.pdf`. Record the source, credits and adaptations in both `main.tex` and `licenses/Templates.txt`. Keep test documents in `tests/fixtures/`.

On macOS or Linux, run `scripts/tex-cache.sh --previews` to rebuild the gallery PDFs from source. Run `scripts/tex-cache.sh --offline` to verify that the templates compile with the local TeX cache.

## Test citation search

On macOS, run `scripts/test-gui.sh target/debug/prism zotero` after the visual test build. The exercise uses a temporary project and local fixtures for Zotero and the AI provider. It checks offline completion, group selection, linked library refresh and approval of an assistant import in Full access.

For an optional live check, run `scripts/prism test --locked --features visual-tests -- live_public_zotero --ignored`. This contacts a public Zotero library and needs no account or API key.

## Test assistant tools and updates

The worker tests use a loopback provider. They cover zero-based starts, a 40-round turn, native Responses search with stateless replay, Chat Completions search, citations and provider errors. They need no model credentials.

When changing the ChatGPT request, compare the hosted tool with the [Codex web search specification](https://github.com/openai/codex/blob/c38deaad741577294d6fc4769532ec6c3d07dc79/codex-rs/core/src/tools/hosted_spec.rs) and the [OpenAI web search guide](https://developers.openai.com/api/docs/guides/tools-web-search/). Keep the hosted tool alongside the local function namespace. Only local function calls should produce a function result from Prism.

Run `scripts/prism test --locked updates::` for release filtering, checksum validation and platform tests. The optional `scripts/prism test --locked public_package_integrity -- --ignored` downloads the current public installer to temporary storage and checks its bytes without running it.

On Apple Silicon, run `scripts/prism package` and `scripts/installer-macos.sh` once, then `scripts/prism test --locked stage_and_swap_packaged_dmg -- --ignored`. The test mounts the local DMG read-only, verifies the staged bundle, runs its offline self-check with a temporary profile and swaps a disposable app in `.work/`.

## Disk maintenance

Use `scripts/disk-maintenance.sh status` to check usage and `scripts/disk-maintenance.sh dry-run` to preview cleanup. Run `scripts/disk-maintenance.sh auto` after each stage. Defer cleanup during builds. Verify that a recorded process has exited before removing a stale lock. The runner marks active GUI sessions so maintenance can keep the temporary project and TeX cache until the exercise finishes. Preserve `dist/` and never clean other projects or global caches.

## Continuous integration

GitHub Actions checks all three desktop targets on pull requests and pushes to main. It keeps the portable archives as CI artifacts. The same jobs build and test the native installers from those packages.

| Platform | Installer step after packaging | Verification |
| --- | --- | --- |
| Apple Silicon | `scripts/installer-macos.sh` with macOS disk image tools | Mount the DMG, copy the app, verify its signature and run offline self-checks. |
| Windows x64 | `.\scripts\installer-windows.ps1` with PowerShell 7, NSIS and Python 3 | A disposable CI runner stages an update, checks that staging leaves the installed app alone, installs twice, runs self-checks and tests removal with a temporary profile. |
| Ubuntu 24.04 amd64 | `scripts/installer-linux.sh` with Python 3, dpkg-dev and desktop-file-utils | Verify the extracted DEB. CI also installs, reinstalls and removes the package. |

## Publish a stable release

1. Check the package version in `Cargo.toml` and the macOS build number in `packaging/Info.plist`. Add English notes under `packaging/releases/<version>.md` and confirm the signing details in `scripts/release-assets.sh`.
2. Wait for the desktop checks on the release changes. Push the matching tag, such as `v1.0.2`, at the reviewed commit. The release workflow builds all three installers and compares their hashes with the values from each runner.
3. GitHub Actions creates a draft, downloads its assets and verifies `SHA256SUMS.txt` before publishing. If verification fails, inspect the draft and workflow logs before retrying. The workflow will not overwrite a published release.
4. Verify the public installers and checksums before publishing website changes. Update the download links, screenshots and [guide availability](/docs/development/writing-documentation#mark-availability) together.

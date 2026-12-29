---
title: "Troubleshooting"
description: "Diagnose a stale preview, missing references or a failed connection before filing a report."
order: 3
status: published
---

## Prism will not open after download

The installers are unsigned. [Verify your download](/docs/getting-started/installation#verify-the-download), then follow the steps for [macOS Gatekeeper](/docs/getting-started/installation#macos), [Windows SmartScreen](/docs/getting-started/installation#windows) or [Ubuntu](/docs/getting-started/installation#ubuntu). Stop if your system reports malware or a damaged file.

## The PDF did not change

Check that you opened the folder containing the main document. Save the edited file, confirm it is included in the main source and choose **Recompile**. Look for a build error. The last good PDF remains visible after a failure. On released versions, check network access and retry if a package is missing.

**Unreleased.** Check the compiler and main document in [Compilation & PDF](/docs/compilation/offline-compilers). Use **Manage packages** to review missing dependencies. If downloads are disabled, check **Strict offline mode**.

## Images or references are missing

Leave draft mode and check the path and filename case. Inspect the first error in the [compiler output](/docs/compilation/diagnostics). For question marks in place of references, compare the exact citation key or label with its definition, then recompile.

## The assistant cannot connect

Confirm the provider, endpoint, protocol and selected model in [Integrations](/docs/assistant/providers). Try a short request without attachments. If that succeeds, add one source at a time. For a session-only credential, check whether your operating system credential store is available.

## Report a reproducible problem

If you suspect a security vulnerability, [report it privately on GitHub](https://github.com/hieunguyen1053/prism/security/advisories/new).

Try the same steps in [a minimal project](/docs/getting-started/first-project). Include the Prism version, OS, actions, expected result and first relevant error in a [GitHub issue](https://github.com/hieunguyen1053/prism/issues/new). Replace private manuscript text with a small example.

## Review the debug log



Choose **Help → Debug Information…** and review the preview. Prism replaces matching project and home directory paths with `<project>` and `~`. **Copy Log** copies the preview. Paste it into a local editor and remove any remaining sensitive text, filenames, credentials or other paths before sharing.

The separate **Copy raw logs** action in [Problems and Compilation Log](/docs/compilation/diagnostics) preserves the original compiler output.

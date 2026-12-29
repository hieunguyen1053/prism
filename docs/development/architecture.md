---
title: "Architecture"
description: "Find the native UI, typesetting pipeline, project storage and assistant code."
order: 2
status: published
---

## From an edit to a page

Prism is a Rust application. GPUI renders the picker and workspace. The workspace maintains open documents, selections and panel state. A build runs Tectonic against the manuscript, collects diagnostics and publishes successful output. MuPDF renders PDF pages. SyncTeX connects typeset locations to source lines.

## Embedded compilers (unreleased)

The desktop process sends a single JSON request to a bundled Rust worker over standard input. `crates/compiler-protocol` defines the message. `crates/prism-compiler` links Tectonic and ReTeX as libraries. Its separate Cargo workspace lets GPUI and Tectonic use different native fontconfig bindings.

Each worker receives a private output directory, project paths, a cache location and permission for this build only. Ordinary builds use the local Tectonic bundle or ReTeX with downloads disabled. The parent streams logs, enforces cancellation and timeouts, and checks the source revision before publishing a full build. Drafts use temporary source copies. Formula previews always use Tectonic offline.

During bootstrap, `scripts/tex-cache.py` runs the tracked fixtures and gallery templates through Tectonic. It copies selected classes, packages and fonts into a TeX directory tree for ReTeX. The tree includes the font map from the locked `retex-data` archive plus entries for the gallery's extra Type 1 fonts. The compiler uses this tree as its private `TEXMFHOME`. Resources downloaded while working on a project stay in the local cache, outside the distribution seed.

## Find the code

| Area | Starting point |
| --- | --- |
| Startup, windows and menus | `src/main.rs` and `src/menus.rs` |
| Theme and shared controls | `src/ui.rs` and the [design system](/docs/development/design-system) |
| Project files and workspace | `src/project.rs` and `src/workspace/` |
| LaTeX analysis and compilation | `src/latex.rs` and `src/compiler.rs` |
| Local application data | `src/storage.rs` |
| Agent loop and conversation context | `src/agent.rs` and `src/conversation/` |
| Version control | `src/vcs/` |
| Local client sessions | `src/mcp/` |

## Runtime boundaries

Keep UI, business logic, document readers and tool execution in Rust. Python is used for development tasks outside the app. The website has its own build and dependencies. Never bundle a Python runtime, Node.js, Electron or a webview in Prism.

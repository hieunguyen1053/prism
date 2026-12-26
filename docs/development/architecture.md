---
title: "Architecture"
description: "Find the native UI, typesetting pipeline, project storage and assistant code."
order: 2
status: published
---

## From an edit to a page

Prism is a Rust application. GPUI renders the picker and workspace. The workspace maintains open documents, selections and panel state. A build runs Tectonic against the manuscript, collects diagnostics and publishes successful output. MuPDF renders PDF pages. SyncTeX connects typeset locations to source lines.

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

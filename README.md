# Prism

**A native LaTeX writing environment with an integrated AI assistant and live PDF preview.**

[![Desktop CI](https://github.com/hieunguyen1053/prism/actions/workflows/desktop.yml/badge.svg?branch=main)](https://github.com/hieunguyen1053/prism/actions/workflows/desktop.yml)
[![Release workflow](https://github.com/hieunguyen1053/prism/actions/workflows/release.yml/badge.svg)](https://github.com/hieunguyen1053/prism/actions/workflows/release.yml)
[![License: AGPL-3.0-only](https://img.shields.io/badge/License-AGPL--3.0--only-blue.svg)](LICENSE)
[![Sponsor](https://img.shields.io/badge/Sponsor-GitHub%20Sponsors-ea4aaa?logo=githubsponsors)](https://github.com/sponsors/hieunguyen1053)

Prism brings LaTeX editing, compilation, PDF review, project history, and AI-assisted writing into one desktop application. The interface and application logic are written in Rust with GPUI. Prism uses Tectonic to compile documents, MuPDF to render PDFs, and SQLite for local application data. It does not bundle Electron, Node.js, or an embedded web browser.

## Features

- **Write and compile in one workspace.** Start from a project template or open an existing folder. Prism saves edits as you work, can compile automatically, and keeps the most recent successful PDF available when a new compile fails.
- **Review changes with context.** Compare local snapshots, label versions, and restore a previous state. Assistant edits are presented for review before you keep or undo them.
- **Work with research material.** Read PDFs, images, Office and OpenDocument files, RTF, EPUB, and CSV. PDF page images can be included in assistant requests when the selected model supports image input.
- **Choose how to connect an assistant.** Sign in with an eligible ChatGPT plan or use an OpenAI-compatible API with Responses or Chat Completions. Prism also supports Zotero integrations.
- **Keep projects on your machine.** Project files, application settings, and local history stay on disk. When you use the assistant, the context you choose to share is sent to the configured provider.
- **Use a native desktop app.** Prism targets Apple Silicon Macs, Windows 11 x64, and Ubuntu 24.04 LTS x86_64.

## Download

The release workflow publishes versioned builds to the [Releases page](https://github.com/hieunguyen1053/prism/releases). Each release contains these platform packages and SHA-256 checksums:

| Platform | Package | Run |
| --- | --- | --- |
| macOS, Apple Silicon | `Prism-macOS-arm64.zip` | Open `Prism.app` |
| Windows 11, x64 | `Prism-Windows-x64.zip` | Extract and run `Prism-Windows-x64/Prism.exe` |
| Ubuntu 24.04, x86_64 | `Prism-Linux-x86_64.tar.gz` | Extract and run `Prism-Linux-x86_64/prism` |

The macOS build is ad hoc signed and is not notarized. Linux needs a Wayland or X11 desktop session and a compatible Vulkan or OpenGL graphics driver. Bubblewrap (`bwrap`) is needed for the assistant's optional Bash tool on Linux; the Windows build does not expose Bash.

## Getting started

1. Create a project from a template or open a folder containing a LaTeX project.
2. Open **Settings → Integrations** to connect an assistant or configure an API endpoint.
3. Edit your document and use **Recompile** to build it. Open **Tools → Log** for compiler diagnostics.
4. Use `@` in the assistant composer to attach project files. Review proposed edits before applying them.

The assistant supports project-aware reading, editing, search, document conversion, compilation, and PDF export. You can request specific PDF pages to control the amount of document context shared with a provider.

## Privacy and security

- API keys and account tokens are stored in the operating system credential store: Keychain on macOS, Credential Manager on Windows, and Secret Service on Linux. If the store is unavailable, a newly entered credential is kept in memory for the current session only.
- Project files and revision history remain local. The selected assistant provider receives the conversation and any project context you include in a request.
- Assistant edits can be reviewed and reverted in Prism. The optional Bash tool asks for approval for each command and runs in a read-only project sandbox on macOS and Linux.
- Local project history can retain content that has since been removed from a document. Review `.prism/history.git` before sharing a project.

## Build from source

### Supported development environments

| Platform | Requirements |
| --- | --- |
| macOS | Apple Silicon, Xcode with Metal tools, Rust stable, and `uv` |
| Windows | Windows 11 x64, Rust stable for MSVC, Visual Studio Build Tools with **Desktop development with C++**, LLVM/Clang with `libclang.dll`, and Developer PowerShell for Visual Studio |
| Linux | Ubuntu 24.04 x86_64, Rust stable, C/C++ build tools, CMake, and the GPUI system libraries below |

Install Linux build dependencies:

```sh
sudo apt update
sudo apt install build-essential cmake pkg-config libfontconfig-dev \
  libwayland-dev libxkbcommon-dev libxcb1-dev libxkbcommon-x11-dev libvulkan1
```

Install `bubblewrap` as well if you want to use the assistant's Bash tool. Linux builds enable both GPUI's Wayland and X11 backends.

Use the repository wrappers so build files and temporary data stay under `target` and `.work`:

```sh
# macOS and Linux
scripts/prism bootstrap
scripts/prism check --locked
scripts/prism run --locked
```

```powershell
# Windows, from Developer PowerShell for Visual Studio
.\scripts\prism.ps1 bootstrap
.\scripts\prism.ps1 check --locked
.\scripts\prism.ps1 run --locked
```

For a release package, run `scripts/prism package` on macOS or Linux, or `.\scripts\prism.ps1 package` on Windows. The package scripts verify the app and archive before placing output in `dist`.

## Continuous integration and releases

GitHub Actions checks the macOS, Windows, and Linux build configurations. Push a version tag that matches the version in `Cargo.toml` (for example, `v1.0.0`) to build all three packages and publish them with checksums as a GitHub Release.

## Contributing

Bug reports, focused pull requests, and reproducible build reports are welcome. Open an [issue](https://github.com/hieunguyen1053/prism/issues) before starting a large change so its scope can be discussed. Keep the desktop app native: application UI, business logic, document readers, and assistant tool execution belong in Rust and GPUI.

## Sponsorship

Prism is maintained as an open-source project. Sponsorship helps fund cross-platform CI, release maintenance, and ongoing development. If Prism is useful to you or your organization, you can [sponsor the maintainer on GitHub](https://github.com/sponsors/hieunguyen1053).

## License and acknowledgements

Prism is licensed under [AGPL-3.0-only](LICENSE). Third-party dependency notices and bundled resource licenses are included in `resources/licenses` in release packages and listed in [`licenses/`](licenses/).

Prism's initial codebase builds on Lumen at commit `4f69a8a`. The project also uses GPUI, MuPDF, Tectonic, tex-fmt, and other open-source software; see the bundled notices for the full dependency list.

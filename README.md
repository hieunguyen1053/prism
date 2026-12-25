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
- **Keep projects on your machine.** Project files, application settings, and local history stay on disk. Chat sends the conversation and relevant project context to your configured provider.
- **Use a native desktop app.** Prism targets Apple Silicon Macs, Windows 11 x64, and Ubuntu 24.04 LTS x86_64.

See the [Prism roadmap](ROADMAP.md) to follow planned features and join the discussion on GitHub.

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

For multi-file documents, use **Open Folder** on the directory containing the main document and its chapters. Opening a single file in a new workspace sets its parent directory as the project boundary. You can ask the assistant to work across chapters while a single chapter is open, or narrow the request to a file or selected text.

### Editor keybindings

Pick **Default**, **Vim** or **Emacs** under **Settings → Editor → Keybindings**. The choice is saved and applies only to source editors. Chat, search fields and system shortcuts keep their normal behavior.

| Mode | Supported keys |
| --- | --- |
| Vim normal | `h j k l` move, `w b` move by word, `0 $` go to line boundaries, `gg G` jump to the first or last line. Use `x` to delete a character, `dd` to delete a line, `yy` to copy a line, `p` to put it below and `u` to undo. |
| Vim insert | Enter with `i a I A` or open a new line with `o O`. Press Escape to return to normal mode. |
| Emacs | Ctrl+B/F move by character, Ctrl+P/N move by line and Ctrl+A/E move to the line boundaries. Ctrl+D deletes forward. Ctrl+K kills the selection or the rest of the line and Ctrl+Y yanks the last kill. |

Prism refreshes a compact project map for each chat turn. It helps the assistant locate the main document, follow LaTeX includes and bibliography links, and find relevant sections. Large projects may have a partial map. The assistant can search the project and read specific sources or PDF pages as needed.

### LaTeX snippets

On a line of its own, type `fig`, `eq`, or `align` and press **Tab** to expand a figure, equation, or aligned equation block. Use **Tab** and **Shift+Tab** to move between fields and **Escape** to finish. The figure snippet uses `graphicx` and the alignment snippet uses `amsmath`. Add those packages to your preamble when needed.

### Working with the assistant

- Expand an activity summary to inspect individual calls, open project files or copy output. Failed and declined actions appear separately.
- For longer tasks, `update_plan` updates one checklist per turn. Select **Step** to see completed, current and pending work.
- With `request_user_input`, the assistant can ask up to three questions together. Choose an option or type an answer, then use **Next**, **Submit** or **Skip**. A suggested answer takes effect only after you submit it. Collapse chat and select **Answer questions** to return to a draft.
- In **Ask for approval**, inspect the proposed additions and deletions before choosing **Allow edit** or **Deny**. Answering an assistant question cannot grant file or shell permissions. Review applied changes individually or undo them in the editor.
- With **Compile as you type** enabled, Prism checks the document once per batch of accepted source edits. The assistant receives the result automatically. Open **LaTeX check** in chat to inspect errors and warnings. The arrow opens the first reported location in a project file. Use **Review request** to return to a pending approval.
- Successful builds publish the PDF in the project root. A failed build leaves the previous PDF in place. With automatic compilation off, use **Recompile** before asking the assistant about the latest changes.

### Folding LaTeX source

Click a fold control in the gutter or use **Cmd+Option+[** on macOS and **Ctrl+Alt+[** on Windows and Linux to collapse the current section, environment, or preamble. Use the same modifiers with **]** to expand it. Navigating to a hidden match opens its enclosing folds.

### Connect a local MCP client

1. Open the project, save the files you intend to share and select **Tools → Project Info → MCP access**. Access starts off. Select **Enable for this project** and inspect **Show files**.
2. Choose **Copy client config** and paste it into a trusted local client's private MCP settings. The config runs this Prism executable with `--mcp` over [stdio](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio). It contains a temporary session key. Keep it out of the project, version control, logs and shared clipboards.
3. The client can use `list_sources` and `read_source` to inspect the snapshot. To propose one replacement, send `propose_edit` with the listed `path`, the returned `revision`, a unique `old_text` passage and its `new_text`. Review the diff in Project Info. **Decline** keeps the original. **Apply for review** writes the change and opens the usual hunk controls for keeping or undoing it.
4. Use `compile` for offline diagnostics from a temporary copy of the snapshot. It leaves the project's published PDF alone. **Revoke access** or close the project window to disconnect the client and discard pending proposals. Enable access again and replace the client's configuration to share an updated snapshot.

Each session serves one connected client at a time. The snapshot includes saved UTF-8 TeX, LTX, BibTeX, STY, CLS and BST sources up to 4 MiB each. Compilation can use PNG, JPEG and PDF assets under `figures/` up to 32 MiB each. The total limit is 128 MiB and 4,096 files. The client cannot read images, private app storage, hidden files, linked files, attachments, or project history. Check manuscript contents for sensitive material before sharing. A client may retain content it has already received.

## Privacy and security

- API keys and account tokens are stored in the operating system credential store: Keychain on macOS, Credential Manager on Windows, and Secret Service on Linux. If the store is unavailable, a newly entered credential is kept in memory for the current session only.
- The selected provider receives the conversation, attachments, project guidance from AGENTS.md, a bounded project map, and tool results. The map can include relative paths, file relationships, headings, labels, citation keys, and line numbers matching words in your request. Prism builds it locally without attaching the entire folder or saving the map in chat history.
- The assistant receives current LaTeX diagnostics, including locations and nearby log lines, when it has source access. Prism ignores reports from an older source version.
- On macOS and Linux, **Ask for approval** runs each approved Bash command in a read-only project sandbox. **Read only** disables shell commands and file edits. **Full access** allows edits and unsandboxed shell commands without individual prompts.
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

On macOS, run `scripts/prism build --locked --features visual-tests` followed by `scripts/test-gui.sh target/debug/prism chat` to test the native chat with a temporary project and local model fixture.

## Continuous integration and releases

GitHub Actions checks the macOS, Windows, and Linux build configurations. Push a version tag that matches the version in `Cargo.toml` (for example, `v1.0.0`) to build all three packages and publish them with checksums as a GitHub Release.

## Contributing

Bug reports, focused pull requests, and reproducible build reports are welcome. Open an [issue](https://github.com/hieunguyen1053/prism/issues) before starting a large change so its scope can be discussed. Keep the desktop app native: application UI, business logic, document readers, and assistant tool execution belong in Rust and GPUI.

## Sponsorship

Prism is maintained as an open-source project. Sponsorship helps fund cross-platform CI, release maintenance, and ongoing development. If Prism is useful to you or your organization, you can [sponsor the maintainer on GitHub](https://github.com/sponsors/hieunguyen1053).

## License and acknowledgements

Prism is licensed under [AGPL-3.0-only](LICENSE). Third-party dependency notices and bundled resource licenses are included in `resources/licenses` in release packages and listed in [`licenses/`](licenses/).

Prism uses GPUI, MuPDF, Tectonic, tex-fmt, and other open-source software. See the bundled notices for the full dependency list.

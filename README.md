# Prism

**A native LaTeX writing environment with an integrated AI assistant and live PDF preview.**

[![Desktop CI](https://github.com/hieunguyen1053/prism/actions/workflows/desktop.yml/badge.svg?branch=main)](https://github.com/hieunguyen1053/prism/actions/workflows/desktop.yml)
[![Release workflow](https://github.com/hieunguyen1053/prism/actions/workflows/release.yml/badge.svg)](https://github.com/hieunguyen1053/prism/actions/workflows/release.yml)
[![License: AGPL-3.0-only](https://img.shields.io/badge/License-AGPL--3.0--only-blue.svg)](LICENSE)
[![Sponsor](https://img.shields.io/badge/Sponsor-GitHub%20Sponsors-ea4aaa?logo=githubsponsors)](https://github.com/sponsors/hieunguyen1053)

Prism brings LaTeX editing, compilation, PDF review, project history, and AI-assisted writing into one desktop application. The interface and application logic are written in Rust with GPUI. Prism uses Tectonic to compile documents, MuPDF to render PDFs, and SQLite for local application data. It does not bundle Electron, Node.js, or an embedded web browser.

## Features

- **Write and compile in one workspace.** Start from a project template or open an existing folder. Prism saves edits as you work, can compile automatically, and keeps the most recent successful PDF available when a new compile fails.
- **Review changes with context.** Compare and restore saved files in Timeline without committing. In Git projects, review commits and tag milestones. Assistant edits are presented for review before you keep or undo them.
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

1. [Choose a project](docs/getting-started/project-picker.md) on Home. Start with **Blank Document**, browse the 15 offline templates in **New**, or select **Open** to return to a local project.
2. Open **Settings → Integrations** to connect an assistant or configure an API endpoint.
3. Edit your document and choose **Tools → Recompile** to build it. Open **Tools → Problems and Compilation Log** for diagnostics. Use **F8** and **Shift+F8** to move between problems.
4. Use `@` in the assistant composer to attach project files. Review proposed edits before applying them.

For multi-file documents, use **Open Folder** on the directory containing the main document and its chapters. Opening a single file in a new workspace sets its parent directory as the project boundary. You can ask the assistant to work across chapters while a single chapter is open, or narrow the request to a file or selected text.

### Application menus

On macOS, Prism uses the system menu bar. On Windows and Linux, the menu bar appears at the top of each Prism window. Press **F10** on Windows or Linux to open it. Use **←** and **→** to switch menus, **↑** and **↓** to choose a command, **Enter** to run it and **Esc** to return to your work.

Use **File → Open File…** (⌘O or Ctrl+O) or **File → Open Folder…** (⇧⌘O or Ctrl+Shift+O). Select text in a LaTeX editor to apply **Insert → Bold** or **Insert → Italic**. To search for workspace commands, use **View → Command Palette…** (⇧⌘P or Ctrl+Shift+P). Settings are under **Prism** on macOS and **File** on Windows and Linux.

Open **Tools → Citation Health** to review references across the project. Select a finding to jump to its source. The panel updates as you edit, including unsaved changes.

### Draft previews and final PDFs

Select **Draft** in the PDF toolbar or choose **Tools → Toggle Draft Preview**. Prism runs Tectonic on a temporary snapshot, including unsaved text, and requests placeholders from the [LaTeX graphics packages](https://mirrors.ctan.org/macros/latex/required/graphics/graphics.pdf). The banner identifies the draft. Automatic previews stay in draft mode for this workspace until you select **Recompile** or turn Draft off.

Custom drawing commands, per-image overrides and packages that bypass the graphics driver can still render. The compiler may read image dimensions, so missing images can still cause errors. Snapshots include up to 1 GiB of visible project files and skip hidden paths and symbolic links.

Drafts leave the published PDF and SyncTeX files untouched. Run **Recompile** to restore source navigation and final diagnostics. Choose **File → Export Final PDF…** to copy the current successful build.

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

### Insert a table

In a `.tex` file, choose **Insert → Table…** at the cursor or right-click where you want the table and choose **Insert table…**. Fill in the grid, review the LaTeX preview, then click **Insert**. If you right-click inside a selection, the table replaces the selected text.

### Working with the assistant

- Select a passage in the editor and choose **Rewrite**, **Shorten**, **Explain** or **Proofread**, or enter your own instruction. Inspect the editable request in Chat before sending. Removing its attachment restores your previous draft if the prepared instruction is still intact. Explanations are read-only. Revisions require approval even in Full access, stay inside the original selection and go through change review. Select the passage again if the file has changed.
- **Academic Writing** asks for style suggestions and separates them from possible meaning changes. Use the previous and next arrows in change review to inspect sentences, then the checkmark or cross to keep or reject each one. Merged sentences or moved technical material can stay in one block. Check the meaning yourself, especially domain-specific terminology and qualifications.
- Capture a PDF region with **Cmd+X** on macOS or **Ctrl+X** on Windows and Linux while the preview is focused, then drag across the table or equation. You can also drop or paste an image in Chat. Click the preview to enlarge it, choose **Image to Table** or **Image to Equation**, and edit the request. For equations, inspect the alignment and comments about uncertain symbols. Use **Replace…** or remove the attachment before sending. Choose a model with image input. The assistant returns code in read-only Chat for you to inspect.
- Under **Research skills**, choose **Literature Review** or type `@Literature`. Write the research question and use **Add sources**, drag files, or choose project documents with `@`. Inspect and remove individual attachments before sending. The skill compares the studies in a read-only turn using the selected papers. It identifies unavailable sources and requests PDF page numbers when available. Prism links an unambiguous BibTeX key by filename stem or a matching `file` field. Check the returned locations against the original papers.
- Select a claim with its citations and choose **Citation Verification** in the editor or from **Research skills**. Inspect the matched documents, use **Add sources** for missing evidence, and use **Resolve** after changing keys. A document must be readable to serve as evidence. If the scope contains only metadata, Prism explains the gap locally without requesting a model response.
- **AI Reviewer** in **Research skills** prepares an advisory review of a selection or previously attached materials. With no selection or attachments, it offers the active manuscript. Review the source chips and edit the question before sending. The response prioritizes findings with locations and concrete revisions. Request any edits in a separate turn after checking the evidence.
- Expand an activity summary to inspect individual calls, open project files or copy output. Failed and declined actions appear separately.
- For longer tasks, `update_plan` updates one checklist per turn. Select **Step** to see completed, current and pending work.
- With `request_user_input`, the assistant can ask up to three questions together. Choose an option or type an answer, then use **Next**, **Submit** or **Skip**. A suggested answer takes effect only after you submit it. Collapse chat and select **Answer questions** to return to a draft.
- In **Ask for approval**, inspect the proposed additions and deletions before choosing **Allow edit** or **Deny**. Answering an assistant question cannot grant file or shell permissions. Review applied changes individually or undo them in the editor.
- With **Compile as you type** enabled, Prism checks the document once per batch of accepted source edits. The assistant receives the result automatically. Open **LaTeX check** in chat to inspect errors and warnings. The arrow opens the first reported location in a project file. Use **Review request** to return to a pending approval.
- Successful final builds publish the PDF in the project root. A failed build leaves the previous PDF in place. With automatic compilation off, use **Recompile** before asking the assistant about the latest changes.

### Recover a file with Local History

Expand **Files → Timeline** or right-click a text file and choose **Open Timeline**. In a folder without Git, **Tools → Version → Open Local History** also opens the timeline. Local History is on by default. Prism keeps the original file on the first changed save, then records changes from autosave, manual saves, assistant edits and reversions, symbol renames and bibliography updates. Simply opening a file or recompiling unchanged sources creates no entries.

- Click an entry to compare it with your current file, including unsaved edits. Right-click to open a read-only copy, compare with a previous or selected entry, or rename or delete a local entry. In a Git checkout you can also show or hide commits affecting that file.
- Choose **Timeline → … → Create Local History Entry…** to name a copy of your current text. Prism keeps named entries separate from nearby autosaves.
- To bring back a version, inspect the comparison and choose **Restore…**. Prism checks for changes since the preview. Confirming a restore authorizes safety copies of the file and any distinct unsaved edits, even when automatic recording is off. A small entry limit can temporarily be exceeded to keep both copies.
- Use **Tools → Find Entry to Restore…** to search the current project, including deleted files. Moving a file or folder in Prism moves its history.
- Under **Settings → Editor → Local History**, choose the size limit, entry count, merge window and excluded paths. By default, Prism tracks files up to 256 KB, keeps 50 entries per file including named copies and groups saves from the same source less than 10 seconds apart. Set the merge window to 0 to keep every changed save. Enter one glob per line, such as `drafts/**` or `*.private.tex`. Disabling recording keeps existing entries.

Local copies are plain text in `~/.prism/History` (`$PRISM_HOME/History` for an isolated profile), grouped by the file's absolute path. Prism skips hidden files, linked paths, build outputs, binary files and recognizable credentials. **Delete All Local History…** applies to the open project. Prism leaves older project-local history folders untouched. Keep a separate backup for long-term recovery.

### Manage versions with Git

Click **Git** in the sidebar to open **Tools → Version**. Both entry points share the same view. Open the root folder of an existing checkout or choose **Initialize Git** to create a local repository on `main`. Opening, saving, compiling and reviewing assistant edits leave Git history alone. Prism uses your project's Git repository and ignores older private history folders.

1. Save the files you want to include. Under **Changes**, click a file to review its diff. Use **+** to stage it and **−** to unstage it, or use **Stage all** and **Unstage all**. Git ignore rules apply to untracked files. Add generated PDFs and other build outputs to `.gitignore` if you want to keep them local.
2. Enter a message and click **Commit** to record the staged content with your Git identity. Configure `user.name` and `user.email` in Git first. Edits made after staging remain in your working tree. You can work offline.
3. Open **History** to inspect commits and compare each with its first parent. Right-click a commit to **Create tag…** or **Preview restore…**. A confirmed restore changes project files, including deletions, while keeping HEAD and the index intact. Review the result in **Changes** before committing it.
4. Use **Branches** to create or switch local branches, fetch remote branches, set up tracking branches and delete merged local branches. Publish a tag separately from a branch push. Removing a tag in Prism affects only the local tag.
5. Use **Sync → Push…** when you are ready to publish the committed history. Review the branch and destination before confirming. On the first push of a branch without tracking configuration, Prism also sets its upstream.

### Connect GitHub

Open **Settings → Integrations → GitHub** and select **Connect GitHub**. Enter the displayed code on GitHub in your browser, approve access and keep Settings open until your account appears. Prism saves the token in the system credential store. **Disconnect** removes the local credential and leaves your checkouts and remotes in place.

- Choose **GitHub** in the project picker sidebar, search your personal and organization repositories, select one, choose a parent folder and click **Clone and open**. Prism creates a new folder and refuses to overwrite an existing checkout.
- In an uninitialized project or **Version → Sync** with no remote, choose **Create on GitHub…**. Select an owner, name and visibility. The default is private. Prism creates an empty repository and adds `origin`. Stage, commit and push separately.
- For an existing checkout, Prism reads the configured remote. HTTPS connections to GitHub.com can use the connected account. Other destinations use your Git credentials. Install Git on your PATH for cloning and remote operations.

For builds without a bundled client ID, enter the public client ID of a [GitHub OAuth app with Device Flow enabled](https://docs.github.com/en/apps/oauth-apps/building-oauth-apps/authorizing-oauth-apps#device-flow) in Integrations. Maintainers can set `PRISM_GITHUB_CLIENT_ID` at build time, at launch or as a repository variable for the desktop and release workflows. Use only the public client ID. Prism requests `repo` and `read:org` for private repositories and organization discovery.

### Discuss a manuscript with Git

Make an initial commit, then select a passage and choose **Comment on selection**, or open **Version → Comments**. Type a comment and press **Enter** to post locally. Select a quotation to jump to it. You can reply, resolve or reopen a discussion. If the passage moved, use **Refresh**. If it was deleted or occurs in several indistinguishable places, select the intended text and choose **Reattach**.

Prism groups discussions by their original commit in [Git Notes](https://git-scm.com/docs/git-notes) under `refs/notes/prism-comments`. Inspect a note with `git notes --ref=prism-comments show <commit>`. The default Git notes, staging area and manuscript history stay independent.

If this checkout contains local comments from an earlier Prism build, choose **Import earlier comments** to copy missing discussions into Git Notes. This leaves the original comments untouched and does not publish anything.

**Fetch comments** merges discussion events from the configured remote. **Publish comments…** asks before pushing the notes ref. This shares quoted text, Git display names, timestamps, replies and earlier anchors. If another author publishes first, fetch their comments and review the result before publishing again. Branch pushes and pulls leave comments alone.

### Review manuscript changes

Go to **Version → Track changes** and compare saved files with a branch, tag, commit or revision such as `HEAD~1`. Choose **Recent** to pick a commit from the history. The review pins that commit until you compare again. Save any unsaved buffers first. Use the arrows or a file name to move between changes.

**Accept** remembers this exact change locally. **Reject** restores only the selected lines from the baseline. Rejecting an added file requires a separate confirmation to move it to Trash. Refresh after an external edit or a change to HEAD or the index. Neither action stages files or creates commits. Review covers visible UTF-8 manuscript sources up to 4 MiB per file and 64 MiB per comparison.

### Sync with Git or GitHub

Open **Version → Sync** to inspect the current branch, local files and the last fetched commit. Prism uses your configured upstream or the current branch name on the default remote. **Fetch** checks for updates without changing your manuscript. Select a file under **Incoming** or **Outgoing** to preview committed text.

- **Pull…** asks before fast-forwarding the current branch. Save the editor, finish pending reviews and commit or set aside tracked changes first. If the branch advances during confirmation, review the new commits. Resolve divergent branches and conflicts with Git.
- **Push…** asks before publishing the displayed branch and its committed history. Your working files, staged edits, tags and discussions are separate. Use **Comments** to exchange discussion history explicitly.
- Use a configured HTTPS or SSH remote with Git on your PATH. For HTTPS, sign in through Git Credential Manager on Windows, the Keychain helper on macOS or the libsecret helper on Linux. For SSH, configure your agent and verify the host in Git first. Absolute local remotes work offline.

Keep old `.prism/` folders and credentials out of Git. Publication checks reachable history for private paths and common credential patterns, including files removed in later commits. Always review the outgoing history yourself. Use Git directly for signed commits, custom hooks, a separate push destination, shallow repository, symbolic links, submodules or unsupported files.

### Navigate with Outline

**Outline** follows the cursor across the main LaTeX file and its included chapters. Click a title to jump to its source, or click its arrow to fold the branch. A folded branch stays closed and highlights its parent heading while you edit inside it.

Use **Filter Outline** to hide figures, tables or equations. **Collapse All** switches to **Expand All** once every branch is closed. Drag the divider above Outline to resize it, or double-click the divider to restore its default height.

### Folding LaTeX source

Click a fold control in the gutter or use **Cmd+Option+[** on macOS and **Ctrl+Alt+[** on Windows and Linux to collapse the current section, environment, or preamble. Use the same modifiers with **]** to expand it. Navigating to a hidden match opens its enclosing folds.

### Project Info

Open **Tools → Project Info** to see the project summary. Its eight cards count words, words in text, words in headings, words outside text, headings, figures, inline math and displayed math. Counts use the saved and open source files in the project.

### Connect a local MCP client

1. Save your work. Open **Tools → Manage MCP Access…** or scroll to **Model Context Protocol** in **Project Info**. Set **Allow External Agents** to **While Project Is Open**.
2. Choose **Set Up…** beside your app or select **Manual Configuration…**. Review the project and permissions, then choose **Enable**. Expand **Shared Files** to check the saved snapshot.
3. Select **Copy Configuration** and follow the instructions for your app. The preview masks the temporary key. The clipboard contains the real key, so paste only into a trusted local client's private settings. Keep it out of project files, version control, logs and shared clipboards.
4. Save the configuration and reload the client. It starts Prism with `--mcp` over [stdio](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio). **Waiting for connection** changes to **Connected** when the client connects. Choose **Configure Client…** to reopen the guides for the same session.

If the JSON already contains `mcpServers`, add or replace only the `prism` entry. Leave other servers intact.

The client can use `list_sources` and `read_source` to inspect the snapshot. To propose one replacement, send `propose_edit` with the listed `path`, the returned `revision`, a unique `old_text` passage and its `new_text`. Review the diff in Project Info. **Decline** keeps the original. **Apply for Review** writes the change and opens the usual hunk controls for keeping or undoing it.

Use `compile` for offline diagnostics from a temporary copy of the snapshot. It leaves the project's published PDF alone. Choose **Off** under **Allow External Agents** or close the project window to disconnect the client and discard pending proposals. Enable access again and replace the client's configuration to share an updated snapshot.

Each session serves one connected client at a time. The snapshot includes saved UTF-8 TeX, LTX, BibTeX, STY, CLS and BST sources up to 4 MiB each. Compilation can use PNG, JPEG and PDF assets under `figures/` up to 32 MiB each. The total limit is 128 MiB and 4,096 files. The client cannot read images, private app storage, hidden files, linked files, attachments, or project history. Check manuscript contents for sensitive material before sharing. A client may retain content it has already received.

## Privacy and security

- API keys and account tokens are stored in the operating system credential store: Keychain on macOS, Credential Manager on Windows, and Secret Service on Linux. If the store is unavailable, a newly entered credential is kept in memory for the current session only.
- The selected provider receives the conversation, attachments, project guidance from AGENTS.md, a bounded project map, and tool results. The map can include relative paths, file relationships, headings, labels, citation keys, and line numbers matching words in your request. Prism builds it locally without attaching the entire folder or saving the map in chat history.
- The assistant receives current LaTeX diagnostics, including locations and nearby log lines, when it has source access. Prism ignores reports from an older source version.
- On macOS and Linux, **Ask for approval** runs each approved Bash command in a read-only project sandbox. **Read only** disables shell commands and file edits. **Full access** allows edits and unsandboxed shell commands without individual prompts.
- Commits and published discussion notes can retain text you removed from a document. Review both histories before sharing a project.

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

Run `scripts/test-gui.sh target/debug/prism outline` to check Outline navigation, folding, filters, both themes and scrolling through 10,000 entries.

Run `scripts/test-gui.sh target/debug/prism timeline` to test autosaves, local comparisons, unsaved backups, recovery of deleted files and the combined Git timeline in an isolated profile.

Use `scripts/test-gui.sh target/debug/prism menu` to check the macOS menus and `scripts/test-gui.sh target/debug/prism menu-bar` to exercise the Windows and Linux menu component on the same Mac.

Run `scripts/test-gui.sh target/debug/prism git` to exercise the sidebar shortcut, **Tools → Version**, staging, commits, tags, restore, comments and sync with a temporary local remote. The GitHub setup tests use sample account data.

## Continuous integration and releases

GitHub Actions checks the macOS, Windows, and Linux build configurations. Push a version tag that matches the version in `Cargo.toml` (for example, `v1.0.0`) to build all three packages and publish them with checksums as a GitHub Release.

## Contributing

Bug reports, focused pull requests, and reproducible build reports are welcome. Open an [issue](https://github.com/hieunguyen1053/prism/issues) before starting a large change so its scope can be discussed. Keep the desktop app native: application UI, business logic, document readers, and assistant tool execution belong in Rust and GPUI.

## Sponsorship

Prism is maintained as an open-source project. Sponsorship helps fund cross-platform CI, release maintenance, and ongoing development. If Prism is useful to you or your organization, you can [sponsor the maintainer on GitHub](https://github.com/sponsors/hieunguyen1053).

## License and acknowledgements

Prism is licensed under [AGPL-3.0-only](LICENSE). Third-party dependency notices and bundled resource licenses are included in `resources/licenses` in release packages and listed in [`licenses/`](licenses/). See the [template credits](licenses/Templates.txt) for authors, sources and adaptations.

Prism uses GPUI, MuPDF, Tectonic, tex-fmt, and other open-source software. See the bundled notices for the full dependency list.

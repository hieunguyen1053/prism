---
title: "Connect an MCP client"
description: "Give a local Model Context Protocol client temporary access to a saved project snapshot."
order: 7
status: published
---

## Enable a session

1. Save your work. Open **Tools → Manage MCP Access…** or scroll to **Model Context Protocol** in **Project Info**. Set **Allow External Agents** to **While Project Is Open**.
2. Choose **Set Up…** beside your app or select **Manual Configuration…**. Review the project and permissions, then choose **Enable**. Expand **Shared Files** to check the saved snapshot.
3. Select **Copy Configuration** and follow the instructions for your app. The preview masks the temporary key. The clipboard contains the real key, so paste only into a trusted local client's private settings. Keep it out of project files, version control, logs and shared clipboards.
4. Save the configuration and reload the client. It starts Prism with `--mcp` over [stdio](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio). **Waiting for connection** changes to **Connected** when the client connects. Choose **Configure Client…** to reopen the guides for the same session.

**Unreleased.** Expand **Model Context Protocol** below **Document statistics** in **Project Info**. The **Manage MCP Access…** command opens this section directly. A pending request also opens it for review.

## Configure your client

| Client | Personal configuration |
| --- | --- |
| Codex | Add or replace the Prism tables in `~/.codex/config.toml`. Restart Codex and check `/mcp`. |
| Claude Desktop | Open **Settings → Developer → Edit Config**. Quit and reopen Claude Desktop after saving. |
| Cursor | Use `~/.cursor/mcp.json` and reload Cursor. |
| VS Code with local Copilot | Use **Copilot Global** at `$COPILOT_HOME/mcp-config.json` or `~/.copilot/mcp-config.json` by default. Reload VS Code. |
| Manual configuration | Paste the JSON template or choose **Fields** to copy the command, argument and session key individually. |

If the JSON already contains `mcpServers`, add or replace only the `prism` entry. Leave other servers intact.

## Review proposals

The client can use `list_sources` and `read_source` to inspect the snapshot. To propose one replacement, send `propose_edit` with the listed `path`, the returned `revision`, a unique `old_text` passage and its `new_text`. Review the diff in Project Info. **Decline** keeps the original. **Apply for Review** writes the change and opens the usual hunk controls for keeping or undoing it.

**Unreleased.** Each session captures the project's [compiler and main file](/docs/compilation/offline-compilers) when you start sharing. The main file must be part of the shared snapshot. Start a new session after changing these settings.

Use `compile` for offline diagnostics from a temporary copy of the snapshot. It leaves the project's published PDF alone. Choose **Off** under **Allow External Agents** or close the project window to disconnect the client and discard pending proposals. Enable access again and replace the client's configuration to share an updated snapshot.

## What is shared

Each session serves one connected client at a time. The snapshot includes saved UTF-8 TeX, LTX, BibTeX, STY, CLS and BST sources up to 4 MiB each. Compilation can use PNG, JPEG and PDF assets under `figures/` up to 32 MiB each. The total limit is 128 MiB and 4,096 files. The client cannot read images, private app storage, hidden files, linked files, attachments, or project history. Check manuscript contents for sensitive material before sharing. A client may retain content it has already received.

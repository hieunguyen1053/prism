---
title: "Assistant permissions"
description: "Choose whether the assistant can read, edit or run commands and review requests before granting access."
order: 4
status: published
---

## Choose a mode

| Mode | Use it for | Behavior |
| --- | --- | --- |
| Read only | Questions and explanations | Disables file edits and shell commands |
| Ask for approval | Supervised revisions | Prompts before edits or supported shell actions |
| Full access | Trusted work in a backed-up project | Allows ordinary edits without individual prompts. Shell commands run unrestricted unless [folder restrictions](#run-shell-commands-with-a-linked-folder) apply. |

On macOS and Linux, **Ask for approval** runs approved Bash commands in a read-only project sandbox. Linux requires `bubblewrap` for this tool. Windows does not expose Bash.

[Web search](/docs/assistant/providers#search-the-web) is available in regular chats, including **Read only**, without a separate approval prompt. To turn it off, open **Settings → Integrations** and disable **Web search**. This stops an active assistant reply. Tasks restricted to selected research material omit this tool.

## Run shell commands with a linked folder

**Unreleased.** When you [link a folder](/docs/assistant/attachments#link-a-code-folder-to-a-paper) or use `/add-dir`, **Full access** still permits ordinary edits to the manuscript. On macOS and Linux every Bash command now requires approval and runs in the same read-only sandbox as **Ask for approval**, without network access. **Read only** still disables Bash. Windows supports file search and reading without Bash.

In a shell approval, `$PRISM_PROJECT` points to the paper. Each available folder gets a filtered, temporary copy for that command. For example, the assistant can search `external_1/` with the following command.

```sh
grep -rn "class Transformer" "$PRISM_EXTERNAL_1"
```

Check the folder number in **+ → Manage Linked Folders**. If a command cannot start, check that the linked folder is available and that the sandbox can run. For copies exceeding 50,000 files or 1 GiB in total, link a smaller folder or ask the assistant to use its search and read tools. Removing the last folder while in **Full access** returns the chat to **Ask for approval**.

## Check access when returning to a chat

Hover over the shield in the composer to check the current mode. **Full access** requires confirmation and shows a warning while active. Press **Esc** at the prompt to keep your previous mode.

On Windows the confirmation covers edits to project files. On macOS and Linux, check the confirmation for the current shell permissions. Unrestricted commands can send data over the network.

When you load a saved conversation that used **Full access**, it opens in **Ask for approval**. This also applies to conversations saved by older versions. **Read only** stays read-only. Expanding or collapsing the active chat keeps its current permissions. To stop full access now, stop any active reply and choose a more restrictive mode from the shield menu.

Review any [shared folders](/docs/assistant/attachments#share-a-folder-for-reading) separately.

## Allow Zotero tools for one project

[Enable assistant access](/docs/research/zotero#give-the-assistant-access) separately for each project. The editor’s selected libraries determine what `ZoteroSearch` and `ZoteroGetItem` can read. These tools can send reference metadata and abstracts to your provider. `ZoteroImport` is unavailable in **Read only** and always presents a diff for approval in the other modes. While Zotero access is enabled, the assistant also asks before using ordinary file editing tools to change any `.bib` file. Declining leaves the file unchanged.

Prism protects linked bibliographies from ordinary editor and assistant file edits. An unsandboxed shell command or an external program can still change files on disk.

## Read a request

In **Ask for approval**, inspect the proposed additions and deletions before choosing **Allow edit** or **Deny**. Answering an assistant question cannot grant file or shell permissions. Review applied changes individually or undo them in the editor.

Before allowing a command, inspect its arguments and expected output. For a limited writing task, select a passage and use a [scoped revision](/docs/assistant/reviewing-edits). File permissions and [data sent to a provider](/docs/reference/privacy) are separate decisions.

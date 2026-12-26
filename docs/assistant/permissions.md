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
| Full access | Trusted work in a backed-up project | Allows ordinary edits and unsandboxed shell commands without individual prompts |

On macOS and Linux, **Ask for approval** runs approved Bash commands in a read-only project sandbox. Linux requires `bubblewrap` for this tool. Windows does not expose Bash.

## Allow Zotero tools for one project

**Unreleased** · [Enable assistant access](/docs/research/zotero#give-the-assistant-access) separately for each project. The editor’s selected libraries determine what `ZoteroSearch` and `ZoteroGetItem` can read. These tools can send reference metadata and abstracts to your provider. `ZoteroImport` is unavailable in **Read only** and always presents a diff for approval in the other modes. While Zotero access is enabled, the assistant also asks before using ordinary file editing tools to change any `.bib` file. Declining leaves the file unchanged.

Prism protects linked bibliographies from ordinary editor and assistant file edits. An unsandboxed shell command or an external program can still change files on disk.

## Read a request

In **Ask for approval**, inspect the proposed additions and deletions before choosing **Allow edit** or **Deny**. Answering an assistant question cannot grant file or shell permissions. Review applied changes individually or undo them in the editor.

Before allowing a command, inspect its arguments and expected output. For a limited writing task, select a passage and use a [scoped revision](/docs/assistant/reviewing-edits). File permissions and [data sent to a provider](/docs/reference/privacy) are separate decisions.

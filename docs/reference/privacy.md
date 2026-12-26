---
title: "Privacy and data sharing"
description: "Understand what stays on your computer and what leaves it when you use connected features."
order: 2
status: published
---

## Local work

Prism stores project files on disk and uses SQLite for local application data. You can edit a manuscript without connecting an AI provider. TeX may download missing resources during compilation.

API keys and account tokens are stored in the operating system credential store. Prism uses Keychain on macOS, Credential Manager on Windows and Secret Service on Linux. If the store is unavailable, a newly entered credential is kept in memory for the current session only.

[Project History](/docs/collaboration/project-history) keeps local copies of eligible sources and figures, including earlier versions of files you later remove. Turning off recording keeps existing copies. **Delete All Local History…** clears both file and project history for the open project. ZIP files you downloaded remain where you saved them.

## Assistant requests

The selected provider receives the conversation, attachments, project guidance from AGENTS.md, a bounded project map, and tool results. The map can include relative paths, file relationships, headings, labels, citation keys, and line numbers matching words in your request. Prism builds it locally without attaching the entire folder or saving the map in chat history.

The assistant receives current LaTeX diagnostics, including locations and nearby log lines, when it has source access. Prism ignores reports from an older source version.

Use [permissions](/docs/assistant/permissions) to control actions and inspect attachments separately. Check your provider’s data policy before sharing sensitive content.

**Unreleased · Prism 1.0.1** — Reloading a saved chat clears [extra folder access](/docs/assistant/attachments#share-a-folder-for-reading) and resets **Full access** to **Ask for approval**. Previously shared excerpts may still appear in the conversation and in your provider’s records.

## Collaboration and integrations

- [GitHub Sync](/docs/collaboration/github-sync) sends earlier commits on the branch along with the selected changes. Deselecting an edit leaves older committed copies in that history.
- Commits and published discussion notes can retain text you removed from a document. Review both histories before sharing a project.
- DOI lookup sends the identifier to the registry.
- [Zotero](/docs/research/zotero) is optional. Enabling editor searches sends citation search terms to Zotero. Prism caches recent BibTeX entries locally by project, account and library. Linking and refreshing a library download its bibliographic records.
- Giving the assistant Zotero access lets your AI provider receive matching metadata, abstracts and BibTeX from the selected libraries. Disabling access stops future tool requests. Existing chat content, local cache entries and project files can remain.
- An [MCP client](/docs/assistant/mcp) can retain data it has already read. Review the saved snapshot before granting access.
- Review logs and screenshots for project paths, private text and credentials before posting an issue.

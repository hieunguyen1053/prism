---
title: "Privacy and data sharing"
description: "Understand what stays on your computer and what leaves it when you use connected features."
order: 2
status: published
---

## Local work

Prism stores project files on disk and uses SQLite for local application data. You can edit a manuscript without connecting an AI provider. Released versions may download missing TeX resources during compilation.

**Unreleased.** [Compiler settings](/docs/compilation/offline-compilers) are stored locally by project. A normal build uses local resources. **Download and recompile** allows a single build to contact package servers. Requests can reveal the resources needed by your document. The packages are cached locally for reuse. **Strict offline mode** blocks package downloads for the project and leaves other network settings unchanged.

**Unreleased.** [File → Submit…](/docs/compilation/academic-publishing) builds and verifies an archive locally. You choose where to save it and how to share it. Review source comments and entire bibliography files, including any linked library records, before sharing.

API keys and account tokens are stored in the operating system credential store. Prism uses Keychain on macOS, Credential Manager on Windows and Secret Service on Linux. If the store is unavailable, a newly entered credential is kept in memory for the current session only.

[Project History](/docs/collaboration/project-history) keeps local copies of eligible sources and figures, including earlier versions of files you later remove. Turning off recording keeps existing copies. **Delete All Local History…** clears both file and project history for the open project. ZIP files you downloaded remain where you saved them.

## Assistant requests

The selected provider receives the conversation, attachments, project guidance from AGENTS.md, a bounded project map, and tool results. The map can include relative paths, file relationships, headings, labels, citation keys, and line numbers matching words in your request. Prism builds it locally without attaching the entire folder or saving the map in chat history.

The assistant receives current LaTeX diagnostics, including locations and nearby log lines, when it has source access. Prism ignores reports from an older source version.

Use [permissions](/docs/assistant/permissions) to control actions and inspect attachments separately. Check your provider’s data policy before sharing sensitive content.

Reloading a saved chat clears [temporary folder access](/docs/assistant/attachments#share-a-folder-for-reading) and resets **Full access** to **Ask for approval**. Previously shared excerpts may still appear in the conversation and in your provider’s records.

[Web search](/docs/assistant/providers#search-the-web) is enabled by default. The model can form search terms from your conversation, and the provider may share those terms with search services. Queries and source links may appear in saved chat activity. Turn off **Settings → Integrations → Web search** before discussing sensitive material. This leaves normal requests to your selected provider enabled.

**Unreleased.** [Add Folder](/docs/assistant/attachments#link-a-code-folder-to-a-paper) stores the folder path in local project settings. All chats for this project can use it until you remove the link. The assistant receives a folder name and a numbered alias. Searches and reads can send filenames and code excerpts to your provider. An approved sandboxed Bash command uses filtered copies of the linked folders. Review the command before sharing its output. Removing a link does not erase previous messages or content already shared.

## Application updates

Prism checks GitHub’s public release API for updates by default. GitHub receives a network request that includes your IP address and Prism version. The check requires no sign-in and sends no project files or GitHub Sync credentials. Prism remembers the last check and dismissed release on this device.

Disable **Settings → General → Updates → Check for updates automatically** to check only on demand. Selecting [Update and restart](/docs/getting-started/installation#update-from-prism) downloads the checksum list and the installer from GitHub’s release servers.

## Collaboration and integrations

- [GitHub Sync](/docs/collaboration/github-sync) sends earlier commits on the branch along with the selected changes. Deselecting an edit leaves older committed copies in that history.
- Commits and published discussion notes can retain text you removed from a document. Review both histories before sharing a project.
- DOI lookup sends the identifier to the registry.
- [Zotero](/docs/research/zotero) is optional. Enabling editor searches sends citation search terms to Zotero. Prism caches recent BibTeX entries locally by project, account and library. Linking and refreshing a library download its bibliographic records.
- Giving the assistant Zotero access lets your AI provider receive matching metadata, abstracts and BibTeX from the selected libraries. Disabling access stops future tool requests. Existing chat content, local cache entries and project files can remain.
- An [MCP client](/docs/assistant/mcp) can retain data it has already read. Review the saved snapshot before granting access.
- Review logs and screenshots for project paths, private text and credentials before posting an issue.

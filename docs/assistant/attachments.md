---
title: "Files and images"
description: "Control the sources attached to a chat turn and capture just the region you need."
order: 3
status: published
---

## Choose a source

Type `@` in Chat and select a project file, or drag a document into the composer. Check the attachment names and remove irrelevant sources before sending. Give the assistant a page number or chapter when asking about a long document.

Prism refreshes a compact project map for each chat turn. It helps the assistant locate the main document, follow LaTeX includes and bibliography links, and find relevant sections. Large projects may have a partial map. The assistant can search the project and read specific sources or PDF pages as needed.

## Read from the beginning

The assistant’s `Read` tool accepts `offset: 0` for the first line and `pages: 0` or `pages: "0"` for the first PDF page. For example, `pages: "0-3"` returns pages 1 through 3. Existing positive numbers, editor line labels and page numbers stay the same. A zero line limit uses the default window of 2,000 lines.

If a long read stops early, ask for the next range shown in the result. Request at most 20 PDF pages at once.

## Share a folder for reading

1. Type `/add-dir` in Chat, press **Enter** and choose a folder. Pick the smallest folder that contains the sources you need.
2. Check the folder name above the message box. Hover over it to verify the full path. The assistant’s search and read tools can now return content from this folder to your provider.
3. Once the assistant is idle, select **×** next to the folder to remove that grant. Stop an active request first if needed. Other folders and attachments stay in place.

Loading a saved chat clears temporary `/add-dir` grants. Removing a grant leaves earlier messages and information already sent to the provider intact. See [assistant permissions](/docs/assistant/permissions) for shell access.

## Link a code folder to a paper

**Unreleased.** Keep your manuscript and code in separate folders. For example, open `Research/paper` in Prism and link `Research/model-code` to it.

1. In Chat, choose **+ → Add Folder…**. Select one or more folders outside the paper. Each folder must be separate from the others. **Add Files…** still attaches individual files.
2. Check the lock beside the folder name. Hover over it to see the full path. All chats for this paper can read linked files, including after you restart Prism.
3. Type `@training` and choose `model-code/src/training.py` under **Linked folders**. If two folders have the same name, match their `external_N/` identifiers under **+ → Manage Linked Folders**.
4. Ask “Compare the loss function in this file with my Methods section. Cite the source lines and propose corrections to the paper.” You can also ask the assistant to locate the implementation itself.

Prism gives the assistant a read-only reference. It reads saved code on demand. Your provider receives the content the assistant reads. The paper's compile inputs, history, Git repository and MCP snapshot stay separate from the linked folder.

Use **Manage Linked Folders** to inspect paths or **Relink…** a missing folder. If you move the paper itself, link the folders again at its new location. Stop any active reply before changing access. Choose **×** to remove a link from the project and discard pending mentions of its files. Your files on disk remain in place.

Prism skips hidden files, symbolic links, files excluded by local `.gitignore` rules, common build and dependency directories, files larger than 64 MiB and recognizable credentials. These filters cannot detect every secret. Choose the smallest suitable folder. If a file is missing, check the linked path, filters and file size first.

## Capture a table or equation

Capture a PDF region with **Cmd+X** on macOS or **Ctrl+X** on Windows and Linux while the preview is focused, then drag across the table or equation. You can also drop or paste an image in Chat. Click the preview to enlarge it, choose **Image to Table** or **Image to Equation**, and edit the request. For equations, inspect the alignment and comments about uncertain symbols. Use **Replace…** or remove the attachment before sending. Choose a model with image input. The assistant returns code in read-only Chat for you to inspect.

For a table, check merged cells, units and decimal points against the original. For a formula, check superscripts, subscripts and the difference between visually similar symbols.

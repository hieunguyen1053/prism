---
title: "Zotero"
description: "Search selected Zotero libraries while citing, link a read-only bibliography or give the assistant access to one project."
order: 3
status: published
---

## Start with project references

You can [cite papers](/docs/research/citations#find-a-reference) using the project’s own `.bib` files without a Zotero account. Advanced search is local by default. Connecting an account, including Zotero in a project’s searches and giving the assistant access are separate choices.

| What you want | Where to start | What Prism saves in the project |
| --- | --- | --- |
| Cite individual items | **Reference search → Include Zotero** | The selected entries in an editable `.bib` file |
| Keep a whole library available | **New File → From Zotero** | A read-only `.bib` snapshot you can refresh |
| Have the assistant find a source | **Reference search → Allow assistant access** | A BibTeX entry only after you approve the proposed import |

## Cite without Zotero

Choose **Simple** under **Reference search** to match local citation keys, or keep **Advanced** to search local authors, titles and years as well. Both modes work offline. Select **Main bibliography** to choose the editable file for imports.

Type `\cite{` inside a TeX document. Use **↑** and **↓** to highlight a match, then press **Enter** or **Tab**, or click a result. **Esc** closes the list and **Ctrl+Space** reopens it inside the braces. In `\citep[see]{first, new}`, choosing `newton1704` replaces only `new`.

## Connect your account

1. From the project, open **Settings → Integrations**. Select **Zotero** under **References**.
2. In Prism 1.0.0, paste a [Zotero API key](https://www.zotero.org/settings/keys) and choose **Validate**. Grant read access to the libraries you want to use. Prism does not need write access. **Connect with OAuth** requires separately configured Zotero consumer credentials.
3. Check the account name and the project path. Credentials are kept in the [system credential store](/docs/reference/privacy#local-work) when available.

## Cite individual items

1. Under **Reference search**, choose **Advanced** and enable **Include Zotero**. Select **My Library**, one or more group libraries, or both. Use **Refresh** to reload the library list.
2. Optionally choose a **Main bibliography**. With **Automatic**, Prism prefers an editable bibliography declared in the document, then the first editable project bibliography in path order. If it needs a new file, Prism creates `references.bib` or a numbered alternative when that name is reserved.
3. Type `\cite{` and part of an author, a title or a year. Check **From your project** and **From Zotero**. You can also use **⇧⌘C** or **Ctrl+Shift+C**.

   ![A citation suggestion from a Zotero group library inside a LaTeX document](/group-citation.webp)

4. Choose an entry. Prism adds a new reference to the editable bibliography before inserting the key. A matching project entry can supply the existing key. If a key belongs to a different work, resolve the conflict and search again.
5. Check the bibliography declaration and recompile. For example, use `\bibliography{references}` with BibTeX or `\addbibresource{references.bib}` in a biblatex preamble. Follow your template’s citation setup.

Prism sends the terms you type in citation searches to the selected Zotero libraries. If Zotero is unavailable, you can still search project files and recent cached entries for the selected libraries. A single imported entry stays editable and does not update automatically.

## Link a whole library

Choose **New File → From Zotero**, pick **My Library** or one group library and enter a file name such as `lab.bib`. Choose **Create**. References from the library and its collections appear in one flat file. Declare the file in your document, for example with `\bibliography{lab}`. Avoid declaring the same citation key in two bibliographies.

A link icon marks the file. Open it and choose **Refresh** to fetch a new snapshot from the original account. Keep editing the source records in Zotero. A cancelled or incomplete download leaves the existing snapshot in place. If another program changed the file, Prism blocks refresh to protect those edits.

Choose **Unlink** to keep the current bytes as an editable project file. You can do this offline. Previously imported collection files also remain ordinary editable files. To start a new link, choose an unused file name.

## Give the assistant access

Turn on **Allow assistant access** for the current project only if you want the selected AI provider to receive search results and item details, including abstracts and BibTeX. The assistant can search only the libraries selected above. A request such as “Find the 1959 paper on automatic programming in Zotero and propose adding it” lets you review the proposed bibliography change.

In **Read only**, the assistant can search and read metadata. In an editing mode, check the file name, citation key and entry before choosing **Allow edit** or **Deny**. Every Zotero import requires this decision, including in **Full access**. While you allow assistant access to Zotero, ordinary assistant edits to `.bib` files also require approval. These tools do not retrieve PDFs, annotations or child notes. A bibliographic record alone cannot establish what the paper says.

## Stop sharing a library

Turn off **Allow assistant access** to keep editor search available. Turn off **Include Zotero** to return to local search and disable the assistant’s Zotero tools for this project. Choose **Disconnect** to remove the account connection. Existing files remain available for compilation and linked files stay read-only until you unlink them.

Turning off access leaves existing chat history and locally cached results in place. Files in the project can still be read by other programs or changed by unsandboxed shell commands. Review the files before sharing the project or giving the assistant [file access](/docs/assistant/permissions).

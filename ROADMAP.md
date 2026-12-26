# Prism roadmap

Prism is a native desktop workspace for writing, reviewing and publishing LaTeX documents. This roadmap covers six areas of development. Open a feature to see its current status, acceptance criteria and discussion. The order below does not imply a release schedule.

## [Editor & Navigation #3](https://github.com/hieunguyen1053/prism/issues/3)

Write and navigate multi-file documents with local tools that work offline.

| Feature | What you can do |
| --- | --- |
| [LaTeX Autocomplete #9](https://github.com/hieunguyen1053/prism/issues/9) | Complete commands, environments, packages and project macros as you type. |
| [Smart Snippets #10](https://github.com/hieunguyen1053/prism/issues/10) | Expand common LaTeX structures and tab between placeholders. |
| [Project-wide Search #11](https://github.com/hieunguyen1053/prism/issues/11) | Find text across files, including unsaved edits, and jump to each match. |
| [Command Palette #12](https://github.com/hieunguyen1053/prism/issues/12) | Search and run workspace actions from the keyboard. |
| [Project Outline #13](https://github.com/hieunguyen1053/prism/issues/13) | Navigate headings, figures, tables and equations across chapters. |
| [Code Folding #14](https://github.com/hieunguyen1053/prism/issues/14) | Collapse sections, environments and the preamble. |
| [Symbol Palette #15](https://github.com/hieunguyen1053/prism/issues/15) | Find symbols by name, glyph or command and see which packages they need. |
| [Native OS Spell Check #16](https://github.com/hieunguyen1053/prism/issues/16) | Check prose with system dictionaries while skipping commands, math and citation keys. |
| [Vim and Emacs Keybindings #17](https://github.com/hieunguyen1053/prism/issues/17) | Choose familiar editing controls without changing shortcuts in search or chat. |

## [Citations & References #4](https://github.com/hieunguyen1053/prism/issues/4)

Find sources while writing and keep references consistent when a document changes.

| Feature | What you can do |
| --- | --- |
| [Advanced Reference Search #18](https://github.com/hieunguyen1053/prism/issues/18) | Search local bibliographies and [selected Zotero libraries](docs/research/zotero.md) while citing. Link a whole library or approve individual imports proposed by the assistant. |
| [Smart References #19](https://github.com/hieunguyen1053/prism/issues/19) | Choose a label by its heading, caption or type while writing a reference. |
| [Reference Preview #20](https://github.com/hieunguyen1053/prism/issues/20) | Inspect a cited work, figure or equation without leaving the current line. |
| [Go to Definition #21](https://github.com/hieunguyen1053/prism/issues/21) | Jump to the source of a citation, label, macro or included file. |
| [DOI Import #22](https://github.com/hieunguyen1053/prism/issues/22) | Look up a DOI, review the metadata and add a BibTeX entry. |
| [Citation Health #23](https://github.com/hieunguyen1053/prism/issues/23) | Identify unresolved citations, duplicate keys and unused entries. |
| [Rename Symbol #24](https://github.com/hieunguyen1053/prism/issues/24) | Preview and apply label or citation key changes across files. |

## [Visual Editing #5](https://github.com/hieunguyen1053/prism/issues/5)

Edit individual document elements visually while keeping LaTeX as the source of truth.

| Feature | What you can do |
| --- | --- |
| [Table Generator #25](https://github.com/hieunguyen1053/prism/issues/25) | Build a table in a grid and preview the resulting LaTeX. |
| [Paste Spreadsheet #26](https://github.com/hieunguyen1053/prism/issues/26) | Turn a copied spreadsheet range into an editable table. |
| [Insert Figure #27](https://github.com/hieunguyen1053/prism/issues/27) | Place an image and set its width, caption and label. |
| [Equation Editor #28](https://github.com/hieunguyen1053/prism/issues/28) | Edit inline or displayed math with a live preview. |
| [Visual Table Editor #29](https://github.com/hieunguyen1053/prism/issues/29) | Edit an existing LaTeX table in a grid while preserving surrounding source. |
| [Markdown Support #31](https://github.com/hieunguyen1053/prism/issues/31) | Preview Markdown notes and insert selected material as LaTeX. |

## [Compilation & Diagnostics #6](https://github.com/hieunguyen1053/prism/issues/6)

Catch problems early and distinguish quick previews from final output.

| Feature | What you can do |
| --- | --- |
| [Code Check #32](https://github.com/hieunguyen1053/prism/issues/32) | Catch syntax errors, broken references and missing inputs as you edit. |
| [Problems Panel #33](https://github.com/hieunguyen1053/prism/issues/33) | Browse editor and compiler findings by file and severity, then jump to the source. |
| [Word Count #34](https://github.com/hieunguyen1053/prism/issues/34) | Estimate the length of the main document, abstract and individual sections. |
| [Draft Mode #35](https://github.com/hieunguyen1053/prism/issues/35) | Preview a document with image placeholders while keeping the final PDF separate. |

## [AI & Research Workflows #7](https://github.com/hieunguyen1053/prism/issues/7)

Writing and image actions use Chat Composer. Literature Review, Citation Verification, AI Reviewer and Journal Formatting are planned as built-in skills that authors can launch from the workspace.

| Feature | What you can do |
| --- | --- |
| [Inline Rewrite #36](https://github.com/hieunguyen1053/prism/issues/36) | Send selected prose to Chat Composer with an editable rewrite request. |
| [Error Assist #37](https://github.com/hieunguyen1053/prism/issues/37) | Ask the assistant to explain build diagnostics and suggest minimal repairs. **Available.** |
| [Image to Table #38](https://github.com/hieunguyen1053/prism/issues/38) | Attach a table image to Chat Composer with a request for LaTeX code. |
| [Image to Equation #39](https://github.com/hieunguyen1053/prism/issues/39) | Attach an equation image to Chat Composer for transcription. |
| [Academic Writing #40](https://github.com/hieunguyen1053/prism/issues/40) | Review suggestions for clarity, concision, grammar and academic tone. |
| [Literature Review #41](https://github.com/hieunguyen1053/prism/issues/41) | Compare selected papers and trace findings to the original sources. |
| [Citation Verification #42](https://github.com/hieunguyen1053/prism/issues/42) | Check whether cited evidence supports a claim and flag gaps. |
| [AI Reviewer #43](https://github.com/hieunguyen1053/prism/issues/43) | Request a manuscript review with findings tied to specific passages. |
| [Journal Formatting #44](https://github.com/hieunguyen1053/prism/issues/44) | Adapt a manuscript to a selected template and review the proposed edits. |
| [MCP Integration #45](https://github.com/hieunguyen1053/prism/issues/45) | Give an external MCP client explicit access to a selected project. |

## [Git & Collaboration #8](https://github.com/hieunguyen1053/prism/issues/8)

Use [Project History](docs/collaboration/project-history.md) to label, compare, download and restore project versions offline. **Open File History** shows individual saves. Review changes in [GitHub Sync](docs/collaboration/github-sync.md), manage branches and commits in **Tools → Advanced Git**, or open **Review** in the right pane for comments and tracked changes.

| Feature | What you can do |
| --- | --- |
| [Git-backed Comments #46](https://github.com/hieunguyen1053/prism/issues/46) | Discuss passages in Git Notes anchored to commits and publish discussions separately. |
| [Git-backed Track Changes #47](https://github.com/hieunguyen1053/prism/issues/47) | Review individual edits against a chosen Git revision. |
| [Git and GitHub Sync #48](https://github.com/hieunguyen1053/prism/issues/48) | Connect GitHub, import or create repositories, stage, commit, fetch, fast-forward and push reviewed changes. |

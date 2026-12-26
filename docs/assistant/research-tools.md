---
title: "Research tools"
description: "Compare studies, check a citation, review a draft or prepare a journal submission."
order: 5
status: unreleased
---

## Choose a command or skill

Type `/` at the start of a chat message to see **Commands** and **Skills**. Filter by name or description, then click a result or use the arrow keys and press **Enter** or **Tab**. Choosing a research skill prepares an editable draft. Check the question and sources before sending. Use `@` to attach project files.

Prism also lists custom skills from `SKILL.md` files under `.agents/skills` and `.codex/skills` in the project or your home directory. A skill named **House Style** appears as `/house-style`. Project skills take precedence over personal skills with the same name. If a slash name is already taken, look for a numbered suffix such as `/review-2`.

## Literature review

Choose `/literature-review`. Write the research question and use **Add sources**, drag files, or choose project documents with `@`. Inspect and remove individual attachments before sending. The skill compares the studies in a read-only turn using the selected papers. It identifies unavailable sources and requests PDF page numbers when available. Prism links an unambiguous BibTeX key by filename stem or a matching `file` field. Check the returned locations against the original papers.

For example, ask “Compare the measurement methods in these two papers. Report the wavelength range and cite the page for each value.”

## Citation verification

Select a claim with its citations and choose **Citation Verification** in the editor or `/citation-verification` in chat. Inspect the matched documents, use **Add sources** for missing evidence, and use **Resolve** after changing keys. A document must be readable to serve as evidence. If the scope contains only metadata, Prism explains the gap locally without requesting a model response.

## AI Reviewer

Choose `/ai-reviewer` to prepare an advisory review of a selection or previously attached materials. With no selection or attachments, it offers the active manuscript. Review the source chips and edit the question before sending. The response prioritizes findings with locations and concrete revisions. Request any edits in a separate turn after checking the evidence.

## Journal formatting

Open the main TeX document. Choose `/journal-formatting` and attach the actual template or submission instructions with **Add guidelines** or `@`. Review the proposed preamble change before approving it. If you edited the manuscript after attaching it, select the skill again to refresh the snapshot.

Recompile and compare page size, margins and title treatment with the journal’s instructions. Check the submission requirements yourself before sending a manuscript.

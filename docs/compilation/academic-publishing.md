---
title: "Prepare a submission ZIP"
description: "Review the source files for arXiv or a journal and compile the archive offline before sharing it."
order: 6
status: unreleased
---

## Choose the submission type

Save your edits and finish any pending reviews. Choose **File → Submit…** or search for **Academic Publishing** in the command palette. The command also works from a separate PDF window. Prism opens the submission dialog in the editor.

Check the main document and compiler. If either is wrong, close the dialog and change the [compiler settings](/docs/compilation/offline-compilers). Choose a destination and click **Continue**.

| Destination | Bibliography | Manuscript PDF |
| --- | --- | --- |
| **arXiv** | Prefers a freshly generated `.bbl`. If one is unavailable, the referenced `.bib` files stay selected. | Kept separate. PDF figures can still be included. |
| **Journal submission** | Selects the referenced `.bib` files and the new `.bbl` when available. | Select the generated PDF in the file list if the journal asks for it. |

Prism runs a full build in a temporary folder even when [draft preview](/docs/compilation/draft-mode) is on. The checks use local resources and never request a download. Your editor preview, PDF and SyncTeX map stay in place.

## Review the files

Open **Problems** to inspect the build and source checks. Select a problem with an available source location to leave the dialog and go to the corresponding line. After making changes, save and run **Submit…** again.

On **Files**, check the paths, sizes and reasons for inclusion. The main document stays selected. You can change the bibliography selection, remove unneeded files and add supplementary material. In particular, check figures, fonts and data loaded through macros or calculated paths. Press Tab to switch between **Files** and **Problems**. Use the up and down arrows to move through the list. Press Space to select a file or collapse a folder, and Enter on a problem to open its source.

For example, a project named `canopy` might use `main.tex`, `chapters/results.tex`, `figures/shade.pdf` and `sources.bib`. With a successful bibliography build, the default arXiv ZIP contains the first three files and `main.bbl`. It preserves the chapter and figure folders without adding a `canopy/` folder around them.

Check the contents before sharing. Source comments stay in the files. Selecting a `.bib` file includes **every entry**, including uncited records from a linked Zotero library. Prism uses the local copy and does not refresh linked files. Hidden paths, symbolic links, Git and Prism history, build logs, stale auxiliary files and recognizable credentials are excluded. The scan cannot identify all private information. A submission snapshot supports up to 10,000 source files and 1 GiB.

## Verify and export

1. Choose **Verify package**. Prism creates the ZIP, extracts it to a clean folder and compiles those files with the selected engine.
2. Check the result and any warnings. Choose **Preview** or press P to read the PDF built from the ZIP. Use the left and right arrows to change pages. Choose **Fit width** or press W to read smaller text. Check figures, citations and pagination against the journal’s instructions.
3. Choose **Export ZIP** and a new filename, such as `canopy-arxiv.zip` or `canopy-journal.zip`. Use **Show in folder** to locate the archive.

Prism saves the verified archive on your computer. It does not open a submission site or upload any files. The publisher’s compiler, available packages and requirements may differ. Submit the file yourself through the destination’s usual process.

## Recover from a failed check

Use **Back** to restore a missing chapter, bibliography or figure, then verify again. For a missing package, close the dialog and [prepare the project for offline use](/docs/compilation/offline-compilers#prepare-a-project-for-offline-use). If the project, main document or compiler changes, prepare a new submission.

If you need the archive despite a failed local compilation, select **Continue**, read the warning and explicitly choose **Export unverified ZIP**. The archive may be incomplete. You can cancel at any time before saving. An invalid archive or a changed project requires a new check.

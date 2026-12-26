---
title: "Version control with Git"
description: "Initialize a repository, stage selected changes and record a milestone."
order: 2
status: unreleased
---

## Open a repository

Open **Tools → Advanced Git** or choose [Settings → Integrations → Advanced Git](/docs/reference/find-settings#manage-integrations). Open the root folder of an existing checkout or choose **Initialize Git** to create a local repository on `main`. Opening, saving, compiling and reviewing assistant edits leave Git history alone. Prism uses your project's Git repository and ignores older private history folders.

![Changes on the main branch](/version.webp)

## Make a commit

1. Save the files you want to include. Under **Changes**, click a file to review its diff. Use **+** to stage it and **−** to unstage it, or use **Stage all** and **Unstage all**. Git ignore rules apply to untracked files. Add generated PDFs and other build outputs to `.gitignore` if you want to keep them local.
2. Enter a message and click **Commit** to record the staged content with your Git identity. Configure `user.name` and `user.email` in Git first. Edits made after staging remain in your working tree. You can work offline.

For a manuscript project, choose a specific message such as `Correct angle units in Table 2`. To keep generated files out of the commit, add these patterns to the project’s `.gitignore` if they match your build outputs.

```text
/main.pdf
*.synctex.gz
```

## Inspect a milestone

Open **Advanced Git → History** to inspect commits and compare each with its first parent. Right-click a commit to **Create tag…** or **Preview restore…**. A confirmed restore changes project files, including deletions, while keeping HEAD and the index intact. Review the result in **Changes** before committing it.

The clock above the PDF opens [Project History](/docs/collaboration/project-history), which keeps local snapshots independently of Git commits.

Use [branches and tags](/docs/collaboration/branches) to mark a submission or [sync](/docs/collaboration/sync) when your commit is ready to share.

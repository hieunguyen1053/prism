---
title: "Sync with a remote"
description: "Fetch incoming work and preview the changes you intend to publish."
order: 7
status: unreleased
---

## Inspect the destination

Choose **Tools → Advanced Git** and open **Sync** to inspect the current branch, local files and the last fetched commit. Prism uses your configured upstream or the current branch name on the default remote. **Fetch** checks for updates without changing your manuscript. Select a file under **Incoming** or **Outgoing** to preview committed text.

For a guided review of selected manuscript files on GitHub, see [GitHub Sync](/docs/collaboration/github-sync).

## Pull or push

- **Pull…** asks before fast-forwarding the current branch. Save the editor, finish pending reviews and commit or set aside tracked changes first. If the branch advances during confirmation, review the new commits. Resolve divergent branches and conflicts with Git.
- **Push…** asks before publishing the displayed branch and its committed history. Your working files, staged edits, tags and discussions are separate. Use **Comments** to exchange discussion history explicitly.
- Use a configured HTTPS or SSH remote with Git on your PATH. For HTTPS, sign in through Git Credential Manager on Windows, the Keychain helper on macOS or the libsecret helper on Linux. For SSH, configure your agent and verify the host in Git first. Absolute local remotes work offline.

## Check what will be shared

Keep old `.prism/` folders and credentials out of Git. Publication checks reachable history for private paths and common credential patterns, including files removed in later commits. Always review the outgoing history yourself. Use Git directly for signed commits, custom hooks, a separate push destination, shallow repository, symbolic links, submodules or unsupported files.

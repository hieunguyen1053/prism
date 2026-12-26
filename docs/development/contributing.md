---
title: "Contribute to Prism"
description: "Report an issue or prepare a focused code or documentation change."
order: 4
status: published
---

## Report a security vulnerability

[Send a private report on GitHub](https://github.com/hieunguyen1053/prism/security/advisories/new). Keep vulnerability details out of public issues and pull requests. See the [security policy](https://github.com/hieunguyen1053/prism/security/policy) for what to include.

## Report a problem

Bug reports, focused pull requests, and reproducible build reports are welcome. Open an [issue](https://github.com/hieunguyen1053/prism/issues) before starting a large change so its scope can be discussed. Keep application UI, business logic, document readers and assistant tool execution in Rust and GPUI.

Include the version or commit, operating system, steps to reproduce, expected result and actual result. A minimal TeX file is especially useful for compiler issues. Remove private text, access tokens and personal paths from your report.

## Prepare a pull request

1. Fork [Prism](https://github.com/hieunguyen1053/prism) and create a branch for one change.
2. Read [AGENTS.md](https://github.com/hieunguyen1053/prism/blob/main/AGENTS.md). Use the repository scripts to [build](/docs/development/build-from-source) and [test](/docs/development/testing).
3. Add a regression test for a bug. For visible changes, include a screenshot with sample content.
4. Update [the affected guides](/docs/development/writing-documentation) in the same pull request.
5. Describe the user-facing result and list the checks you ran and platforms you tested.

## License and support

Prism is licensed under [AGPL-3.0-only](https://github.com/hieunguyen1053/prism/blob/main/LICENSE). Preserve third-party notices and include license information for new assets.

Prism is maintained as an open-source project. Sponsorship helps fund cross-platform CI, release maintenance, and ongoing development. If Prism is useful to you or your organization, you can [sponsor the maintainer on GitHub](https://github.com/sponsors/hieunguyen1053).

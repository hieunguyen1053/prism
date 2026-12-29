# Prism

**A native LaTeX workspace with live PDF preview and an optional AI assistant.**

[Website](https://prism.logitropic.com) · [Documentation](https://prism.logitropic.com/docs) · [Downloads](https://prism.logitropic.com/#download) · [Roadmap](ROADMAP.md)

[![Desktop CI](https://github.com/hieunguyen1053/prism/actions/workflows/desktop.yml/badge.svg?branch=main)](https://github.com/hieunguyen1053/prism/actions/workflows/desktop.yml)
[![Release workflow](https://github.com/hieunguyen1053/prism/actions/workflows/release.yml/badge.svg)](https://github.com/hieunguyen1053/prism/actions/workflows/release.yml)
[![License: AGPL-3.0-only](https://img.shields.io/badge/License-AGPL--3.0--only-blue.svg)](LICENSE)
[![Sponsor](https://img.shields.io/badge/Sponsor-GitHub%20Sponsors-ea4aaa?logo=githubsponsors)](https://github.com/sponsors/hieunguyen1053)

![Prism editing a research paper alongside the compiled PDF](https://prism.logitropic.com/light.webp)

Prism brings your source files, references and PDF into one desktop application. Open a local project, start from a template or work with a multi-file manuscript. Editing and compiling work without an AI account.

## Highlights

- Start with one of 15 offline templates and choose from 19 interface languages.
- Write LaTeX with a searchable project, a chapter outline and reference previews.
- Compile with Tectonic and inspect pages rendered by MuPDF. The development build also includes pdfLaTeX and LuaLaTeX compatibility through ReTeX.
- Organize sources with BibTeX and Zotero.
- Recover a draft with [Project History](docs/collaboration/project-history.md) or review commits with [GitHub Sync](docs/collaboration/github-sync.md).
- Connect an eligible ChatGPT account or an OpenAI-compatible API and review proposed edits before keeping them.

Prism is written in Rust with GPUI. Project files stay on your machine. When you use Chat, the selected provider receives the conversation and relevant context. Read about [privacy and data sharing](https://prism.logitropic.com/docs/reference/privacy).

## Get started

[Download Prism 1.0.2](https://github.com/hieunguyen1053/prism/releases/tag/v1.0.2) for macOS on Apple Silicon, Windows 11 x64 or Ubuntu 24.04 amd64. Check the [installation guide](https://prism.logitropic.com/docs/getting-started/installation) for signing details, SHA-256 verification and upgrades.

1. Create a project or open the folder containing your main TeX file.
2. Edit the source and choose **Recompile** to preview the PDF.
3. Follow [Your first PDF](https://prism.logitropic.com/docs/getting-started/first-project) for a complete example.

For GitHub Sync, [set up a public OAuth client ID](https://prism.logitropic.com/docs/collaboration/github#builds-without-a-client-id).

## Build from source

Install Rust stable and the [platform dependencies](https://prism.logitropic.com/docs/development/build-from-source). Clone the repository and run the wrapper from the project root.

```sh
git clone https://github.com/hieunguyen1053/prism.git
cd prism
```

### macOS and Linux

```sh
scripts/prism bootstrap
scripts/prism check --locked
scripts/prism run --locked
```

### Windows

Use Developer PowerShell for Visual Studio.

```powershell
.\scripts\prism.ps1 bootstrap
.\scripts\prism.ps1 check --locked
.\scripts\prism.ps1 run --locked
```

For release packages, run `scripts/prism package` or `.\scripts\prism.ps1 package`. Output goes to `dist/`. See [testing and releases](https://prism.logitropic.com/docs/development/testing).

## Contributing

We welcome reproducible [bug reports](https://github.com/hieunguyen1053/prism/issues), focused pull requests and documentation improvements. [Report security vulnerabilities privately](SECURITY.md). Read the [contributing guide](https://prism.logitropic.com/docs/development/contributing) and [AGENTS.md](AGENTS.md). User guides live in [docs/](https://github.com/hieunguyen1053/prism/tree/main/docs).

[Sponsor Prism](https://github.com/sponsors/hieunguyen1053) to support cross-platform testing, releases and ongoing development.

## License

Prism is licensed under [AGPL-3.0-only](LICENSE). See [third-party notices](licenses/) and the licenses bundled in release packages for GPUI, MuPDF, Tectonic, ReTeX, tex-fmt and other dependencies.

---
title: "Install Prism"
description: "Download Prism 1.0.0 for macOS, Windows or Ubuntu, verify your installer and open your first project."
order: 1
status: published
---

Choose your platform below and [verify the download](#verify-the-download) before opening it. The [Prism 1.0.0 release notes](https://github.com/hieunguyen1053/prism/releases/tag/v1.0.0) include file sizes and signing details.

**Upgrading from Alpha 1?** Save your work, quit Prism and back up important projects. After installing, open the folder containing your main TeX file. There is no need to import your manuscripts.

## macOS

[Download for Apple Silicon (DMG)](https://github.com/hieunguyen1053/prism/releases/download/v1.0.0/Prism-1.0.0-macOS-arm64.dmg)

1. Open the disk image. Drag **Prism** to **Applications**. If you are upgrading, replace the previous copy.
2. Eject the disk image, then open Prism from Applications.

The app has an ad hoc signature. The disk image is unsigned and Apple has not notarized this build. If macOS blocks it, read [Apple’s guidance on downloaded apps](https://support.apple.com/en-us/102445) before deciding whether to open it.

## Windows

[Download for Windows 11 x64 (Setup EXE)](https://github.com/hieunguyen1053/prism/releases/download/v1.0.0/Prism-1.0.0-Windows-x64-Setup.exe)

Run Setup for your account and open **Prism** from Start. If you still have a **Prism Alpha** shortcut, use the new **Prism** shortcut for 1.0.0. Both the installer and app are unsigned, so Windows may show an unknown publisher warning.

If Windows reports a missing `VCRUNTIME` or `MSVCP` DLL, install the [Microsoft Visual C++ v14 Redistributable for x64](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist?view=msvc-170) and reopen Prism.

## Ubuntu

[Download for Ubuntu 24.04 LTS amd64 (DEB)](https://github.com/hieunguyen1053/prism/releases/download/v1.0.0/Prism-1.0.0-Ubuntu-24.04-amd64.deb)

Open a terminal in your download directory. The following command installs the unsigned local package or upgrades an existing `prism-latex` installation.

```sh
sudo apt install ./Prism-1.0.0-Ubuntu-24.04-amd64.deb
prism-latex
```

You can also open **Prism** from your applications menu. Use a Wayland or X11 session with a compatible graphics driver.

## Verify the download

Download [SHA256SUMS.txt](https://github.com/hieunguyen1053/prism/releases/download/v1.0.0/SHA256SUMS.txt). Run the command for your platform in the download directory and compare its output with the line for your installer.

```sh
# macOS
shasum -a 256 Prism-1.0.0-macOS-arm64.dmg

# Ubuntu
sha256sum Prism-1.0.0-Ubuntu-24.04-amd64.deb
```

```powershell
Get-FileHash .\Prism-1.0.0-Windows-x64-Setup.exe -Algorithm SHA256
```

A matching hash checks for corruption. It does not verify the publisher’s identity. If the hashes differ, discard the file and download it again from the release page.

## Next steps

[Create your first PDF](/docs/getting-started/first-project) or [choose an offline template](/docs/getting-started/project-picker). You can write and compile locally without an account. For GitHub Sync, [set up a GitHub OAuth client ID](/docs/collaboration/github#builds-without-a-client-id) before connecting.

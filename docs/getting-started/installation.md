---
title: "Install Prism"
description: "Choose a desktop installer for Prism 1.0.0 Alpha 1, verify your download and launch the app."
order: 1
status: published
---

This public alpha is for testing. Try a sample or a copy of your manuscript and keep a separate backup. The [release notes](https://github.com/hieunguyen1053/prism/releases/tag/1.0.0-alpha.1) list the installer sizes and signing status.

## macOS

[Download for Apple Silicon (DMG)](https://github.com/hieunguyen1053/prism/releases/download/1.0.0-alpha.1/Prism-1.0.0-alpha.1-macOS-arm64.dmg)

1. Open the disk image. Drag **Prism** to **Applications**.
2. Eject the image, then open Prism from Applications.

The app has an ad hoc signature. The disk image is unsigned and Apple has not notarized this build. If macOS blocks it, read [Apple’s guidance on downloaded apps](https://support.apple.com/en-us/102445) before deciding whether to open it.

## Windows

[Download for Windows 11 x64 (EXE)](https://github.com/hieunguyen1053/prism/releases/download/1.0.0-alpha.1/Prism-1.0.0-alpha.1-Windows-x64-Setup.exe)

Run Setup for your account. Open **Prism Alpha** from the Start menu. Both the installer and app are unsigned, so Windows may show an unknown publisher warning.

If Windows reports a missing `VCRUNTIME` or `MSVCP` DLL, install the [Microsoft Visual C++ v14 Redistributable for x64](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist?view=msvc-170) and reopen Prism.

## Ubuntu

[Download for Ubuntu 24.04 LTS amd64 (DEB)](https://github.com/hieunguyen1053/prism/releases/download/1.0.0-alpha.1/Prism-1.0.0-alpha.1-Ubuntu-24.04-amd64.deb)

From a terminal in the download directory, install the local package.

```sh
sudo apt install ./Prism-1.0.0-alpha.1-Ubuntu-24.04-amd64.deb
prism-latex
```

You can also open **Prism** from your applications menu. Use a Wayland or X11 session with a compatible graphics driver.

## Verify the download

Before opening an installer, compare its hash with the matching line in [SHA256SUMS.txt](https://github.com/hieunguyen1053/prism/releases/download/1.0.0-alpha.1/SHA256SUMS.txt). Run the command for your platform in the download directory.

```sh
# macOS
shasum -a 256 Prism-1.0.0-alpha.1-macOS-arm64.dmg

# Ubuntu
sha256sum Prism-1.0.0-alpha.1-Ubuntu-24.04-amd64.deb
```

```powershell
Get-FileHash .\Prism-1.0.0-alpha.1-Windows-x64-Setup.exe -Algorithm SHA256
```

A matching hash checks for corruption. It does not verify the publisher’s identity. If the hashes differ, discard the file and download it again from the release page.

## Next steps

[Create your first PDF](/docs/getting-started/first-project). For features marked **Unreleased**, [build from source](/docs/development/build-from-source).

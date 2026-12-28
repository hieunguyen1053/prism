---
title: "Install Prism"
description: "Verify the Prism 1.0.2 installer and open Prism for the first time on macOS, Windows or Ubuntu."
order: 1
status: published
---

The [Prism 1.0.2 installers](https://github.com/hieunguyen1053/prism/releases/tag/v1.0.2) are unsigned. Your computer may ask you to approve Prism the first time you open it. Only continue if you trust the source. **Stop if your system reports malware or a damaged file.**

**Upgrading from 1.0.1 or earlier?** Save your work, quit Prism and back up important projects. Use the installer below once, then reopen the folder containing your main TeX file. You can [update from Prism](#update-from-prism) for future releases.

## Verify the download

1. Download [SHA256SUMS.txt](https://github.com/hieunguyen1053/prism/releases/download/v1.0.2/SHA256SUMS.txt) and the installer for [macOS](#macos), [Windows](#windows) or [Ubuntu](#ubuntu).
2. Run the checksum command in your platform’s section below, in the folder where you saved the installer.
3. Compare the 64 characters of the SHA-256 hash with the line for that filename in `SHA256SUMS.txt`. Uppercase and lowercase letters are equivalent.

**If the hashes differ, do not open the file.** Delete it and download it again from the release page. A matching hash checks file integrity. It does not verify the publisher’s identity.

## macOS

[Download for Apple Silicon (DMG)](https://github.com/hieunguyen1053/prism/releases/download/v1.0.2/Prism-1.0.2-macOS-arm64.dmg)

In Terminal, [verify the download](#verify-the-download) before opening the disk image.

```sh
shasum -a 256 Prism-1.0.2-macOS-arm64.dmg
```

Open the DMG and drag **Prism** to **Applications**. Replace the previous copy if you are upgrading. Eject the disk image, then open **Prism** from **Applications**.

### If Gatekeeper blocks Prism

Prism has an ad hoc signature. Apple has not notarized this build. If macOS cannot verify the developer or check Prism for malicious software, approve this copy only if you trust its source and the checksum matches. **Stop if macOS says Prism is damaged or will damage your computer.**

1. Dismiss the alert with **Done** or **Cancel**.
2. Open **Apple menu → System Settings → Privacy & Security**. Scroll down to **Security**.
3. Find the message about **Prism** and click **Open Anyway**. If you see **Open** first, click it to reveal **Open Anyway**.
4. Confirm that the prompt names Prism, authenticate if asked and choose **Open**. You can now launch Prism normally from **Applications**.

The option appears for [about an hour after the first attempt](https://support.apple.com/guide/mac-help/open-a-mac-app-from-an-unknown-developer-mh40616/mac). If it is missing, try opening Prism again and return to **Privacy & Security**. On a managed Mac, ask your administrator. Leave [Gatekeeper](https://support.apple.com/en-us/102445) enabled.

## Windows

[Download for Windows 11 x64 (Setup EXE)](https://github.com/hieunguyen1053/prism/releases/download/v1.0.2/Prism-1.0.2-Windows-x64-Setup.exe)

In PowerShell, [verify the download](#verify-the-download).

```powershell
(Get-FileHash .\Prism-1.0.2-Windows-x64-Setup.exe -Algorithm SHA256).Hash
```

Double-click the installer and finish Setup for your account. Open **Prism** from **Start**. If you still have a **Prism Alpha** shortcut, use the new **Prism** shortcut for 1.0.2.

### If SmartScreen shows “Windows protected your PC”

Both Setup and Prism are unsigned. Windows may list **Unknown publisher**. Use these steps only for a SmartScreen warning about an unrecognized app. **Stop if Windows detects a threat.**

1. Select **More info** and check that the filename is `Prism-1.0.2-Windows-x64-Setup.exe`.
2. If you trust the download and its checksum matches, select **Run anyway**.
3. Finish Setup and open **Prism** from **Start**.

If **Run anyway** is unavailable or [Smart App Control](https://support.microsoft.com/en-us/windows/security/threat-malware-protection/smart-app-control-frequently-asked-questions) blocks the installer, stop. Keep Windows security protections on and ask your administrator if the PC is managed.

If Windows reports a missing `VCRUNTIME` or `MSVCP` DLL, install the [Microsoft Visual C++ v14 Redistributable for x64](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist?view=msvc-170) and reopen Prism.

## Ubuntu

[Download for Ubuntu 24.04 LTS amd64 (DEB)](https://github.com/hieunguyen1053/prism/releases/download/v1.0.2/Prism-1.0.2-Ubuntu-24.04-amd64.deb)

Open a terminal in your download directory and [verify the download](#verify-the-download).

```sh
sha256sum Prism-1.0.2-Ubuntu-24.04-amd64.deb
```

If the checksum matches and you trust the source, use APT to install the unsigned local package or upgrade an existing `prism-latex` installation.

```sh
sudo apt install ./Prism-1.0.2-Ubuntu-24.04-amd64.deb
```

Once installation finishes, open **Prism** from your applications menu or run `prism-latex`. Use a Wayland or X11 session with a compatible graphics driver.

## Update from Prism

Starting with Prism 1.0.2, you can check for a new version, install it and reopen your projects from inside the app.

![General settings showing automatic update checks, the installed version and the Check for Updates button](/update-settings.png)

1. Wait for the new version notification or choose **Help → Check for Updates…**. You can also check from **Settings → General → Updates** next to the installed version. Select **Release notes** to review the changes. Closing the notification skips automatic reminders for that version. You can still check manually.
2. Finish active builds, assistant replies and sync operations in all windows. Save or clear pending chat, commit and comment drafts. Finish entering credentials in Settings, close dialogs and resolve any save conflicts.
3. Choose **Update and restart**. Prism saves open documents and confirms that the version, installer size and SHA-256 still match the offer you accepted. It downloads the installer and checks its size and SHA-256 against GitHub’s release metadata and the published checksum list. Select **×** during the download to cancel.
4. Approve any system permission prompt if you trust the release. Prism tests the new app, replaces the current installation and reopens your projects. If new work arrived during the download, finish it and confirm the restart again.

Use a writable copy of **Prism.app** on Apple Silicon, the per-user Setup installation on Windows x64, or the installed `prism-latex` package on Ubuntu 24.04 amd64. Ubuntu uses [`pkexec`](https://packages.ubuntu.com/noble/pkexec) to request permission to run APT. If you skipped recommended packages during installation, install `pkexec` with APT and restart Prism to enable updates. Source builds and portable Windows or Linux archives can display release notes but cannot update themselves.

If Prism cannot verify an update, it keeps the current version. Select **Retry** to check for a fresh offer and review the version before accepting. If verification keeps failing, stay on your current version and report the problem. A checksum confirms that the bytes match the release. It cannot establish the publisher’s identity.

For other installation failures, check your network, available disk space and installation permissions, then choose **Retry**. Keep operating system protections enabled.

Prism checks for stable releases daily. Turn off **Check for updates automatically** under **Settings → General → Updates** to check manually. Installation always requires your approval.

## Next steps

[Create your first PDF](/docs/getting-started/first-project) or [choose an offline template](/docs/getting-started/project-picker). You can write and compile locally without an account. For GitHub Sync, [set up a GitHub OAuth client ID](/docs/collaboration/github#builds-without-a-client-id) before connecting.

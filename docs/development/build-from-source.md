---
title: "Build from source"
description: "Set up the native Rust and GPUI application on macOS, Windows or Linux."
order: 1
status: published
---

## Check prerequisites

| Platform | Requirements |
| --- | --- |
| macOS | Apple Silicon, Xcode with Metal tools, Rust stable, and `uv` |
| Windows | Windows 11 x64, Rust stable for MSVC, Visual Studio Build Tools with **Desktop development with C++**, LLVM/Clang with `libclang.dll`, and Developer PowerShell for Visual Studio |
| Linux | Ubuntu 24.04 x86_64, Rust stable, C/C++ build tools, CMake, and the GPUI system libraries below |

Install Git on all platforms. On macOS, open Xcode to finish installing its components and verify `xcrun --find metal`. On Windows, set `LIBCLANG_PATH` to the folder containing `libclang.dll` if it cannot be found.

## Compiler build dependencies (unreleased)

Use the Prism wrapper for the first compiler check or build on each platform. It verifies the SHA-256 checksums of `tectonic` and `tectonic_bundles`, then applies `patches/tectonic-zip9.patch` to copies under `.work`. This lets the compiler use the same `zip` 9 release as the desktop app. The wrapper leaves Cargo's registry unchanged.

For an offline build, prepare these copies first or keep both original crate archives in Cargo's download cache. The wrapper honors `--offline` and `--frozen`.

On Apple Silicon, install the native libraries used by the embedded compiler. The packaging script copies the required dynamic libraries into the application.

```sh
brew install pkgconf freetype graphite2 libpng icu4c zlib bzip2
```

On Windows, install Python 3.11 or later for build scripts and set `VCPKG_ROOT` to the directory containing the `vcpkg.exe` you use. Run the following command in Developer PowerShell.

```powershell
vcpkg install --triplet x64-windows-static-md fontconfig freetype graphite2 icu
```

The Windows wrapper checks the `retex-bib` archive against the compiler lockfile and unpacks it under `.work` with a Windows-safe name for `aux.rs`. Cargo uses this local copy for the compiler. The first build needs the crate in Cargo's download cache or an internet connection.

On Ubuntu 24.04, install the system packages used by CI.

```sh
sudo apt update
sudo apt install build-essential cmake pkg-config curl git unzip \
  libfontconfig-dev libwayland-dev libxkbcommon-dev libxcb1-dev \
  libxkbcommon-x11-dev libx11-dev libxcb-shape0-dev libxcb-xfixes0-dev \
  libvulkan1 libdbus-1-dev bubblewrap python3 \
  libicu-dev libgraphite2-dev libfreetype-dev libpng-dev libssl-dev
```

The optional assistant Bash tool uses `bubblewrap`. Linux builds enable both GPUI's Wayland and X11 backends.

## Get the source

```sh
git clone https://github.com/hieunguyen1053/prism.git
cd prism
```

The first bootstrap downloads pinned helpers. Keep the checkout on a disk with enough room for Rust dependencies and native build artifacts. The wrappers keep build data in `target` and `.work` and handle disk maintenance.

## Run the application

```sh
# macOS and Linux
scripts/prism bootstrap
scripts/prism check --locked
scripts/prism run --locked
```

```powershell
# Windows, from Developer PowerShell for Visual Studio
.\scripts\prism.ps1 bootstrap
.\scripts\prism.ps1 check --locked
.\scripts\prism.ps1 run --locked
```

Open a sample project and choose **Recompile**. Check that the editor and PDF preview appear. GitHub sign-in in a custom build can use a [public OAuth client ID](/docs/collaboration/github#builds-without-a-client-id).

## Package a build

For a release package, run `scripts/prism package` on macOS or Linux, or `.\scripts\prism.ps1 package` on Windows. The package scripts verify the app and archive before placing output in `dist`.

| Target | Archive |
| --- | --- |
| macOS arm64 | `Prism-macOS-arm64.zip` |
| Windows x64 | `Prism-Windows-x64.zip` |
| Ubuntu x86_64 | `Prism-Linux-x86_64.tar.gz` |

CI also builds [desktop installers](/docs/getting-started/installation) from the verified packages. See [Testing and releases](/docs/development/testing#continuous-integration) for the extra tools and checks. Building the website is independent of the native desktop build.

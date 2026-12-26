#!/bin/bash
# Assemble the three installer artifacts on Linux. This step needs no credentials.
set -euo pipefail
version=$(awk -F '"' '/^version = / {print $2; exit}' Cargo.toml)
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
notes="$PWD/packaging/releases/$version.md"
test -s "$notes"
cd "${1:?Expected a directory of installer artifacts}"
files=("Prism-$version-macOS-arm64.dmg" "Prism-$version-Windows-x64-Setup.exe" "Prism-$version-Ubuntu-24.04-amd64.deb")
shopt -s nullglob
assets=(*.dmg *.exe *.deb *.sha256)
[[ ${#assets[@]} == 6 ]] || { echo "Expected three installers and their hashes." >&2; exit 1; }
for file in "${files[@]}"; do
  [[ -s "$file" && ! -L "$file" && -f "$file.sha256" && ! -L "$file.sha256" ]]
  # Git Bash may mark the binary with an asterisk and use CRLF.
  sha256sum "$file" | cmp - <(tr -d '\r' < "$file.sha256" | sed 's/ \*/  /')
done
sha256sum "${files[@]}" > SHA256SUMS.txt
sha256sum -c SHA256SUMS.txt

base="https://github.com/${GITHUB_REPOSITORY:-hieunguyen1053/prism}/releases/download/v$version"
download() {
  local size
  size=$(wc -c < "$2" | awk '{printf "%.1f", $1 / 1048576}')
  printf '| %s | [Download %s](%s/%s) · %s MiB | %s |\n' "$1" "$3" "$base" "$2" "$size" "$4"
}
{
  cat "$notes"
  printf '\n## Downloads\n\n| Platform | Installer | Signing status |\n| --- | --- | --- |\n'
  download 'macOS · Apple Silicon' "${files[0]}" 'DMG' 'Ad hoc app signature. Unsigned disk image. No Apple notarization.'
  download 'Windows 11 · x64' "${files[1]}" 'Setup EXE' 'Unsigned installer and application.'
  download 'Ubuntu 24.04 LTS · amd64' "${files[2]}" 'DEB' 'Unsigned local package.'
  printf '\n[SHA-256 checksums](%s/SHA256SUMS.txt) · [Installation guide](https://prism.logitropic.com/docs/getting-started/installation) · [Source](https://github.com/%s/tree/v%s)\n' "$base" "${GITHUB_REPOSITORY:-hieunguyen1053/prism}" "$version"
} > RELEASE.md

#!/bin/bash
# Create a disk image from the verified Apple Silicon package.
set -euo pipefail
cd -P "$(dirname "$0")/.."
version=$(awk -F '"' '/^version = /{print $2;exit}' Cargo.toml)
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && ! -L .work && ! -L dist ]]
[[ "$(cat dist/.prism-package)" == "com.logitropic.prism $version" ]]
[[ "$(plutil -extract CFBundleShortVersionString raw dist/Prism.app/Contents/Info.plist)" == "$version" ]]
stage=$(mktemp -d "$PWD/.work/dmg-XXXXXXXX")
image="Prism-$version-macOS-arm64.dmg"
finish() {
  if [[ -n "${mounted:-}" ]]; then hdiutil detach "$stage/mount" || return 1; fi
  rm -r -- "$stage"
}
trap finish EXIT
mkdir "$stage/disk" "$stage/mount"
ditto dist/Prism.app "$stage/disk/Prism.app"
ln -s /Applications "$stage/disk/Applications"
hdiutil create -fs HFS+ -volname "Prism $version" -format UDZO \
  -srcfolder "$stage/disk" "$stage/$image"
hdiutil verify "$stage/$image"
hdiutil attach -nobrowse -readonly -mountpoint "$stage/mount" "$stage/$image"
mounted=yes
[[ "$(readlink "$stage/mount/Applications")" == /Applications ]]
ditto "$stage/mount/Prism.app" "$stage/Prism.app"
hdiutil detach "$stage/mount"
mounted=
scripts/test-bundle.sh "$stage/Prism.app"
[[ ! -e "dist/$image" && ! -L "dist/$image" ]] || { echo "Already exists: dist/$image" >&2; exit 1; }
mv "$stage/$image" dist/

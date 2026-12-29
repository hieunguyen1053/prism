#!/bin/bash
set -euo pipefail
cd -P "$(dirname "$0")/.."
[[ ! -L dist && ! -L .work && ! -L .work/staging ]] || exit 2
mkdir -p .work/staging dist
stage=$(mktemp -d "$PWD/.work/staging/package-XXXXXXXX")
trap 'rm -r -- "$stage"' EXIT
export COPYFILE_DISABLE=1
# Exercise the shipped worker even when the GPUI harness needs a debug app.
export PRISM_COMPILER_PROFILE=release
scripts/bootstrap.sh
case "${1:-release}" in
  release) scripts/cargo.sh build --release --locked; profile=release ;;
  --test)
    scripts/cargo.sh test --release --locked --manifest-path crates/prism-compiler/Cargo.toml
    scripts/cargo.sh build --features visual-tests --locked
    profile=debug ;;
  *) echo "Usage: scripts/prism package [--test]" >&2; exit 2 ;;
esac
scripts/cargo.sh metadata --locked --offline --format-version 1 --filter-platform aarch64-apple-darwin >"$stage/dependencies.json"
scripts/cargo.sh metadata --manifest-path crates/prism-compiler/Cargo.toml --locked --offline --format-version 1 --filter-platform aarch64-apple-darwin >"$stage/compiler.json"
app="$stage/Prism.app"
res="$app/Contents/Resources"
py="$PWD/.work/python/cpython-3.13.18-macos-aarch64-none"
version=$(awk -F '"' '/^version = /{print $2;exit}' Cargo.toml)
mkdir -p "$app/Contents/MacOS" "$res/licenses" "$res/tex-cache"
install -m 755 "target/$profile/prism" "$app/Contents/MacOS/prism"
cp packaging/Info.plist "$app/Contents/Info.plist"
plutil -replace CFBundleShortVersionString -string "$version" "$app/Contents/Info.plist"
cp assets/Prism.icns "$res/"
cp LICENSE licenses/*.txt "$res/licenses/"
"$py/bin/python3" -I -B scripts/notices.py "$stage/dependencies.json" "$stage/compiler.json" "$res/licenses/Dependencies.txt"
install -m 755 .work/vendor/prism-compiler .work/vendor/tex-fmt "$res/"
"$py/bin/python3" -I -B scripts/compiler-libraries.py "$app"
rsync -r --exclude='*.lock' --exclude='*.prefetch' .work/vendor/tex-cache/ "$res/tex-cache/"
# Other accounts must be able to read the bundled formats in /Applications.
chmod -R u=rwX,go=rX "$res/tex-cache"

# Default to ad hoc for local builds. Only use an identity explicitly supplied
# for a release. Tests never request access to a signing key.
identity=-
if [[ "$profile" == release && -n "${PRISM_CODESIGN_IDENTITY:-}" ]]; then
  identity=$PRISM_CODESIGN_IDENTITY
fi
while IFS= read -r -d '' file; do
  codesign --force --timestamp=none --sign "$identity" "$file"
done < <(find "$app/Contents/Frameworks" "$res" -type f \( -name '*.so' -o -name '*.dylib' \) -print0)
for exe in "$res/prism-compiler" "$res/tex-fmt"; do
  codesign --force --timestamp=none --sign "$identity" "$exe"
done
codesign --force --timestamp=none --sign "$identity" "$app"
scripts/test-bundle.sh "$app"

source_zip=Prism-source.zip
"$py/bin/python3" -I -B scripts/source.py "$stage/$source_zip"
if [[ "$profile" = debug ]]; then
  scripts/test-gui.sh "$app/Contents/MacOS/prism"
  echo "The development test app was verified and will now be removed."
  exit 0
fi
# Only replace an earlier Prism build produced by this script.
archive=Prism-macOS-arm64.zip
outputs=(Prism.app "$archive" "$archive.sha256" "$source_zip" "$source_zip.sha256" .prism-package)
if [[ -L dist/.prism-package ]] || { [[ -e dist/.prism-package ]] && {
    [[ ! -f dist/.prism-package ]] || ! grep -Eq '^com\.logitropic\.prism [0-9]+\.[0-9]+\.[0-9]+$' dist/.prism-package;
  }; }; then
  echo "Unexpected marker in dist." >&2; exit 2
fi
for name in "${outputs[@]}"; do
  item="dist/$name"
  [[ ! -L "$item" ]] || { echo "Refusing symlink: $item" >&2; exit 2; }
  if [[ -e "$item" && ! -f dist/.prism-package ]]; then
    echo "A file already exists outside the Prism build output: $item" >&2; exit 1
  fi
  [[ "$name" == Prism.app || ! -e "$item" || -f "$item" ]] || exit 2
done
if [[ -e dist/Prism.app ]]; then
  [[ "$(plutil -extract CFBundleIdentifier raw dist/Prism.app/Contents/Info.plist)" == com.logitropic.prism ]] || exit 2
fi
ditto -c -k --norsrc --keepParent "$app" "$stage/$archive"
for name in "$archive" "$source_zip"; do
  unzip -tq "$stage/$name"
  (cd "$stage"; shasum -a 256 "$name" >"$name.sha256")
done
ditto -x -k "$stage/$archive" "$stage/Archive Test"
scripts/test-bundle.sh "$stage/Archive Test/Prism.app"
printf 'com.logitropic.prism %s\n' "$version" >"$stage/.prism-package"
if [[ -d dist/Prism.app ]]; then
  programs=$(ps -A -o comm=)
  if grep -Fq "$PWD/dist/Prism.app/" <<<"$programs"; then
    echo "Prism in dist is running. Kept the current app." >&2; exit 1
  fi
fi
# Restore every previous output if a move or checksum fails. Keep unrelated
# files in dist, and keep the backup if recovery itself is interrupted.
backup=$(mktemp -d "$PWD/dist/.previous-XXXXXXXX")
rollback() {
  local rv=$? name
  trap - EXIT
  for name in "${outputs[@]}"; do
    if [[ ! -e "$stage/$name" && -e "dist/$name" ]]; then mv "dist/$name" "$stage/$name"; fi
    if [[ -e "$backup/$name" ]]; then mv "$backup/$name" "dist/$name"; fi
  done
  rmdir "$backup"
  rm -r -- "$stage"
  exit "$rv"
}
trap rollback EXIT
for name in "${outputs[@]}"; do
  if [[ -e "dist/$name" ]]; then mv "dist/$name" "$backup/$name"; fi
  mv "$stage/$name" "dist/$name"
done
(cd dist; shasum -a 256 -c "$archive.sha256" "$source_zip.sha256")
trap 'rm -r -- "$stage"' EXIT
rm -r -- "$backup"
echo "Prism $version for Apple Silicon"
du -sh dist/Prism.app "dist/$archive" "dist/$source_zip"

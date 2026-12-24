#!/bin/bash
# Make project-private copies. Never patch the Cargo registry or other checkouts.
set -euo pipefail
cd -P "$(dirname "$0")/.."
# The local copies exist only to patch the macOS GPUI backend. Linux and
# Windows use the matching crates.io platform implementations unchanged.
[[ "$(uname -s)" == Darwin ]] || exit 0
cache="${CARGO_HOME:-$HOME/.cargo}/registry/cache"
overrides="$PWD/.work/gpui-src"
[[ ! -L .work && ! -L "$overrides" ]] || exit 2
mkdir -p "$overrides"
for name in gpui gpui_platform_apple; do
  archive="$name-0.3.0"
  dest="$overrides/$archive"
  file="patches/$archive.patch"
  sha=$(awk -v package="$name" '$1=="name" {matchname=$3=="\""package"\""} matchname && $1=="checksum" {gsub(/"/,"",$3);print $3;exit}' Cargo.lock)
  [[ "${#sha}" == 64 && ! -L "$dest" ]] || exit 2
  signature="$sha:$(shasum -a 256 "$file" | awk '{print $1}')"
  if [[ -e "$dest/.prism-build" && "$(cat "$dest/.prism-build")" = "$signature" ]]; then continue; fi
  tmp=$(mktemp -d "$overrides/unpack.XXXXXX")
  trap 'rm -r -- "$tmp"' EXIT
  package="$tmp/$archive.crate"
  for candidate in "$cache"/*/"$archive.crate"; do
    if [[ -f "$candidate" ]]; then package=$candidate; break; fi
  done
  if [[ ! -f "$package" ]]; then
    curl --fail --location --silent --show-error --retry 3 --proto '=https' \
      "https://static.crates.io/crates/$name/$archive.crate" -o "$package"
  fi
  if [[ "$(shasum -a 256 "$package" | awk '{print $1}')" != "$sha" ]]; then
    echo "Crate hash mismatch for $archive" >&2; exit 1
  fi
  tar -xzf "$package" -C "$tmp"
  patch -s -f -p1 -d "$tmp/$archive" < "$file"
  printf '%s\n' "$signature" > "$tmp/$archive/.prism-build"
  if [[ -d "$dest" ]];then
    [[ -f "$dest/Cargo.toml" && -e "$dest/.prism-build" ]] || { echo "Unexpected directory $dest" >&2; exit 1; }
    mv "$dest" "$tmp/old"
  fi
  mv "$tmp/$archive" "$dest"
  rm -r -- "$tmp"
  trap - EXIT
done
# gpui_platform_apple finds this sibling to generate Metal bindings.
if [[ ! -e "$overrides/gpui" ]]; then ln -s gpui-0.3.0 "$overrides/gpui"; fi
[[ "$(readlink "$overrides/gpui")" = gpui-0.3.0 ]] || exit 2

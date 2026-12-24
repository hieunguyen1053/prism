#!/bin/bash
# Prepare Linux helpers only inside this checkout.
set -euo pipefail
cd -P "$(dirname "$0")/.."
[[ "$(uname -sm)" == 'Linux x86_64' ]] || {
  echo "Use Ubuntu 24.04 x86_64 for the supported Linux build." >&2
  exit 1
}
for tool in rustc cargo cc cmake pkg-config curl tar sha256sum; do
  command -v "$tool" >/dev/null || { echo "Missing build tool: $tool" >&2; exit 1; }
done
for d in .work .work/tmp .work/vendor .work/vendor/tex-cache; do
  [[ ! -L "$d" ]] || { echo "Unexpected symlink: $d" >&2; exit 2; }
done
mkdir -p .work/tmp .work/logs .work/vendor .work/vendor/tex-cache
tmp=$(mktemp -d "$PWD/.work/tmp/bootstrap-linux-XXXXXXXX")
trap 'rm -r -- "$tmp"' EXIT

install_archive() {
  local name=$1 archive=$2 expected=$3 url=$4 kind=$5
  local dest="$PWD/.work/vendor/$name" file="$tmp/$archive"
  [[ ! -L "$dest" && ! -d "$dest" ]] || { echo "Unexpected helper path: $dest" >&2; exit 2; }
  echo "Downloading $name for Linux x86_64"
  curl --silent --show-error --fail --location --retry 3 --proto '=https' "$url" -o "$file"
  [[ "$(sha256sum "$file" | awk '{print $1}')" == "$expected" ]] || {
    echo "Bad $name download" >&2
    exit 1
  }
  mkdir "$tmp/unpack-$name"
  if [[ "$kind" == tar ]]; then
    tar -xzf "$file" -C "$tmp/unpack-$name" "$name"
  else
    unzip -q "$file" -d "$tmp/unpack-$name"
  fi
  local extracted
  extracted=$(find "$tmp/unpack-$name" -type f -name "$name" -print -quit)
  [[ -n "$extracted" && ! -L "$extracted" ]] || { echo "Missing $name in release archive" >&2; exit 1; }
  chmod 755 "$extracted"
  mv -f "$extracted" "$dest"
  "$dest" --version
}

install_archive tectonic \
  tectonic-0.17.0-x86_64-unknown-linux-gnu.tar.gz \
  1a715688baf591e650c8aeb160ae934e181685eecbb38b317de30b269ac5d606 \
  'https://github.com/tectonic-typesetting/tectonic/releases/download/tectonic%400.17.0/tectonic-0.17.0-x86_64-unknown-linux-gnu.tar.gz' \
  tar
install_archive tex-fmt \
  tex-fmt-x86_64-linux.tar.gz \
  3176d9f05ab7b2cabf718c72a840be450ace045f88cd2b00899f22686f3d8907 \
  'https://github.com/WGUNDERWOOD/tex-fmt/releases/download/v0.6.0/tex-fmt-x86_64-linux.tar.gz' \
  tar

scripts/tex-cache.sh
echo "Linux dependencies ready."

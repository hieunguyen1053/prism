#!/bin/bash
# Build the private typesetter in its own Cargo workspace. The project's
# wrapper sets the common target directory and holds the maintenance lock.
set -euo pipefail
cd -P "$(dirname "$0")/.."
[[ -d .work/active && ! -L .work/vendor ]] || { echo "Use scripts/prism bootstrap" >&2; exit 2; }
mkdir -p .work/vendor
dest=.work/vendor/prism-compiler
[[ ! -L "$dest" && ! -d "$dest" ]] || exit 2
manifest=crates/prism-compiler/Cargo.toml
profile=${1:-debug}
args=()
case "$profile" in
  release) args+=(--release) ;;
  debug) ;;
  *) exit 2 ;;
esac
# Local builds often run after maintenance has reclaimed target/. Reuse
# the staged debug tool only while its inputs are unchanged.
if [[ "$profile" == debug && -x "$dest" && -f "$dest.debug" ]] &&
   [[ -f .work/tectonic-zip9/.prism-build ]] &&
   [[ -z "$(find crates/compiler-protocol crates/prism-compiler scripts/build-compiler.sh scripts/cargo.sh \
      scripts/prepare-compiler.py patches/tectonic-zip9.patch -type f -newer "$dest.debug" -print -quit)" ]]; then
  exit 0
fi
scripts/cargo.sh build --manifest-path "$manifest" --locked ${args[@]+"${args[@]}"}
tmp=$(mktemp .work/vendor/compiler-XXXXXXXX)
trap 'rm -f -- "$tmp"' EXIT
install -m 755 "target/$profile/prism-compiler" "$tmp"
[[ "$("$tmp" </dev/null)" == "Prism compiler 2" ]]
rm -f "$dest.debug"
mv -f "$tmp" "$dest"
if [[ "$profile" == debug ]]; then touch "$dest.debug"; fi

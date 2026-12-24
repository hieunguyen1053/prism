#!/bin/bash
# Native app resources and development-only tooling belong to this checkout.
set -euo pipefail
cd -P "$(dirname "$0")/.."
[[ "$(uname -sm)" == 'Darwin arm64' ]] || { echo "Build on an Apple Silicon Mac." >&2; exit 1; }
for tool in rustc cargo uv clang xcrun shasum curl patch; do
  command -v "$tool" >/dev/null || { echo "Missing build tool: $tool" >&2; exit 1; }
done
xcrun -f clang >/dev/null
for d in .work .work/tools .work/tmp .work/tools/env .work/vendor .work/python .work/vendor/tex-cache; do
  [[ ! -L "$d" ]] || { echo "Unexpected symlink: $d" >&2; exit 1; }
done
mkdir -p .work/{tools,tmp,logs,vendor}
tmp=$(mktemp -d "$PWD/.work/tmp/bootstrap-XXXXXXXX")
trap 'rm -r -- "$tmp"' EXIT
checksum() { shasum -a 256 "$1" | awk '{print $1}'; }
install_helper() {
  local name=$1 bin_sha=$2 archive_sha=$3 url=$4
  local dest="$PWD/.work/vendor/$name"
  [[ ! -L "$dest" && ! -d "$dest" ]] || exit 2
  if [[ -x "$dest" && "$(checksum "$dest")" = "$bin_sha" ]]; then return; fi
  echo "Downloading $name"
  curl --silent --show-error --fail --location --retry 3 --proto '=https' "$url" -o "$tmp/$name.tgz"
  [[ "$(checksum "$tmp/$name.tgz")" = "$archive_sha" ]] || { echo "Bad $name download" >&2; exit 1; }
  tar -xzf "$tmp/$name.tgz" -C "$tmp" "$name"
  [[ -f "$tmp/$name" && ! -L "$tmp/$name" && "$(checksum "$tmp/$name")" = "$bin_sha" ]] || exit 1
  chmod 755 "$tmp/$name"
  mv -f "$tmp/$name" "$dest"
}
install_helper tectonic \
  b52b5a730e2b0b33087304f7720f649603953f270a6b1c88bb031e1ae01f7f9c \
  a3f1cac7c5678f01661a92212f58480ae3b0634115d880dbc59e2953ded45667 \
  'https://github.com/tectonic-typesetting/tectonic/releases/download/tectonic%400.17.0/tectonic-0.17.0-aarch64-apple-darwin.tar.gz'
install_helper tex-fmt \
  e9512d4b6fe1123ee610203575f72b91ba666194d973fa6892aa191b969f45d3 \
  5e1e84eb040cf3b5ebfa3cda86b7fcbf7e76cc95d3ceef16646104df4c4290db \
  'https://github.com/WGUNDERWOOD/tex-fmt/releases/download/v0.6.0/tex-fmt-aarch64-macos.tar.gz'

# Development only: CMake, offline notices, source ZIP and loopback GUI fixture.
py="$PWD/.work/python/cpython-3.13.18-macos-aarch64-none/bin/python3"
if [[ ! -x "$py" || "$("$py" -V)" != 'Python 3.13.18' ]]; then
  uv python install --no-config --no-bin 3.13.18
fi
[[ "$("$py" -V)" == 'Python 3.13.18' ]]
if [[ ! -x .work/tools/env/bin/python ]]; then
  uv venv --no-config --python "$py" .work/tools/env
fi
if [[ ! -x .work/tools/env/bin/cmake ]]; then
  uv pip install --no-config --python .work/tools/env/bin/python --only-binary :all: 'cmake==4.5.1'
fi
scripts/prepare-gpui.sh
scripts/tex-cache.sh
echo "Prism dependencies ready."

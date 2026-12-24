#!/bin/bash
set -euo pipefail
cd -P "$(dirname "$0")/.."
if [[ "$(uname -s)" == Darwin ]]; then
  scripts/prepare-gpui.sh
  export PRISM_NATIVE_GPUI=1
  paths='paths=[".work/gpui-src/gpui-0.3.0",".work/gpui-src/gpui_platform_apple-0.3.0"]'
  # cargo-clippy starts a second Cargo process, so forward the override to it.
  if [[ "${1:-}" = clippy ]]; then
    shift
    exec cargo clippy --config "$paths" "$@"
  fi
  exec cargo --config "$paths" "$@"
fi
exec cargo "$@"

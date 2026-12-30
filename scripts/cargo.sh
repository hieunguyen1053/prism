#!/bin/bash
set -euo pipefail
cd -P "$(dirname "$0")/.."
# A root build also starts a separate Cargo invocation for the compiler.
if [[ " $* " == *" --offline "* || " $* " == *" --frozen "* ]]; then
  export CARGO_NET_OFFLINE=true
fi
if [[ "$*" == *prism-compiler/Cargo.toml* ]]; then
  python3 -I -B scripts/prepare-compiler.py
fi
case "${1:-}" in
  check)
    if [[ "$*" != *--manifest-path* && "$*" != *prism-compiler-protocol* ]]; then
      args=(--manifest-path crates/prism-compiler/Cargo.toml --tests --locked)
      scripts/cargo.sh check "${args[@]}"
    fi ;;
  test|build|run)
    if [[ "$*" != *--manifest-path* && "$*" != *prism-compiler-protocol* ]]; then
      profile=${PRISM_COMPILER_PROFILE:-debug}
      if [[ " $* " == *" --release "* ]]; then profile=release; fi
      scripts/build-compiler.sh "$profile"
    fi ;;
esac
if [[ "$(uname -s)" == Darwin ]]; then
  # ICU 76+ headers require C++17. Keep the override local to this build.
  export CXXFLAGS_aarch64_apple_darwin="${CXXFLAGS_aarch64_apple_darwin:-${CXXFLAGS:-}} -std=c++17"
  export PATH="$PWD/.work/tools/texdeps/bin:$PATH"
  export PKG_CONFIG_PATH="${PKG_CONFIG_PATH:+$PKG_CONFIG_PATH:}$PWD/.work/tools/texdeps/lib/pkgconfig:/opt/homebrew/opt/icu4c/lib/pkgconfig:/opt/homebrew/opt/zlib/lib/pkgconfig:/opt/homebrew/opt/bzip2/lib/pkgconfig:/opt/homebrew/lib/pkgconfig"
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

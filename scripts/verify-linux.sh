#!/bin/bash
set -euo pipefail
cd -P "$(dirname "$0")/.."
scripts/bootstrap-linux.sh
scripts/cargo.sh fmt --all -- --check
scripts/cargo.sh fmt --manifest-path crates/prism-compiler/Cargo.toml --all -- --check
scripts/cargo.sh test --locked --manifest-path crates/prism-compiler/Cargo.toml
scripts/cargo.sh check --locked --features visual-tests
echo "Prism Linux compile verification complete."

#!/bin/bash
set -euo pipefail
cd -P "$(dirname "$0")/.."
scripts/bootstrap.sh
scripts/test-disk.sh
scripts/cargo.sh fmt --all -- --check
scripts/cargo.sh fmt --manifest-path crates/prism-compiler/Cargo.toml --all -- --check
scripts/cargo.sh test --locked --manifest-path crates/prism-compiler/Cargo.toml
scripts/cargo.sh test --locked --features visual-tests
scripts/cargo.sh build --locked --features visual-tests
scripts/test-gui.sh
scripts/test-gui.sh target/debug/prism zotero
scripts/test-gui.sh target/debug/prism updates
echo "Prism verification complete."

#!/bin/bash
set -euo pipefail
cd -P "$(dirname "$0")/.."
scripts/bootstrap.sh
scripts/test-disk.sh
scripts/cargo.sh fmt --all -- --check
scripts/cargo.sh test --locked --features visual-tests
scripts/cargo.sh build --locked --features visual-tests
scripts/test-gui.sh
scripts/test-gui.sh target/debug/prism zotero
echo "Prism verification complete."

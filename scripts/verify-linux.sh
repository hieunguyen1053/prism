#!/bin/bash
set -euo pipefail
cd -P "$(dirname "$0")/.."
scripts/bootstrap-linux.sh
scripts/cargo.sh fmt --all -- --check
scripts/cargo.sh check --locked --features visual-tests
echo "Prism Linux compile verification complete."

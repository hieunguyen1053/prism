#!/bin/bash
set -euo pipefail
cd -P "$(dirname "$0")/.."
exec python3 -I -B scripts/tex-cache.py "$@"

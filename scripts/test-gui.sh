#!/bin/bash
set -euo pipefail
cd -P "$(dirname "$0")/.."
[[ ! -L .work && ! -L .work/visual-temp ]]
mkdir -p .work/visual-temp
dir=$(mktemp -d "$PWD/.work/visual-temp/gui-XXXXXXXX")
mkdir "$dir/home"
touch "$dir/exercise"
trap '[[ -z "${server:-}" ]] || { kill "$server" 2>/dev/null || true; wait "$server" 2>/dev/null || true; }' EXIT
py="$PWD/.work/python/cpython-3.13.18-macos-aarch64-none/bin/python3"
"$py" -I -B -u tests/agent_server.py > "$dir/url" 2>"$dir/server.log" &
server=$!
for ((attempt=0;attempt<100;attempt++)); do
  [[ ! -s "$dir/url" ]] || break
  sleep 0.05
done
grep -q '^http://127.0.0.1:[0-9]*/v1$' "$dir/url"
echo "GPUI test directory: $dir"
export PRISM_HOME="$dir/home" PRISM_SCENE=exercise PRISM_SCREENSHOT="$dir/native.png"
unset OPENAI_API_KEY
app=("${1:-target/debug/prism}")
if [[ "${2:-}" == menu-bar ]]; then
  export PRISM_TEST_MENU_BAR=1
  touch "$dir/menu-activity"
elif [[ "${2:-}" == language ]]; then
  mkdir -p "$dir/projects"
  cp -R tests/fixtures/paper-vietnamese "$dir/projects/sample"
  touch "$dir/language-activity"
  app+=("$dir/projects/sample")
elif [[ "${2:-}" == zotero || "${2:-}" == chat || "${2:-}" == git || "${2:-}" == menu || "${2:-}" == mcp || "${2:-}" == timeline ]]; then
  mkdir -p "$dir/projects"
  cp -R tests/fixtures/paper-standard "$dir/projects/sample"
  touch "$dir/${2}-activity"
  app+=("$dir/projects/sample")
fi
run_exercise() {
  "$py" -I -B - "${app[@]}" <<'PY'
import subprocess, sys
subprocess.run(sys.argv[1:], check=True, timeout=90)
PY
  [[ -e "$dir/passed" ]] && [[ ! -s "$dir/server.log" ]] || { cat "$dir/server.log"; exit 1; }
}
run_exercise
if [[ "${2:-}" == language ]]; then
  # Start a fresh process on the same temporary profile. Also exercise the
  # in-window menu bar used by Windows and Linux.
  mv "$dir/passed" "$dir/language-restart"
  export PRISM_TEST_MENU_BAR=1
  run_exercise
fi
echo "Native GUI and agent integration passed."
if [[ "${PRISM_KEEP_SHOTS:-0}" != 1 ]]; then rm -r -- "$dir"; fi

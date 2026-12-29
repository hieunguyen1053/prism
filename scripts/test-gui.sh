#!/bin/bash
set -euo pipefail
cd -P "$(dirname "$0")/.."
[[ ! -L .work && ! -L .work/visual-temp ]]
mkdir -p .work/visual-temp
dir=$(mktemp -d "$PWD/.work/visual-temp/gui-XXXXXXXX")
echo $$ >"$dir/runner.pid"
mkdir "$dir/home"
touch "$dir/exercise"
finish_gui_test() {
  if [[ -n "${server:-}" ]]; then
    kill "$server" 2>/dev/null || true
    wait "$server" 2>/dev/null || true
  fi
  rm -f -- "$dir/runner.pid"
}
trap finish_gui_test EXIT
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
case "${2:-}" in
  menu-bar)
    export PRISM_TEST_MENU_BAR=1
    touch "$dir/menu-activity"
    ;;
  design|chat|skills|git|menu|mcp|outline|manuscript|publishing|problems|timeline|versions|integrations|zotero|language|updates)
    fixture=paper-standard
    if [[ "$2" == language ]]; then fixture=paper-vietnamese; fi
    mkdir -p "$dir/projects"
    cp -R "tests/fixtures/$fixture" "$dir/projects/sample"
    touch "$dir/$2-activity"
    app+=("$dir/projects/sample")
    ;;
esac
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

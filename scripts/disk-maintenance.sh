#!/bin/bash
# Only disposable paths belonging to this checkout may be removed.
set -euo pipefail
cd -P "$(dirname "$0")/.."
root=$PWD
[[ "$root" != / && -f Cargo.toml && -f scripts/prism && ! -L target && ! -L .work ]] || {
  echo "Refusing unexpected project or symlinked build root." >&2
  exit 2
}
mode=${1:-status}
case "$mode" in status|dry-run|clean|auto) ;; *) echo 'Usage: disk-maintenance.sh status|dry-run|clean|auto' >&2; exit 2;; esac
gib=1048576
free_kb() { df -Pk . | awk 'NR==2 {print $4}'; }
used_kb() { 
  local paths=()
  for d in target .work; do if [[ -d "$d" ]]; then paths+=("$d"); fi; done
  if [[ ${#paths[@]} == 0 ]]; then echo 0; else du -sk "${paths[@]}" | awk '{s+=$1} END {printf "%.0f\n",s}'; fi
}
measure() { free=$(free_kb); used=$(used_kb); }
report() {
  awk -v f="$free" -v u="$used" -v b="$gib" 'BEGIN {printf "Prism build data %.2f GiB, disk available %.2f GiB\n",u/b,f/b}'
}
measure
report
[[ "$mode" != status ]] || exit 0
if [[ "$mode" == auto && $used -le $((10*gib)) && $free -ge $((20*gib)) ]]; then exit 0; fi
if [[ "$mode" != dry-run ]]; then
  if [[ -d .work/active ]] || pgrep -x cargo >/dev/null || pgrep -x rustc >/dev/null; then
    echo 'Build in progress. Cleanup deferred.'
    [[ $free -ge $((10*gib)) ]] && exit 0
    exit 1
  fi
  mkdir -p .work
  mkdir .work/cleaning || { echo 'Another cleanup is active.' >&2; exit 1; }
  trap 'rmdir .work/cleaning' EXIT
  [[ ! -d .work/active ]] || exit 1
fi
before=$free
for item in .work/tmp .work/staging .work/visual-temp .work/uv-cache .work/tex-work .work/logs/old target/debug/incremental target/release/incremental target/doc target/release target/debug target; do
  if [[ "$mode" == auto && $used -le $((6*gib)) && $free -ge $((20*gib)) ]]; then break; fi
  [[ -e "$item" ]] || continue
  path=$root/$item
  while [[ "$path" != "$root" ]]; do
    if [[ -L "$path" ]]; then echo "Refusing symlink: $path" >&2; exit 2; fi
    path=$(dirname "$path")
  done
  if [[ "$item" == .work/visual-temp || "$item" == .work/tex-work ]]; then
    # The GUI exercise uses both its own fixture and the debug TeX cache.
    for marker in .work/visual-temp/gui-*/runner.pid; do
      [[ -f "$marker" && ! -L "$marker" && ! -L "${marker%/*}" ]] || continue
      if read -r runner <"$marker" && [[ "$runner" =~ ^[1-9][0-9]*$ ]] && kill -0 "$runner" 2>/dev/null; then
        echo "Keeping $item while a GUI exercise is running."
        continue 2
      fi
    done
  fi
  if [[ "$item" == target* ]]; then
    if [[ ! -f target/CACHEDIR.TAG ]] || ! grep -q 'Signature: 8a477f597d28d172789f06886806bc55' target/CACHEDIR.TAG; then
      echo 'Refusing unmarked target directory.' >&2; exit 2
    fi
    # A user can run a built Prism directly, after cargo has already exited.
    # Compare executable paths only, without looking at any process arguments.
    if ! programs=$(ps -A -o comm=); then
      echo "Cannot check running applications. Skipping $item." >&2
      continue
    fi
    if grep -Fq "$root/$item/" <<< "$programs"; then
      echo "Keeping $item while an executable in it is running."
      continue
    fi
  fi
  if [[ "$mode" == dry-run ]]; then echo "Would clean $item"; continue; fi
  echo "Cleaning $item"
  if [[ "$item" == target ]]; then
    CARGO_TARGET_DIR="$root/target" CARGO_BUILD_BUILD_DIR="$root/target" cargo clean --frozen --target-dir "$root/target"
  else
    rm -r -- "$root/$item"
  fi
  measure
done
if [[ "$mode" != dry-run ]]; then
  report
  awk -v d="$((free-before))" -v b="$gib" 'BEGIN {printf "Free space change %+.2f GiB\n",d/b}'
fi
if [[ "$mode" == auto && $free -lt $((10*gib)) ]]; then
  echo "Less than 10 GiB free after cleanup. Build paused." >&2; exit 1
fi

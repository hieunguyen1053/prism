#!/bin/bash
# Warm only from sources included with Prism. Never build a distribution using
# the user's cache or the contents of an open project.
set -euo pipefail
cd -P "$(dirname "$0")/.."
[[ ! -L .work && ! -L .work/logs && ! -L .work/vendor && ! -L .work/vendor/tex-cache ]] || exit 2
mkdir -p .work/{logs,vendor/tex-cache}
# A standalone preview rebuild can overlap maintenance of the shared .work/tmp.
tmp=$(mktemp -d "$PWD/.work/tex-check-XXXXXXXX")
trap 'rm -r -- "$tmp"' EXIT
export TECTONIC_CACHE_DIR="$PWD/.work/vendor/tex-cache"
engine="$PWD/.work/vendor/tectonic"
for src in tests/fixtures/*/main.tex tests/tex-resources/*.tex assets/templates/*/main.tex; do
  name=$(basename "$src" .tex)
  if [[ "$name" = main ]]; then name=$(basename "$(dirname "$src")"); fi
  if [[ "$src" = assets/templates/* ]]; then name="template-$name"; fi
  echo "Checking TeX resources for $name"
  mkdir -p "$tmp/$name"
  if [[ "$src" = assets/templates/* ]]; then
    cp -R "$(dirname "$src")/." "$tmp/$name/"
  else
    cp "$src" "$tmp/$name/main.tex"
    for bib in "$(dirname "$src")"/*.bib; do
      if [[ -f "$bib" ]]; then cp "$bib" "$tmp/$name/"; fi
    done
  fi
  log="$PWD/.work/logs/tex-$name.log"
  compile_tex() {
    (cd "$tmp/$name"; "$engine" --untrusted --color never --synctex "$@" main.tex) >"$log" 2>&1 || return 1
    # A missing .bst can leave a successful PDF with unresolved citations.
    [[ "$src" != assets/templates/* ]] || ! grep -q 'errors were issued by BibTeX' "$log"
  }
  if ! compile_tex --only-cached; then
    if [[ "${1:-}" = --offline ]]; then tail -24 "$log" >&2; exit 1; fi
    echo "Fetching missing TeX resources"
    fetched=false
    for attempt in 1 2 3; do
      if compile_tex; then fetched=true; break; fi
    done
    if [[ "$fetched" != true ]] || ! compile_tex --only-cached; then tail -24 "$log" >&2; exit 1; fi
  fi
  [[ -s "$tmp/$name/main.pdf" && -s "$tmp/$name/main.synctex.gz" ]]
  if [[ "${1:-}" = --previews && "$src" = assets/templates/* ]]; then
    cp "$tmp/$name/main.pdf" "$(dirname "$src").pdf"
  fi
done

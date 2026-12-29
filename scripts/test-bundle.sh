#!/bin/bash
set -euo pipefail
cd -P "$(dirname "$0")/.."
app=$(cd -P "${1:-dist/Prism.app}"; pwd)
bin="$app/Contents/MacOS/prism"
res="$app/Contents/Resources"
plutil -lint "$app/Contents/Info.plist"
codesign --verify --strict --deep --verbose=2 "$app"
[[ -s "$res/Prism.icns" && -x "$bin" && -s "$res/licenses/Dependencies.txt" ]]
if find "$res/tex-cache" \( -type d ! -perm -005 -o -type f ! -perm -004 \) | grep .; then
  echo "The TeX cache is not readable by other accounts." >&2
  exit 1
fi
for exe in "$bin" "$res/prism-compiler" "$res/tex-fmt" "$app/Contents/Frameworks/"*.dylib; do
  [[ -f "$exe" ]] || exit 1
  lipo "$exe" -verify_arch arm64
  if otool -L "$exe" | tail -n +2 | grep -Ev '^[[:space:]]*(/System/Library/|/usr/lib/|@loader_path/(\.\./Frameworks/)?[a-zA-Z0-9_.+-]+\.dylib )'; then
    echo "Unexpected non-system library in $exe" >&2; exit 1
  fi
done
if find "$app" \( -iname '*python*' -o -name '*.py' -o -name '*.pyc' -o -name '*.pyo' -o -name '*.pyd' -o -name 'agent-runtime' -o -name 'sdk' -o -name 'requirements.txt' -o -name '*.node' -o -name 'node_modules' -o -name 'Electron*' -o -name '*.asar' -o -name '.env' \) | grep .; then exit 1; fi
[[ ! -L .work && ! -L .work/tmp ]]
mkdir -p .work/tmp
tmp=$(mktemp -d "$PWD/.work/tmp/verify-XXXXXXXX")
trap 'rm -r -- "$tmp"' EXIT
(
  cd "$tmp"
  env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin HOME="$tmp" LANG=en_US.UTF-8 PRISM_HOME="$tmp/profile" "$bin" --self-check
)
codesign --verify --strict --deep "$app"
echo "Offline bundle checks passed."

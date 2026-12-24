#!/bin/bash
set -euo pipefail
cd -P "$(dirname "$0")/.."
[[ ! -L .work && ! -L .work/tmp && ! -L assets && ! -L assets/Prism.icns ]] || exit 2
mkdir -p .work/tmp
work=$(mktemp -d "$PWD/.work/tmp/icon-XXXXXXXX")
trap 'rm -r -- "$work"' EXIT
iconset="$work/Prism.iconset"
mkdir "$iconset"
{
  cat <<'SVG'
<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
  <rect width="1024" height="1024" rx="230" fill="#2D3748"/>
  <g transform="translate(512 512) scale(8.8) translate(-70 -83)">
SVG
  xmllint --xpath '/*[local-name()="svg"]/*[local-name()="defs" or local-name()="g"]' assets/logitropic.svg
  cat <<'SVG'
  </g>
</svg>
SVG
} >"$work/Prism.svg"

for spec in "16 16x16" "32 16x16@2x" "32 32x32" "64 32x32@2x" \
            "128 128x128" "256 128x128@2x" "256 256x256" \
            "512 256x256@2x" "512 512x512" "1024 512x512@2x"; do
  read -r size name <<<"$spec"
  sips -s format png -z "$size" "$size" "$work/Prism.svg" \
    --out "$iconset/icon_${name}.png" >/dev/null
done
iconutil -c icns -o "$work/Prism.icns" "$iconset"
iconutil -c iconset "$work/Prism.icns" -o "$work/roundtrip.iconset"
for spec in "16 16x16" "32 16x16@2x" "32 32x32" "64 32x32@2x" \
            "128 128x128" "256 128x128@2x" "256 256x256" \
            "512 256x256@2x" "512 512x512" "1024 512x512@2x"; do
  read -r size name <<<"$spec"
  png="$work/roundtrip.iconset/icon_${name}.png"
  [[ -s "$png" ]]
  width=$(sips -g pixelWidth "$png" | sed -n '2s/^.*: //p')
  [[ "$width" == "$size" ]]
done
mv "$work/Prism.icns" assets/Prism.icns
echo "Generated and verified assets/Prism.icns from assets/logitropic.svg."

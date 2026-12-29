#!/bin/bash
# Convert a verified Ubuntu package to a local .deb without installing it on the host.
set -euo pipefail
cd -P "$(dirname "$0")/.."
version=$(awk -F '"' '/^version = /{print $2;exit}' Cargo.toml)
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && ! -L .work && ! -L dist ]]
[[ "$(cat dist/.prism-package-linux)" == "com.logitropic.prism $version linux-x86_64" ]]
stage=$(mktemp -d "$PWD/.work/deb-XXXXXXXX")
trap 'rm -r -- "$stage"' EXIT
deb="Prism-$version-Ubuntu-24.04-amd64.deb"
root="$stage/package"
app="$root/usr/lib/prism-latex"
mkdir -p "$root/DEBIAN" "$root/usr/bin" "$app"
cp -a dist/Prism-Linux-x86_64/. "$app/"
ln -s ../lib/prism-latex/prism "$root/usr/bin/prism-latex"
desktop=packaging/com.logitropic.prism.desktop
desktop-file-validate "$desktop"
install -Dm644 "$desktop" "$root/usr/share/applications/com.logitropic.prism.desktop"
install -Dm644 LICENSE "$root/usr/share/doc/prism-latex/copyright"
python3 -I -B scripts/installer-icons.py "$root/usr/share/icons/hicolor"

# Derive linked libraries from all three binaries. GPUI also loads drivers at runtime.
linked=$(
  cd "$stage"
  mkdir debian
  printf 'Source: prism-latex\n\nPackage: prism-latex\nArchitecture: amd64\n' > debian/control
  dpkg-shlibdeps -O "$app/prism" "$app/resources/prism-compiler" "$app/resources/tex-fmt"
)
[[ "$linked" == shlibs:Depends=?* ]]
deps=${linked#shlibs:Depends=}
for lib in libvulkan1 libgl1 libwayland-client0 libxcb1 libxkbcommon-x11-0 libdbus-1-3; do
  [[ ", $deps," == *", $lib,"* || ", $deps," == *", $lib ("* ]] || deps+=", $lib"
done
cat > "$root/DEBIAN/control" <<CONTROL
Package: prism-latex
Version: $version
Section: editors
Priority: optional
Architecture: amd64
Maintainer: Hieu Nguyen <41591244+hieunguyen1053@users.noreply.github.com>
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: $deps
Recommends: bubblewrap, libsecret-1-0, pkexec
Homepage: https://prism.logitropic.com
Description: Native LaTeX editor with live PDF preview
 Write, compile and review manuscripts in Prism. Includes Tectonic, ReTeX,
 tex-fmt, offline templates and an optional AI assistant.
CONTROL
(cd "$root" && find usr -type f -print0 | sort -z | xargs -0 md5sum > DEBIAN/md5sums)
dpkg-deb --root-owner-group --build "$root" "$stage/$deb"
dpkg-deb --info "$stage/$deb"
dpkg-deb --extract "$stage/$deb" "$stage/install"
(cd "$stage/install" && md5sum --quiet -c "$root/DEBIAN/md5sums")
if find "$stage/install/usr" \( -type d ! -perm -005 -o -type f ! -perm -004 \) | grep .; then
  echo "The root-owned package must be readable by ordinary users." >&2
  exit 1
fi
PRISM_HOME="$stage/profile" "$stage/install/usr/bin/prism-latex" --self-check
[[ ! -e "dist/$deb" && ! -L "dist/$deb" ]] || { echo "Already exists: dist/$deb" >&2; exit 1; }
mv "$stage/$deb" dist/

#!/bin/bash
set -euo pipefail
cd -P "$(dirname "$0")/.."
[[ ! -L dist && ! -L .work && ! -L .work/staging ]] || exit 2
command -v python3 >/dev/null || { echo "Python 3 is needed for development-time license reporting." >&2; exit 1; }
PRISM_COMPILER_PROFILE=release scripts/bootstrap-linux.sh
mkdir -p .work/staging dist
stage=$(mktemp -d "$PWD/.work/staging/package-linux-XXXXXXXX")
trap 'rm -r -- "$stage"' EXIT
scripts/cargo.sh build --release --locked
scripts/cargo.sh metadata --locked --offline --format-version 1 \
  --filter-platform x86_64-unknown-linux-gnu >"$stage/dependencies.json"

scripts/cargo.sh metadata --manifest-path crates/prism-compiler/Cargo.toml --locked --offline --format-version 1 \
  --filter-platform x86_64-unknown-linux-gnu >"$stage/compiler.json"
version=$(awk -F '"' '/^version = /{print $2;exit}' Cargo.toml)
app="$stage/Prism-Linux-x86_64"
res="$app/resources"
mkdir -p "$res/licenses"
install -m 755 target/release/prism "$app/prism"
install -m 755 .work/vendor/prism-compiler "$res/prism-compiler"
install -m 755 .work/vendor/tex-fmt "$res/tex-fmt"
cp LICENSE licenses/*.txt "$res/licenses/"
python3 -I -B scripts/notices.py "$stage/dependencies.json" "$stage/compiler.json" "$res/licenses/Dependencies.txt"
cp -a .work/vendor/tex-cache "$res/tex-cache"
find "$res/tex-cache" -type f \( -name '*.lock' -o -name '*.prefetch' \) -delete
# Tectonic writes owner-only format files. The installed copy belongs to root.
chmod -R u=rwX,go=rX "$res/tex-cache"
cp assets/logitropic.svg "$res/prism.svg"
env -i PATH=/usr/bin:/bin HOME="$stage/home" TMPDIR="$stage" LANG=C.UTF-8 \
  PRISM_HOME="$stage/profile" "$app/prism" --self-check

archive=Prism-Linux-x86_64.tar.gz
tar -czf "$stage/$archive" -C "$stage" "Prism-Linux-x86_64"
tar -tzf "$stage/$archive" >/dev/null
(cd "$stage"; sha256sum "$archive" >"$archive.sha256")
mkdir "$stage/archive-check"
tar -xzf "$stage/$archive" -C "$stage/archive-check"
env -i PATH=/usr/bin:/bin HOME="$stage/home-extracted" TMPDIR="$stage" LANG=C.UTF-8 \
  PRISM_HOME="$stage/profile-extracted" \
  "$stage/archive-check/Prism-Linux-x86_64/prism" --self-check
printf 'com.logitropic.prism %s linux-x86_64\n' "$version" >"$stage/.prism-package-linux"

outputs=(Prism-Linux-x86_64 "$archive" "$archive.sha256" .prism-package-linux)
if [[ -L dist/.prism-package-linux ]] || {
  [[ -e dist/.prism-package-linux ]] && {
    [[ ! -f dist/.prism-package-linux ]] ||
      ! grep -Eq '^com\.logitropic\.prism [0-9]+\.[0-9]+\.[0-9]+ linux-x86_64$' dist/.prism-package-linux
  }
}; then
  echo "Unexpected Linux package marker in dist." >&2
  exit 2
fi
for name in "${outputs[@]}"; do
  [[ ! -L "dist/$name" ]] || { echo "Refusing symlink: dist/$name" >&2; exit 2; }
  if [[ -e "dist/$name" && ! -f dist/.prism-package-linux ]]; then
    echo "A file already exists outside the Prism Linux package: dist/$name" >&2
    exit 1
  fi
done

backup=$(mktemp -d "$PWD/dist/.previous-linux-XXXXXXXX")
rollback() {
  local status=$? name
  trap - EXIT
  for name in "${outputs[@]}"; do
    if [[ ! -e "$stage/$name" && -e "dist/$name" ]]; then mv "dist/$name" "$stage/$name"; fi
    if [[ -e "$backup/$name" ]]; then mv "$backup/$name" "dist/$name"; fi
  done
  rmdir "$backup"
  rm -r -- "$stage"
  exit "$status"
}
trap rollback EXIT
for name in "${outputs[@]}"; do
  if [[ -e "dist/$name" ]]; then mv "dist/$name" "$backup/$name"; fi
  mv "$stage/$name" "dist/$name"
done
(cd dist; sha256sum -c "$archive.sha256")
trap 'rm -r -- "$stage"' EXIT
rm -r -- "$backup"
echo "Prism $version for Ubuntu 24.04 x86_64"
du -sh dist/Prism-Linux-x86_64 "dist/$archive"

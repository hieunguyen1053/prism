#!/bin/bash
# Use an isolated toy checkout. Never test destructive operations on real builds.
set -euo pipefail
cd -P "$(dirname "$0")/.."
sandbox=$(mktemp -d)
trap 'rm -r -- "$sandbox"' EXIT
mkdir -p "$sandbox/repo/scripts" "$sandbox/bin" "$sandbox/other"
cp scripts/{prism,disk-maintenance.sh} "$sandbox/repo/scripts/"
cd "$sandbox/repo"
mkdir -p .work/tmp dist src target/debug/incremental target/release
echo 'keep' > dist/App.zip
echo 'keep' > ../other/data
echo 'fn main(){}' > src/main.rs
printf '[package]\nname="example"\nversion="1.0.0"\nedition="2024"\n' > Cargo.toml
echo 'Signature: 8a477f597d28d172789f06886806bc55' >target/CACHEDIR.TAG
echo data > target/debug/live
echo data > target/debug/incremental/temp
echo data > target/release/app
cat >../bin/df <<'D'
#!/bin/bash
echo 'Filesystem blocks used available percent mount'
echo "test 1 1 $((SPACE*1048576)) 90% /"
D
cat >../bin/du <<'D'
#!/bin/bash
if [[ -e target/release/app && "$LARGE" == 1 ]]; then echo '11534336 target'; else echo '100 target'; fi
D
printf '#!/bin/bash\nexit 1\n' >../bin/pgrep
printf '#!/bin/bash\necho "${PROCESS:-/bin/bash}"\n' >../bin/ps
chmod +x ../bin/*
export PATH="$sandbox/bin:$PATH" LARGE=0 SPACE=30
cleanup=scripts/disk-maintenance.sh
$cleanup status
$cleanup dry-run
$cleanup auto
[[ -e target/debug/incremental/temp && -e target/release/app ]]
mkdir .work/active
LARGE=1 $cleanup auto
[[ -e target/release/app ]]
rmdir .work/active
mkdir -p .work/visual-temp/gui-test .work/tex-work
echo $$ > .work/visual-temp/gui-test/runner.pid
echo data > .work/tex-work/input.tex
PROCESS="$PWD/target/release/app" LARGE=1 $cleanup auto
[[ -e target/release/app && ! -e target/debug ]]
[[ -e .work/visual-temp/gui-test/runner.pid && -e .work/tex-work/input.tex ]]
rm .work/visual-temp/gui-test/runner.pid
mkdir -p target/debug/incremental
echo data > target/debug/live
LARGE=1 $cleanup auto
[[ ! -e target/release && ! -e target/debug/incremental && -e target/debug/live ]]
[[ ! -e .work/visual-temp && ! -e .work/tex-work ]]
ln -s "$sandbox/other" target/release
if $cleanup clean; then exit 1; fi
unlink target/release
mv target/CACHEDIR.TAG .work/tag
if $cleanup clean; then exit 1; fi
mv .work/tag target/CACHEDIR.TAG
if SPACE=8 $cleanup auto; then exit 1; fi
[[ ! -e target/debug/live && -e ../other/data && -e dist/App.zip && -e src/main.rs ]]
ln -s "$sandbox/other" target
if $cleanup clean; then exit 1; fi
[[ -f ../other/data ]]
echo 'Disk safety checks passed.'

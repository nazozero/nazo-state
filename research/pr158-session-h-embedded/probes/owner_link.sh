set -eu
a=$1; mode=$2
root=${3:-$a}
libs="$root"/target-"$mode"/release/build
rlib=$(find "$libs/nazo-state" -name 'libnazo_state-*.rlib')
test -f "$rlib"
mkdir -p bin
rustc --edition=2024 -C debuginfo=1 -C opt-level=3 -C codegen-units=1 -C lto=thin owner.rs $(find "$libs" -name out -type d -printf '-Ldependency=%p\n'|sort -u) --extern nazo_state="$rlib" -o bin/$a-owner
sha256sum "$rlib" bin/$a-owner
readelf -n bin/$a-owner|grep 'Build ID' || echo 'no build ID'

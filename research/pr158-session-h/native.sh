set -e
for a in "$@"; do
    libs=$a/target/release/build
    rustc --edition=2024 -C debuginfo=1 -C opt-level=3 -C codegen-units=1 -C lto=thin native.rs $(find "$libs" -name out -type d -printf '-Ldependency=%p\n'|sort -u) --extern nazo_state=$(find "$libs/nazo-state" -name 'libnazo_state-*.rlib'|head -1) -o bin/native-$a
done

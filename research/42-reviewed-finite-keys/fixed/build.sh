#!/usr/bin/env bash
# Run with the timing lock held. WORK already contains the snapshot from ../build.py --reviewed.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(realpath "${1:?need build work dir}")
sources=$(realpath "${2:?need prepared sources dir}")
stamp="$work/fixed-work"
mkdir -p "$stamp/elf"
cp "$work/snapshot/acceptance/closed/main.rs" "$stamp/pre-fixed-main.rs"
cp "$work/snapshot/src/store.rs" "$stamp/pre-fixed-store.rs"
restore() {
    cp "$stamp/pre-fixed-main.rs" "$work/snapshot/acceptance/closed/main.rs"
    cp "$stamp/pre-fixed-store.rs" "$work/snapshot/src/store.rs"
}
trap restore EXIT
python3 "$here/make_driver.py" "$stamp/pre-fixed-main.rs" "$stamp/driver-fixed.rs"
cp "$stamp/driver-fixed.rs" "$work/snapshot/acceptance/closed/main.rs"
for arm in A B DL; do
    cp "$sources/$arm.rs" "$work/snapshot/src/store.rs"
    touch "$work/snapshot/src/lib.rs" "$work/snapshot/acceptance/closed/main.rs"
    cargo +1.100.0 build --offline --locked --release --manifest-path "$work/snapshot/acceptance/Cargo.toml" \
        --bin acceptance-closed --target-dir "$work/target" > "$stamp/build-$arm.log" 2>&1
    cp "$work/target/release/acceptance-closed" "$stamp/elf/$arm"
done

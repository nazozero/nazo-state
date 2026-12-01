#!/usr/bin/env bash
set -euo pipefail
cd /tmp/mkv87-final
mkdir -p source
tar xf base.tar -C source
mkdir -p source/examples evidence
cp fault.rs source/examples/write-boundary-fault.rs
cp gen_dispatch.py source/examples/gen_dispatch.py
gcc -O2 -Wall -Wextra -fPIC -shared -o fault.so fault.c
cd source
export CARGO_TARGET_DIR=/tmp/c78-exact-target
{
  rustc -vV
  cargo -V
  uname -a
  sha256sum Cargo.toml Cargo.lock src/{store,durable,commit,journal}.rs
  findmnt -T . -n -o FSTYPE || true
} > ../evidence/source-receipt.txt
cargo build --offline --locked --release --features persistence --example write-boundary-fault
cp "$CARGO_TARGET_DIR/release/examples/write-boundary-fault" ../fault-bin
cd ..
python3 verify.py ./fault-bin ./fault.so witness
cp witness/result.json evidence/fault-results.json
cd source
for arity in 1 31 63; do
  python3 ../gen_dispatch.py "$arity" examples/write-boundary-arity.rs
  cargo build --offline --locked --release --features fixed-clock --example write-boundary-arity
  elf="$CARGO_TARGET_DIR/release/examples/write-boundary-arity"
  saved="../dispatch-$arity"
  cp "$elf" "$saved"
  objcopy --strip-all "$saved" "$saved-stripped"
  sha256sum examples/write-boundary-arity.rs "$saved" "$saved-stripped" > "../evidence/dispatch-$arity.sha256"
  size -A "$saved" > "../evidence/dispatch-$arity.sections"
  wc -c "$saved" "$saved-stripped" > "../evidence/dispatch-$arity.bytes"
  nm -C "$saved" | grep 'write_boundary_arity::fixed' | wc -l > "../evidence/dispatch-$arity.symbols"
  for n in $(seq 1 "$arity"); do
    "$saved" memory "$n" del ignored >/dev/null
    "$saved" sync "$n" del "../arity-datadir-$arity-$n" >/dev/null
    if [ "$n" -le 31 ]; then
      "$saved" memory "$n" put ignored >/dev/null
      "$saved" sync "$n" put "../arity-datadir-$arity-$n" >/dev/null
    fi
  done
  echo "ELF $arity alive all arities Memory + Sync; put <=31, del <=63" >> ../evidence/dispatch-verified.txt
done


#!/usr/bin/env bash
set -euo pipefail
study=$(cd "$(dirname "$0")" && pwd)
root=${1:?directory containing final1 and delclock sources plus matching rlibs}
driver=${2:?pristine F native.rs}
out=${3:?new build directory}
mkdir "$out"
out=$(cd "$out" && pwd)
python3 "$study/finite.py" "$driver" "$out/finite.rs"
cc -shared -fPIC -O2 "$study/clock.c" -ldl -o "$out/libnazo_clock_count.so"
for name in final1 delclock; do
  release="$root/$name/target/release"
  flags=(--edition=2024 -Copt-level=3 -Clto=thin -Ccodegen-units=1 -Cdebuginfo=1 --extern "nazo_state=$release/libnazo_state.rlib")
  while IFS= read -r dir; do flags+=(-L "dependency=$dir"); done < <(find "$release" -name '*.rlib' -printf '%h\n' | sort -u)
  rustc +1.100.0 "${flags[@]}" --crate-name native "$out/finite.rs" -o "$root/$name-finite"
  rustc +1.100.0 "${flags[@]}" "$study/proof.rs" -L "$out" -l nazo_clock_count -o "$out/$name-proof"
  mode=plain; if [[ "$name" == "delclock" ]];then mode=lazy;fi
  LD_LIBRARY_PATH="$out" LD_PRELOAD="$out/libnazo_clock_count.so" "$out/$name-proof" "$mode" > "$out/$name.csv"
done
sha256sum "$root/"{final1,delclock}-finite "$out/"{final1,delclock}-proof "$out/libnazo_clock_count.so" > "$out/executed.txt"

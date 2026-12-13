#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset LD_PRELOAD H_PROFILE_FD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
mkdir -p tcp/bin
cp ../joint33/tcp/client tcp/
cp network.py tcp/
for pair in 'anchor local' 'self local' 'pr pr' 'base base';do
    read -r label src <<<"$pair"
    if test ! -L "tcp/bin/$label"; then ln -s ../../../hold35/bench/tcp/bin/"$src" "tcp/bin/$label";fi
done
python3 -B typed.py
rustfmt --edition 2024 tcp/typed.rs
rustc --edition=2024 -C opt-level=3 -C codegen-units=1 -C lto=thin tcp/typed.rs -o tcp/typed
(cd tcp; python3 -B - <<'PY'
from run import run
for a in ('anchor','base'):
    for op in ('mixed4','binary16'):run(a,(op,16,2,64,1),0)
PY
) >out/preflight.jsonl
test "$(wc -l <out/preflight.jsonl)" = 4
sha256sum tcp/typed.rs tcp/client tcp/typed tcp/run.py tcp/network.py >out/client.txt

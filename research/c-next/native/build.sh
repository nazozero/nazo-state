#!/bin/sh
set -eu
d=/workspace/nazo-c-next-native
older=/workspace/nazo-stage83-native
cd "$d"
export CARGO_HOME="$older/cargo" RUSTUP_HOME="$older/rustup"
export PATH="$CARGO_HOME/bin:$PATH" CARGO_BUILD_JOBS=4
if [ ! -e source/.git ]; then
  git clone -q --shared --no-checkout "$older/active" source
  git -C source checkout --detach ce9613752e4dcde5eaca050302e612e53300a7e2
fi
cd source
python3 ../prepare.py
git diff --binary > ../adapter.patch
flock /tmp/nazo-state-round5-timing.lock cargo +1.100.0 build --locked --offline --release --manifest-path acceptance/Cargo.toml --bin acceptance-closed --target-dir "$d/build"
cd "$d"
gcc -O2 -fPIC -shared -o probe.so probe.c
sha256sum adapter.patch build/release/acceptance-closed probe.c probe.so > build-sha.txt
grep '^const WAL_NAME' source/src/journal.rs
build/release/acceptance-closed --verify-wal-bytes "$d/wal-fixture" > format-check.json
sha256sum "$d"/wal-fixture/*/state.wal > format-sha.txt


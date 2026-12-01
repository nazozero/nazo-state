#!/usr/bin/env bash
set -euo pipefail
# NAZO_SRC is a checkout at af3f425; LMDB_SRC is the pinned vendor directory.
: "${NAZO_SRC:?}" "${LMDB_SRC:?}" "${BUILD_DIR:?}"
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$BUILD_DIR/engine/src/bin" "$BUILD_DIR/lib"
for file in Cargo.toml Cargo.lock README.md rust-toolchain.toml; do cp "$NAZO_SRC/$file" "$BUILD_DIR/engine/"; done
cp "$NAZO_SRC"/src/*.rs "$BUILD_DIR/engine/src/"
cp "$here/main.rs" "$BUILD_DIR/engine/src/bin/layout.rs"
for file in mdb midl; do cc -O3 -DNDEBUG -pthread -I"$LMDB_SRC" -c "$LMDB_SRC/$file.c" -o "$BUILD_DIR/lib/$file.o"; done
cc -O3 -Wall -Wextra -Werror -I"$LMDB_SRC" -c "$here/bridge.c" -o "$BUILD_DIR/lib/bridge.o"
ar rcs "$BUILD_DIR/lib/liblayout.a" "$BUILD_DIR/lib/"{bridge,mdb,midl}.o
cd "$BUILD_DIR/engine"
RUSTFLAGS="-L native=$BUILD_DIR/lib" cargo +1.100.0 build --offline --locked --release --features persistence --bin layout

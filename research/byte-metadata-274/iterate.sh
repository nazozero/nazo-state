set -eu
p=$PWD; stage=$1
export CARGO_HOME="$p/cargo" RUSTUP_HOME="$p/rustup" PATH="$p/cargo/bin:$PATH" CC="$p/cc" CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$p/cc" CARGO_TARGET_DIR="$p/target"
tar xf "$stage.tgz" -C source
find source/src/byte_memory source/crates/nazo-state-server/src -type f -exec touch {} +
cargo build --locked --release --manifest-path source/Cargo.toml -p nazo-state-server
cargo build --locked --release --manifest-path test/driver/Cargo.toml --bin iface
mkdir "$stage"
cp panel/*.py "$stage/"
for f in meter hot paced base-server; do ln "panel/$f" "$stage/$f"; done
cp target/release/nazo-state-server "$stage/new-server"
cp target/release/iface "$stage/abi"
(cd "$stage" && tar czf "../$stage-build.tgz" abi new-server)
cargo test --workspace --locked --all-features --release --manifest-path source/Cargo.toml >"$stage-tests.log" 2>&1
touch "$stage/tested"


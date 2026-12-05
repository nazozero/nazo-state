set -eu
p=$PWD
export CARGO_HOME="$p/cargo" RUSTUP_HOME="$p/rustup" PATH="$p/cargo/bin:$PATH" CC="$p/cc" CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$p/cc" CARGO_TARGET_DIR="$p/target"
mkdir seventh
cp panel/*.py seventh/
for f in meter hot paced base-server; do ln panel/$f seventh/$f; done
tar xf seventh-src.tgz -C source
# Git archives carry commit dates which need not be newer than cargo's last build.
touch source/src/byte_memory/table/compact.rs
touch source/src/byte_memory/mod.rs source/src/byte_memory/table.rs source/src/byte_memory/tests.rs source/crates/nazo-state-server/src/engine.rs source/crates/nazo-state-server/src/memory.rs
cargo build --locked --release --manifest-path source/Cargo.toml -p nazo-state-server
cp target/release/nazo-state-server seventh/new-server
tar xf drv.tgz test/driver/client/adapter.rs
touch test/driver/client/adapter.rs
cargo build --locked --release --manifest-path test/driver/Cargo.toml --bin iface
cp target/release/iface seventh/abi
cargo build --locked --release --manifest-path test/driver/Cargo.toml --bin ownership273
cp target/release/ownership273 seventh/ownership
python3 api-adapter.py
cargo build --locked --release --manifest-path test/driver/Cargo.toml --bin iface
cp target/release/iface seventh/api-abi
cp api.py seventh/
(cd seventh && tar czf ../build7.tgz abi new-server ownership api-abi)
cargo test --workspace --locked --all-features --release --manifest-path source/Cargo.toml >tests7.log 2>&1
touch tested7

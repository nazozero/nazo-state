set -eu
p=$PWD
export CARGO_HOME="$p/cargo" RUSTUP_HOME="$p/rustup" PATH="$p/cargo/bin:$PATH" CC="$p/cc" CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$p/cc" CARGO_TARGET_DIR="$p/target"
mkdir fifth
cp panel/*.py fifth/
for f in meter hot paced base-server; do ln panel/$f fifth/$f; done
tar xf fifth-src.tgz -C source
# Git archives carry commit dates which need not be newer than cargo's last build.
touch source/src/byte_memory/table/compact.rs
touch source/src/byte_memory/mod.rs source/src/byte_memory/table.rs source/src/byte_memory/tests.rs source/crates/nazo-state-server/src/engine.rs source/crates/nazo-state-server/src/memory.rs
cargo build --locked --release --manifest-path source/Cargo.toml -p nazo-state-server
cp target/release/nazo-state-server fifth/new-server
cargo build --locked --release --manifest-path test/driver/Cargo.toml --bin iface
cp target/release/iface fifth/abi
cargo build --locked --release --manifest-path test/driver/Cargo.toml --bin ownership273
cp target/release/ownership273 fifth/ownership
(cd fifth && tar czf ../build5.tgz abi new-server ownership)
cargo test --workspace --locked --all-features --release --manifest-path source/Cargo.toml >tests5.log 2>&1
touch tested5

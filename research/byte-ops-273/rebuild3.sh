set -eu
p=$PWD
export CARGO_HOME="$p/cargo" RUSTUP_HOME="$p/rustup" PATH="$p/cargo/bin:$PATH" CC="$p/cc" CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$p/cc" CARGO_TARGET_DIR="$p/target"
mkdir third
cp panel/*.py third/
for f in meter hot paced base-server; do ln panel/$f third/$f; done
tar xf third-src.tgz -C source
# Git archives carry commit dates which need not be newer than cargo's last build.
touch source/src/byte_memory/table/compact.rs
touch source/src/byte_memory/mod.rs source/src/byte_memory/table.rs source/src/byte_memory/tests.rs source/crates/nazo-state-server/src/engine.rs source/crates/nazo-state-server/src/memory.rs
cargo build --locked --release --manifest-path source/Cargo.toml -p nazo-state-server
cp target/release/nazo-state-server third/new-server
cargo build --locked --release --manifest-path test/driver/Cargo.toml --bin iface
cp target/release/iface third/abi
cp ownership.rs test/driver/client/
printf '\n[[bin]]\nname="ownership273"\npath="client/ownership.rs"\n' >>test/driver/Cargo.toml
cargo build --locked --release --manifest-path test/driver/Cargo.toml --bin ownership273
cp target/release/ownership273 third/ownership
(cd third && tar czf ../build3.tgz abi new-server ownership)
cargo test --workspace --locked --all-features --release --manifest-path source/Cargo.toml >tests3.log 2>&1
touch tested3

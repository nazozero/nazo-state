set -eu
p=$PWD
export CARGO_HOME="$p/cargo" RUSTUP_HOME="$p/rustup" PATH="$p/cargo/bin:$PATH" CC="$p/cc" CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$p/cc" CARGO_TARGET_DIR="$p/target"
tar xf v2.tgz -C source
touch source/src/lib.rs source/crates/nazo-state-server/src/main.rs
cargo build --locked --release --manifest-path source/Cargo.toml -p nazo-state-server
cp target/release/nazo-state-server second/new-server
touch test/driver/client/adapter.rs
cargo build --release --locked --bin iface --manifest-path test/driver/Cargo.toml
cp target/release/iface second/abi
(cd second && tar czf binaries.tgz abi new-server)
touch binaries2
cargo test --locked --release --workspace --all-features --manifest-path source/Cargo.toml >tests2.log 2>&1
python3 geo2.py new
for w in 31 64 81; do WIDTH="$w" cargo test --release --locked --manifest-path source/Cargo.toml -p nazo-state --lib measure_geometry_269 -- --nocapture; done
touch tested2

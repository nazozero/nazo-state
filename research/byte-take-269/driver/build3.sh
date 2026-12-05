set -eu
p=$PWD
export CARGO_HOME="$p/cargo" RUSTUP_HOME="$p/rustup" PATH="$p/cargo/bin:$PATH" CC="$p/cc" CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$p/cc" CARGO_TARGET_DIR="$p/target"
tar xf v3.tgz -C source
touch source/src/lib.rs source/crates/nazo-state-server/src/main.rs
cargo build --locked --release --manifest-path source/Cargo.toml -p nazo-state-server
cp target/release/nazo-state-server second/direct-server
touch test/driver/client/adapter.rs
cargo build --release --locked --bin iface --manifest-path test/driver/Cargo.toml
cp target/release/iface second/abi-direct
(cd second && tar czf direct.tgz direct-server abi-direct)
touch built3
cd second
python3 gate.py gb1
touch gate-done

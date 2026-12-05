set -eu
p=$PWD
export CARGO_HOME="$p/cargo" RUSTUP_HOME="$p/rustup" PATH="$p/cargo/bin:$PATH" CC="$p/cc" CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$p/cc" CARGO_TARGET_DIR="$p/target"
tar xf probe.tgz -C source
python3 probe-lock.py
touch source/src/lib.rs
cargo build --release --locked --manifest-path test/driver/Cargo.toml --bin iface
cp target/release/iface panel/diag-abi
touch diag-built

set -eu
p=$PWD
export CARGO_HOME="$p/cargo" RUSTUP_HOME="$p/rustup" PATH="$p/cargo/bin:$PATH" CC="$p/cc" CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$p/cc" CARGO_TARGET_DIR="$p/target"
sed -i "s|/usr/lib/x86_64-linux-gnu/libc_nonshared.a|$p/sys/usr/lib/x86_64-linux-gnu/libc_nonshared.a|g" sys/usr/lib/x86_64-linux-gnu/libc.so
mkdir source
tar xf src.tgz -C source
tar xf drv.tgz
cargo build --locked --release --manifest-path source/Cargo.toml -p nazo-state-server
cp target/release/nazo-state-server panel/new-server
cargo build --locked --release --manifest-path test/driver/Cargo.toml --bin iface
cp target/release/iface panel/abi
(cd panel && tar czf ../build.tgz abi new-server)
cargo test --workspace --locked --all-features --release --manifest-path source/Cargo.toml >tests.log 2>&1
touch tested

set -eu
p=$PWD
export CARGO_HOME="$p/cargo" RUSTUP_HOME="$p/rustup" PATH="$p/cargo/bin:$PATH" CC="$p/cc" CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$p/cc" CARGO_TARGET_DIR="$p/target"
sed -i "s|/usr/lib/x86_64-linux-gnu/libc_nonshared.a|$p/sys/usr/lib/x86_64-linux-gnu/libc_nonshared.a|g" sys/usr/lib/x86_64-linux-gnu/libc.so
mkdir source
tar xf probe.tgz -C source
tar xf drv.tgz
python3 diag.py
cargo build --locked --release --manifest-path source/Cargo.toml -p nazo-state-server
cp target/release/nazo-state-server panel/diag-server
cargo build --locked --release --manifest-path test/driver/Cargo.toml --bin iface
cp target/release/iface panel/diag-abi
(cd panel && tar czf ../diagnostic.tgz diag-server diag-abi)
touch built

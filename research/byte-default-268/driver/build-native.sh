set -eu
p=$PWD
export CARGO_HOME="$p/cargo" RUSTUP_HOME="$p/rustup" PATH="$p/cargo/bin:$PATH" CC="$p/cc" CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$p/cc" CARGO_TARGET_DIR="$p/target"
while test ! -e servers-built;do sleep 1;done
mkdir -p test
cp -r source/research/command-panel-267/driver/test/driver test/
sed -i 's|path="../base"|path="../../source"|' test/driver/Cargo.toml
python3 adapt.py
cargo build --release --locked --bin iface --manifest-path test/driver/Cargo.toml 
cp target/release/iface abi
sha256sum abi base-server new-server meter > elf.txt
touch abi-built

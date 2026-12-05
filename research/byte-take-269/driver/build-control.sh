set -eu
p=$PWD
export CARGO_HOME="$p/cargo" RUSTUP_HOME="$p/rustup" PATH="$p/cargo/bin:$PATH" CC="$p/cc" CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$p/cc" CARGO_TARGET_DIR="$p/target"
python3 ablate.py
cargo build --release --locked --manifest-path source/Cargo.toml -p nazo-state-server
cp target/release/nazo-state-server indirect-expiry-server
for arm in old new; do
 tar xf "$arm.tgz" -C source
 python3 geo.py "$arm"
 for w in 31 64 81; do WIDTH="$w" cargo test --release --locked --manifest-path source/Cargo.toml -p nazo-state --lib measure_geometry_269 -- --nocapture; done
done
touch controls-built

set -eu
p=$PWD
export CARGO_HOME="$p/cargo" RUSTUP_HOME="$p/rustup" PATH="$p/cargo/bin:$PATH" CC="$p/cc" CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$p/cc" CARGO_TARGET_DIR="$p/target"
mkdir -p source
for arm in base new;do
 tar xf "$arm.tgz" -C source
 touch source/src/lib.rs source/crates/nazo-state-server/src/main.rs
 cargo build --locked --release --manifest-path source/Cargo.toml -p nazo-state-server
 cp target/release/nazo-state-server "$arm-server"
done
touch servers-built
cargo test --locked --release --workspace --all-features --manifest-path source/Cargo.toml >tests.log 2>&1
touch tests-done

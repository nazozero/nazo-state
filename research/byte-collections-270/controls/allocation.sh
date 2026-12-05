set -eu
p=$PWD
export CARGO_HOME="$p/cargo" RUSTUP_HOME="$p/rustup" PATH="$p/cargo/bin:$PATH" CC="$p/cc" CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$p/cc" CARGO_TARGET_DIR="$p/target"
while test ! -e delivery;do sleep 1;done
tar xf src.tgz -C source
cp alloc.rs test/driver/alloc.rs
cat >>test/driver/Cargo.toml <<'END'

[[bin]]
name="alloc"
path="alloc.rs"
END
cargo build --release --locked --bin alloc --manifest-path test/driver/Cargo.toml
for op in exists xx rmw;do for arm in typed legacy new;do taskset -c "$(awk '/Cpus_allowed_list/{print $2}' /proc/self/status | cut -d- -f1)" target/release/alloc "$arm" "$op";done;done > allocations.txt
touch alloc-done

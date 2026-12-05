set -eu
p=$PWD
export CARGO_HOME="$p/cargo" RUSTUP_HOME="$p/rustup" PATH="$p/cargo/bin:$PATH" CC="$p/cc" CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$p/cc" CARGO_TARGET_DIR="$p/target"
tar xf second.tgz -C source
touch source/src/lib.rs source/crates/nazo-state-server/src/main.rs
cargo build --release --locked --manifest-path source/Cargo.toml -p nazo-state-server
cp target/release/nazo-state-server second/new-server
python3 named.py
cargo build --release --locked --bin iface --manifest-path test/driver/Cargo.toml
cp target/release/iface second/abi
(cd second && tar czf artifacts.tgz abi new-server)
touch built2
cargo test --release --locked --workspace --all-features --manifest-path source/Cargo.toml >tests2.log 2>&1
cargo build --release --locked --bin alloc --manifest-path test/driver/Cargo.toml
for op in exists xx rmw;do for arm in typed legacy new;do taskset -c "$(awk '/Cpus_allowed_list/{print $2}' /proc/self/status | cut -d- -f1)" target/release/alloc "$arm" "$op";done;done >alloc2.txt
# Single-variable control: an identical wide index, but read key length and
# deadline from the row on each EXISTS, bypassing the two verified summaries.
python3 - <<'PY'
from pathlib import Path
p=Path('source/src/byte_memory/table/compact.rs');s=p.read_text();a=s.index('    fn contains(&self,');b=s.index('    fn replace_if_present(',a)
s=s[:a]+'''    fn contains(&self,h:u64,k:&[u8],time:&Deadlines,_permanent:bool)->bool {
 self.rows.find(h,|r|super::key_eq(r.body.key(),k)).is_some_and(|r|r.expiry(time).is_none_or(|d|Instant::now()<d))
}
'''+s[b:];p.write_text(s)
PY
cargo build --release --locked --bin iface --manifest-path test/driver/Cargo.toml
cp target/release/iface second/abi-field
touch controls2
cd second
sh run.sh gb1 && python3 focused.py gb1 && touch delivery

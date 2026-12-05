set -eu
p=$PWD
mkdir third
cp second/*.py second/run.sh third/
for f in base-server old120-server abi-old abi-direct meter hot paced;do test ! -f second/$f || ln second/$f third/$f;done
if [ "$1" = gb1 ];then
 export CARGO_HOME="$p/cargo" RUSTUP_HOME="$p/rustup" PATH="$p/cargo/bin:$PATH" CC="$p/cc" CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$p/cc" CARGO_TARGET_DIR="$p/target"
 tar xf third.tgz -C source
 touch source/src/lib.rs source/crates/nazo-state-server/src/main.rs
 cargo build --release --locked --manifest-path source/Cargo.toml -p nazo-state-server
 cp target/release/nazo-state-server third/new-server
 cargo build --release --locked --manifest-path test/driver/Cargo.toml --bin iface
 cp target/release/iface third/abi
 (cd third && tar czf artifacts.tgz abi new-server)
 cargo test --release --workspace --locked --all-features --manifest-path source/Cargo.toml >tests3.log 2>&1
else
 while test ! -f third/received;do sleep 2;done
 (cd third && tar xf artifacts.tgz)
fi
cd third
for f in panel.py hot268.py offer268.py boundary.py panel_confirm.py footprint.py;do test -s "$f";done
sha256sum abi base-server new-server abi-direct old120-server hot paced meter > "$1-elf.sha"
cp ../second/"$1-env.txt" .
python3 panel.py "$1" tcp
python3 hot268.py "$1"
python3 offer268.py "$1"
python3 panel.py "$1" embedded
python3 boundary.py "$1"
python3 panel_confirm.py "$1" tcp
python3 panel_confirm.py "$1" embedded
python3 footprint.py "$1"
cp offered.jsonl "$1-offer.jsonl"
# Predeclared final paired check vs production, previous PR and previous round.
cp ../second/abi abi-second
python3 focus3.py "$1"
tar czf receipts.tgz "$1"-*.jsonl "$1-elf.sha" "$1-env.txt"
touch delivery

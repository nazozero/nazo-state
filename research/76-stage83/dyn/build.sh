set -eu
cd /workspace/nazo-stage83-dyn
export CARGO_HOME=/workspace/nazo-interface-study-20261201/.cargo
export RUSTUP_HOME=/workspace/nazo-interface-study-20261201/.rustup
export PATH="$CARGO_HOME/bin:$PATH"
export FROZEN83=/workspace/nazo-stage83-sync/repo
mkdir -p driver/src
python3 adapt-dyn83.py
rustc +1.100.0 -Vv > compiler.txt
flock /tmp/nazo-state-round5-timing.lock cargo +1.100.0 generate-lockfile --offline --manifest-path driver/Cargo.toml
flock /tmp/nazo-state-round5-timing.lock cargo +1.100.0 build --release --locked --offline --manifest-path driver/Cargo.toml > build.log 2>&1
sha256sum driver/target/release/f82-native-reads original.rs driver/src/main.rs driver/Cargo.lock > manifest.sha256
cat manifest.sha256

set -euo pipefail
P=research/full-path-after-143
(cd "$BASE" && cargo +1.100.0 build --release --locked -p nazo-state-server)
mkdir -p crates/nazo-state-server/examples
cp "$P/copy_pages.rs" crates/nazo-state-server/examples/
cargo +1.100.0 build --release --locked -p nazo-state-server --bin nazo-state-server --example copy_pages
python3 "$P/copy_pages.py" "$BASE/target/release/nazo-state-server" target/release/nazo-state-server target/release/examples/copy_pages 6 | tee "$DATA/pages.csv"

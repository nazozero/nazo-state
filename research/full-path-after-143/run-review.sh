set -euo pipefail
rustup component add rustfmt clippy --toolchain 1.100.0
cargo +1.100.0 fmt --all
git diff --no-color --unified=1 > "$DATA/fmt.patch"
echo 'BEGIN_FORMAT_DIFF'
cat "$DATA/fmt.patch"
echo 'END_FORMAT_DIFF'
cargo +1.100.0 clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo +1.100.0 test --workspace --all-features --locked

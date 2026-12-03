#!/usr/bin/env bash
# Linux x86_64, Git checkout, Rust 1.100.0, Python 3.13, Docker and a trusted daemon.
set -euo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
out=${1:?usage: replay.sh EMPTY_OUTPUT_DIRECTORY}
mkdir "$out"
out=$(cd "$out" && pwd)
mkdir "$out/bin"
export CARGO_TARGET_DIR="$out/build"
cargo +1.100.0 build --release --locked --manifest-path "$repo/Cargo.toml" -p nazo-state-server
cargo +1.100.0 build --release --locked --manifest-path "$here/Cargo.toml" --bin nazo-migrate-native --example kevy_business
cargo +1.100.0 test --release --locked --manifest-path "$here/Cargo.toml" > "$out/native-tests.txt"
cp "$CARGO_TARGET_DIR/release/nazo-state-server" "$CARGO_TARGET_DIR/release/nazo-migrate-native" "$out/bin/"
cp "$CARGO_TARGET_DIR/release/examples/kevy_business" "$out/bin/kevy-business"
redis_image='redis@sha256:56a1737794e36c3ebe8a4544a8ab421af3ab1a6488fb2238aec228c404933fed'
valkey_image='valkey/valkey@sha256:169567d6288e5f08aa141847c0c3e0864a32e727682ca6f052a20567c7103ef8'
for kind in redis valkey; do
    image_var="${kind}_image"
    id=$(docker create "${!image_var}")
    trap 'docker rm "$id" >/dev/null' EXIT
    docker cp -L "$id:/usr/local/bin/$kind-server" "$out/bin/"
    docker rm "$id" >/dev/null
    trap - EXIT
done
python3.13 -m venv "$out/venv"
"$out/venv/bin/python" -m pip install --only-binary=:all: --require-hashes -r "$here/requirements.lock"
git -C "$repo" rev-parse HEAD > "$out/revision"
rustc +1.100.0 -Vv > "$out/rustc.txt"
(cd "$out/bin" && sha256sum * > "$out/ELF.sha256")
export NAZO_SERVICE_SHA256=$(sha256sum "$out/bin/nazo-state-server" | cut -d' ' -f1)
export PYTHONPATH="$here"
export PATH="$out/bin:$out/venv/bin:$PATH"
docker run --rm --network none -e NAZO_SERVICE_SHA256 -e PYTHONDONTWRITEBYTECODE=1 \
    -e PYTHONPATH=/study:/deps -v "$here:/study:ro" -v "$out/bin:/qualification:ro" \
    -v "$out/venv/lib/python3.13/site-packages:/deps:ro" \
    python@sha256:168d3a5d10f2152f8e8d77b6843ac82c22a846cfefeef7afdf9aa630404e82a7 \
    sh -ec 'export PATH=/qualification:$PATH; python /study/tests/acceptance.py' > "$out/cli.jsonl"
python "$here/tests/intake.py" > "$out/intake.jsonl"

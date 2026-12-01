#!/usr/bin/env bash
# Run from a checkout containing af3f425 and this evidence directory.
# args: fresh output directory, optional downloaded GitHub comment JSON.
set -euo pipefail
evidence=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$evidence" rev-parse --show-toplevel)
test "$#" -ge 1 && test "$#" -le 2
mkdir "$1"
out=$(cd "$1" && pwd)
comment=${2:-"$out/methods-1.json"}
if [[ $# -eq 1 ]]; then
    curl --fail --silent --show-error --location --retry 2 \
        https://api.github.com/repos/nazozero/nazo-state/issues/comments/7303669906 -o "$comment"
fi
test "$(rustc --version | cut -d' ' -f2)" = 1.100.0
mkdir "$out/src"
baseline=af3f425c13d345e168eddb91dec60ee53baee237
git -C "$repo" archive "$baseline" src acceptance Cargo.toml Cargo.lock rust-toolchain.toml | tar -x -C "$out/src"
acceptance="$out/src/acceptance"
mkdir "$acceptance/interfaces" "$acceptance/lifetime"
python3 - "$comment" "$acceptance/interfaces" <<'PY'
import hashlib
import json
from pathlib import Path
import re
import sys

body = json.loads(Path(sys.argv[1]).read_bytes())["body"]
root = Path(sys.argv[2])
for name, dest, expected in [
    ("iface.rs", "main.rs", "5fc5aee9544af37508920569fb871873cef4d980bf2b8b1b8fafcbbdf2157d09"),
    ("adapter.rs", "adapter.rs", "917aa6de8413799f909f6245385419be881506a0eaf7359b2aac7f2aba667577"),
    ("wire.rs", "wire.rs", "db24546c9f408813a42787085eeb1257088c739a37e38ff5326556b69ed6fffc"),
]:
    pattern = rf"^### {re.escape(name)}\n\n```rust\n([\s\S]+?)^```"
    block = re.search(pattern, body, re.MULTILINE).group(1)
    # The Markdown excerpt omits one trailing LF from the published source.
    data = (block + "\n").encode()
    assert hashlib.sha256(data).hexdigest() == expected, name
    (root / dest).write_bytes(data)
PY
cp "$evidence/lifetime.rs" "$acceptance/lifetime/main.rs"
cat >> "$acceptance/Cargo.toml" <<'TOML'

[[bin]]
name = "interfaces"
path = "interfaces/main.rs"

[[bin]]
name="getdel-lifetime"
path="lifetime/main.rs"
TOML
cargo fetch --locked --manifest-path "$acceptance/Cargo.toml"
build=(cargo build --offline --locked --release -j3 --manifest-path "$acceptance/Cargo.toml" --target-dir "$out/target")
"${build[@]}" --bin interfaces --bin getdel-lifetime
cp "$out/target/release/interfaces" "$out/stock"
cp "$out/target/release/getdel-lifetime" "$out/lifetime-stock"
patch --batch --fuzz=0 --directory="$out/src" -p1 < "$evidence/candidate.patch"
echo "33407ab403350c61c2966557e805e30e1efc2e8893ce96de837c1d9894ad110e  $out/src/src/store.rs" | sha256sum -c -
"${build[@]}" --bin interfaces
cp "$out/target/release/interfaces" "$out/direct"
(cd "$out" && sha256sum stock direct lifetime-stock)
git -C "$repo" show "$baseline:src/store.rs" > "$out/stock-store.rs"
python3 "$evidence/prepare-switchback.py" "$out/stock-store.rs" "$out/src/src/store.rs" "$out/src/src/store.rs"
mkdir "$acceptance/switchback"
cp "$evidence/switchback.rs" "$acceptance/switchback/main.rs"
cat >> "$acceptance/Cargo.toml" <<'TOML'

[[bin]]
name="getdel-switchback"
path="switchback/main.rs"
TOML
"${build[@]}" --bin getdel-switchback
cp "$out/target/release/getdel-switchback" "$out/switchback"
sha256sum "$out/switchback"

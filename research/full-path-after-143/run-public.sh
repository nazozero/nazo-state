set -euo pipefail
p=research/full-path-after-143
tmp=$(mktemp -d)
for dir in "$BASE" "$CAND"; do
  mkdir -p "$dir/crates/nazo-state-server/examples"
  cp "$CAND/$p/public_copy.rs" "$dir/crates/nazo-state-server/examples/public_copy.rs"
done
build_copy() {
  (cd "$1" && cargo +1.100.0 build --release --locked -p nazo-state-server --example public_copy)
  cp "$1/target/release/examples/public_copy" "$tmp/$2"
}
build_copy "$BASE" old
file="$CAND/src/byte_memory/mod.rs"
cp "$file" "$tmp/restore"
trap 'cp "$tmp/restore" "$file"; rm -rf "$tmp"' EXIT
python3 - "$file" <<'PY'
from pathlib import Path
import sys
p = Path(sys.argv[1])
s = p.read_text()
a = 'self.with_value(key, |v| v.map(<[u8]>::to_vec))'
b = 'self.with_value(key, |v| v.map(table::copy_payload))'
assert s.count(a) + s.count(b) == 1
p.write_text(s.replace(a,b))
PY
build_copy "$CAND" basic
python3 - "$file" <<'PY'
from pathlib import Path
import sys
p = Path(sys.argv[1])
s = p.read_text()
old = '''    pub fn get_owned(&self, key: &[u8]) -> Option<Vec<u8>> {
        self.with_value(key, |v| v.map(table::copy_payload))
    }'''
new = '''    #[inline]
    pub fn get_owned(&self, key: &[u8]) -> Option<Vec<u8>> {
        self.with_value(key, |value| {
            value.map(|bytes| {
                #[cfg(target_os = "linux")]
                if bytes.len() >= 2 * 1024 * 1024 {
                    return table::copy_payload(bytes);
                }
                bytes.to_vec()
            })
        })
    }'''
assert s.count(old)==1
p.write_text(s.replace(old,new))
PY
build_copy "$CAND" late
python3 "$CAND/$p/public_copy.py" "$tmp/old" "$tmp/basic" "$tmp/late" 8 | tee "$DATA/public-copy.csv"

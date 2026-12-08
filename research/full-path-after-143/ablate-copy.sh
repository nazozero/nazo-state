set -euo pipefail
p=research/full-path-after-143
tmp=$(mktemp -d)
file="$BASE/src/byte_memory/mod.rs"
cp "$file" "$tmp/original"
trap 'cp "$tmp/original" "$file"; rm -rf "$tmp"' EXIT
mkdir -p "$BASE/crates/nazo-state-server/examples"
cp "$CAND/$p/public_copy.rs" "$BASE/crates/nazo-state-server/examples/public_copy.rs"
for variant in base inline basic late; do
  python3 - "$tmp/original" "$file" "$variant" <<'PY'
from pathlib import Path
import sys
orig, dest, variant = sys.argv[1:]
s = Path(orig).read_text()
old = '''    pub fn get_owned(&self, key: &[u8]) -> Option<Vec<u8>> {
        self.with_value(key, |v| v.map(<[u8]>::to_vec))
    }'''
assert s.count(old) == 1
if variant == 'base':
    new = old
elif variant == 'inline':
    new = '    #[inline]\n' + old
elif variant == 'basic':
    new = '    #[inline]\n' + old.replace('<[u8]>::to_vec', 'table::copy_payload')
elif variant == 'late':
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
else:
    raise ValueError(variant)
Path(dest).write_text(s.replace(old, new))
PY
  (cd "$BASE" && cargo +1.100.0 build --release --locked -p nazo-state-server --example public_copy)
  cp "$BASE/target/release/examples/public_copy" "$tmp/$variant"
done
python3 "$CAND/$p/ablate_copy.py" "$tmp/base" "$tmp/inline" "$tmp/basic" "$tmp/late" 10 | tee "$DATA/ablate-copy.csv"

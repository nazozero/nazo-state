set -euo pipefail
p=research/full-path-after-143
tmp=$(mktemp -d)
file="$BASE/src/byte_memory/mod.rs"
cp "$file" "$tmp/original"
trap 'cp "$tmp/original" "$file"; rm -rf "$tmp"' EXIT
mkdir -p "$BASE/crates/nazo-state-server/examples"
cp "$CAND/$p/churn_copy.rs" "$BASE/crates/nazo-state-server/examples/churn_copy.rs"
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
        #[cfg(not(target_os = "linux"))]
        return self.with_value(key, |value| value.map(<[u8]>::to_vec));

        #[cfg(target_os = "linux")]
        {
            let h = self.hash.hash_bytes(key);
            let shard = &self.shards[self.shard_id(h)].table;
            let size = {
                let table = shard.read();
                let value = table.read(h, key)?;
                if value.len() < nazo_linux_io::PREFAULT_MIN_BYTES {
                    return Some(value.to_vec());
                }
                value.len()
            };
            let mut result = Vec::with_capacity(size);
            nazo_linux_io::prefault_cold(&mut result.spare_capacity_mut()[..size]);
            let table = shard.read();
            let value = table.read(h, key)?;
            if value.len() != size {
                return Some(value.to_vec());
            }
            result.extend_from_slice(value);
            Some(result)
        }
    }'''
else:
    raise ValueError(variant)
Path(dest).write_text(s.replace(old, new))
PY
  (cd "$BASE" && cargo +1.100.0 build --release --locked -p nazo-state-server --example churn_copy)
  cp "$BASE/target/release/examples/churn_copy" "$tmp/$variant"
done
python3 "$CAND/$p/churn_copy.py" "$tmp/base" "$tmp/inline" "$tmp/basic" "$tmp/late" | tee "$DATA/churn-copy.csv"

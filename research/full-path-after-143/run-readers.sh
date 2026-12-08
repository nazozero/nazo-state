set -euo pipefail
p=research/full-path-after-143
tmp=$(mktemp -d)
f="$BASE/src/byte_memory/mod.rs"
cp "$f" "$tmp/original"
trap 'cp "$tmp/original" "$f"; rm -rf "$tmp"' EXIT
mkdir -p "$BASE/crates/nazo-state-server/examples"
cp "$CAND/$p/copy_reader_writer.rs" "$BASE/crates/nazo-state-server/examples/copy_reader_writer.rs"
for arm in old cand; do
  if [ "$arm" = cand ]; then
    python3 - "$f" <<'PY'
from pathlib import Path
import sys
p=Path(sys.argv[1]);s=p.read_text()
a='    pub fn get_owned(&self, key: &[u8]) -> Option<Vec<u8>> {'
b='v.map(<[u8]>::to_vec)'
assert s.count(a)==s.count(b)==1
p.write_text(s.replace(a,'    #[inline]\n'+a).replace(b,'v.map(table::copy_payload)'))
PY
  fi
  (cd "$BASE" && cargo +1.100.0 build --release --locked -p nazo-state-server --example copy_reader_writer)
  cp "$BASE/target/release/examples/copy_reader_writer" "$tmp/$arm"
done
python3 "$CAND/$p/copy_reader_writer.py" "$tmp/old" "$tmp/cand" | tee "$DATA/reader-writer.csv"

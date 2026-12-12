set -euo pipefail
export PATH=/root/.cargo/bin:$PATH
python3 - <<'PY'
from pathlib import Path
s=Path('view.rs').read_text().replace('if std::env::var_os("LRU").is_some()', 'if layer=="lru"').replace('match (layer.as_str(), op.as_str()) {','''match ("byte", op.as_str()) {
                        ("byte", "mget") => {
                            let ks: [&[u8];4]=std::array::from_fn(|x|keys[(i*197+7+x)%256].as_bytes());
                            db.read_many_dyn(black_box(&ks), |v| {
                                assert_eq!(v.len(),4);
                                for row in v {assert_eq!(row.unwrap(),vals[0]);}
                            }).unwrap()
                        }''')
Path('e2.rs').write_text(s)
s=Path('native.py').read_text().replace("['byte','native'],['get','set'],[1,4])),8","['byte','lru'],['get','mget','set'],[1,4])),12").replace("bin/native-","bin/e2-")
Path('e2.py').write_text(s)
PY
for a in foundation htick;do
    libs=$a/target/release/build
    rustc --edition=2024 -C debuginfo=1 -C opt-level=3 -C codegen-units=1 -C lto=thin e2.rs $(find "$libs" -name out -type d -printf '-Ldependency=%p\n'|sort -u) --extern nazo_state=$(find "$libs/nazo-state" -name 'libnazo_state-*.rlib'|head -1) -o bin/e2-$a
    sha256sum bin/e2-$a "$libs"/nazo-state/*/out/libnazo_state-*.rlib
    readelf -n bin/e2-$a|grep 'Build ID'
done
PIN=1 python3 e2.py foundation,htick 6 > embedded2.jsonl
date -u

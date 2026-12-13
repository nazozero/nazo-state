#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
unset RUSTFLAGS CARGO_TARGET_DIR CARGO_ENCODED_RUSTFLAGS H158_OBS LD_PRELOAD
mkdir -p bin tcp/bin out j1
cp ../{sessions.rs,sessions_link.sh,identity.py,code.py,turn.rs} .
ln -s ../sq6-m sq6-m
for name in anchor base read joined;do
    ln -s "../$name" "$name"
    cp "../out/$name.tree" out/
done
mkdir joint
tar -C joined --exclude='target*' -cf - .|tar -C joint -xf -
python3 -B make.py joint
file=crates/nazo-state-server/tests/diagnostics_families.rs
python3 -B identity.py joint >out/joint-pretest.tree
grep -q ' 86abdc0873a377ad993bb27d30fe9b2d61e31eaf ' out/joint-pretest.tree
python3 -B - "$file" <<'PY'
from pathlib import Path
import sys
p=Path('joint')/sys.argv[1]
t=Path('turn.rs').read_text()
control=t[t.index('#[test]\nfn two_stores_reuse_connections_across_calling_threads'):].replace('nazo_state::ByteStore::new','ByteStore::new')
p.write_text(p.read_text().rstrip()+'\n\n'+control)
PY
rustfmt --edition 2024 --config skip_children=true "joint/$file"
python3 -B identity.py joint >out/joint.tree
cmp joint/Cargo.lock anchor/Cargo.lock
diff -qr joint/crates joined/crates >out/diff.txt || test $? = 1
diff -u "joined/$file" "joint/$file" >out/oracle.txt || test $? = 1
sha256sum "joint/$file" joint/crates/nazo-state-server/src/{diagnostics,embedded,session/info}.rs >out/source.txt
cat out/joint*.tree out/diff.txt

#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
unset LD_PRELOAD H_COMPENSATION_COST CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
tar -xf drivers.tar.gz
tar -xf oracle.tar.gz
sed -i 's/\r$//' driver.rs link.sh run.py j8/* j9/{p,x,z}/*
test "$(git hash-object j8/pock8.diff)" = 9e03f82a96b9dbb47a296cfa16a0cf161a3b56bb
test "$(git hash-object driver.rs)" = e3035fd3a7bb87cacb50c7643403bd316f3daa0e
mkdir bin out
cp ../identity.py .
sed -i 's/{30}/{166}/g' run.py
sed -e 's/,60,62/,162,164/' j8/s8.py >cases.py
cp j8/watch8.rs .
cp ../anchor/src/byte_memory/usage.rs before.rs
ln -s ../anchor exact
ln -s ../base base
for x in exact base;do
    python3 -B identity.py "$x" >out/"$x".tree
    diff -u <(sed 's/^anchor /exact /' ../out/"${x/exact/anchor}".tree) out/"$x".tree
done
for a in pulse gap hint both;do
    mkdir "$a"
    ref=exact
    if test "$a" != pulse;then ref=pulse;fi
    tar -C "$ref" --exclude='target*' -cf - .|tar -C "$a" -xf -
    if test "$a" = pulse;then
        (cd "$a";git apply --exclude=src/byte_memory/usage.rs ../j8/pock8.diff)
        python3 -B j9/p/install.py "$a" j9/p/fold.rs
        python3 -B j9/x/new.py "$a"
    else python3 -B j9/z/layout.py "$a";fi
    rustfmt --edition 2024 --config skip_children=true "$a/src/byte_memory/usage.rs"
    python3 -B identity.py "$a" >out/"$a".tree
    diff -qr "$ref/src" "$a/src" >out/"$a"-source.txt || test $? = 1
    cmp "$a/Cargo.lock" ../anchor/Cargo.lock
done
sed -n '/^from pathlib import Path/,/^PY$/p' j9/z/two-paths.sh|sed '$d' >exercise.py
cp j9/p/proof.rs .
python3 -B - <<'PY'
from pathlib import Path
s=Path('cases.py').read_text()
i=s.index('    for r in range(6):')
filters="""    cells=[c for c in cells if c[0]=='byte' and c[3]==64 and c[1] in ('resize','take','get','set','mix') and c[2]<=4]
"""
s=s[:i]+filters+s[i:]
i=s.index('    cases+=')
j=s.index('    for r in range(6):',i)
s=s[:i]+"""    cases += [(w,n,us,131072) for w in (1,4) for n,us in ((0,0),(1,1000),(1,0),(2,0))]
    cases += [(12,2,0,32768)]
"""+s[j:]
assert "162,164" in s
Path('cases.py').write_text(s)
PY
(sha256sum *.py *.sh *.rs ../anchor/Cargo.lock ../base/Cargo.lock;date -u;rustc -Vv;grep Cpus_allowed_list /proc/self/status) >out/inputs.txt
cat out/*.tree

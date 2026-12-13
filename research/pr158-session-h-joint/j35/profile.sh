#!/bin/bash
set -euo pipefail
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS CARGO_TARGET_DIR H_FOCUS
test "$(cat ../joint33/timed)" = 0
test ! -e out
(cd ../joint33;sha256sum --quiet -c out/links.txt)
(cd ../parts27;sha256sum --quiet -c out/links.txt)
mkdir out tcp tcp/bin
cp ../joint33/tcp/{client,run.py} tcp/
cp ../parts27/libsample.so tcp/
for a in anchor base local;do
    ln -s "../../../joint33/tcp/bin/$a" tcp/bin/$a
    cp ../joint33/out/$a.{tree,id} out/
done
python3 -B - <<'PY'
from pathlib import Path
s=Path('../parts27/samples.py').read_text()
s=s[:s.rindex('for i in (0,1,2,3):')]
s=s.replace("file=file.partition('/h158/iqu/'+a+'/')[-1] or file","file=file.partition('/h158/iqu/joint33/'+a+'/')[-1] or file.partition('/h158/iqu/'+a+'/')[-1] or file")
s=s.replace('files,sites,functions=Counter(),Counter(),Counter()', 'files,sites,functions,owners=Counter(),Counter(),Counter(),Counter()')
needle="            functions[function[:120]]+=w"
assert s.count(needle)==1
s=s.replace(needle,'''            for label in ('update_prepared','replace_compact','compact::','finish_access','touch','borrowed_update','memory_usage','put_tracking','Account::','memory_controls::','diagnostics::','history::','nazo_state::byte_memory','stripe','try_native_put','locate_update','footprint','note_search','Client','access::','find_bucket_index'):
                if any(label in f for f,p in frames):
                    owners[label]+=w
'''+needle)
s=s.replace('mapping=[first,hi-lo],','mapping=[first,hi-lo],owners=owners,')
s+='''panel=[('set',16,16,64,80),('varset',16,16,64,80),('varmix',16,16,64,100)]
for i in range(3):
    for a in (['base','anchor','local'] if i%2==0 else ['local','anchor','base']):
        one(a,i,4)
'''
Path('samples.py').write_text(s)
PY
sha256sum ../parts27/{sample.rs,samples.py} tcp/client tcp/run.py tcp/libsample.so tcp/bin/* profile.sh SCOPE.md samples.py >out/profile.txt
date -u
python3 -B samples.py >out/samples.jsonl
test "$(wc -l <out/samples.jsonl)" = 9
echo 0 >profiled
date -u

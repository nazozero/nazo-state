#!/bin/bash
set -euo pipefail
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS CARGO_TARGET_DIR H_FOCUS
test "$(cat ../joint33/timed)" = 0
test "$(cat built)" = 0
test "$(cat anchor.rc)" = 0
test ! -e tcp
sha256sum --quiet -c out/inputs.txt
(cd ../joint33;sha256sum --quiet -c out/links.txt)
(cd ../parts27;sha256sum --quiet -c out/links.txt)
mkdir tcp tcp/bin
cp ../joint33/tcp/{client,run.py} tcp/
cp ../parts27/libsample.so tcp/
ln -s ../../anchor/target-builtin/release/nazo-state-server tcp/bin/anchor
ln -s ../../../joint33/tcp/bin/base tcp/bin/base
ln -s anchor tcp/bin/self
cp ../joint33/out/base.{tree,id} out/
python3 -B - <<'PY'
from pathlib import Path
s=Path('../parts27/samples.py').read_text()
s=s[:s.rindex('for i in (0,1,2,3):')]
s=s.replace("file=file.partition('/h158/iqu/'+a+'/')[-1] or file","file=file.partition('/h158/iqu/load39/'+a+'/')[-1] or file.partition('/h158/iqu/joint33/'+a+'/')[-1] or file.partition('/h158/iqu/'+a+'/')[-1] or file")
s=s.replace('files,sites,functions=Counter(),Counter(),Counter()', 'files,sites,functions,owners=Counter(),Counter(),Counter(),Counter()')
needle="            functions[function[:120]]+=w"
assert s.count(needle)==1
s=s.replace(needle,'''            for label in ('resp::header','resp::Decoder','resp::Args','resp::append','resp::bulk','::command_index','commands::metadata','diagnostics::Probe','diagnostics::Stats','diagnostics::','::note_command','::record_command','::authorize','::admit_command','::plain_command','::client::','::pause::','::command_clock','::tracking::','::execute_inner','::execute_with_reply','::dispatch','::observe','::byte_memory','::access::','::effect','::hotkey','::expire','::replication','::cluster','::search','::indexing','::database::','::acl::','::Memory','::session::','::monitor::','::args::','::to_ascii','::eq_ignore_ascii','::clock::','::authority'):
                if any(label in f for f,p in frames):
                    owners[label]+=w
'''+needle)
s=s.replace('mapping=[first,hi-lo],','mapping=[first,hi-lo],owners=owners,')
s=s.replace('sites=sites.most_common(25)', 'sites=sites.most_common(65)')
s+='''for i in (0,1,2,3,6):
    for a in (['base','anchor'] if i%2==0 else ['anchor','base']):
        one(a,i,4)
'''
Path('samples.py').write_text(s)
PY
sha256sum ../parts27/{sample.rs,samples.py} tcp/client tcp/run.py tcp/libsample.so tcp/bin/* profile.sh SCOPE.md samples.py >out/profile.txt
date -u
python3 -B samples.py >out/samples.jsonl
test "$(wc -l <out/samples.jsonl)" = 10
echo 0 >profiled
date -u

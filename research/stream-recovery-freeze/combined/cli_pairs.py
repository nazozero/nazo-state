"""Measure the actual Nazo CLI. The Kevy permanent-only control substitutes only
the native snapshot enumerator and makes the same outer export steps."""
import csv, itertools, json, os, shutil, subprocess, sys, time
from pathlib import Path
import migration as m
old,new,data=map(lambda v:Path(v).resolve(),sys.argv[1:4]);work=data.parent
os.umask(0o077)
os.sched_setaffinity(0,{min(os.sched_getaffinity(0))})
for arm,src in [('nazo',data/'nazo'),('kevy',data/'kevy')]:
    root=work/('cli-'+arm);root.mkdir()
    dest=root/'g-initial'
    if arm=='kevy':
        dest.mkdir();dest=dest/'kevy'
    shutil.copytree(src,dest)
    with m.lease(root,True):
        m.save_state(root,dict(kind='write' if arm=='nazo' else 'kevy',name='g-initial',phase='clean',digest=m.identity(root/'g-initial',True)))
adapter=work/'peer';adapter.mkdir()
code=(old/'migration.py').read_text().replace('active["kind"] in NAZO, "expected a sealed Nazo generation"', 'active["kind"] == "kevy", "expected sealed peer fixture"')
assert code!=(old/'migration.py').read_text()
(adapter/'migration.py').write_text(code)
helper=adapter/'nazo-migrate-native'
helper.write_text('#!/bin/sh\nset -eu\n"'+str(old/'visit_bench')+'" snapshot "$3" 8192 4096 "$4" >/dev/null\nprintf "8192 0\\n"\n')
helper.chmod(0o700)
from fixture import verify
with (work/'cli.csv').open('x',newline='') as f:
    w=csv.writer(f);w.writerow(['round','pos','arm','ns','bytes'])
    for r,order in enumerate(itertools.permutations(['old','new','kevy'])):
        for pos,arm in enumerate(order):
            bin_dir={'old':old,'new':new,'kevy':adapter}[arm]
            script=(adapter if arm=='kevy' else old)/'migration.py'
            root=work/('cli-kevy' if arm=='kevy' else 'cli-nazo')
            out=work/'cli-output.tsv'
            env={**os.environ,'PATH':str(bin_dir)+':'+os.environ['PATH']}
            t=time.perf_counter_ns()
            receipt=json.loads(subprocess.check_output([sys.executable,script,'export',root,'g-initial',out],env=env))
            elapsed=time.perf_counter_ns()-t
            verify(out);assert receipt['rows']==8192
            w.writerow([r,pos,arm,elapsed,out.stat().st_size]);f.flush();out.unlink()


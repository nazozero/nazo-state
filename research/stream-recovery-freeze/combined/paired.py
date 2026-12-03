"""Run on each host with OLD and NEW artifact directories and a preseeded data directory."""
import csv, hashlib, itertools, json, os, pathlib, subprocess, sys, time
from pathlib import Path
old,new,data=map(Path,sys.argv[1:4]); work=data.parent
old,new,data=old.resolve(),new.resolve(),data.resolve()
cpu=min(os.sched_getaffinity(0));os.sched_setaffinity(0,{cpu})
from fixture import verify
def digest(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()
def inputs():
    return {str(p.relative_to(data)):digest(p) for p in sorted(data.rglob('*')) if p.is_file()}
before=inputs()
(work/'identity.json').write_text(json.dumps(dict(cpu=cpu,host=os.uname().nodename,files=before,
  binaries={str(p):digest(p) for p in [old/'visit_bench',new/'visit_bench',old/'nazo-migrate-native',new/'nazo-migrate-native']}),indent=2))
with (work/'paired.csv').open('x',newline='') as f:
    w=csv.writer(f);w.writerow('round pos engine open_ns emit_ns total_ns rss_kib open_hwm_kib final_hwm_kib output_bytes'.split())
    for r,order in enumerate(itertools.permutations(['old','new','kevy'])):
        for pos,arm in enumerate(order):
            out=work/'out.tsv'
            result=subprocess.check_output([(new if arm=='new' else old)/'visit_bench','snapshot' if arm=='kevy' else 'visit',data,'8192','4096',out],text=True)
            row=list(map(int,result.split()))
            verify(out);w.writerow([r,pos,arm,*row[:6],out.stat().st_size]);f.flush();out.unlink()
assert before==inputs()


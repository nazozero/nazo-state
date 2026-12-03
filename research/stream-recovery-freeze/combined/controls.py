import csv, hashlib, os, subprocess, sys
from pathlib import Path
from fixture import verify
old,new,data=map(lambda v:Path(v).resolve(),sys.argv[1:4]);work=data.parent
os.sched_setaffinity(0,{min(os.sched_getaffinity(0))})
history=work/'history';history.mkdir()
subprocess.run([new/'full-window','seed',history,'8192','4096'],env={**os.environ,'NZ_TEST_NO_CHECKPOINT':'1'},check=True)
with (work/'controls.csv').open('x',newline='') as f:
    w=csv.writer(f);w.writerow('fixture round arm open_ns rss_kib open_hwm_kib total_ns'.split())
    for kind,folder,control in [('checkpoint',data,new/'full-window'),('8192frames',history,old/'visit_bench')]:
        digest=lambda: hashlib.sha256((folder/'nazo'/'state.wal').read_bytes()).hexdigest()
        before=digest()
        for r in range(4):
            order=[('control',control),('new',new/'visit_bench')]
            for arm,exe in (order if r%2==0 else reversed(order)):
                out=work/'control.tsv'
                row=list(map(int,subprocess.check_output([exe,'visit',folder,'8192','4096',out],text=True).split()))
                verify(out);out.unlink()
                w.writerow([kind,r,arm,row[0],row[3],row[4],row[2]]);f.flush()
        assert digest()==before


"""Two saturated owned readers; 4000/s fixed-field writer or 2000/s resize/delete writer."""
import csv
import os
import subprocess
import sys
from pathlib import Path

base, inline, hint, outside = [str(Path(p).resolve()) for p in sys.argv[1:5]]
bins = dict(A=base,X=base,I=inline,U=hint,D=outside)
cpu = ','.join(map(str,sorted(os.sched_getaffinity(0))[:3]))
out=csv.writer(sys.stdout)
out.writerow('r arm bytes allocator edit cores read_hits read_hits_s reader_cpu_ns_hit hit_p99_us minflt_hit writes_s writer_cpu_ns writer_p99_us writer_planned_p99_us misses'.split())
for r in range(5):
    order='AXIUD'[r:]+'AXIUD'[:r]
    for size,hot,churn in [(524288,False,False),(524288,True,False),(2097152,False,False),
                           (2097152,True,False),(524288,False,True),(2097152,True,True)]:
        env=os.environ.copy()
        env['MALLOC_MMAP_THRESHOLD_']=str(32<<20 if hot else 128<<10)
        if hot: env['MALLOC_TRIM_THRESHOLD_']=str(128<<20)
        for arm in order:
            mode='churn' if churn else 'field'
            x=subprocess.check_output([bins[arm],str(size),cpu,mode],text=True,env=env)
            out.writerow((r,arm,size,'hot' if hot else 'cold',mode,cpu,*x.strip().split(',')))
            sys.stdout.flush()

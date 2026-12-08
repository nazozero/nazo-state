"""Compare two independent release consumers, steady open-loop writer and saturated readers."""
import csv
import os
import subprocess
import sys
from pathlib import Path

base, cand = [str(Path(p).resolve()) for p in sys.argv[1:3]]
cpu = ','.join(map(str, sorted(os.sched_getaffinity(0))[:3]))
out=csv.writer(sys.stdout)
out.writerow('r arm bytes allocator cores reads reads_s reader_cpu_ns reader_p99_us read_minflt writers_s writer_cpu_ns writer_p99_us writer_planned_p99_us'.split())
for r,order in enumerate(('AXB','BXA','XAB','ABX','XBA','BAX')):
    for size,hot in ((524288,False),(524288,True),(2097152,False),(2097152,True)):
        env = os.environ.copy()
        env['MALLOC_MMAP_THRESHOLD_'] = str((32 << 20) if hot else (128 << 10))
        if hot: env['MALLOC_TRIM_THRESHOLD_'] = str(128 << 20)
        for arm in order:
            x=subprocess.check_output([cand if arm=='B' else base,str(size),cpu],text=True,env=env)
            out.writerow((r,arm,size,'hot' if hot else 'cold',cpu,*x.strip().split(',')))
            sys.stdout.flush()

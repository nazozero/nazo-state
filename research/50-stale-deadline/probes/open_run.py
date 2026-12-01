"""Run the fixed-arrival trial on Linux, one process at a time. Capture all events."""
import argparse
import csv
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile
import time

p = argparse.ArgumentParser()
p.add_argument('baseline',type=Path)
p.add_argument('candidate',type=Path)
p.add_argument('out',type=Path)
p.add_argument('--reps',type=int,default=4)
a=p.parse_args()
process_fields='rate,last_ns,panel_cpu_ns,foreground_cpu_ns,maintenance_thread_cpu_ns,rss_pre,pss_pre,rss_end,pss_end,api_p95_ns,api_p99_ns,api_p999_ns,e2e_p95_ns,e2e_p99_ns,e2e_p999_ns,cpu_before_quantiles_ns,cpu_through_quantiles_ns'.split(',')
event_fields='round,start_ns,wall_ns,sweep_cpu_ns,arm_cpu_ns,examined'.split(',')
a.out.mkdir(parents=True,exist_ok=True)
with (a.out/'open-process.csv').open('x') as pr, (a.out/'open-events.csv').open('x') as ev:
    pw,ew=csv.writer(pr),csv.writer(ev)
    pw.writerow(['rep','arm','elf_sha256',*process_fields,'wait4_cpu_ns','wait4_wall_ns','maxrss_kib','involuntary_switches'])
    ew.writerow(['rep','arm','rate',*event_fields])
    for rep in range(a.reps):
        for j,rate in enumerate([60000,240000]):
            arms=[('baseline',a.baseline),('candidate',a.candidate)]
            if (rep+j)%2: arms.reverse()
            for arm,binary in arms:
                with tempfile.TemporaryFile() as out:
                    start=time.monotonic_ns()
                    child=subprocess.Popen([str(binary.resolve()),str(rate)],stdout=out)
                    _,st,ru=os.wait4(child.pid,0)
                    elapsed=time.monotonic_ns()-start
                    child.returncode=os.waitstatus_to_exitcode(st)
                    assert child.returncode==0, (rep,rate,arm,child.returncode)
                    out.seek(0)
                    rows=[s.decode().strip().split(',') for s in out]
                assert len(rows)==11 and len(rows[-1])-1==len(process_fields)
                for row in rows[:-1]:
                    assert row[0]=='event' and len(row)-1==len(event_fields)
                    ew.writerow([rep,arm,rate,*row[1:]])
                pw.writerow([rep,arm,hashlib.sha256(binary.read_bytes()).hexdigest(),*rows[-1][1:],
                             round((ru.ru_utime+ru.ru_stime)*1e9),elapsed,ru.ru_maxrss,ru.ru_nivcsw])
                pr.flush()
                ev.flush()

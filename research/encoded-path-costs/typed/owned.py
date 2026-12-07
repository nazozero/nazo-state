"""Run from Linux with candidate executables A and B built from probe.rs."""
import csv
import hashlib
import itertools
import os
import subprocess
import sys
from pathlib import Path

folder = Path(sys.argv[1]).resolve()
cpu = sys.argv[2]
writer = csv.writer(sys.stdout, lineterminator='\n')
writer.writerow(['round','arm','key_input_bytes','keys','reps','time_ns','process_cpu_s','maxrss_kib','sha256'])
digests = {a: hashlib.sha256((folder/a).read_bytes()).hexdigest() for a in ('A','B')}
for iteration, order in enumerate(itertools.permutations(('A','AA','B'))):
    for width, keys in [(4096,64),(17,64),(17,1),(4096,1),(17,16),(4096,16),(17,4),(4096,4)]:
        reps = max(8192,(4194304 if width==17 else 524288)//keys)
        for arm in order:
            artifact = 'A' if arm=='AA' else arm
            process = subprocess.Popen(['taskset','-c',cpu,folder/artifact,str(width),str(keys),str(reps)],stdout=subprocess.PIPE, text=True)
            _, status, usage = os.wait4(process.pid,0)
            process.returncode=os.waitstatus_to_exitcode(status)
            assert process.returncode==0
            value=int(process.stdout.read())
            writer.writerow([iteration,arm,width,keys,reps,value,round(usage.ru_utime+usage.ru_stime,6),usage.ru_maxrss,digests[artifact]])
            sys.stdout.flush()

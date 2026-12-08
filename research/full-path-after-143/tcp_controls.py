"""Compare TCP Memory endpoints with real concurrent INCR and a million live keys."""
from pathlib import Path
import itertools
import os
import subprocess
import sys
import tempfile

candidate = Path(__file__).resolve().parent
base, change = map(Path,sys.argv[1:])
cpus = sorted(os.sched_getaffinity(0))
assert len(cpus)>=2
placements = [(1,str(cpus[-1]),','.join(map(str,cpus[:-1])),0)]
placements.append((2,','.join(map(str,cpus[-2:])),','.join(map(str,cpus[:-2] or cpus[:1])),int(len(cpus)==2)))
print('round,arm,server_cpus,shared_client_core,case,connections,pipeline,batches_per_conn,offered_ops_s,rate,server_cpu_ns_op,p99_pipeline_ns,p99_planned_ns,server_pss_kib,io_workers_above_5pct',flush=True)
with tempfile.TemporaryDirectory() as tmp:
    client = Path(tmp)/'tcp_controls'
    subprocess.run(['rustc','+1.100.0','--edition=2024','-O',candidate/'tcp_controls.rs','-o',client],check=True)
    for count,server_cpu,client_cpu,shared in placements:
        for i,order in enumerate(itertools.permutations('AXB')):
            for letter in order:
                binary = change if letter=='B' else base
                server = subprocess.Popen(['taskset','-c',server_cpu,binary,'127.0.0.1:0','12'],stdout=subprocess.PIPE)
                try:
                    port = int(server.stdout.readline().strip().split(b':')[-1])
                    result=subprocess.check_output(['taskset','-c',client_cpu,client,'127.0.0.1:'+str(port),str(server.pid)],text=True,timeout=120)
                    for row in result.splitlines():
                        if count==2 and row.startswith('counter,4,16,2048,0,'):
                            assert int(row.split(',')[-1])==2,'two active I/O workers required'
                        print(f'{i},{letter},{count},{shared},{row}',flush=True)
                finally:
                    server.terminate()
                    server.wait(timeout=10)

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
server_cpu = str(cpus[-1])
client_cpu = ','.join(map(str,cpus[:-1]))
print('round,arm,case,connections,pipeline,batches_per_conn,offered_ops_s,rate,server_cpu_ns_op,p99_pipeline_ns,p99_planned_ns,server_pss_kib',flush=True)
with tempfile.TemporaryDirectory() as tmp:
    client = Path(tmp)/'tcp_controls'
    subprocess.run(['rustc','+1.100.0','--edition=2024','-O',candidate/'tcp_controls.rs','-o',client],check=True)
    for i,order in enumerate(itertools.permutations('AXB')):
        for letter in order:
            binary = change if letter=='B' else base
            server = subprocess.Popen(['taskset','-c',server_cpu,binary,'127.0.0.1:0','12'],stdout=subprocess.PIPE)
            try:
                port = int(server.stdout.readline().strip().split(b':')[-1])
                result=subprocess.check_output(['taskset','-c',client_cpu,client,'127.0.0.1:'+str(port),str(server.pid)],text=True,timeout=120)
                for row in result.splitlines(): print(f'{i},{letter},{row}',flush=True)
            finally:
                server.terminate()
                server.wait(timeout=10)

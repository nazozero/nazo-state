"""Each round calibrates the baseline once and runs both revisions at identical absolute rates."""
import csv
import itertools
import os
from pathlib import Path
import statistics
import subprocess
import tempfile

base,candidate,data=map(lambda k:Path(os.environ[k]),('BASE','CAND','DATA'))
for tree in [base,candidate]:
    (tree/'examples/typed_arrival.rs').write_bytes((candidate/'research/full-path-after-143/typed_arrival.rs').read_bytes())
    subprocess.run(['cargo','+1.100.0','build','--locked','--release','--features','persistence','--example','typed_arrival'],cwd=tree,check=True)
def measure(root,offer,count):
    with tempfile.TemporaryDirectory(dir=os.environ['RUNNER_TEMP']) as store:
        exe=root/'target/release/examples/typed_arrival'
        return list(csv.reader(subprocess.check_output([exe,store,str(offer),str(count)],text=True).splitlines()))
with (data/'typed-arrival.csv').open('w',buffering=1) as outf,(data/'typed-writers.csv').open('w',buffering=1) as outw:
    summary,threads=csv.writer(outf),csv.writer(outw)
    summary.writerow('round arm fraction baseline_rate offered count actual_rate cpu_ns call_p99_ns admission_delay_p99_ns planned_p99_ns'.split())
    threads.writerow('round arm fraction writer completed_at_planned_half call_p99_ns planned_p99_ns mean_start_delay_ns'.split())
    for i,order in enumerate(itertools.permutations('AXB')):
        speed=statistics.median(float(measure(base,0,320)[0][2]) for _ in range(3))
        for fraction in ([.7,1.1] if i%2==0 else [1.1,.7]):
            offer=max(1,round(speed*fraction))
            for arm in order:
                allrows=measure(candidate if arm=='B' else base,offer,1024)
                total,*writers=allrows
                assert total[0]=='all' and len(writers)==4
                summary.writerow([i,arm,fraction,speed,offer,*total[1:]])
                for row in writers:
                    assert row[0]=='writer'
                    threads.writerow([i,arm,fraction,*row[1:]])

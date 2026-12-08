"""Run the parser-only binary against two independent processes of the same baseline ELF."""
import csv
import importlib.util
from pathlib import Path
import statistics
import sys

spec = importlib.util.spec_from_file_location('trial', Path(__file__).parent/'tcp'/'trial.py')
trial = importlib.util.module_from_spec(spec)
spec.loader.exec_module(trial)
out = Path(sys.argv[3])
cases = [('write-group','incr64',1024),('write-group','mixed',1024),
         ('sync-published','incr16',1024),('sync-published','mixed',768),
         ('sync-published','shared',480),('memory','shared',512)]
with (out/'tcp-control.csv').open('w') as f:
    writer=csv.writer(f)
    writer.writerow(['round','arm','mode','shape','units_per_s','cpu_ns','batch_p99_us','warm_pss_kib'])
    for mode,shape,loops in cases:
        windows=[]
        for i,order in enumerate(['AXB','BXA','XBA','ABX','BAX','XAB']):
            r={}
            for arm in order:
                binary=trial.HEAD if arm=='B' else trial.BASE
                cpus=trial.SERVER[:2] if shape=='shared' else trial.SERVER[:1]
                r[arm]=trial.run(binary,mode,shape,loops,cpus)
                writer.writerow([i,arm,mode,shape,*r[arm]]);f.flush()
            windows.append(r)
        for i,name in enumerate(['throughput','cpu','p99','pss']):
            relative=[r['B'][i]/(r['A'][i]*r['X'][i])**.5 for r in windows]
            repeat=[r['X'][i]/r['A'][i] for r in windows]
            print(mode,shape,name,
                  'B/sqrt(AX) median',round(statistics.median(relative),4),
                  'X/A median,min,max',*[round(v,4) for v in (statistics.median(repeat),min(repeat),max(repeat))],
                  'rounds B below both',sum(r['B'][i]<min(r['A'][i],r['X'][i]) for r in windows),
                  'medians A/B',round(statistics.median(r['A'][i] for r in windows),3),
                  round(statistics.median(r['B'][i] for r in windows),3),flush=True)

import json, math, os, random, statistics, subprocess, tempfile, time
from pathlib import Path
import argparse
parser = argparse.ArgumentParser()
for name in ('control', 'variant', 'load', 'output'):
    parser.add_argument(name, type=Path)
args = parser.parse_args()
control, variant, load, ev = (x.resolve() for x in (args.control, args.variant, args.load, args.output))
ev.mkdir(parents=True, exist_ok=True)
cpus=sorted(os.sched_getaffinity(0))
srvs=set(cpus[:4]); clients=set(cpus[4:8])
assert len(srvs)==4 and len(clients)==4
def pin(cpus):
    return lambda: os.sched_setaffinity(0,cpus)
def sample(exe,mode,kind):
    with tempfile.TemporaryDirectory() as d:
        a=[str(exe),'127.0.0.1:0','4']
        if mode!='Memory': a += [d,mode]
        p=subprocess.Popen(a,stdout=subprocess.PIPE,preexec_fn=pin(srvs))
        try:
            line=p.stdout.readline().decode().strip()
            assert line,line
            port=line.rsplit(':',1)[1]
            return json.loads(subprocess.check_output([str(load),port,str(kind),'2000',str(p.pid)],timeout=30,preexec_fn=pin(clients)))
        finally:
            p.terminate();p.wait(timeout=5)
rng=random.Random(15877)
cells=[('Memory',0),('Memory',1),('Memory',2),('write-group',2)]
out=[]
header={'control_commit':'88a1e322d7a01e762a956d109cdf10eee987bbd4','variant':'only plain GET/SET/MGET/MSET gate','warmup_ms':500,'sample_ms':2000,'clients':4,'pipeline':16,'server_cpus':sorted(srvs),'client_cpus':sorted(clients)}
(ev/'dispatch-metadata.json').write_text(json.dumps(header,indent=2)+'\n')
with (ev/'dispatch-runs.jsonl').open('w') as f:
    for i in range(6):
        for mode,kind in rng.sample(cells,len(cells)):
            for role in rng.sample(['a1','a2','b'],3):
                r=sample(variant if role=='b' else control,mode,kind)
                row={'block':i,'mode':mode,'kind':kind,'role':role,**r}
                out.append(row);print(json.dumps(row),file=f,flush=True)
def summary(x):
    return [round(y,4) for y in (statistics.median(x),min(x),max(x))]
for mode,kind in cells:
    estimates={}
    for k in ('cmd_s','p99_us','p999_us','server_cpu_ns_op'):
        rs=[[r[k] for r in sorted([r for r in out if r['mode']==mode and r['kind']==kind and r['block']==i],key=lambda r:r['role'])] for i in range(6)]
        aa=[b/a for a,b,_ in rs];ab=[c/math.sqrt(a*b) for a,b,c in rs]
        estimates[k]={'AA':summary(aa),'AB':summary(ab),'candidate_above_1':sum(v>1 for v in ab)}
    print(mode,kind,json.dumps(estimates))

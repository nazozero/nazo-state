"""Counterbalanced fixed-offer sweeps. Run with python run.py --help."""
import argparse
import json
import statistics
import subprocess
import tempfile
from pathlib import Path

def main():
    p=argparse.ArgumentParser()
    p.add_argument("--binary", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--storage", type=Path, required=True)
    p.add_argument("--one-cpu", default="5")
    p.add_argument("--four-cpus", default="1,2,3,4")
    p.add_argument("--reps", type=int, default=3)
    p.add_argument("--section", choices=["all","single","parallel"], default="all")
    a=p.parse_args()
    profiles=[
        ("one-uniform-80-20",a.one_cpu,"memory",8192,0,20),
        ("one-hot-incr",a.one_cpu,"memory",256,95,100),
        ("one-sync-incr",a.one_cpu,"sync",32,95,100),
        ("four-uniform-80-20",a.four_cpus,"memory",8192,0,20),
        ("four-hot-incr",a.four_cpus,"memory",256,95,100),
        ("four-wide-read",a.four_cpus,"memory",65536,0,0),
        ("four-wide-hot-50-50",a.four_cpus,"memory",65536,95,50),
        ("four-sync-incr",a.four_cpus,"sync",32,95,100)]
    a.storage.mkdir(exist_ok=True, parents=True)
    a.out.parent.mkdir(exist_ok=True, parents=True)
    with a.out.open("x", buffering=1) as out:
        for profile,cpus,mode,keys,hot,writes in profiles:
            if a.section=="single" and not profile.startswith("one"):continue
            if a.section=="parallel" and not profile.startswith("four"):continue
            jobs=131072 if mode=="memory" else 640
            def run(engine,rate,rep,load):
                seed=3390151+rep
                with tempfile.TemporaryDirectory(dir=a.storage) as directory:
                    cmd=[str(a.binary.resolve()),engine,mode,cpus,str(keys),str(hot),str(writes),
                         str(rate),str(jobs),str(seed),directory]
                    result=json.loads(subprocess.check_output(cmd,text=True))
                result.update(profile=profile,rep=rep,load=load)
                print(json.dumps(result,separators=(",",":")),file=out)
                return jobs*1e9/result["request_wall_ns"]
            rates={e:[] for e in ["nazo","kevy"]}
            for r in range(a.reps):
                for e in (["nazo","kevy"] if r%2==0 else ["kevy","nazo"]):
                    rates[e].append(run(e,0,r,"unpaced"))
            base=min(statistics.median(v) for v in rates.values())
            print(profile,"slower unpaced",int(base),flush=True)
            fractions=[0.25,0.65,1.0,1.6,2.5]
            for r in range(a.reps):
                order=fractions[r:]+fractions[:r]
                for factor in order:
                    rate=max(1,round(base*factor))
                    if mode=="memory":
                        run("noop",rate,r,factor)
                    for e in (["nazo","kevy"] if (r+fractions.index(factor))%2==0 else ["kevy","nazo"]):
                        run(e,rate,r,factor)
if __name__=="__main__":
    main()

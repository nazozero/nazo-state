import json,os,sys,subprocess
from pathlib import Path
root=Path(__file__).resolve().parent
host=sys.argv[1]
h=("0js","78t","bad").index(host)
old=Path("/tmp/nazo-memory-check-v2")
pin=json.loads((old/f"{host}.jsonl").read_text().splitlines()[0])["pin"]
with (root/f"{host}-slots.jsonl").open("x",buffering=1) as out:
    for r in range(4):
        for j in range(2):
            arms=["nazo","kevy","slots"]
            i=(h+r//2+j)%3
            order=arms[i:]+arms[:i]
            if (r+h+j)%2:order.reverse()
            for arm in order:
                seed=str(521329+r*65537)
                args=[root/"slots",seed,pin] if arm=="slots" else [old/"off",arm,"take","8",seed,pin]
                env=os.environ.copy()
                env.pop("LD_PRELOAD",None)
                if j:env["LD_PRELOAD"]="/lib/x86_64-linux-gnu/libjemalloc.so.2"
                p=subprocess.run(["taskset","-c",pin,*args],env=env,capture_output=True,text=True)
                row=dict(host=host,r=r,arm=arm,jem=bool(j),status=p.returncode)
                if p.returncode==0:row["m"]=json.loads(p.stdout)
                else:row["error"]=p.stderr
                print(json.dumps(row),file=out)
                assert p.returncode==0 and row["m"]["verified_keys"]==65536

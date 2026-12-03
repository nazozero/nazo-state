import os,json,sys,subprocess
from pathlib import Path
root=Path(__file__).resolve().parent
host=sys.argv[1]; h=("0js","78t","bad").index(host)
pin=json.loads((Path("/tmp/nazo-memory-check-v2")/f"{host}.jsonl").read_text().splitlines()[0])["pin"]
with (root/f"{host}-remove.jsonl").open("x",buffering=1) as out:
    for r in range(4):
        for j in (False,True):
            order=["split.elf","direct-remove"]
            if (r+h+int(j))%2: order.reverse()
            for arm in order:
                env=os.environ.copy()
                env.pop("LD_PRELOAD",None)
                if j:env["LD_PRELOAD"]="/lib/x86_64-linux-gnu/libjemalloc.so.2"
                p=subprocess.run(["taskset","-c",pin,root/arm,"nazo","take","8",str(762331+65537*r),pin],env=env,capture_output=True,text=True)
                row=dict(host=host,r=r,arm=arm,jem=j,status=p.returncode)
                if p.returncode==0:row["m"]=json.loads(p.stdout)
                else:row["error"]=p.stderr
                print(json.dumps(row),file=out)
                assert p.returncode==0 and row["m"]["verified_keys"]==65536

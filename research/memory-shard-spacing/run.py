"""Four rounds per host in forward/reverse pairs. All raw observations retained."""
import hashlib, json, os, subprocess, sys
from pathlib import Path
root=Path(__file__).resolve().parent
host,suite=sys.argv[1:]
h=("0js","78t","bad").index(host)
pin=json.loads((Path("/tmp/nazo-memory-check-v2")/f"{host}.jsonl").read_text().splitlines()[0])["pin"]
full=Path("/tmp/nazo-codec-01/life/selected-memory")
native=Path("/tmp/nazo-memory-check-v2/off")
mi=root/"libmimalloc.so.3.0"
jem=Path("/lib/x86_64-linux-gnu/libjemalloc.so.2")
def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()
files={str(p):sha(p) for p in (native,full,mi,jem)} if suite=="alloc" else {a:sha(root/(a+".elf")) for a in ("base","compact","split")}
assert suite in ("alloc","layout")
if suite=="alloc":
    assert files[str(native)].startswith("6af8d372") and files[str(full)].startswith("a28e87aa")
(root/(host+"-"+suite+"-ids.json")).write_text(json.dumps(files,indent=2))
with (root/(host+"-"+suite+".jsonl")).open("x",buffering=1) as out:
    for r in range(4):
        seed=str(976813+r*65537)
        if suite=="layout":
            cells=[("read",s,n) for s in (8,256) for n in (1,4)]+[("take",8,4)]
            arms=[("base","nazo"),("compact","nazo"),("split","nazo"),("base","kevy")]
        else:
            cells=[("take",8,4),("record",8,4),("mixed",8,4),("bytes4k",8,4)]
            arms=[(a,e) for a in ("system","jem","mi") for e in ("nazo","kevy")]
        for k,(work,shards,callers) in enumerate(cells):
            cpus=",".join(pin.split(",")[:callers])
            for timed in (False,True) if work in ("record","mixed","bytes4k") else (False,):
                idx=(h+r//2+k+int(timed))%len(arms)
                order=arms[idx:]+arms[:idx]
                if (r+h+k+int(timed))%2:order.reverse()
                for arm,eng in order:
                    env=os.environ.copy()
                    env.pop("LD_PRELOAD",None)
                    if arm in ("jem","mi"):env["LD_PRELOAD"]=str(jem if arm=="jem" else mi)
                    if work in ("read","take"):
                        binary=root/(arm+".elf") if suite=="layout" else native
                        args=[binary,eng,work,str(shards),seed,cpus]
                    else:
                        w={"record":"take","bytes4k":"read","mixed":"mixed80"}[work]
                        keys=65536 if work=="record" else 4096
                        n={"record":16384,"mixed":65536,"bytes4k":262144}[work]
                        args=[full,eng,"memory","latency" if timed else "throughput",work,w,"4",str(keys),str(n),"8",seed,"unused",pin+","+pin.split(",")[0]]
                    p=subprocess.run(["taskset","-c",cpus,*args],env=env,text=True,capture_output=True)
                    row=dict(host=host,r=r,suite=suite,work=work,shards=shards,callers=callers,timed=timed,arm=arm,engine=eng,status=p.returncode)
                    if p.returncode==0:row["m"]=json.loads(p.stdout)
                    else:row["error"]=p.stderr
                    print(json.dumps(row,separators=(",",":")),file=out)
                    assert p.returncode==0 and row["m"]["verified_keys"] in (4096,65536)

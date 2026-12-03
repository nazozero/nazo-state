import itertools, json, os, subprocess, sys
from pathlib import Path
root=Path(__file__).resolve().parent
host=sys.argv[1]
pin=json.loads((Path("/tmp/nazo-memory-check-v2")/f"{host}.jsonl").read_text().splitlines()[0])["pin"].split(",")
h=("0js","78t","bad").index(host)
# Fixed after geometry screening; retain the original load as a replication and adverse controls.
cells=[("bytes4k","read",8,4),("bytes4k","read",256,4),("bytes4k","read",8,1),
       ("bytes4k","hot",8,4),("bytes64","write",8,4),("mixed","mixed80",8,4),
       ("bytes64","ttl",8,4),("record","take",8,4)]
with (root/f"{host}-holdout.jsonl").open("x",buffering=1) as out:
    for r in range(4):
        for k,(shape,work,shards,n) in enumerate(cells):
            keys=65536 if work=="take" else 4096
            ops={"read":262144,"hot":131072,"take":16384,"ttl":16384}.get(work,65536)
            for timed in (False,True):
                order=[("base","nazo"),("split","nazo"),("base","kevy")]
                i=(h+k+int(timed)+r//2)%3
                order=order[i:]+order[:i]
                if (r+h+k)%2:order.reverse()
                for arm,eng in order:
                    cpus=",".join(pin[:n])
                    args=["taskset","-c",cpus,root/(arm+"-panel"),eng,"memory","latency" if timed else "throughput",
                          shape,work,str(n),str(keys),str(ops),str(shards),str(1933159+65537*r),"unused",cpus+","+pin[0]]
                    p=subprocess.run(args,text=True,capture_output=True)
                    row=dict(host=host,r=r,arm=arm,engine=eng,timed=timed,shards=shards,callers=n,work=work,shape=shape,status=p.returncode)
                    if p.returncode==0:row["m"]=json.loads(p.stdout)
                    else:row["error"]=p.stderr
                    print(json.dumps(row,separators=(",",":")),file=out)
                    assert p.returncode==0 and row["m"]["ops"]==n*ops and row["m"]["verified_keys"]==keys

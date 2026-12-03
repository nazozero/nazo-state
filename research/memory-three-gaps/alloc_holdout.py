from pathlib import Path
import os,json,subprocess,sys
p=Path(__file__).resolve().parent
host=sys.argv[1]; h=("0js","78t","bad").index(host)
pin=json.loads((Path("/tmp/nazo-memory-check-v2")/f"{host}.jsonl").read_text().splitlines()[0])["pin"].split(",")
binary=Path("/tmp/nazo-memory-cost-03/split-panel")
cells=[("record","take",8,4),("bytes4k","read",8,1),("bytes4k","read",256,4),("bytes4k","read",8,4),("mixed","mixed80",8,4),("bytes64","write",8,4),("bytes64","ttl",8,4),("bytes4k","hot",8,4)]
with (p/f"{host}-alloc.jsonl").open("x",buffering=1) as out:
 for r in range(4):
  for k,(shape,work,shards,n) in enumerate(cells):
   cpus=",".join(pin[:n])
   ops={"read":262144,"hot":131072,"take":16384,"ttl":16384}.get(work,65536)
   for timed in (False,True):
    arms=[(e,a) for e in ("nazo","kevy") for a in ("sys","tc")]
    j=(h+k+r//2+int(timed))%4; arms=arms[j:]+arms[:j]
    if (h+k+r)%2:arms.reverse()
    for e,a in arms:
     env=os.environ.copy();env.pop("LD_PRELOAD",None)
     if a=="tc":env["LD_PRELOAD"]=str(p/"libtc.so")
     cmd=["taskset","-c",cpus,binary,e,"memory","latency" if timed else "throughput",shape,work,str(n),str(65536 if work=="take" else 4096),str(ops),str(shards),str(460871+r*65537),"unused",cpus+","+pin[0]]
     v=subprocess.run(cmd,capture_output=True,text=True,env=env)
     row=dict(host=host,r=r,shape=shape,work=work,t=n,s=shards,a=a,e=e,timed=timed,rc=v.returncode)
     if v.returncode==0:row["m"]=json.loads(v.stdout)
     else:row["error"]=v.stderr
     print(json.dumps(row,separators=(",",":")),file=out)
     assert v.returncode==0 and row["m"]["ops"]==ops*n

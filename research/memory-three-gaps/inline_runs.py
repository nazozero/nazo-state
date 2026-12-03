import os,sys,json,subprocess
from pathlib import Path
p=Path(__file__).resolve().parent;host=sys.argv[1];h=["0js","78t","bad"].index(host)
pins=json.loads((Path("/tmp/nazo-memory-check-v2")/f"{host}.jsonl").read_text().splitlines()[0])["pin"].split(",")
with (p/f"{host}-inline.jsonl").open("x",buffering=1) as out:
 for rnd in range(4):
  for k,(n,s) in enumerate(((1,8),(4,256),(4,8))):
   cpus=",".join(pins[:n])
   for a in ("sys","tc"):
    arms=[("hold-stock","nazo"),("typed","nazo"),("inline-stock","nazo"),("inline-typed","nazo"),("outline-typed","nazo"),("hold-stock","kevy")]
    j=(k+h+rnd//2)%len(arms);arms=arms[j:]+arms[:j]
    if (rnd+h+k)%2:arms.reverse()
    for b,e in arms:
     env=os.environ.copy();env.pop("LD_PRELOAD",None)
     if a=="tc":env["LD_PRELOAD"]=str(p/"libtc.so")
     v=subprocess.run(["taskset","-c",cpus,p/b,e,"memory","throughput","bytes4k","read",str(n),"4096","262144",str(s),str(4515389+rnd*65537),"unused",cpus+","+pins[0]],capture_output=True,text=True,env=env)
     r=dict(host=host,r=rnd,n=n,s=s,a=a,e=e,b=b,rc=v.returncode)
     if not v.returncode:r["m"]=json.loads(v.stdout)
     else:r["error"]=v.stderr
     print(json.dumps(r,separators=(",",":")),file=out)
     assert not v.returncode and r["m"]["ops"]==n*262144

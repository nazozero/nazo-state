import os,sys,json,subprocess
from pathlib import Path
p=Path(__file__).resolve().parent;host=sys.argv[1];h=["0js","78t","bad"].index(host)
pins=json.loads((Path("/tmp/nazo-memory-check-v2")/f"{host}.jsonl").read_text().splitlines()[0])["pin"].split(",")
cells=[("bytes4k","read",1,8),("bytes4k","read",4,256),("record","take",4,8),("bytes4k","read",4,8),("bytes4k","hot",4,8),("mixed","mixed80",4,8),("bytes64","write",4,8),("bytes64","ttl",4,8)]
with (p/f"{host}-combine.jsonl").open("x",buffering=1) as out:
 for rnd in range(4):
  for k,(shape,work,n,s) in enumerate(cells):
   cpus=",".join(pins[:n]);ops={"take":16384,"read":262144,"ttl":16384,"hot":131072}.get(work,65536)
   for timed in (False,True):
    arms=[("nazo","stock"),("nazo","owned"),("kevy","stock")]
    if work=="read":arms+= [("nazo","prefix")]
    for a in ("sys","tc"):
     j=(k+rnd//2+h+int(timed)+int(a=="tc"))%len(arms);order=arms[j:]+arms[:j]
     if (k+rnd+h)%2:order.reverse()
     for e,b in order:
      env=os.environ.copy();env.pop("LD_PRELOAD",None)
      if a=="tc":env["LD_PRELOAD"]=str(p/"libtc.so")
      args=["taskset","-c",cpus,p/("hold-"+b),e,"memory","latency" if timed else "throughput",shape,work,str(n),str(65536 if work=="take" else 4096),str(ops),str(s),str(2023393+rnd*65537),"unused",cpus+","+pins[0]]
      proc=subprocess.run(args,capture_output=True,text=True,env=env)
      r=dict(host=host,r=rnd,e=e,b=b,a=a,timed=timed,shape=shape,work=work,n=n,s=s,rc=proc.returncode)
      if proc.returncode==0:r["m"]=json.loads(proc.stdout)
      else:r["error"]=proc.stderr
      print(json.dumps(r,separators=(",",":")),file=out)
      assert proc.returncode==0 and r["m"]["ops"]==n*ops

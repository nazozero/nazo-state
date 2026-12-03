# Matched compiler target for the official opponent. Stop after a fixed four rounds per host.
import os,json,sys,subprocess
from pathlib import Path
p=Path(__file__).resolve().parent;host=sys.argv[1];h=["0js","78t","bad"].index(host)
pins=json.loads((Path("/tmp/nazo-memory-check-v2")/f"{host}.jsonl").read_text().splitlines()[0])["pin"].split(",")
with (p/f"{host}-arch.jsonl").open("x",buffering=1) as out:
 for rnd in range(4):
  for k,(n,s) in enumerate(((1,8),(4,256),(4,8))):
   cpus=",".join(pins[:n])
   for a in ("sys","tc"):
    for isa in ("v3","hold"):
     arms=[("stock","kevy"),("stock","nazo"),("word","nazo"),("owned","nazo")]
     j=(k+rnd//2+h+int(isa=="v3")+int(a=="sys"))%4;order=arms[j:]+arms[:j]
     if (k+rnd+h)%2:order.reverse()
     for b,e in order:
      env=os.environ.copy();env.pop("LD_PRELOAD",None)
      if a=="tc":env["LD_PRELOAD"]=str(p/"libtc.so")
      cmd=["taskset","-c",cpus,p/(isa+"-"+b),e,"memory","throughput","bytes4k","read",str(n),"4096","262144",str(s),str(2851423+rnd*65537),"unused",cpus+","+pins[0]]
      v=subprocess.run(cmd,capture_output=True,text=True,env=env)
      row=dict(host=host,r=rnd,n=n,s=s,a=a,isa=isa,b=b,e=e,rc=v.returncode)
      if not v.returncode:row["m"]=json.loads(v.stdout)
      else:row["error"]=v.stderr
      print(json.dumps(row,separators=(",",":")),file=out)
      assert not v.returncode and row["m"]["ops"]==262144*n

from pathlib import Path
import json,sys,os,subprocess
p=Path(__file__).resolve().parent;h=sys.argv[1];i=["0js","78t","bad"].index(h)
pin=json.loads((Path("/tmp/nazo-memory-check-v2")/f"{h}.jsonl").read_text().splitlines()[0])["pin"]
with (p/f"{h}-cycles.jsonl").open("x",buffering=1) as out:
 for r in range(4):
  arms=[(e,a) for e in ("nazo","kevy") for a in ("sys","tc","jem")]
  k=(i+r//2)%len(arms);arms=arms[k:]+arms[:k]
  if (r+i)%2:arms.reverse()
  for e,a in arms:
   env=os.environ.copy();env.pop("LD_PRELOAD",None)
   if a!="sys":env["LD_PRELOAD"]=str(p/"libtc.so") if a=="tc" else "/lib/x86_64-linux-gnu/libjemalloc.so.2"
   v=subprocess.run(["taskset","-c",pin,p/"cycle",e,str(760889+65537*r),pin],capture_output=True,text=True,env=env)
   row=dict(host=h,r=r,e=e,a=a,rc=v.returncode)
   if v.returncode==0:row["m"]=json.loads(v.stdout)
   else:row["error"]=v.stderr
   print(json.dumps(row,separators=(",",":")),file=out)
   assert v.returncode==0 and row["m"]["ops"]==65536*12

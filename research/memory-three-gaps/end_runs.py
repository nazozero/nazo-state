import os,sys,json,subprocess
from pathlib import Path
p=Path(__file__).resolve().parent;host=sys.argv[1];h=["0js","78t","bad"].index(host)
pins=json.loads((Path("/tmp/nazo-memory-check-v2")/f"{host}.jsonl").read_text().splitlines()[0])["pin"].split(",")
with (p/f"{host}-touch.jsonl").open("x",buffering=1) as out:
 for rnd in range(4):
  for k,(n,s) in enumerate(((1,8),(4,256))):
   cpus=",".join(pins[:n])
   for size,d in ((4096,0),(4096,1),(4096,2),(3840,2),(4352,2)):
    for a in ("sys","tc"):
     for e in (("nazo","kevy") if (rnd+k+h+d)%2==0 else ("kevy","nazo")):
      env=dict(os.environ,VALUE_BYTES=str(size));env.pop("LD_PRELOAD",None)
      if a=="tc":env["LD_PRELOAD"]=str(p/"libtc.so")
      v=subprocess.run(["taskset","-c",cpus,p/"touch",e,"d"+str(d),str(s),str(3024871+rnd*65537),cpus],capture_output=True,text=True,env=env)
      r=dict(host=host,r=rnd,n=n,s=s,size=size,d=d,a=a,e=e,rc=v.returncode)
      if not v.returncode:r["m"]=json.loads(v.stdout)
      else:r["error"]=v.stderr
      print(json.dumps(r,separators=(",",":")),file=out)
      assert v.returncode==0 and r["m"]["ops"]==524288*n
s=(p/"paired.py").read_text().replace('-combine.jsonl','-tbb.jsonl').replace('if work=="read":arms+= [("nazo","prefix")]','').replace('for a in ("sys","tc"):','for a in ("tbb",):').replace('if a=="tc":env["LD_PRELOAD"]=str(p/"libtc.so")','env["LD_LIBRARY_PATH"]=str(p/"tbblib");env["LD_PRELOAD"]=str(p/"tbblib/libtbbmalloc_proxy.so.2")')
exec(compile(s,"paired.py","exec"))

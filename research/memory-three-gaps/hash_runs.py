import json,os,subprocess,sys
from pathlib import Path
p=Path(__file__).resolve().parent;host=sys.argv[1];h=["0js","78t","bad"].index(host)
cpus=json.loads((Path("/tmp/nazo-memory-check-v2")/f"{host}.jsonl").read_text().splitlines()[0])["pin"].split(",")
with (p/f"{host}-hash.jsonl").open("x",buffering=1) as out:
 for r in range(6):
  for k,(n,s) in enumerate(((1,8),(4,256),(4,8))):
   arms=["nazo","kevy","primed","prefix"]
   j=(r//2+h+k)%4;arms=arms[j:]+arms[:j]
   if (r+h+k)%2:arms.reverse()
   pin=",".join(cpus[:n])
   for a in arms:
    proc=subprocess.run(["taskset","-c",pin,p/"prefix-control",a,"read",str(s),str(861829+r*65537),pin],capture_output=True,text=True)
    row=dict(host=host,r=r,n=n,s=s,a=a,rc=proc.returncode)
    if proc.returncode==0:row["m"]=json.loads(proc.stdout)
    else:row["error"]=proc.stderr
    print(json.dumps(row,separators=(",",":")),file=out)
    assert not proc.returncode and row["m"]["ops"]==n*524288 and row["m"]["verified_keys"]==4096

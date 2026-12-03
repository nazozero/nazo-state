import os,sys,subprocess,json,tempfile
from pathlib import Path
root=Path(__file__).resolve().parent
host=sys.argv[1]; h=("0js","78t","bad").index(host)
pin=json.loads((Path("/tmp/nazo-memory-check-v2")/f"{host}.jsonl").read_text().splitlines()[0])["pin"].split(",")
with (root/f"{host}-persist.jsonl").open("x",buffering=1) as out:
    for r in range(4):
        for mode in ("write","sync"):
            for size,threads in ((64,1),(4096,4)):
                for arm in (("base","split") if (r+h)%2==0 else ("split","base")):
                    with tempfile.TemporaryDirectory(dir=root) as work:
                        args=["taskset","-c",",".join(pin[:threads]),root/f"{arm}-{mode}",work+"/db","8","1024","1024",str(size),str(threads),"1",str(2048//threads),str(994339+r*65537),"false"]
                        env=dict(os.environ,BYTE_PUT="generic",PANEL_FINAL_ONLY="1",PANEL_READ_PERCENT="0",PANEL_ROTATION_BYTES=str(2**40))
                        p=subprocess.run(args,env=env,text=True,capture_output=True)
                        row=dict(host=host,r=r,mode=mode,size=size,threads=threads,arm=arm,status=p.returncode)
                        if p.returncode==0:row["m"]={k:int(v) for k,v in (l.split("\t") for l in p.stdout.splitlines())}
                        else:row["error"]=p.stderr
                        print(json.dumps(row),file=out)
                        assert p.returncode==0 and row["m"]["verified_live"]==row["m"]["verified_live_reopen"]==1024 and row["m"]["operations"]==2048
